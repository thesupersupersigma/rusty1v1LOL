//! World skeleton: construction, spawning, the fixed step (docs/map/player.md §2, modes.md §8.1).
mod common;
use common::*;
use rusty1v1_sim::{PlayerInput, SimError, World};

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn practice_world_spawns_player_and_dummies() {
    let (w, p) = world_with_player("Practice", 1);
    // player.md §14: fixed timestep 0.05 s (20 Hz)
    assert_eq!(w.cfg.dt, 0.05);
    // 5 dummies from maps/practice.ron come first, then the player
    assert_eq!(w.avatars.len(), 6);
    let a = w.avatar(p).unwrap();
    // docs/port/coordinates.md: point1 Unity (40,5,50) -> Bevy (40,5,-50), Unity yaw +90 faces +X
    assert_eq!(a.pos, glam::Vec3::new(40.0, 5.0, -50.0));
    let fwd = glam::Vec3::new(-a.yaw.sin(), 0.0, -a.yaw.cos());
    assert!((fwd - glam::Vec3::X).length() < 1e-5, "{fwd}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn unknown_mode_is_an_error() {
    assert_eq!(
        World::new(data(), "NoSuchMode", 0).unwrap_err(),
        SimError::UnknownMode("NoSuchMode".into())
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn step_advances_one_tick_and_applies_look() {
    let (mut w, p) = world_with_player("Practice", 1);
    w.step(&[PlayerInput {
        player: p,
        yaw: 1.0,
        pitch: 0.25,
        ..Default::default()
    }]);
    assert_eq!(w.tick, 1);
    assert_eq!(
        (w.avatar(p).unwrap().yaw, w.avatar(p).unwrap().pitch),
        (1.0, 0.25)
    );
}
