//! Sign in with Google, Discord and GitHub (`docs/port/backend.md` §3b, Super's decision 2026-12-15). Our server is
//! the OAuth client: the providers only ever see `<public URL>/api/v1/oauth/<provider>/callback`, and the game never
//! sees a provider's token.
//!
//! 1. The client makes a PKCE pair and opens `GET /oauth/<p>/start?challenge&return[&link]` in a browser; `return` is
//!    `<public>/play/app/` (web) or `http://127.0.0.1:<port>/oauth` (a native client's loopback, RFC 8252 §7.3), and
//!    `link` a one-use ticket from `POST /oauth/link-ticket` (the browser carries no Bearer).
//! 2. The server keeps the pending sign-in in memory (10 minutes) and sends the browser to the provider (code flow,
//!    its own PKCE, `state`, Google's `nonce`, the smallest scope).
//! 3. The callback trades the code for the provider's stable user id (the tokens are dropped at once) and sends the
//!    browser back to `return?login=<code>`: a one-use login code, 60 s, bound to the client's challenge.
//! 4. The client redeems it with its verifier (`POST /oauth/redeem`): a device token, a link, or a conflict.
//!
//! What is kept (`logins`): `<provider>:<user id>` → account, and `device:<SHA-256>` for the device tokens of
//! accounts signed in with a provider on another device. Never a provider token, email, name or picture.
use crate::{db, error, guest_login, json, new_token, parse, Account, Backend, Reply, Request};
use data_encoding::BASE64URL_NOPAD;
use rusqlite::{params, OptionalExtension};
use rusty1v1_protocol::api::{
    LinkTicket, OAuthConflict, OAuthDone, OAuthProviders, OAuthRedeem, PREFIX,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// This feature's table (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "1101_logins",
    "CREATE TABLE logins (
        -- '<provider>:<the provider's user id>' (a linked sign-in) or 'device:<SHA-256 of a device token>' (a device
        -- that signed in with a provider; the account's own recovery code stays accounts.login).
        key     TEXT PRIMARY KEY,
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created INTEGER NOT NULL
    );
    CREATE INDEX logins_account ON logins (account);",
)];

/// Every provider this server knows, in the order the client shows them.
pub const PROVIDERS: [&str; 3] = ["google", "discord", "github"];

/// A pending sign-in (start → callback) and a link ticket live this long; a login code [`CODE_LIFE`].
const PENDING_LIFE: Duration = Duration::from_secs(600);
const CODE_LIFE: Duration = Duration::from_secs(60);
/// Each map's hard cap: past it (after dropping what expired) a new entry is refused.
const MAX_ENTRIES: usize = 10_000;
const AGENT: (&str, &str) = ("User-Agent", "rusty1v1-server");

/// One provider's OAuth application (`RUSTY1V1_OAUTH_<P>_*`).
#[derive(Debug, Clone, Default)]
pub struct ProviderConfig {
    /// `google`, `discord` or `github`.
    pub name: String,
    pub client_id: String,
    pub client_secret: String,
    pub auth_url: String,
    pub token_url: String,
    /// Discord's and GitHub's user endpoint (Google's id comes in its `id_token`).
    pub user_url: String,
    /// Google's `iss`.
    pub issuer: String,
}

/// The sign-in providers that are on, and the server's public address (`https://1v1.example.com`).
#[derive(Debug, Clone, Default)]
pub struct Config {
    pub public: String,
    pub providers: Vec<ProviderConfig>,
}

impl Config {
    /// From the environment: `RUSTY1V1_PUBLIC_URL` and, per provider, `RUSTY1V1_OAUTH_<P>_CLIENT_ID` and
    /// `_CLIENT_SECRET` (both, or the provider is off). Testing and self-hosting only: `_AUTH_URL`, `_TOKEN_URL`,
    /// `_USER_URL`, `_ISSUER` point a provider elsewhere (the mock). `None`: no public URL or no provider.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let var = |k: &str| {
            var(k)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let public = var("RUSTY1V1_PUBLIC_URL")?.trim_end_matches('/').to_owned();
        let providers: Vec<_> = PROVIDERS
            .iter()
            .filter_map(|&name| {
                let up = name.to_uppercase();
                let v = |k: &str| var(&format!("RUSTY1V1_OAUTH_{up}_{k}"));
                let (auth, token, user, issuer) = defaults(name);
                Some(ProviderConfig {
                    name: name.to_owned(),
                    client_id: v("CLIENT_ID")?,
                    client_secret: v("CLIENT_SECRET")?,
                    auth_url: v("AUTH_URL").unwrap_or_else(|| auth.into()),
                    token_url: v("TOKEN_URL").unwrap_or_else(|| token.into()),
                    user_url: v("USER_URL").unwrap_or_else(|| user.into()),
                    issuer: v("ISSUER").unwrap_or_else(|| issuer.into()),
                })
            })
            .collect();
        (!providers.is_empty()).then_some(Self { public, providers })
    }
}

