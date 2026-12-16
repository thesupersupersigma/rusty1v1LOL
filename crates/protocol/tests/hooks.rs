//! Task 26: player hooks are offline only. A room other players can join refuses them; only the player's own
//! local room takes them. On the made-up fixture pack (`crates/data/tests/fixtures/pack`), so it runs everywhere.
use glam::{Quat, Vec3};
use rusty1v1_data::DataPack;
use rusty1v1_protocol::room::{HooksRefused, Room};
use rusty1v1_sim::collide::{Obb, Solid};
use rusty1v1_sim::hooks::PlayerHook;
use rusty1v1_sim::WorldSetup;
use std::path::Path;

fn fixture() -> DataPack {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/tests/fixtures/pack");
    let data = DataPack::load_dir(&dir).unwrap();
    // The sim's shared tables too, which would otherwise be data/original's.
    data.share();
    data
}

#[test]
fn a_network_room_refuses_hooks_and_a_local_one_applies_them() {
    let data = fixture();
    let mode = data.modes.modes[0].mode_name.clone();
    for max in [1, 2, 8] {
        let mut room = Room::new(&data, &mode, 0, max).unwrap();
        for h in [
            PlayerHook::GravityScale(0.0),
            PlayerHook::Teleport(Vec3::ONE),
            PlayerHook::SolidGroup(0, false),
            PlayerHook::Reset,
        ] {
            assert_eq!(room.hook(None, h), Err(HooksRefused));
            assert_eq!(room.hook(Some(0), h), Err(HooksRefused));
        }
    }

    let setup = WorldSetup {
        solids: vec![(
            7,
            Solid::Box(Obb::new(
                Vec3::NEG_Y,
                Vec3::new(50.0, 1.0, 50.0),
                Quat::IDENTITY,
            )),
        )],
        spawns: vec![(Vec3::ZERO, 0.0)],
        ..Default::default()
    };
    let mut room = Room::local(&data, &mode, 0, Some(&setup)).unwrap();
    assert_eq!(room.world().cfg.static_solids.len(), 1);
    room.hook(None, PlayerHook::SolidGroup(7, false)).unwrap();
    // Queued: applied at the start of the next tick.
    assert_eq!(room.world().cfg.static_solids.len(), 1);
    room.step();
    assert!(room.world().cfg.static_solids.is_empty());
    assert!(room.world().solid_groups_off.contains(&7));
}
