//! Sign-in with providers against the local mock (`oauth_mock.rs`): the flows, the refusals and the migration.
use super::*;
use crate::oauth_mock::{self, Mock};
use crate::tests::{call, data, guest, temp_db};
use crate::Config as BackendConfig;
use rusqlite::Connection;
use serde_json::json;
use std::io::{Read as _, Write as _};

const PUBLIC: &str = "http://127.0.0.1:1";
const LOOPBACK: &str = "http://127.0.0.1:5555/oauth";

fn config(mock: &Mock, names: &[&str]) -> Config {
    Config {
        public: PUBLIC.into(),
        providers: names
            .iter()
            .map(|n| ProviderConfig {
                name: (*n).into(),
                client_id: "mock-id".into(),
                client_secret: "mock-secret".into(),
                auth_url: format!("{}/authorize", mock.base),
                token_url: format!("{}/token", mock.base),
                user_url: format!("{}/user", mock.base),
                issuer: mock.base.clone(),
            })
            .collect(),
    }
}

fn setup(name: &str, names: &[&str]) -> (Backend, Mock) {
    let mock = oauth_mock::start("127.0.0.1:0", "mock-id", "mock-secret").unwrap();
    let cfg = BackendConfig {
        db: temp_db(name),
        guests: true,
        oauth: Some(config(&mock, names)),
        ..BackendConfig::default()
    };
    (Backend::open(&cfg, &data()).unwrap(), mock)
}

/// The `Location` of a GET to `url` (the mock's redirect).
fn location(url: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap());
    let mut s = std::net::TcpStream::connect(host).unwrap();
    write!(s, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out.lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .unwrap_or_else(|| panic!("no redirect: {out}"))
        .to_owned()
}

/// The query a callback URL carries for our server.
fn callback_query(to: &str, provider: &str) -> String {
    let prefix = format!("{PUBLIC}{PREFIX}/oauth/{provider}/callback?");
    to.strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("{to}"))
        .to_owned()
}

fn start_query(verifier: &str, ret: &str, ticket: Option<&str>) -> String {
    let link = ticket.map_or(String::new(), |t| format!("&link={t}"));
    format!(
        "challenge={}&return={}{link}",
        challenge(verifier),
        enc(ret)
    )
}

/// Start → the mock → the callback; where the browser goes back to (`LOOPBACK?login=...` or `?login_error=`).
fn browse(b: &Backend, provider: &str, verifier: &str, ticket: Option<&str>) -> String {
    let q = start_query(verifier, LOOPBACK, ticket);
    let to = b
        .oauth_browser("GET", &format!("/oauth/{provider}/start"), &q)
        .unwrap()
        .unwrap();
    let back = callback_query(&location(&to), provider);
    b.oauth_browser("GET", &format!("/oauth/{provider}/callback"), &back)
        .unwrap()
        .unwrap()
}

fn login_code(back: &str) -> String {
    back.strip_prefix(&format!("{LOOPBACK}?login="))
        .unwrap_or_else(|| panic!("{back}"))
        .to_owned()
}

fn redeem(b: &Backend, code: &str, verifier: &str) -> (u16, serde_json::Value) {
    let body = json!({"code": code, "verifier": verifier}).to_string();
    call(b, "", "POST", "/oauth/redeem", &body)
}

/// A whole sign-in (or a link, with the signed-in `token`) as `user` of the mock.
fn sign_in(
    b: &Backend,
    mock: &Mock,
    provider: &str,
    user: &str,
    token: Option<&str>,
) -> serde_json::Value {
    mock.set(user, "");
    let ticket = token.map(|t| {
        let (s, v) = call(b, t, "POST", "/oauth/link-ticket", "");
        assert_eq!(s, 200, "{v}");
        v["ticket"].as_str().unwrap().to_owned()
    });
    let v = "v".repeat(43);
    let back = browse(b, provider, &v, ticket.as_deref());
    let (s, done) = redeem(b, &login_code(&back), &v);
    assert_eq!(s, 200, "{done}");
    done
}

fn me(b: &Backend, token: &str) -> serde_json::Value {
    let (s, v) = call(b, token, "GET", "/me", "");
    assert_eq!(s, 200, "{v}");
    v
}

