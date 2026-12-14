//! The dedicated server and headless clients over real localhost WebSockets: two are matched into a
//! room and play a scripted 1v1 (one builds, one shoots), after which both hold the server's state; a
//! third waits in the queue for an opponent.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::Role;
use rusty1v1_protocol::session::Status;
use rusty1v1_server::{serve, spawn_bot, Options};
use rusty1v1_sim::World;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn two_clients_over_websocket_converge() {
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "Practice".into(),
        seed: 5,
        max_players: 2,
        ..Options::default()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, addr) = channel();
    let server = {
        let (data, stop) = (data.clone(), stop.clone());
        std::thread::spawn(move || serve(&data, &opts, stop, Some(ready)))
    };
    let url = format!("ws://{}", addr.recv().unwrap());
    let builder = spawn_bot(url.clone(), data.clone(), Role::Builder, "builder".into());
    let shooter = spawn_bot(url.clone(), data.clone(), Role::Shooter, "shooter".into());
    std::thread::sleep(Duration::from_secs(12));
    // A third player waits in the queue: the room is full and nobody else is looking.
    let third = spawn_bot(url, data, Role::Shooter, "third".into());
    builder.idle();
    shooter.idle();
    std::thread::sleep(Duration::from_secs(2));
    let third = third.stop().unwrap();
    assert_eq!(third.status(), &Status::Queued { players: 1, max: 2 });
    let clients = [builder.stop().unwrap(), shooter.stop().unwrap()];
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    assert_eq!(lobby.rooms().len(), 1);
    let room = &lobby.rooms()[0].host.room;
    let roster = room.roster();
    assert_eq!(roster.len(), 2);
    let shooter_row = roster.iter().find(|r| r.name == "shooter").unwrap();
    assert!(shooter_row.kills >= 1, "{roster:?}");
    let server = room.world();
    assert!(server.pieces.len() >= 2, "{} pieces", server.pieces.len());
    for s in &clients {
        let auth = s.authoritative().unwrap();
        assert_eq!(
            Some(auth),
            room.state_at(auth.tick),
            "authoritative state differs"
        );
        let me = s.me().unwrap() as usize;
        let drawn = s.world().unwrap();
        let d = drawn.avatars[me].pos.distance(server.avatars[me].pos);
        assert!(d < 0.05, "own player {d} m off");
        let pieces = |w: &World| -> Vec<_> {
            w.pieces
                .values()
                .map(|p| (p.id, p.kind, p.pos, p.mask))
                .collect()
        };
        assert_eq!(pieces(drawn), pieces(server), "piece sets differ");
        assert_eq!(s.roster(), roster, "scoreboards differ");
    }
}

/// One port for everything (`docs/port/deploy.md`): the web build's files over HTTP with their types,
/// revalidation and precompressed copies, and the game's WebSocket on `/ws` beside them.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn one_port_serves_the_page_and_the_game() {
    use std::io::{Read, Write};
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-web-root");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("assets/audio")).unwrap();
    std::fs::write(root.join("index.html"), "<!doctype html>hi").unwrap();
    std::fs::write(root.join("rusty1v1_bg.wasm"), b"\0asm-plain").unwrap();
    std::fs::write(root.join("rusty1v1_bg.wasm.gz"), b"gz-bytes").unwrap();
    std::fs::write(root.join("assets/audio/A b.ogg"), b"ogg").unwrap();
    // The full site (tools/build-site.sh): the game under /play/app/.
    std::fs::create_dir_all(root.join("play/app")).unwrap();
    std::fs::write(root.join("play/app/index.html"), "game").unwrap();
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "Practice".into(),
        seed: 1,
        max_players: 1,
        web_root: Some(root),
        ..Options::default()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, addr) = channel();
    let server = {
        let (data, stop) = (data.clone(), stop.clone());
        std::thread::spawn(move || serve(&data, &opts, stop, Some(ready)))
    };
    let addr = addr.recv().unwrap();
    // Several requests on one keep-alive connection, as a browser sends them.
    let mut c = std::net::TcpStream::connect(addr).unwrap();
    let mut get = |path: &str, extra: &str| -> String {
        write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").unwrap();
        let mut got = Vec::new();
        let mut b = [0u8; 4096];
        // Head, then exactly Content-Length bytes.
        loop {
            let n = c.read(&mut b).unwrap();
            assert!(n > 0, "closed early: {}", String::from_utf8_lossy(&got));
            got.extend_from_slice(&b[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            if let Some(i) = text.find("\r\n\r\n") {
                let len: usize = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .map_or(0, |v| v.trim().parse().unwrap());
                if got.len() >= i + 4 + len || text.starts_with("HTTP/1.1 304") {
                    return text;
                }
            }
        }
    };
    let page = get("/", "");
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(
        page.contains("Content-Type: text/html; charset=utf-8"),
        "{page}"
    );
    assert!(page.ends_with("<!doctype html>hi"), "{page}");
    let etag = page
        .lines()
        .find_map(|l| l.strip_prefix("ETag: "))
        .unwrap()
        .to_owned();
    let again = get("/index.html", &format!("If-None-Match: {etag}\r\n"));
    assert!(again.starts_with("HTTP/1.1 304"), "{again}");
    let wasm = get(
        "/rusty1v1_bg.wasm",
        "Accept-Encoding: gzip, deflate, br\r\n",
    );
    assert!(wasm.contains("Content-Type: application/wasm"), "{wasm}");
    assert!(wasm.contains("Content-Encoding: gzip"), "{wasm}");
    assert!(wasm.ends_with("gz-bytes"), "{wasm}");
    let plain = get("/rusty1v1_bg.wasm", "");
    assert!(plain.ends_with("asm-plain") && !plain.contains("Content-Encoding"));
    let spaced = get("/assets/audio/A%20b.ogg", "");
    assert!(spaced.contains("Content-Type: audio/ogg") && spaced.ends_with("ogg"));
    assert!(get("/../Cargo.toml", "").starts_with("HTTP/1.1 404"));
    assert!(get("/missing.js", "").starts_with("HTTP/1.1 404"));
    assert!(get("/healthz", "").ends_with("\r\n\r\nok\n"));
    // Old game links and short addresses land on the game; both pages revalidate on every load.
    let old = get("/?connect=ws://127.0.0.1:1/ws&name=A", "");
    assert!(old.starts_with("HTTP/1.1 302"), "{old}");
    assert!(
        old.contains("\r\nLocation: /play/app/?connect=ws://127.0.0.1:1/ws&name=A\r\n"),
        "{old}"
    );
    assert!(get("/play", "").contains("\r\nLocation: /play/app/\r\n"));
    let game = get("/play/app/", "");
    assert!(
        game.ends_with("game") && game.contains("Cache-Control: no-cache"),
        "{game}"
    );
    assert!(page.contains("Cache-Control: no-cache"), "{page}");
    // The game on /ws of the same port, and a WebSocket elsewhere is refused.
    let bot = spawn_bot(
        format!("ws://{addr}/ws"),
        data.clone(),
        Role::Shooter,
        "web".into(),
    );
    assert!(rusty1v1_protocol::ws::connect(&format!("ws://{addr}/nope")).is_err());
    std::thread::sleep(Duration::from_secs(3));
    let s = bot.stop().unwrap();
    assert!(
        s.world().is_some(),
        "joined a room over /ws: {:?}",
        s.status()
    );
    stop.store(true, Ordering::Relaxed);
    let lobby = server.join().unwrap().unwrap();
    assert_eq!(lobby.rooms().len(), 1);
}