/// The real endpoints: authorize, token, user, issuer.
fn defaults(name: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match name {
        "google" => (
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "",
            "https://accounts.google.com",
        ),
        "discord" => (
            "https://discord.com/oauth2/authorize",
            "https://discord.com/api/oauth2/token",
            "https://discord.com/api/users/@me",
            "",
        ),
        _ => (
            "https://github.com/login/oauth/authorize",
            "https://github.com/login/oauth/access_token",
            "https://api.github.com/user",
            "",
        ),
    }
}

/// The smallest scope that gives a stable user id: Google `openid`, Discord `identify`, GitHub none (public data).
fn scope(name: &str) -> &'static str {
    match name {
        "google" => "openid",
        "discord" => "identify",
        _ => "",
    }
}

struct Pending {
    provider: String,
    /// Our PKCE verifier towards the provider.
    verifier: String,
    nonce: String,
    /// The client's PKCE challenge, which its login code is bound to.
    challenge: String,
    ret: String,
    link: Option<u64>,
}

pub(crate) struct Code {
    provider: String,
    subject: String,
    link: Option<u64>,
    challenge: String,
}

type Map<T> = Mutex<HashMap<String, (T, Instant)>>;

pub struct OAuth {
    cfg: Config,
    /// By `state`.
    pending: Map<Pending>,
    /// Login codes.
    pub(crate) codes: Map<Code>,
    /// Link tickets → account.
    tickets: Map<u64>,
}

fn put<T>(m: &Map<T>, key: String, v: T, life: Duration) -> bool {
    let mut m = m.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if m.len() >= MAX_ENTRIES {
        m.retain(|_, (_, until)| *until > now);
    }
    if m.len() >= MAX_ENTRIES {
        return false;
    }
    m.insert(key, (v, now + life));
    true
}

/// Removes `key` (one use, whatever happens next); its value if it has not expired.
fn take<T>(m: &Map<T>, key: &str) -> Option<T> {
    let (v, until) = m.lock().unwrap_or_else(|e| e.into_inner()).remove(key)?;
    (until > Instant::now()).then_some(v)
}

/// 32 random bytes, base64url: a PKCE verifier (RFC 7636 §4.1).
fn verifier() -> Option<String> {
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).ok()?;
    Some(BASE64URL_NOPAD.encode(&b))
}

/// PKCE `S256`: base64url(SHA-256(verifier)).
pub fn challenge(verifier: &str) -> String {
    BASE64URL_NOPAD
        .encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}

/// A device token's key in `logins`.
pub(crate) fn device_login(token: &str) -> String {
    guest_login(token).replacen("guest:", "device:", 1)
}

/// `return` is on the allow-list: exactly the web game's page, or a native client's loopback
/// `http://127.0.0.1:<port>/oauth` (any port, that path only; not `localhost`, RFC 8252 §8.3).
pub fn allowed(public: &str, ret: &str) -> bool {
    if ret == format!("{public}/play/app/") {
        return true;
    }
    let Some((port, path)) = ret
        .strip_prefix("http://127.0.0.1:")
        .and_then(|r| r.split_once('/'))
    else {
        return false;
    };
    path == "oauth"
        && (1..=5).contains(&port.len())
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}

/// Percent-encoding for a query value (RFC 3986 unreserved characters kept).
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `key`'s value in a query string, percent-decoded (`+` is a space).
pub fn param(query: &str, key: &str) -> Option<String> {
    let raw = query
        .split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))?;
    let b = raw.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// A provider's user id as we keep it: short, plain (Google's `sub`, Discord's snowflake, GitHub's number).
fn subject(id: &str) -> Result<String, String> {
    let ok = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| id.to_owned())
        .ok_or_else(|| "the provider's user id is not plain".into())
}

