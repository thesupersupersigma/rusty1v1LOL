//! The dedicated server and two headless clients over real localhost WebSockets: a scripted
//! 1v1 (one builds, one shoots), after which both clients hold the server's state.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::Role;
use rusty1v1_server::{serve, spawn_bot, Options};
use rusty1v1_sim::World;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn two_clients_over_websocket_converge() {
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let opts = Options {
        bind: ([127, 0, 0, 1], 0).into(),
        mode: "Practice".into(),
        seed: 5,
        max_players: 2,
        tick_log: false,
        bots: 0,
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
    // A third player is turned away: the room is full.
    let third = spawn_bot(url, data, Role::Shooter, "third".into());
    builder.idle();
    shooter.idle();
    std::thread::sleep(Duration::from_secs(2));
    let third = third.stop().map(|_| ()).expect_err("room was full");
    assert!(third.contains("full"), "{third}");
    let clients = [builder.stop().unwrap(), shooter.stop().unwrap()];
    stop.store(true, Ordering::Relaxed);
    let host = server.join().unwrap().unwrap();

    let room = &host.room;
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
