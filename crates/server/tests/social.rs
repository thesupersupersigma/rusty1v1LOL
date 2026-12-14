//! A party queueing together through the real server (Task 14 Part C.3, `docs/port/backend.md` §9.3): two friends
//! make a party over HTTP, the leader presses Play for a team mode, and their game connections (and three strangers')
//! come in over WebSocket. The lobby waits for the party's second member, puts both into one room and one team, and
//! leaves a stranger waiting rather than split the party.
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

fn api(addr: SocketAddr, token: &str, method: &str, path: &str, body: &str) -> serde_json::Value {
    let auth = format!("Bearer {token}");
    let headers: Vec<(&str, &str)> = if token.is_empty() {
        vec![]
    } else {
        vec![("Authorization", &auth)]
    };
    let body = (!body.is_empty()).then_some(body);
    let url = format!("http://{addr}/api/v1{path}");
    let (status, text) = request(method, &url, &headers, body).unwrap();
    assert_eq!(status, 200, "{method} {path}: {text}");
    serde_json::from_str(&text).unwrap()
}

/// A named guest: (token, account id).
fn guest(addr: SocketAddr, name: &str) -> (String, u64) {
    let token = api(addr, "", "POST", "/guest", "")["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let me = api(
        addr,
        &token,
        "PUT",
        "/me/name",
        &format!(r#"{{"name":"{name}"}}"#),
    );
    (token, me["id"].as_u64().unwrap())
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_party_queues_into_one_room_and_one_team() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-backend/social.sqlite");
    let _ = std::fs::remove_file(&db);
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "2v2".into(),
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
    let (a, a_id) = guest(addr, "Alpha");
    let (b, b_id) = guest(addr, "Bravo");
    api(addr, &a, "POST", "/friends/invite", r#"{"name":"Bravo"}"#);
    api(
        addr,
        &b,
        "POST",
        "/friends/accept",
        &format!(r#"{{"id":{a_id}}}"#),
    );
    let party = api(
        addr,
        &a,
        "POST",
        "/party/invite",
        &format!(r#"{{"id":{b_id}}}"#),
    );
    let code = party["party"]["code"].as_str().unwrap();
    api(
        addr,
        &b,
        "POST",
        "/party/join",
        &format!(r#"{{"code":"{code}"}}"#),
    );
    let v = api(addr, &a, "POST", "/party/play", r#"{"mode":"2v2"}"#);
    assert_eq!(v["party"]["queue"]["mode"], "2v2");
    // Bravo sees the queue in its poll (its client would queue now).
    let v = api(addr, &b, "GET", "/social", "");
    assert_eq!(v["party"]["queue"]["seq"], 1);

    let ws = |t: &str| format!("ws://{addr}/ws?token={t}");
    let others: Vec<(String, u64)> = ["Charlie", "Delta", "Echo"]
        .iter()
        .map(|n| guest(addr, n))
        .collect();
    let mut bots = vec![spawn_bot(ws(&a), data.clone(), Role::Builder, "a".into())];
    for (t, _) in &others {
        std::thread::sleep(Duration::from_millis(300));
        bots.push(spawn_bot(ws(t), data.clone(), Role::Builder, "x".into()));
    }
    // Four are queued, without Bravo: no room yet.
    std::thread::sleep(Duration::from_secs(1));
    bots.push(spawn_bot(ws(&b), data.clone(), Role::Builder, "b".into()));
    std::thread::sleep(Duration::from_secs(2));
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    for bot in bots {
        let _ = bot.stop();
    }
    let slot = lobby
        .rooms()
        .first()
        .or(lobby.closed_rooms().last())
        .expect("a room");
    let mut accounts: Vec<u64> = slot.accounts.iter().map(|x| x.1).collect();
    accounts.sort_unstable();
    let mut want = vec![a_id, b_id, others[0].1, others[1].1];
    want.sort_unstable();
    assert_eq!(accounts, want, "the party and the two oldest strangers");
    let g = slot.host.room.world().game.as_ref().unwrap();
    let team = |acc: u64| {
        let p = slot.accounts.iter().find(|x| x.1 == acc).unwrap().0;
        g.teams.iter().find(|t| t.0 == p).map(|t| t.1)
    };
    assert!(team(a_id).is_some());
    assert_eq!(team(a_id), team(b_id), "one team: {:?}", g.teams);
    assert_eq!(lobby.rooms().len() + lobby.closed_rooms().count(), 1);
}

/// Task 20 (`docs/port/backend.md` §9.3): a party of two in the custom game `1v1` with Friendly Match on at champion
/// level 6. Both accounts own nothing (level 0); in the party's room both champions play at 6, the leader's choice
/// (`PlayerChampion.Awake`: `IsFriendlyBattle() ? GetCustomChampionLevel() : Owner.ChampionLevel`).
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_friendly_battle_over_http_and_websocket() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
    let data = DataPack::load_dir(&dir).unwrap();
    let db =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-backend/friendly.sqlite");
    let _ = std::fs::remove_file(&db);
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "1v1".into(),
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
    let (a, a_id) = guest(addr, "Alpha");
    let (b, b_id) = guest(addr, "Bravo");
    api(addr, &a, "POST", "/friends/invite", r#"{"name":"Bravo"}"#);
    let accept = format!(r#"{{"id":{a_id}}}"#);
    api(addr, &b, "POST", "/friends/accept", &accept);
    let invite = format!(r#"{{"id":{b_id}}}"#);
    let party = api(addr, &a, "POST", "/party/invite", &invite);
    let code = party["party"]["code"].as_str().unwrap();
    let join = format!(r#"{{"code":"{code}"}}"#);
    api(addr, &b, "POST", "/party/join", &join);
    let set = r#"{"on":true,"weapon":10,"armor":10,"champion":6}"#;
    let v = api(addr, &a, "POST", "/party/friendly", set);
    assert_eq!(v["party"]["friendly"]["champion"], 6);
    api(addr, &a, "POST", "/party/play", r#"{"mode":"1v1"}"#);
    let v = api(addr, &b, "GET", "/social", "");
    assert_eq!(v["party"]["friendly"]["on"], true, "the member sees it");

    let ws = |t: &str| format!("ws://{addr}/ws?token={t}");
    let bots = [
        spawn_bot(ws(&a), data.clone(), Role::Builder, "a".into()),
        spawn_bot(ws(&b), data.clone(), Role::Builder, "b".into()),
    ];
    std::thread::sleep(Duration::from_secs(2));
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    for bot in bots {
        let _ = bot.stop();
    }
    let slot = lobby
        .rooms()
        .first()
        .or(lobby.closed_rooms().last())
        .expect("a room");
    let w = slot.host.room.world();
    for account in [a_id, b_id] {
        let p = slot.accounts.iter().find(|x| x.1 == account).unwrap().0;
        let level = rusty1v1_sim::abilities::kit(w, p).unwrap().level;
        assert_eq!(level, 6, "account {account}");
    }
}