/// Google's `id_token`: its `sub` once `iss`, `aud`, `exp` and `nonce` check out. The token came straight from
/// Google's token endpoint over TLS (our own request), so OpenID Connect Core §3.1.3.7 item 6 lets us skip its
/// signature.
pub fn google_subject(
    id_token: &str,
    p: &ProviderConfig,
    nonce: &str,
    now: u64,
) -> Result<String, String> {
    let payload = id_token.split('.').nth(1).ok_or("id_token: not a JWT")?;
    let bytes = BASE64URL_NOPAD
        .decode(payload.trim_end_matches('=').as_bytes())
        .map_err(|_| "id_token: bad base64")?;
    let c: Value = serde_json::from_slice(&bytes).map_err(|_| "id_token: not JSON")?;
    let iss = c["iss"].as_str().unwrap_or("");
    // Google writes either form.
    if iss != p.issuer && Some(iss) != p.issuer.strip_prefix("https://") {
        return Err("id_token: another issuer".into());
    }
    let aud_ok = match &c["aud"] {
        Value::String(a) => *a == p.client_id,
        Value::Array(v) => v.iter().any(|a| a.as_str() == Some(&p.client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err("id_token: for another application".into());
    }
    if c["exp"].as_u64().is_none_or(|exp| exp <= now) {
        return Err("id_token: expired".into());
    }
    if c["nonce"].as_str() != Some(nonce) {
        return Err("id_token: wrong nonce".into());
    }
    subject(c["sub"].as_str().unwrap_or(""))
}

impl OAuth {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            pending: Mutex::default(),
            codes: Mutex::default(),
            tickets: Mutex::default(),
        }
    }

    fn provider(&self, name: &str) -> Option<&ProviderConfig> {
        self.cfg.providers.iter().find(|p| p.name == name)
    }

    fn redirect_uri(&self, p: &ProviderConfig) -> String {
        format!("{}{PREFIX}/oauth/{}/callback", self.cfg.public, p.name)
    }

    /// `GET /oauth/<p>/start`: where to send the browser.
    fn start(&self, p: &ProviderConfig, query: &str) -> Result<String, (u16, String)> {
        let bad = |why: &str| Err((400, why.to_owned()));
        let theirs = param(query, "challenge").unwrap_or_default();
        if theirs.len() != 43 || BASE64URL_NOPAD.decode(theirs.as_bytes()).is_err() {
            return bad("bad challenge (PKCE S256 expected)");
        }
        let ret = param(query, "return").unwrap_or_default();
        if !allowed(&self.cfg.public, &ret) {
            return bad("this return address is not allowed");
        }
        let link = match param(query, "link") {
            Some(t) => match take(&self.tickets, &t) {
                Some(a) => Some(a),
                None => return bad("unknown or expired link ticket; start again from the game"),
            },
            None => None,
        };
        let (Some(state), Some(nonce), Some(verifier)) = (new_token(), new_token(), verifier())
        else {
            return Err((500, "no randomness".into()));
        };
        let url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&state={state}&code_challenge={}\
             &code_challenge_method=S256{}{}",
            p.auth_url,
            enc(&p.client_id),
            enc(&self.redirect_uri(p)),
            challenge(&verifier),
            match scope(&p.name) {
                "" => String::new(),
                s => format!("&scope={s}"),
            },
            if p.name == "google" {
                format!("&nonce={nonce}")
            } else {
                String::new()
            },
        );
        let pending = Pending {
            provider: p.name.clone(),
            verifier,
            nonce,
            challenge: theirs,
            ret,
            link,
        };
        if !put(&self.pending, state, pending, PENDING_LIFE) {
            return Err((
                503,
                "too many sign-ins at once; try again in a minute".into(),
            ));
        }
        Ok(url)
    }

    /// `GET /oauth/<p>/callback`: back to the client with a login code (or `login_error`); an unknown, used or
    /// expired `state` is an error page and nothing else.
    fn callback(&self, p: &ProviderConfig, query: &str) -> Result<String, (u16, String)> {
        let state = param(query, "state").unwrap_or_default();
        let Some(pending) = take(&self.pending, &state).filter(|x| x.provider == p.name) else {
            return Err((
                400,
                "This sign-in is unknown, expired or already used. Start again from the game."
                    .into(),
            ));
        };
        let back = |what: &str| Ok(format!("{}?login_error={what}", pending.ret));
        let Some(code) = param(query, "code").filter(|_| param(query, "error").is_none()) else {
            return back("cancelled");
        };
        let subject = match self.subject(p, &code, &pending) {
            Ok(s) => s,
            Err(e) => {
                // Never the code or a token: the reasons above carry neither.
                eprintln!("level=warn event=oauth provider={} error={e:?}", p.name);
                return back("provider");
            }
        };
        let Some(login) = new_token() else {
            return back("server");
        };
        let c = Code {
            provider: p.name.clone(),
            subject,
            link: pending.link,
            challenge: pending.challenge.clone(),
        };
        if !put(&self.codes, login.clone(), c, CODE_LIFE) {
            return back("busy");
        }
        Ok(format!("{}?login={login}", pending.ret))
    }

    /// The provider's stable user id for `code`; its tokens go out of scope here, unlogged.
    fn subject(&self, p: &ProviderConfig, code: &str, pending: &Pending) -> Result<String, String> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri(p)),
            ("client_id", &p.client_id),
            ("client_secret", &p.client_secret),
            ("code_verifier", &pending.verifier),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={}", enc(v)))
        .collect::<Vec<_>>()
        .join("&");
        let headers = [
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
            AGENT,
        ];
        let (status, body) =
            rusty1v1_protocol::http::request("POST", &p.token_url, &headers, Some(&form))?;
        if status != 200 {
            return Err(format!("token endpoint: HTTP {status}"));
        }
        let v: Value = serde_json::from_str(&body).map_err(|_| "token endpoint: not JSON")?;
        if p.name == "google" {
            let id = v["id_token"]
                .as_str()
                .ok_or("token endpoint: no id_token")?;
            return google_subject(id, p, &pending.nonce, db::now());
        }
        let access = v["access_token"]
            .as_str()
            .ok_or("token endpoint: no access_token")?;
        let auth = format!("Bearer {access}");
        let headers = [
            ("Authorization", auth.as_str()),
            ("Accept", "application/json"),
            AGENT,
        ];
        let (status, body) = rusty1v1_protocol::http::request("GET", &p.user_url, &headers, None)?;
        if status != 200 {
            return Err(format!("user endpoint: HTTP {status}"));
        }
        let v: Value = serde_json::from_str(&body).map_err(|_| "user endpoint: not JSON")?;
        match &v["id"] {
            Value::String(s) => subject(s),
            Value::Number(n) => subject(&n.to_string()),
            _ => Err("user endpoint: no id".into()),
        }
    }
}

