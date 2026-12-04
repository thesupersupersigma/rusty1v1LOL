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

/// Steps `n` ticks with the same input, collecting events.
pub fn run(w: &mut World, input: PlayerInput, n: usize) -> Vec<SimEvent> {
    (0..n).flat_map(|_| w.step(&[input])).collect()
}
