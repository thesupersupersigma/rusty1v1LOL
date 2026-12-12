//! Quests through the real server (Task 14 Part C.2, `docs/port/backend.md` §9): a match of a mode that counts,
//! played over WebSocket by two signed-in scripted players, moves their quests as the game server saw it (a win
//! and a match played for the winner, no win for the loser), and a client cannot claim what is not done.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::quests::Quests;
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
) -> (u16, String) {
    let auth = format!("Bearer {token}");
    let headers: Vec<(&str, &str)> = if token.is_empty() {
        vec![]
    } else {
        vec![("Authorization", &auth)]
    };
    request(
        method,
        &format!("http://{addr}/api/v1{path}"),
        &headers,
        body,
    )
    .unwrap()
}

fn guest(addr: SocketAddr, name: &str) -> String {
    let (s, v) = api(addr, "", "POST", "/guest", None);
    assert_eq!(s, 200, "{v}");
    let v: serde_json::Value = serde_json::from_str(&v).unwrap();
    let token = v["token"].as_str().unwrap().to_owned();
    let body = format!(r#"{{"name":"{name}"}}"#);
    assert_eq!(api(addr, &token, "PUT", "/me/name", Some(&body)).0, 200);
    token
}

fn quests(addr: SocketAddr, token: &str) -> Quests {
    let (s, v) = api(addr, token, "GET", "/me/quests", None);
    assert_eq!(s, 200, "{v}");
    serde_json::from_str(&v).unwrap()
}

fn points(q: &Quests, id: &str) -> u32 {
    q.seasonal.iter().find(|q| q.id == id).unwrap().points
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_match_moves_the_quests_the_game_server_saw() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-backend/quests-server.sqlite");
    let _ = std::fs::remove_file(&db);
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "BoxFight_1v1_Competitive".into(),
        max_players: 2,
        backend: Some(rusty1v1_backend::Config {
            db,
            guests: true,
            ..Default::default()
        }),
        ..Options::default()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, addr) = channel();
    let server = {
        let (data, stop) = (data.clone(), stop.clone());
        std::thread::spawn(move || serve(&data, &opts, stop, Some(ready)))
    };
    let addr = addr.recv().unwrap();
    let (a, b) = (guest(addr, "Alpha"), guest(addr, "Bravo"));
    let ws = |token: &str| format!("ws://{addr}/ws?token={token}");
    let alpha = spawn_bot(ws(&a), data.clone(), Role::Shooter, "A".into());
    let bravo = spawn_bot(ws(&b), data.clone(), Role::Builder, "B".into());
    std::thread::sleep(Duration::from_secs(6));
    // Bravo leaves mid-match: Alpha wins.
    let _ = bravo.stop();
    std::thread::sleep(Duration::from_secs(2));
    let _ = alpha.stop();
    let (qa, qb) = (quests(addr, &a), quests(addr, &b));
    // Nothing a client sends makes a quest done: claiming early is refused.
    let claim = Some(r#"{"seasonal":["102"]}"#);
    assert_eq!(api(addr, &a, "POST", "/me/quests/claim", claim).0, 409);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap().unwrap();
    // 102: win 25 matches, 104: play 50 matches. Bravo lost (whether the shooter got them first or they left:
    // a leaver's match not counting as played is `quests::tests` in the backend).
    assert_eq!((points(&qa, "102"), points(&qa, "104")), (1, 1), "{qa:?}");
    assert_eq!(points(&qb, "102"), 0, "{qb:?}");
}
