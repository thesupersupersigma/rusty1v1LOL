//! The API on a temporary database: guests, names, profiles, the one import, stats only from the game server,
//! and Cloudflare Access tokens signed here with a test-only key (`tests/test-only-access-key.der`, made with
//! `openssl genpkey -algorithm RSA` + `openssl rsa -traditional -outform DER`; it signs nothing real).
use super::*;
use ring::signature::{RsaKeyPair, RsaPublicKeyComponents, RSA_PKCS1_SHA256};
use rusty1v1_protocol::api::MatchResult;
use std::path::Path;

pub fn data() -> DataPack {
    DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original")).unwrap()
}

/// A fresh database file under `target/`.
pub fn temp_db(name: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-backend")
        .join(format!("{name}.sqlite"));
    let _ = std::fs::remove_file(&p);
    p
}

pub fn dev(name: &str) -> Backend {
    let cfg = Config {
        db: temp_db(name),
        guests: true,
        ..Config::default()
    };
    Backend::open(&cfg, &data()).unwrap()
}

/// `method path` with `body`, as `token`'s device (`""`: no token).
pub fn call(
    b: &Backend,
    token: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, serde_json::Value) {
    let auth = format!("Bearer {token}");
    let header = |name: &str| {
        if name == "authorization" && !token.is_empty() {
            auth.clone()
        } else {
            String::new()
        }
    };
    let (status, text) = b.handle(&Request {
        method,
        path,
        query: "",
        header: &header,
        body: body.as_bytes(),
    });
    (status, serde_json::from_str(&text).unwrap())
}

