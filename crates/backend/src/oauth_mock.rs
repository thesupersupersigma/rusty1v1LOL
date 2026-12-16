//! A local stand-in for Google, Discord and GitHub, **for tests only** (`oauth.rs`; never a real provider in a
//! test): `GET /authorize` approves at once as the current user and redirects with a code, `POST /token` checks the
//! client secret, the code, the redirect URI and PKCE and answers an access token and a Google-style `id_token`
//! (with the nonce), `GET /user` answers `{"id": ...}` (a number when the user is one, as GitHub). `GET /as?user=<id>
//! [&tamper=<what>]` sets who signs in next and what goes wrong: `deny` (the user says no), `secret` (the token
//! endpoint refuses), `iss`, `aud`, `exp`, `nonce` (a wrong `id_token` claim). Every provider points at one mock with
//! the same client id and secret. Run it alone with `cargo run -p rusty1v1-server --example mock_oauth`.
use crate::oauth::{challenge, param};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct State {
    user: String,
    tamper: String,
    /// code → (redirect_uri, challenge, nonce, user)
    codes: HashMap<String, (String, String, String, String)>,
    /// access token → user
    tokens: HashMap<String, String>,
    n: u64,
}

/// A running mock: its base URL (`http://127.0.0.1:<port>`).
pub struct Mock {
    pub base: String,
    state: Arc<Mutex<State>>,
}

impl Mock {
    /// Who signs in next, and what goes wrong (`""`: nothing).
    pub fn set(&self, user: &str, tamper: &str) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.user = user.to_owned();
        s.tamper = tamper.to_owned();
    }
}

/// Starts the mock on `bind` (`127.0.0.1:0`: any port) for the client `id` with `secret`; the first user is `1001`.
pub fn start(bind: &str, id: &str, secret: &str) -> std::io::Result<Mock> {
    let l = TcpListener::bind(bind)?;
    let base = format!("http://{}", l.local_addr()?);
    let state = Arc::new(Mutex::new(State {
        user: "1001".into(),
        ..State::default()
    }));
    let (s, id, secret, iss) = (
        state.clone(),
        id.to_owned(),
        secret.to_owned(),
        base.clone(),
    );
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (s, id, secret, iss) = (s.clone(), id.clone(), secret.clone(), iss.clone());
            std::thread::spawn(move || {
                let _ = serve(c, &s, &id, &secret, &iss);
            });
        }
    });
    Ok(Mock { base, state })
}

fn serve(
    mut c: TcpStream,
    state: &Mutex<State>,
    id: &str,
    secret: &str,
    iss: &str,
) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = c.read(&mut chunk)?;
        if n == 0 || buf.len() > 16_384 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let field = |name: &str| {
        head.lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
            })
            .unwrap_or_default()
    };
    let length: usize = field("content-length").parse().unwrap_or(0);
    while buf.len() < end + length.min(65_536) {
        let n = c.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[end..]).into_owned();
    let target = head.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    let (status, kind, out, location) = match path {
        "/as" => {
            s.user = param(query, "user").unwrap_or_else(|| "1001".into());
            s.tamper = param(query, "tamper").unwrap_or_default();
            (200, "text/plain", "ok".to_owned(), String::new())
        }
        "/authorize" => {
            let redirect = param(query, "redirect_uri").unwrap_or_default();
            let st = param(query, "state").unwrap_or_default();
            if param(query, "client_id").as_deref() != Some(id)
                || param(query, "code_challenge_method").as_deref() != Some("S256")
            {
                (400, "text/plain", "bad client".into(), String::new())
            } else if s.tamper == "deny" {
                let to = format!("{redirect}?error=access_denied&state={st}");
                (302, "text/plain", String::new(), to)
            } else {
                s.n += 1;
                let code = format!("c{}x%2F", s.n);
                let entry = (
                    redirect.clone(),
                    param(query, "code_challenge").unwrap_or_default(),
                    param(query, "nonce").unwrap_or_default(),
                    s.user.clone(),
                );
                let key = format!("c{}x/", s.n);
                s.codes.insert(key, entry);
                (
                    302,
                    "text/plain",
                    String::new(),
                    format!("{redirect}?code={code}&state={st}"),
                )
            }
        }
        "/token" => {
            let f = |k: &str| param(&body, k).unwrap_or_default();
            let entry = s.codes.remove(&f("code"));
            match entry {
                Some((redirect, ch, nonce, user))
                    if f("client_id") == id
                        && f("client_secret") == secret
                        && s.tamper != "secret"
                        && f("redirect_uri") == redirect
                        && f("grant_type") == "authorization_code"
                        && challenge(&f("code_verifier")) == ch =>
                {
                    let now = crate::db::now();
                    let t = s.tamper.clone();
                    let claims = serde_json::json!({
                        "iss": if t == "iss" { "https://evil.example" } else { iss },
                        "aud": if t == "aud" { "someone-else" } else { id },
                        "exp": if t == "exp" { now - 10 } else { now + 300 },
                        "nonce": if t == "nonce" { "other" } else { nonce.as_str() },
                        "sub": user,
                    });
                    let b64 = |v: &str| data_encoding::BASE64URL_NOPAD.encode(v.as_bytes());
                    let jwt = format!(
                        "{}.{}.c2ln",
                        b64(r#"{"alg":"RS256","kid":"mock"}"#),
                        b64(&claims.to_string())
                    );
                    s.n += 1;
                    let access = format!("at{}", s.n);
                    s.tokens.insert(access.clone(), user);
                    let out = serde_json::json!({
                        "access_token": access, "token_type": "Bearer", "id_token": jwt,
                    });
                    (200, "application/json", out.to_string(), String::new())
                }
                _ => (
                    400,
                    "application/json",
                    r#"{"error":"invalid_grant"}"#.into(),
                    String::new(),
                ),
            }
        }
        "/user" => {
            let auth = field("authorization");
            match auth.strip_prefix("Bearer ").and_then(|t| s.tokens.get(t)) {
                Some(u) => {
                    let id = match u.parse::<u64>() {
                        Ok(n) => serde_json::json!({ "id": n }),
                        Err(_) => serde_json::json!({ "id": u }),
                    };
                    (200, "application/json", id.to_string(), String::new())
                }
                None => (401, "application/json", "{}".into(), String::new()),
            }
        }
        _ => (404, "text/plain", "not found".into(), String::new()),
    };
    drop(s);
    let location = if location.is_empty() {
        String::new()
    } else {
        format!("Location: {location}\r\n")
    };
    write!(
        c,
        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{location}Connection: close\r\n\r\n{out}",
        out.len()
    )
}
