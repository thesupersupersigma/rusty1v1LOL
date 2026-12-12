//! Champion levels end to end through the real server (Task 17, `docs/port/abilities.md` §2, `backend.md` §10):
//! shards and coins the account earned (paid here by the backend's `wallet::grant`, as the game server and the
//! features' claims do; no client endpoint writes them), three upgrades over HTTP at `Champions.asset`'s costs, and
//! the account's next match plays Quick at level 3 with its passive. The other account plays level 0.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::wallet::Reward;
use rusty1v1_protocol::bot::Role;
use rusty1v1_protocol::http::request;
use rusty1v1_server::{serve, spawn_bot, Options};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

fn api(
    addr: SocketAddr,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, serde_json::Value) {
    let auth = format!("Bearer {token}");
    let headers: Vec<(&str, &str)> = if token.is_empty() {
        vec![]
    } else {
        vec![("Authorization", &auth)]
    };
    let (status, text) = request(
        method,
        &format!("http://{addr}/api/v1{path}"),
        &headers,
        body,
    )
    .unwrap();
    (status, serde_json::from_str(&text).unwrap_or_default())
}

/// A named guest: (token, account id).
fn guest(addr: SocketAddr, name: &str) -> (String, u64) {
    let (_, v) = api(addr, "", "POST", "/guest", None);
    let token = v["token"].as_str().unwrap().to_owned();
    let body = format!(r#"{{"name":"{name}"}}"#);
    assert_eq!(api(addr, &token, "PUT", "/me/name", Some(&body)).0, 200);
    let id = api(addr, &token, "GET", "/me", None).1["id"]
        .as_u64()
        .unwrap();
    (token, id)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_upgraded_champion_plays_at_the_accounts_level() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-backend/champions.sqlite");
    let _ = std::fs::remove_file(&db);
    let backend = rusty1v1_backend::Config {
        db: db.clone(),
        guests: true,
        ..Default::default()
    };
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "1v1".into(),
        max_players: 2,
        backend: Some(backend.clone()),
        ..Options::default()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, addr) = channel();
    let server = {
        let (data, stop) = (data.clone(), stop.clone());
        std::thread::spawn(move || serve(&data, &opts, stop, Some(ready)))
    };
    let addr = addr.recv().unwrap();
    let ((a, alpha), (b, _)) = (guest(addr, "Alpha"), guest(addr, "Bravo"));
    let quick = "lol.1v1.champions.quick";
    // Earned (the server's side, never a client's): levels 0→3 cost 25 + 50 + 100 = 175 shards and
    // 300 + 600 + 1200 = 2100 coins (`Champions.asset`); 5 shards and 100 coins are left over.
    {
        let side = rusty1v1_backend::Backend::open(&backend, &data).unwrap();
        let mut conn = side.db();
        let tx = conn.transaction().unwrap();
        let rewards = [
            Reward::shards(quick, 180),
            Reward::new(rusty1v1_protocol::api::wallet::RewardType::LOLCoins, 2200),
        ];
        rusty1v1_backend::wallet::grant(&tx, alpha, &rewards).unwrap();
        tx.commit().unwrap();
    }
    let up = format!(r#"{{"champion":"{quick}"}}"#);
    for level in 1..=3 {
        let (s, w) = api(addr, &a, "POST", "/me/champions/upgrade", Some(&up));
        assert_eq!((s, w["levels"][quick].as_u64()), (200, Some(level)), "{w}");
    }
    // A fourth needs 250 shards: refused, nothing spent.
    let (s, _) = api(addr, &a, "POST", "/me/champions/upgrade", Some(&up));
    assert_eq!(s, 409);
    let (_, w) = api(addr, &a, "GET", "/me/wallet", None);
    assert_eq!(
        (w["shards"][quick].as_u64(), w["coins"].as_u64()),
        (Some(5), Some(100)),
        "{w}"
    );
    // The match: both play Quick (the bots send no champion).
    let ws = |token: &str| format!("ws://{addr}/ws?token={token}");
    let p1 = spawn_bot(ws(&a), data.clone(), Role::Builder, "a".into());
    let p2 = spawn_bot(ws(&b), data.clone(), Role::Builder, "b".into());
    std::thread::sleep(Duration::from_secs(4));
    let _ = (p1.stop(), p2.stop());
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    let slot = lobby
        .rooms()
        .first()
        .or(lobby.closed_rooms().last())
        .unwrap();
    let w = slot.host.room.world();
    let kit = |account: u64| {
        let p = slot.accounts.iter().find(|x| x.1 == account).unwrap().0;
        rusty1v1_sim::abilities::kit(w, p).unwrap().clone()
    };
    let (ka, kb) = (
        kit(alpha),
        kit(slot.accounts.iter().find(|x| x.1 != alpha).unwrap().1),
    );
    assert_eq!((ka.level, kb.level), (3, 0));
    // From level 3 the passive is set up (`PlayerAbilities.SetupAbilities`), not at 0.
    assert!(
        ka.passive.is_some() && kb.passive.is_none(),
        "{ka:?} {kb:?}"
    );
}

/// For screenshots (`docs/port/abilities.md` §5.8), not a test: `SHOTS_DB=<file> cargo test -p rusty1v1-server --test
/// champions -- --ignored`. Makes the database and writes the earned things of account 1, the guest the client's
/// first run on a fresh database becomes (it does not exist yet: the foreign key is off for this one write). Quick 3
/// (40 of the next 250 shards), Violet 10, Fang 2 with its next upgrade's 100 shards and 2000 coins (upgradable),
/// Jade Dragon 0 with 10 of 25 shards, the rest 0. A database file only, never a client endpoint.
#[test]
#[ignore]
fn prepare_screenshot_database() {
    let Ok(db) = std::env::var("SHOTS_DB") else {
        return;
    };
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let _ = std::fs::remove_file(&db);
    let cfg = rusty1v1_backend::Config {
        db: db.into(),
        guests: true,
        ..Default::default()
    };
    let b = rusty1v1_backend::Backend::open(&cfg, &data).unwrap();
    let mut w = rusty1v1_protocol::api::wallet::Wallet {
        coins: 2000,
        ..Default::default()
    };
    for (c, level, shards) in [
        ("quick", 3, 40),
        ("violet", 10, 0),
        ("fang", 2, 100),
        ("jade", 0, 10),
    ] {
        let id = format!("lol.1v1.champions.{c}");
        w.levels.insert(id.clone(), level);
        w.shards.insert(id, shards);
    }
    let conn = b.db();
    conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    rusty1v1_backend::wallet::save(&conn, 1, &w).unwrap();
}
