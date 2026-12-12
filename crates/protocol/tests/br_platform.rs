//! Battle Royale over the loopback with a lossy, late network: once the client has drawn the waiting
//! platform gone (`br::State::platform` 2), no correction brings it back.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::Session;
use rusty1v1_protocol::transport::{pair, NetSim};
use rusty1v1_sim::PlayerInput;
use std::path::Path;
use std::time::Duration;

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_correction_does_not_bring_the_platform_back() {
    let data =
        DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
            .unwrap();
    let mut host = Host::new(Room::new(&data, "GrandBattleRoyale", 7, 1).unwrap());
    let net = NetSim {
        latency: Duration::from_millis(60),
        jitter: Duration::from_millis(30),
        loss: 0.05,
    };
    let (server_end, client_end) = pair(Some(net), 1);
    host.add(Box::new(server_end));
    let mut s = Session::connect(
        Box::new(client_end),
        data.clone(),
        "P",
        &data.skins.default,
        1,
    );
    let mut log = Vec::new();
    for t in 0..420u32 {
        s.update();
        if let Some(b) = s.world().and_then(|w| w.br.as_ref()) {
            log.push((t, b.platform));
        }
        for _ in 0..s.commands_due() {
            // Walk around so the prediction has something to correct.
            let input = PlayerInput {
                move_y: 1.0,
                yaw: t as f32 * 0.05,
                ..Default::default()
            };
            s.send(input);
        }
        host.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    let gone = log
        .iter()
        .position(|l| l.1 == 2)
        .expect("the platform dissolved");
    let back: Vec<_> = log[gone..].iter().filter(|l| l.1 < 2).collect();
    assert!(back.is_empty(), "the platform came back at {back:?}");
}