#[test]
fn only_the_two_return_addresses_are_allowed() {
    let public = "https://1v1.example.com";
    for ok in [
        "https://1v1.example.com/play/app/",
        "http://127.0.0.1:5555/oauth",
        "http://127.0.0.1:1/oauth",
        "http://127.0.0.1:65535/oauth",
    ] {
        assert!(allowed(public, ok), "{ok}");
    }
    for bad in [
        "",
        "//evil.example/oauth",
        "https://evil.example/play/app/",
        "https://1v1.example.com/play/app/x",
        "https://1v1.example.com/play/app",
        "https://1v1.example.com.evil.example/play/app/",
        "http://1v1.example.com/play/app/",
        "http://127.0.0.1.evil.com/oauth",
        "http://127.0.0.1.evil.com:80/oauth",
        "http://127.0.0.1:80@evil.com/oauth",
        "http://127.0.0.1:80/other",
        "http://127.0.0.1:80/oauth/",
        "http://127.0.0.1:80/oauth?x=1",
        "http://127.0.0.1:80/oauth/../x",
        "http://127.0.0.1/oauth",
        "http://127.0.0.1:0/oauth",
        "http://127.0.0.1:65536/oauth",
        "http://127.0.0.1:+80/oauth",
        "https://127.0.0.1:80/oauth",
        "http://localhost:80/oauth",
        "http://[::1]:80/oauth",
    ] {
        assert!(!allowed(public, bad), "{bad}");
    }
}

#[test]
fn google_id_tokens_are_checked() {
    let p = ProviderConfig {
        name: "google".into(),
        client_id: "me".into(),
        issuer: "https://accounts.google.com".into(),
        ..Default::default()
    };
    let tok = |c: serde_json::Value| {
        let b = |s: &str| BASE64URL_NOPAD.encode(s.as_bytes());
        format!("{}.{}.sig", b("{}"), b(&c.to_string()))
    };
    let good = json!({"iss": "https://accounts.google.com", "aud": "me", "exp": 2000, "nonce": "n", "sub": "123"});
    assert_eq!(
        google_subject(&tok(good.clone()), &p, "n", 1000).unwrap(),
        "123"
    );
    let mut short = good.clone();
    short["iss"] = "accounts.google.com".into();
    short["aud"] = json!(["x", "me"]);
    assert_eq!(google_subject(&tok(short), &p, "n", 1000).unwrap(), "123");
    for (k, v, why) in [
        ("iss", json!("https://evil.example"), "issuer"),
        ("aud", json!("other"), "another application"),
        ("exp", json!(999), "expired"),
        ("nonce", json!("m"), "nonce"),
        ("sub", json!("a:b"), "not plain"),
        ("sub", json!(""), "not plain"),
    ] {
        let mut c = good.clone();
        c[k] = v;
        let e = google_subject(&tok(c), &p, "n", 1000).unwrap_err();
        assert!(e.contains(why), "{k}: {e}");
    }
    assert!(google_subject("nope", &p, "n", 1000).is_err());
}

