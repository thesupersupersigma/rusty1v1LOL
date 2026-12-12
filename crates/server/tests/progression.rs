//! Trophies through the real server (Task 14 Part C.1): two signed-in scripted players play a ranked mode that
//! counts; the game server writes the winner's trophies and legacy rating and the loser's, and no client request
//! can change them. Then a second match between the two, now rated apart, matched by rating (`docs/port/backend.md`
//! §9.5).
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::Role;
use rusty1v1_protocol::http::request;
use rusty1v1_server::{serve, spawn_bot, Options};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_game_server_writes_trophies() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-backend/progression.sqlite");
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
    let api = |token: &str, method: &str, path: &str, body: Option<&str>| {
        let auth = format!("Bearer {token}");
        let headers: Vec<(&str, &str)> = if token.is_empty() {
            vec![]
        } else {
            vec![("Authorization", &auth)]
        };
        let url = format!("http://{addr}/api/v1{path}");
        let (s, text) = request(method, &url, &headers, body).unwrap();
        (
            s,
            serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default(),
        )
    };
    let guest = |name: &str| {
        let token = api("", "POST", "/guest", None).1["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let body = format!(r#"{{"name":"{name}"}}"#);
        assert_eq!(api(&token, "PUT", "/me/name", Some(&body)).0, 200);
        token
    };
    let (a, b) = (guest("Alpha"), guest("Bravo"));
    let ws = |token: &str| format!("ws://{addr}/ws?token={token}");
    let alpha = spawn_bot(ws(&a), data.clone(), Role::Shooter, "a".into());
    let bravo = spawn_bot(ws(&b), data.clone(), Role::Builder, "b".into());
    std::thread::sleep(Duration::from_secs(6));
    // Bravo leaves mid-match: Alpha wins.
    let _ = bravo.stop();
    std::thread::sleep(Duration::from_secs(2));
    let _ = alpha.stop();
    let fake = r#"{"trophies":9999,"highest":9999,"ratings":{"BoxOneVsOne":9999}}"#;
    assert_eq!(api(&b, "PUT", "/me/progression", Some(fake)).0, 405);
    let (_, pa) = api(&a, "GET", "/me/progression", None);
    let (_, pb) = api(&b, "GET", "/me/progression", None);
    // Again, now rated apart (Alpha's trophies against Bravo's): the server reads them into the lobby, which matches
    // the two within the window (10 at once, 3010 after 2 s with two online), and Bravo leaves again.
    let alpha = spawn_bot(ws(&a), data.clone(), Role::Shooter, "a".into());
    let bravo = spawn_bot(ws(&b), data.clone(), Role::Builder, "b".into());
    std::thread::sleep(Duration::from_secs(8));
    let _ = bravo.stop();
    std::thread::sleep(Duration::from_secs(2));
    let _ = alpha.stop();
    let (_, pa2) = api(&a, "GET", "/me/progression", None);
    let (_, pb2) = api(&b, "GET", "/me/progression", None);
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    assert_eq!(lobby.closed_rooms().count(), 2, "two matches");
    let t = rusty1v1_protocol::api::progression::table();
    // A win: the first placement step of an unranked player; the rating's first reward.
    assert_eq!(pa["trophies"], t.xp_per_rank[0].1[0], "{pa}");
    assert_eq!(pa["ratings"]["BoxOneVsOne"], t.rating[0].reward, "{pa}");
    // The loser: the second step if shot before leaving, nothing positive if the leave decided it; at a rating
    // of 0 a loss costs nothing.
    let lost = pb["trophies"].as_i64().unwrap();
    assert!(
        lost == 0 || lost == i64::from(t.xp_per_rank[0].1[1]),
        "{pb}"
    );
    assert!(
        pb["ratings"]["BoxOneVsOne"].as_i64().unwrap_or(0) == 0,
        "{pb}"
    );
    // By hand (`RatingSettings.asset`, `progression.ron`): Alpha 20 trophies (below 25: still unranked) wins the
    // first step again, 40; the rating 8 is below 50: +8 again, 16. Bravo at 0: a loss costs 0.
    assert_eq!((t.xp_per_rank[0].1[0], t.rating[0].reward), (20, 8));
    assert_eq!(
        (
            pa2["trophies"].as_i64(),
            pa2["ratings"]["BoxOneVsOne"].as_i64()
        ),
        (Some(40), Some(16)),
        "{pa2}"
    );
    assert_eq!(
        pb2["ratings"]["BoxOneVsOne"].as_i64().unwrap_or(0),
        0,
        "{pb2}"
    );
}
