//! The backend through the real server (Task 14, `docs/port/backend.md`): guests made and named over HTTP, a full
//! match of a mode that counts played over WebSocket by two signed-in scripted players, and the database holding the
//! result the game server wrote. A client cannot sign in as nobody, play without a name, or write its own stats.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::Role;
use rusty1v1_protocol::http::request;
use rusty1v1_server::{serve, spawn_bot, Options};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

const MODE: &str = "BoxFight_1v1_Competitive";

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

fn guest(addr: SocketAddr, name: Option<&str>) -> String {
    let (s, v) = api(addr, "", "POST", "/guest", None);
    assert_eq!(s, 200, "{v}");
    let token = v["token"].as_str().unwrap().to_owned();
    if let Some(n) = name {
        let (s, v) = api(
            addr,
            &token,
            "PUT",
            "/me/name",
            Some(&format!(r#"{{"name":"{n}"}}"#)),
        );
        assert_eq!(s, 200, "{v}");
    }
    token
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_game_server_writes_the_results_of_a_match() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-backend/server.sqlite");
    let _ = std::fs::remove_file(&db);
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: MODE.into(),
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
    let (a, b) = (guest(addr, Some("Alpha")), guest(addr, Some("Bravo")));
    let nameless = guest(addr, None);
    // Signing in is required for the game once accounts exist; a guest must have chosen a name.
    let ws = |token: &str| format!("ws://{addr}/ws?token={token}");
    assert!(rusty1v1_protocol::ws::connect(&format!("ws://{addr}/ws")).is_err());
    assert!(rusty1v1_protocol::ws::connect(&ws("0badc0de")).is_err());
    let unnamed = spawn_bot(ws(&nameless), data.clone(), Role::Builder, "x".into());
    std::thread::sleep(Duration::from_secs(1));
    let Err(e) = unnamed.stop() else {
        panic!("a guest without a name played")
    };
    assert!(e.contains("choose a display name"), "{e}");
    // The match: the names the bots send are not the ones that count.
    let alpha = spawn_bot(ws(&a), data.clone(), Role::Shooter, "Mallory".into());
    let bravo = spawn_bot(ws(&b), data.clone(), Role::Builder, "Mallory".into());
    std::thread::sleep(Duration::from_secs(6));
    // Bravo leaves mid-match: the last one standing wins.
    let _ = bravo.stop();
    std::thread::sleep(Duration::from_secs(2));
    let _ = alpha.stop();
    // A client cannot write stats: not through its profile, not anywhere else.
    let (s, _) = api(
        addr,
        &b,
        "PUT",
        "/me/profile",
        Some(r#"{"stats":{"victories":{"BoxFight_1v1_Competitive":50}}}"#),
    );
    assert_eq!(s, 200);
    assert_eq!(api(addr, &b, "POST", "/me/stats", Some("{}")).0, 404);
    let (_, me_a) = api(addr, &a, "GET", "/me", None);
    let (_, me_b) = api(addr, &b, "GET", "/me", None);
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    let room = lobby
        .rooms()
        .first()
        .or(lobby.closed_rooms().last())
        .map(|s| &s.host.room);
    let names: Vec<_> = room
        .unwrap()
        .roster()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, ["Alpha", "Bravo"]);
    assert_eq!(me_a["stats"]["victories"][MODE], 1, "{me_a}");
    assert_eq!(me_a["stats"]["consecutive_wins"], 1);
    assert_eq!(me_b["stats"]["defeats"][MODE], 1, "{me_b}");
    assert!(me_b["stats"]["victories"][MODE].is_null(), "{me_b}");
    for m in [&me_a, &me_b] {
        assert_eq!(m["stats"]["total_games_played"], 1, "{m}");
    }
}