impl Backend {
    /// The browser's two routes (`GET /oauth/<p>/start`, `/callback`): `Ok(location)` to redirect to, or a status and
    /// a short text; `None`: not one of them.
    pub fn oauth_browser(
        &self,
        method: &str,
        path: &str,
        query: &str,
    ) -> Option<Result<String, (u16, String)>> {
        let (name, what) = path.strip_prefix("/oauth/")?.split_once('/')?;
        if method != "GET" || !matches!(what, "start" | "callback") {
            return None;
        }
        let Some(p) = self
            .oauth
            .as_ref()
            .and_then(|o| Some((o, o.provider(name)?)))
        else {
            return Some(Err((404, "no such sign-in provider here".into())));
        };
        Some(match what {
            "start" => p.0.start(p.1, query),
            _ => p.0.callback(p.1, query),
        })
    }
}

/// The routes anyone may call: the list and the redeem (the code is the proof). `None`: not ours.
pub fn route_public(b: &Backend, req: &Request) -> Option<Reply> {
    match (req.method, req.path) {
        ("GET", "/oauth") => Some(json(
            200,
            &OAuthProviders {
                providers: b.oauth.as_ref().map_or_else(Vec::new, |o| {
                    o.cfg.providers.iter().map(|p| p.name.clone()).collect()
                }),
            },
        )),
        ("POST", "/oauth/redeem") => Some(match &b.oauth {
            Some(o) => parse::<OAuthRedeem>(req.body)
                .and_then(|r| redeem(b, o, &r))
                .unwrap_or_else(|e| e),
            None => error(404, "no sign-in providers here"),
        }),
        _ => None,
    }
}