#[test]
fn the_environment_turns_providers_on() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_owned())
    };
    assert!(Config::from_env(env(&[("RUSTY1V1_OAUTH_GOOGLE_CLIENT_ID", "a")])).is_none());
    let c = Config::from_env(env(&[
        ("RUSTY1V1_PUBLIC_URL", "https://1v1.example.com/"),
        ("RUSTY1V1_OAUTH_GOOGLE_CLIENT_ID", "gid"),
        ("RUSTY1V1_OAUTH_GOOGLE_CLIENT_SECRET", "gs"),
        // A secret alone is not a provider.
        ("RUSTY1V1_OAUTH_DISCORD_CLIENT_SECRET", "ds"),
        ("RUSTY1V1_OAUTH_GITHUB_CLIENT_ID", "hid"),
        ("RUSTY1V1_OAUTH_GITHUB_CLIENT_SECRET", "hs"),
        (
            "RUSTY1V1_OAUTH_GITHUB_TOKEN_URL",
            "http://127.0.0.1:9/token",
        ),
    ]))
    .unwrap();
    assert_eq!(c.public, "https://1v1.example.com");
    let names: Vec<_> = c.providers.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["google", "github"]);
    assert_eq!(
        c.providers[0].token_url,
        "https://oauth2.googleapis.com/token"
    );
    assert_eq!(c.providers[1].token_url, "http://127.0.0.1:9/token");
    assert_eq!(c.providers[1].user_url, "https://api.github.com/user");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn providers_sign_in_link_and_keep_the_guests_progress() {
    let (b, mock) = setup("oauth-flow", &PROVIDERS);
    let (s, v) = call(&b, "", "GET", "/oauth", "");
    assert_eq!((s, v["providers"].clone()), (200, json!(PROVIDERS)));

    // A guest with progress links Google and keeps everything.
    let g = guest(&b);
    call(&b, &g, "PUT", "/me/name", r#"{"name":"Keeper"}"#);
    assert_eq!(call(&b, &g, "GET", "/me/quests", "").0, 200);
    let before = me(&b, &g);
    assert_eq!(
        (before["links"].clone(), before["own_token"].clone()),
        (json!([]), json!(false))
    );
    let done = sign_in(&b, &mock, "google", "1001", Some(&g));
    assert_eq!(
        done,
        json!({"token": null, "linked": "google", "conflict": null})
    );
    let after = me(&b, &g);
    assert_eq!(
        (after["id"].clone(), after["name"].clone()),
        (before["id"].clone(), json!("Keeper"))
    );
    assert_eq!(after["links"], json!(["google"]));
    // Linking it again is fine.
    assert_eq!(
        sign_in(&b, &mock, "google", "1001", Some(&g))["linked"],
        "google"
    );

    // A second device signs in with Google: the same account, a token of its own; the first keeps working.
    let t2 = sign_in(&b, &mock, "google", "1001", None)["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = me(&b, &t2);
    assert_eq!(second["id"], before["id"]);
    assert_eq!(
        second["own_token"], true,
        "a provider's device holds no recovery code"
    );
    assert_eq!(me(&b, &g)["own_token"], false);

    // It links a second provider (GitHub: a numeric id).
    sign_in(&b, &mock, "github", "77", Some(&t2));
    assert_eq!(me(&b, &g)["links"], json!(["google", "github"]));

    // Unlink one, then nothing left to unlink there.
    let (s, v) = call(&b, &g, "DELETE", "/me/links/google", "");
    assert_eq!((s, v["links"].clone()), (200, json!(["github"])));
    assert_eq!(call(&b, &g, "DELETE", "/me/links/google", "").0, 404);
    assert_eq!(call(&b, &g, "DELETE", "/me/links/myspace", "").0, 404);
    // Google is free again: signing in with it now makes a new account.
    let fresh = sign_in(&b, &mock, "google", "1001", None)["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let f = me(&b, &fresh);
    assert_ne!(f["id"], before["id"]);
    assert_eq!(
        (f["own_token"].clone(), f["links"].clone()),
        (json!(false), json!(["google"]))
    );

    // Recovery codes keep working: the second device makes a new one and holds it from then on (its own token is
    // dropped); the old code stops working everywhere.
    let (s, v) = call(&b, &t2, "POST", "/me/recovery", "");
    assert_eq!(s, 200, "{v}");
    let code = v["token"].as_str().unwrap();
    assert_eq!(call(&b, &t2, "GET", "/me", "").0, 401);
    assert_eq!(call(&b, &g, "GET", "/me", "").0, 401);
    let m = me(&b, code);
    assert_eq!(
        (m["id"].clone(), m["own_token"].clone()),
        (before["id"].clone(), json!(false))
    );
    let devices: u64 = b
        .db()
        .query_row(
            "SELECT COUNT(*) FROM logins WHERE key LIKE 'device:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(devices, 0);
    // Only ids and hashes are stored.
    let keys: Vec<String> = b
        .db()
        .prepare("SELECT key FROM logins")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(
        keys.iter().all(|k| k == "github:77" || k == "google:1001"),
        "{keys:?}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_provider_of_another_account_is_never_merged() {
    let (b, mock) = setup("oauth-conflict", &PROVIDERS);
    let a = guest(&b);
    call(&b, &a, "PUT", "/me/name", r#"{"name":"Owner"}"#);
    sign_in(&b, &mock, "discord", "d-1", Some(&a));
    let here = guest(&b);
    call(&b, &here, "PUT", "/me/name", r#"{"name":"Here"}"#);

    mock.set("d-1", "");
    let ticket = call(&b, &here, "POST", "/oauth/link-ticket", "").1["ticket"]
        .as_str()
        .unwrap()
        .to_owned();
    let v = "w".repeat(50);
    let (s, done) = redeem(
        &b,
        &login_code(&browse(&b, "discord", &v, Some(&ticket))),
        &v,
    );
    assert_eq!(s, 200);
    let c = &done["conflict"];
    assert_eq!(
        (c["provider"].clone(), c["name"].clone()),
        (json!("discord"), json!("Owner"))
    );
    assert!(done["token"].is_null() && done["linked"].is_null());
    // "Stay here": nothing changed.
    assert_eq!(me(&b, &here)["links"], json!([]));
    assert_eq!(me(&b, &a)["links"], json!(["discord"]));
    // "Use that account on this device": the conflict's login code, with the same verifier only.
    let login = c["login"].as_str().unwrap();
    assert_eq!(redeem(&b, login, &"x".repeat(50)).0, 400);
    assert_eq!(
        redeem(&b, login, &v).0,
        400,
        "a wrong verifier used the code up"
    );
    let (s, done) = redeem(
        &b,
        &login_code(&browse(&b, "discord", &v, Some(&ticket_of(&b, &here)))),
        &v,
    );
    assert_eq!(s, 200);
    let (s, done) = redeem(&b, done["conflict"]["login"].as_str().unwrap(), &v);
    assert_eq!(s, 200, "{done}");
    let t = done["token"].as_str().unwrap();
    assert_eq!(me(&b, t)["name"], "Owner");
    // The guest left behind is still reachable with its recovery code.
    assert_eq!(me(&b, &here)["name"], "Here");
}

fn ticket_of(b: &Backend, token: &str) -> String {
    call(b, token, "POST", "/oauth/link-ticket", "").1["ticket"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn deleting_an_account_removes_every_row_of_it() {
    let (b, mock) = setup("oauth-delete", &PROVIDERS);
    let a = guest(&b);
    let friend = guest(&b);
    call(&b, &a, "PUT", "/me/name", r#"{"name":"Leaving"}"#);
    call(&b, &friend, "PUT", "/me/name", r#"{"name":"Staying"}"#);
    sign_in(&b, &mock, "google", "1001", Some(&a));
    let device = sign_in(&b, &mock, "google", "1001", None)["token"]
        .as_str()
        .unwrap()
        .to_owned();
    // Friends both ways, a party it leads with the friend in it, quests, a wallet.
    let id = me(&b, &a)["id"].as_u64().unwrap();
    let fid = me(&b, &friend)["id"].as_u64().unwrap();
    assert_eq!(
        call(&b, &a, "POST", "/friends/invite", r#"{"name":"Staying"}"#).0,
        200
    );
    assert_eq!(
        call(
            &b,
            &friend,
            "POST",
            "/friends/accept",
            &format!(r#"{{"id":{id}}}"#)
        )
        .0,
        200
    );
    for t in [&a, &friend] {
        assert_eq!(call(&b, t, "GET", "/social", "").0, 200);
    }
    let (s, v) = call(&b, &a, "POST", "/party/create", r#"{"mode":"FFA_Normal"}"#);
    assert_eq!(s, 200, "{v}");
    let party = call(&b, &a, "GET", "/social", "").1;
    let code = party["party"]["code"].as_str().unwrap_or("").to_owned();
    assert_eq!(
        call(
            &b,
            &friend,
            "POST",
            "/party/join",
            &format!(r#"{{"code":"{code}"}}"#)
        )
        .0,
        200,
        "{party}"
    );
    for p in ["/me/quests", "/me/wallet", "/me/progression"] {
        assert_eq!(call(&b, &a, "GET", p, "").0, 200, "{p}");
    }

    assert_eq!(call(&b, &a, "DELETE", "/me", "").0, 200);
    assert_eq!(call(&b, &a, "GET", "/me", "").0, 401, "the recovery code");
    assert_eq!(
        call(&b, &device, "GET", "/me", "").0,
        401,
        "the other device"
    );
    // Every column that points at an account (each table's foreign keys) and the parties' leaders.
    let db = b.db();
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut checked = vec![
        ("accounts".to_owned(), "id".to_owned()),
        ("parties".into(), "leader".into()),
    ];
    for t in &tables {
        let mut s = db
            .prepare(&format!("PRAGMA foreign_key_list({t})"))
            .unwrap();
        let cols: Vec<(String, String)> = s
            .query_map([], |r| Ok((r.get::<_, String>(2)?, r.get::<_, String>(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .filter(|(to, _)| to == "accounts")
            .map(|(_, from)| (t.clone(), from))
            .collect();
        checked.extend(cols);
    }
    assert!(checked.len() > 15, "{checked:?}");
    for (t, c) in &checked {
        let n: u64 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {t} WHERE {c} = ?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "{t}.{c}");
    }
    drop(db);
    // The friend stays, without it: no friend, and the party handed on to them.
    let s = call(&b, &friend, "GET", "/social", "").1;
    assert_eq!(s["friends"], json!([]), "{s}");
    assert_eq!(s["party"]["leader"].as_u64(), Some(fid), "{s}");
    // Google is free again.
    assert!(sign_in(&b, &mock, "google", "1001", None)["token"].is_string());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn bad_sign_ins_are_refused() {
    let (b, mock) = setup("oauth-bad", &["google", "discord"]);
    let v = "v".repeat(43);
    let start = |p: &str, q: &str| {
        b.oauth_browser("GET", &format!("/oauth/{p}/start"), q)
            .unwrap()
    };
    let code = |r: Result<String, (u16, String)>| r.map_err(|e| e.0);
    // An off provider: every route 404s.
    assert_eq!(
        code(start("github", &start_query(&v, LOOPBACK, None))),
        Err(404)
    );
    assert_eq!(
        code(
            b.oauth_browser("GET", "/oauth/github/callback", "state=x")
                .unwrap()
        ),
        Err(404)
    );
    assert_eq!(code(start("myspace", "")), Err(404));
    assert!(b.oauth_browser("POST", "/oauth/google/start", "").is_none());
    // Bad starts.
    for ret in [
        "http://127.0.0.1.evil.com/oauth",
        "//evil",
        "http://127.0.0.1:80/x",
        "http://localhost:80/oauth",
    ] {
        assert_eq!(
            code(start("google", &start_query(&v, ret, None))),
            Err(400),
            "{ret}"
        );
    }
    assert_eq!(
        code(start(
            "google",
            &format!("challenge=short&return={}", enc(LOOPBACK))
        )),
        Err(400)
    );
    assert_eq!(
        code(start("google", &start_query(&v, LOOPBACK, Some("nope")))),
        Err(400)
    );
    // A web return is allowed.
    assert!(start(
        "google",
        &start_query(&v, &format!("{PUBLIC}/play/app/"), None)
    )
    .is_ok());

    // Callbacks: missing, unknown, replayed state; another provider's state.
    let cb = |p: &str, q: &str| {
        code(
            b.oauth_browser("GET", &format!("/oauth/{p}/callback"), q)
                .unwrap(),
        )
    };
    assert_eq!(cb("google", "code=x"), Err(400));
    assert_eq!(cb("google", "code=x&state=unknown"), Err(400));
    let to = start("google", &start_query(&v, LOOPBACK, None)).unwrap();
    let back = callback_query(&location(&to), "google");
    assert_eq!(
        cb("discord", &back),
        Err(400),
        "Google's state on Discord's callback"
    );
    assert_eq!(cb("google", &back), Err(400), "used up by the try above");
    let to = start("google", &start_query(&v, LOOPBACK, None)).unwrap();
    let back = callback_query(&location(&to), "google");
    let login = login_code(&cb("google", &back).unwrap());
    assert_eq!(cb("google", &back), Err(400), "replayed state");

    // Login codes: a wrong verifier uses the code up; a replay fails; an expired one fails.
    assert_eq!(redeem(&b, &login, &"x".repeat(43)).0, 400);
    assert_eq!(redeem(&b, &login, &v).0, 400);
    let fresh = |b: &Backend| login_code(&browse(b, "google", &v, None));
    let l = fresh(&b);
    assert_eq!(redeem(&b, &l, &v).0, 200);
    assert_eq!(redeem(&b, &l, &v).0, 400, "replayed login code");
    let l = fresh(&b);
    for (_, until) in b.oauth.as_ref().unwrap().codes.lock().unwrap().values_mut() {
        *until = Instant::now() - Duration::from_secs(1);
    }
    assert_eq!(redeem(&b, &l, &v).0, 400, "expired");
    assert_eq!(call(&b, "", "POST", "/oauth/redeem", "{").0, 400);

    // The provider says no, or answers wrong: back to the client with the reason, no code.
    for (tamper, why) in [
        ("deny", "cancelled"),
        ("secret", "provider"),
        ("iss", "provider"),
        ("aud", "provider"),
        ("exp", "provider"),
        ("nonce", "provider"),
    ] {
        mock.set("1001", tamper);
        assert_eq!(
            browse(&b, "google", &v, None),
            format!("{LOOPBACK}?login_error={why}"),
            "{tamper}"
        );
    }
    mock.set("bad:id", "");
    assert_eq!(
        browse(&b, "discord", &v, None),
        format!("{LOOPBACK}?login_error=provider")
    );

    // Link tickets: signed in only, per-account limited.
    assert_eq!(call(&b, "", "POST", "/oauth/link-ticket", "").0, 401);
    let g = guest(&b);
    let over = (0..41)
        .map(|_| call(&b, &g, "POST", "/oauth/link-ticket", "").0)
        .last();
    assert_eq!(over, Some(429));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn without_providers_the_routes_are_off() {
    let b = crate::tests::dev("oauth-off");
    assert_eq!(
        call(&b, "", "GET", "/oauth", "").1,
        json!({"providers": []})
    );
    assert_eq!(
        call(
            &b,
            "",
            "POST",
            "/oauth/redeem",
            r#"{"code":"a","verifier":"b"}"#
        )
        .0,
        404
    );
    let g = guest(&b);
    assert_eq!(call(&b, &g, "POST", "/oauth/link-ticket", "").0, 404);
    let r = b.oauth_browser("GET", "/oauth/google/start", "").unwrap();
    assert_eq!(r.map_err(|e| e.0), Err(404));
}

/// A database as v0.22.0 made it (its migrations, which are never edited, and its writes: guests, a rotated recovery
/// code, progress), then this version's server: everything reads, the old tokens sign in.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_v0_22_database_migrates() {
    let path = temp_db("oauth-v0.22");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (old, rotated, first) = ("a".repeat(26), "b".repeat(26), "c".repeat(26));
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE migrations (name TEXT PRIMARY KEY, applied INTEGER NOT NULL);",
        )
        .unwrap();
        for (name, sql) in crate::db::all().into_iter().flatten() {
            if MIGRATIONS.iter().any(|m| m.0 == *name) {
                continue;
            }
            c.execute_batch(sql).unwrap();
            c.execute("INSERT INTO migrations VALUES (?1, 0)", [name])
                .unwrap();
        }
        // `POST /guest` twice, a name, `POST /me/recovery` on the second (v0.22.0's statements), some progress.
        for t in [&old, &first] {
            c.execute(
                "INSERT INTO accounts (login, created) VALUES (?1, 1)",
                [guest_login(t)],
            )
            .unwrap();
        }
        c.execute("UPDATE accounts SET name = 'Old' WHERE id = 1", [])
            .unwrap();
        c.execute(
            "UPDATE accounts SET login = ?1 WHERE id = 2 AND login LIKE 'guest:%'",
            [guest_login(&rotated)],
        )
        .unwrap();
        c.execute(
            r#"UPDATE accounts SET stats = '{"total_kills":7}' WHERE id = 1"#,
            [],
        )
        .unwrap();
        c.execute(
            r#"INSERT INTO progression (account, data) VALUES (1, '{"trophies":42,"highest":42,"ratings":{}}')"#,
            [],
        )
        .unwrap();
    }
    let mock = oauth_mock::start("127.0.0.1:0", "mock-id", "mock-secret").unwrap();
    let cfg = BackendConfig {
        db: path,
        guests: true,
        oauth: Some(config(&mock, &PROVIDERS)),
        ..BackendConfig::default()
    };
    let b = Backend::open(&cfg, &data()).unwrap();
    let m = me(&b, &old);
    assert_eq!(
        (m["name"].clone(), m["stats"]["total_kills"].clone()),
        (json!("Old"), json!(7))
    );
    assert_eq!(
        (m["own_token"].clone(), m["links"].clone()),
        (json!(false), json!([]))
    );
    assert_eq!(
        call(&b, &old, "GET", "/me/progression", "").1["trophies"],
        42
    );
    assert_eq!(me(&b, &rotated)["id"], 2);
    assert_eq!(
        call(&b, &first, "GET", "/me", "").0,
        401,
        "rotated away in v0.22.0"
    );
    // And the old guest links a provider like any other.
    assert_eq!(
        sign_in(&b, &mock, "github", "5", Some(&old))["linked"],
        "github"
    );
}