pub fn guest(b: &Backend) -> String {
    let (s, v) = call(b, "", "POST", "/guest", "");
    assert_eq!(s, 200, "{v}");
    v["token"].as_str().unwrap().to_owned()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn guests_get_an_account_and_choose_a_unique_name() {
    let b = dev("names");
    assert_eq!(call(&b, "", "GET", "/me", "").0, 401);
    assert_eq!(call(&b, "nope", "GET", "/me", "").0, 401);
    let (a, c) = (guest(&b), guest(&b));
    let (s, me) = call(&b, &a, "GET", "/me", "");
    assert_eq!(
        (s, me["name"].is_null(), me["imported"].as_bool()),
        (200, true, Some(false))
    );
    assert_eq!(
        call(&b, &a, "PUT", "/me/name", r#"{"name":" Super "}"#).1["name"],
        "Super"
    );
    let (s, v) = call(&b, &c, "PUT", "/me/name", r#"{"name":"SUPER"}"#);
    assert_eq!(s, 409, "names are unique, whatever the case: {v}");
    assert_eq!(call(&b, &c, "PUT", "/me/name", r#"{"name":"  "}"#).0, 400);
    assert_eq!(call(&b, &c, "PUT", "/me/name", "{").0, 400);
    assert_eq!(
        call(&b, &a, "PUT", "/me/name", r#"{"name":"super"}"#).0,
        200,
        "my own name, recased"
    );
    // Names stop at 21 characters (the original's 12, raised by Super's decision), so a longer name is cut and
    // then must be unique too.
    let (s, v) = call(
        &b,
        &c,
        "PUT",
        "/me/name",
        r#"{"name":"superTwentyOneChars!!X"}"#,
    );
    assert_eq!(
        (s, v["name"].as_str()),
        (200, Some("superTwentyOneChars!!"))
    );
    let (s, v) = call(
        &b,
        &a,
        "PUT",
        "/me/name",
        r#"{"name":"SUPERTWENTYONECHARS!!!!"}"#,
    );
    assert_eq!(s, 409, "cut to a taken name: {v}");
    assert_eq!(call(&b, &a, "GET", "/nothing", "").0, 404);
    // The token is not kept, only its hash.
    let logins: Vec<String> = b
        .db()
        .prepare("SELECT login FROM accounts")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(logins
        .iter()
        .all(|l| l.starts_with("guest:") && !l.contains(&a)));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_new_recovery_code_replaces_the_old_one() {
    let b = dev("recovery");
    assert_eq!(
        call(&b, "", "POST", "/me/recovery", "").0,
        401,
        "signed in only"
    );
    let old = guest(&b);
    call(&b, &old, "PUT", "/me/name", r#"{"name":"Keeper"}"#);
    let (s, v) = call(&b, &old, "POST", "/me/recovery", "");
    assert_eq!(s, 200, "{v}");
    let new = v["token"].as_str().unwrap().to_owned();
    assert_eq!(new.len(), 26);
    assert_ne!(new, old);
    assert_eq!(
        call(&b, &old, "GET", "/me", "").0,
        401,
        "the old code stops working at once"
    );
    let (s, me) = call(&b, &new, "GET", "/me", "");
    assert_eq!(
        (s, me["name"].as_str()),
        (200, Some("Keeper")),
        "same account"
    );
    // Only the hash is kept.
    let logins: Vec<String> = b
        .db()
        .prepare("SELECT login FROM accounts")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(logins
        .iter()
        .all(|l| !l.contains(&new) && !l.contains(&old)));
    // 3 at once, then 3 a day: the first call above and two more, then 429 (the token still works).
    let mut t = new;
    for _ in 0..2 {
        let (s, v) = call(&b, &t, "POST", "/me/recovery", "");
        assert_eq!(s, 200, "{v}");
        t = v["token"].as_str().unwrap().to_owned();
    }
    assert_eq!(call(&b, &t, "POST", "/me/recovery", "").0, 429);
    assert_eq!(call(&b, &t, "GET", "/me", "").0, 200);
    // Another account has its own budget.
    let other = guest(&b);
    assert_eq!(call(&b, &other, "POST", "/me/recovery", "").0, 200);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn guests_are_off_without_dev_mode() {
    let cfg = Config {
        db: temp_db("nodev"),
        ..Config::default()
    };
    let b = Backend::open(&cfg, &data()).unwrap();
    assert_eq!(call(&b, "", "POST", "/guest", "").0, 404);
    assert!(!b.login_required());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_profile_is_imported_once_and_clients_cannot_write_stats() {
    let b = dev("profile");
    let t = guest(&b);
    let import = r#"{"name":"Local","cosmetics":{"skin":"lol.1v1.playerskins.pack.quick.cyber","pickaxe":null,"emotes":null},
        "settings":{"invert_y":true},"stats":{"total_kills":999}}"#;
    let (s, me) = call(&b, &t, "POST", "/me/import", import);
    assert_eq!(s, 200, "{me}");
    assert_eq!(
        (me["name"].as_str(), me["imported"].as_bool()),
        (Some("Local"), Some(true))
    );
    assert_eq!(me["settings"]["invert_y"], true);
    assert_eq!(
        me["stats"]["total_kills"], 0,
        "stats in a request are ignored"
    );
    assert_eq!(
        call(&b, &t, "POST", "/me/import", import).0,
        409,
        "only once"
    );
    let bad = r#"{"cosmetics":{"skin":"lol.1v1.playerskins.pack.nope"}}"#;
    assert_eq!(call(&b, &t, "PUT", "/me/profile", bad).0, 400);
    // The champion and the skins per champion are checked against abilities.ron and skins.ron (Task 16).
    for bad in [
        r#"{"cosmetics":{"champion":"lol.1v1.champions.nope"}}"#,
        r#"{"cosmetics":{"champion_skins":{"lol.1v1.champions.nope":"lol.1v1.playerskins.pack.quick.cyber"}}}"#,
        r#"{"cosmetics":{"champion_skins":{"lol.1v1.champions.violet":"lol.1v1.playerskins.pack.nope"}}}"#,
    ] {
        assert_eq!(call(&b, &t, "PUT", "/me/profile", bad).0, 400, "{bad}");
    }
    let good = r#"{"cosmetics":{"champion":"lol.1v1.champions.violet",
        "champion_skins":{"lol.1v1.champions.violet":"lol.1v1.playerskins.pack.violet.dark"}}}"#;
    let (s, me) = call(&b, &t, "PUT", "/me/profile", good);
    assert_eq!(s, 200, "{me}");
    assert_eq!(me["cosmetics"]["champion"], "lol.1v1.champions.violet");
    assert_eq!(
        me["cosmetics"]["champion_skins"]["lol.1v1.champions.violet"],
        "lol.1v1.playerskins.pack.violet.dark"
    );
    let (s, me) = call(
        &b,
        &t,
        "PUT",
        "/me/profile",
        r#"{"cosmetics":{},"settings":null,"stats":{"total_kills":5}}"#,
    );
    assert_eq!((s, me["stats"]["total_kills"].as_u64()), (200, Some(0)));
    assert!(me["cosmetics"]["skin"].is_null());
    // Only the game server's record changes the stats, and only for modes that count.
    let id = me["id"].as_u64().unwrap();
    let won = PlayerResult {
        account: id,
        result: MatchResult::Win,
        kills: 2,
        deaths: 0,
        placement: 1,
        places: 2,
        team_kills: 0,
        left: false,
        timed_out: false,
        champion: String::new(),
    };
    let d = data();
    b.record(d.modes.mode("1v1").unwrap(), std::slice::from_ref(&won))
        .unwrap();
    assert_eq!(
        b.me(id).unwrap().stats,
        Stats::default(),
        "1v1 is a custom game"
    );
    b.record(d.modes.mode("FFA_Normal").unwrap(), &[won])
        .unwrap();
    let st = b.me(id).unwrap().stats;
    assert_eq!(
        (
            st.victories["FFA_Normal"],
            st.total_kills,
            st.consecutive_wins
        ),
        (1, 2, 1)
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_counted_match_moves_the_hidden_mmr() {
    let b = dev("mmr");
    let id = |t: &str| call(&b, t, "GET", "/me", "").1["id"].as_u64().unwrap();
    let (a, c) = (id(&guest(&b)), id(&guest(&b)));
    let row = |account, result, kills, placement| PlayerResult {
        account,
        result,
        kills,
        deaths: 0,
        placement,
        places: 2,
        team_kills: 0,
        left: false,
        timed_out: false,
        champion: String::new(),
    };
    let d = data();
    // A custom game (1v1) counts nothing; FFA_Normal does. The Elo moves by 16 each way (rating.rs tests).
    let duel = [
        row(a, MatchResult::Win, 3, 1),
        row(c, MatchResult::Loss, 1, 2),
    ];
    b.record(d.modes.mode("1v1").unwrap(), &duel).unwrap();
    assert_eq!(b.mmr(a).unwrap(), rating::Mmr::default());
    b.record(d.modes.mode("FFA_Normal").unwrap(), &duel)
        .unwrap();
    let (ma, mc) = (b.mmr(a).unwrap(), b.mmr(c).unwrap());
    assert!((ma.elo - 1016.0).abs() < 1e-6 && (mc.elo - 984.0).abs() < 1e-6);
    assert!((ma.mu - 27.635220).abs() < 1e-3 && (mc.mu - 22.364780).abs() < 1e-3);
    // Nothing in the API shows it.
    let me = call(&b, &guest(&b), "GET", "/me/progression", "")
        .1
        .to_string();
    assert!(!me.contains("elo") && !me.contains("sigma"));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn migrations_run_once() {
    let cfg = Config {
        db: temp_db("migrate"),
        guests: true,
        ..Config::default()
    };
    let t = guest(&Backend::open(&cfg, &data()).unwrap());
    let b = Backend::open(&cfg, &data()).unwrap();
    assert_eq!(
        call(&b, &t, "GET", "/me", "").0,
        200,
        "the account is still there"
    );
}

/// Signs `claims` as Cloudflare Access would (RS256, key id `test`).
pub fn sign(claims: &serde_json::Value, kid: &str) -> String {
    let key = RsaKeyPair::from_der(include_bytes!("../tests/test-only-access-key.der")).unwrap();
    let b64 = |b: &[u8]| data_encoding::BASE64URL_NOPAD.encode(b);
    let head = b64(format!(r#"{{"alg":"RS256","kid":"{kid}","typ":"JWT"}}"#).as_bytes());
    let msg = format!("{head}.{}", b64(claims.to_string().as_bytes()));
    let mut sig = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        msg.as_bytes(),
        &mut sig,
    )
    .unwrap();
    format!("{msg}.{}", b64(&sig))
}

/// The test key's certificates file, as `https://<team>/cdn-cgi/access/certs` serves them.
pub fn certs_file(name: &str) -> PathBuf {
    let key = RsaKeyPair::from_der(include_bytes!("../tests/test-only-access-key.der")).unwrap();
    let c = RsaPublicKeyComponents::<Vec<u8>>::from(key.public());
    let b64 = |b: &[u8]| data_encoding::BASE64URL_NOPAD.encode(b);
    let set = serde_json::json!({"keys": [{"kid": "test", "kty": "RSA", "alg": "RS256", "use": "sig",
        "n": b64(&c.n), "e": b64(&c.e)}], "public_cert": {}, "public_certs": []});
    let p = temp_db(name).with_extension("json");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, set.to_string()).unwrap();
    p
}

pub const TEAM: &str = "friends-test.cloudflareaccess.com";
pub const AUD: &str = "0123abcd";

pub fn claims(email: &str, exp: u64) -> serde_json::Value {
    serde_json::json!({"aud": [AUD], "email": email, "exp": exp, "iat": exp - 3600, "nbf": exp - 3600,
        "iss": format!("https://{TEAM}"), "type": "app", "sub": "x"})
}

/// `token` with the first character of its signature changed (still valid base64).
fn tamper(token: &str) -> String {
    let i = token.rfind('.').unwrap() + 1;
    let c = if token[i..].starts_with('A') {
        "B"
    } else {
        "A"
    };
    format!("{}{c}{}", &token[..i], &token[i + 1..])
}

#[test]
fn access_tokens_are_checked() {
    let v = access::Verifier::new(access::Config {
        team: "friends-test".into(),
        aud: AUD.into(),
        certs: Some(certs_file("certs").display().to_string()),
    });
    let now = db::now();
    let ok = sign(&claims("Friend@Example.com", now + 600), "test");
    assert_eq!(v.verify(&ok, now).unwrap(), "friend@example.com");
    let mut wrong_aud = claims("a@b.c", now + 600);
    wrong_aud["aud"] = serde_json::json!(["other"]);
    let mut wrong_iss = claims("a@b.c", now + 600);
    wrong_iss["iss"] = "https://evil.cloudflareaccess.com".into();
    for (token, why) in [
        (sign(&claims("a@b.c", now - 3600), "test"), "expired"),
        (sign(&wrong_aud, "test"), "another Access application"),
        (sign(&wrong_iss, "test"), "issuer"),
        (sign(&claims("a@b.c", now + 600), "other"), "no Access key"),
        (sign(&claims("", now + 600), "test"), "without an email"),
        (tamper(&ok), "signature"),
        ("a.b".into(), "not a JWT"),
    ] {
        let e = v.verify(&token, now).unwrap_err();
        assert!(e.contains(why), "{why}: {e}");
    }
    // `alg: none` with no signature is refused before any key is looked at.
    let none = format!(
        "{}.{}.",
        data_encoding::BASE64URL_NOPAD.encode(br#"{"alg":"none","kid":"test"}"#),
        data_encoding::BASE64URL_NOPAD.encode(claims("a@b.c", now + 600).to_string().as_bytes())
    );
    assert!(v.verify(&none, now).unwrap_err().contains("RS256"));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_access_identity_is_one_account() {
    let cfg = Config {
        db: temp_db("access"),
        access: Some(access::Config {
            team: TEAM.into(),
            aud: AUD.into(),
            certs: Some(certs_file("access-certs").display().to_string()),
        }),
        ..Config::default()
    };
    let b = Backend::open(&cfg, &data()).unwrap();
    assert!(b.login_required());
    let jwt = sign(&claims("friend@example.com", db::now() + 600), "test");
    let header = |n: &str| {
        if n == "cf-access-jwt-assertion" {
            jwt.clone()
        } else {
            String::new()
        }
    };
    let a = b.identify(&header, "").unwrap().unwrap();
    let again = b.identify(&header, "").unwrap().unwrap();
    assert_eq!(a, again);
    assert_eq!(a.name, None);
    let none = |_: &str| String::new();
    assert_eq!(b.identify(&none, "").unwrap(), None);
    let forged = |n: &str| {
        if n == "cf-access-jwt-assertion" {
            "x.y.z".into()
        } else {
            String::new()
        }
    };
    assert!(b.identify(&forged, "").is_err());
    // The email is the login key and nothing shows it.
    let me = b.me(a.id).unwrap();
    assert!(!serde_json::to_string(&me).unwrap().contains("example.com"));
}