/// The signed-in player's routes: a link ticket and unlinking. `None`: not ours.
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    if (req.method, req.path) == ("POST", "/oauth/link-ticket") {
        let Some(o) = &b.oauth else {
            return Some(error(404, "no sign-in providers here"));
        };
        let Some(ticket) = new_token() else {
            return Some(error(500, "no randomness"));
        };
        return Some(if put(&o.tickets, ticket.clone(), me.id, PENDING_LIFE) {
            json(200, &LinkTicket { ticket })
        } else {
            error(503, "too many sign-ins at once; try again in a minute")
        });
    }
    let name = req.path.strip_prefix("/me/links/")?;
    if req.method != "DELETE" || !PROVIDERS.contains(&name) {
        return Some(error(404, "no such endpoint"));
    }
    let n = b.db().execute(
        "DELETE FROM logins WHERE account = ?1 AND key LIKE ?2",
        params![me.id, format!("{name}:%")],
    );
    Some(match n {
        Ok(0) => error(404, "that provider is not linked"),
        Ok(_) => b
            .me(me.id)
            .map_or_else(|e| error(500, &e), |m| json(200, &m)),
        Err(e) => error(500, &e.to_string()),
    })
}

fn redeem(b: &Backend, o: &OAuth, r: &OAuthRedeem) -> Result<Reply, Reply> {
    let c = take(&o.codes, &r.code).ok_or_else(|| error(400, "unknown or expired login code"))?;
    if challenge(&r.verifier) != c.challenge {
        return Err(error(400, "this login code is not this client's"));
    }
    let key = format!("{}:{}", c.provider, c.subject);
    let sql = |e: rusqlite::Error| error(500, &e.to_string());
    let mut db = b.db();
    let owner: Option<u64> = db
        .query_row("SELECT account FROM logins WHERE key = ?1", [&key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sql)?;
    let done = |d: OAuthDone| Ok(json(200, &d));
    match (c.link, owner) {
        (Some(me), Some(o)) if o == me => done(OAuthDone {
            linked: Some(c.provider),
            ..Default::default()
        }),
        (Some(me), None) => {
            db.execute(
                "INSERT INTO logins (key, account, created) VALUES (?1, ?2, ?3)",
                params![key, me, db::now()],
            )
            .map_err(|_| error(400, "that account is gone"))?;
            done(OAuthDone {
                linked: Some(c.provider),
                ..Default::default()
            })
        }
        // Never merged: the player chooses, with a login code for that account (same verifier).
        (Some(_), Some(other)) => {
            let name: Option<String> = db
                .query_row("SELECT name FROM accounts WHERE id = ?1", [other], |r| {
                    r.get(0)
                })
                .map_err(sql)?;
            let login = new_token().ok_or_else(|| error(500, "no randomness"))?;
            let provider = c.provider.clone();
            let code = Code { link: None, ..c };
            if !put(&o.codes, login.clone(), code, PENDING_LIFE) {
                return Err(error(
                    503,
                    "too many sign-ins at once; try again in a minute",
                ));
            }
            done(OAuthDone {
                conflict: Some(OAuthConflict {
                    provider,
                    name,
                    login,
                }),
                ..Default::default()
            })
        }
        // That account on this device: a token of its own, so the other devices keep theirs.
        (None, Some(account)) => {
            let token = new_token().ok_or_else(|| error(500, "no randomness"))?;
            db.execute(
                "INSERT INTO logins (key, account, created) VALUES (?1, ?2, ?3)",
                params![device_login(&token), account, db::now()],
            )
            .map_err(sql)?;
            done(OAuthDone {
                token: Some(token),
                ..Default::default()
            })
        }
        // A new account: this device's token is its recovery code, as a guest's.
        (None, None) => {
            let token = new_token().ok_or_else(|| error(500, "no randomness"))?;
            let tx = db.transaction().map_err(sql)?;
            tx.execute(
                "INSERT INTO accounts (login, created) VALUES (?1, ?2)",
                params![guest_login(&token), db::now()],
            )
            .map_err(sql)?;
            tx.execute(
                "INSERT INTO logins (key, account, created) VALUES (?1, ?2, ?3)",
                params![key, tx.last_insert_rowid(), db::now()],
            )
            // Two sign-ins of one new user at once: the other made the account.
            .map_err(|_| error(409, "signed in elsewhere at the same moment; try again"))?;
            tx.commit().map_err(sql)?;
            done(OAuthDone {
                token: Some(token),
                ..Default::default()
            })
        }
    }
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
