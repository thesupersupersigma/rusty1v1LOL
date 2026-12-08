//! Shared test helpers: the original data pack, a Practice world with one player.
#![allow(dead_code)]
use rusty1v1_sim::data::DataPack;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World};
use std::path::Path;
use std::sync::OnceLock;

pub fn data() -> &'static DataPack {
    static D: OnceLock<DataPack> = OnceLock::new();
    D.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
        let d = DataPack::load_dir(&dir).expect("data/original loads");
        d.validate().expect("data/original validates");
        d
    })
}

/// A `mode` world with one human player; returns the world and the player's id.
pub fn world_with_player(mode: &str, seed: u64) -> (World, EntityId) {
    let mut w = World::new(data(), mode, seed).expect("mode exists");
    let mut ev = Vec::new();
    let p = w.add_player(&mut ev);
    (w, p)
}

/// A Practice world with one player and fall damage on (65 modes have it, Practice not; `Arena`
/// served for this until Task 11 moved it to its own map).
pub fn fall_damage_world(seed: u64) -> (World, EntityId) {
    let (mut w, p) = world_with_player("Practice", seed);
    w.cfg.mode.is_fall_damage_enabled = true;
    (w, p)
}

/// Steps `n` ticks with the same input, collecting events.
pub fn run(w: &mut World, input: PlayerInput, n: usize) -> Vec<SimEvent> {
    (0..n).flat_map(|_| w.step(&[input])).collect()
}

/// Puts player `p` standing at `xz` on the Practice ground, settled, facing +X.
pub fn place(w: &mut World, p: EntityId, x: f32, z: f32) {
    let y =
        rusty1v1_sim::player::rest_height(&w.cfg, w.cfg.map.ground.as_ref().unwrap().walkable_y);
    let a = &mut w.avatars[p as usize];
    a.pos = glam::Vec3::new(x, y, z);
    a.vel = glam::Vec3::ZERO;
    a.grounded = true;
    a.yaw = -std::f32::consts::FRAC_PI_2;
}

/// Input of `p` with `to` in the screen centre (the shot ray comes from the camera).
pub fn aim_input(w: &World, p: EntityId, to: glam::Vec3) -> PlayerInput {
    let (yaw, pitch) = w.look_to(p, to).unwrap();
    PlayerInput {
        player: p,
        yaw,
        pitch,
        ..Default::default()
    }
}
