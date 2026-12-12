//! Same data + mode + seed + inputs => identical event streams and final state hash.
mod common;
use common::*;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::rng::Rng;
use rusty1v1_sim::{PlayerInput, SimEvent, World};

/// `ticks` of random but reproducible inputs (from `input_seed`) for every human, against a world
/// seeded with `world_seed`. Returns every tick's events and the final hash. Every `restore_every`
/// ticks the world is swapped for a fresh one given its `state()`, as a client applies a snapshot.
fn play_restoring(
    mode: &str,
    world_seed: u64,
    input_seed: u64,
    ticks: usize,
    restore_every: Option<usize>,
) -> (Vec<Vec<SimEvent>>, u64) {
    let mut w = World::new(data(), mode, world_seed).unwrap();
    let mut ev = Vec::new();
    let players = [w.add_player(&mut ev), w.add_player(&mut ev)];
    let mut r = Rng::new(input_seed);
    let mut out = vec![ev];
    let pieces = [
        BuildingType::Wall,
        BuildingType::Floor,
        BuildingType::Ramp,
        BuildingType::Roof,
    ];
    let mut held: Vec<PlayerInput> = players
        .iter()
        .map(|&p| PlayerInput {
            player: p,
            ..Default::default()
        })
        .collect();
    for t in 0..ticks {
        if restore_every.is_some_and(|n| t % n == n - 1) {
            let mut fresh = World::new(data(), mode, 12345).unwrap();
            fresh.set_state(w.state());
            assert_eq!(fresh.state_hash(), w.state_hash());
            w = fresh;
        }
        let inputs: Vec<PlayerInput> = held
            .iter_mut()
            .map(|h| {
                // Change the held movement/look every ~10 ticks, press buttons now and then.
                if r.next_f32() < 0.1 {
                    h.move_x = r.range(1.0);
                    h.move_y = r.range(1.0);
                    h.yaw = r.range(std::f32::consts::PI);
                    h.pitch = r.range(0.8);
                    h.fire = r.next_f32() < 0.5;
                    h.aim = r.next_f32() < 0.3;
                    h.place = r.next_f32() < 0.5;
                }
                let press = |r: &mut Rng, p: f32| r.next_f32() < p;
                PlayerInput {
                    jump: press(&mut r, 0.05),
                    crouch: press(&mut r, 0.02),
                    reload: press(&mut r, 0.02),
                    rotate: press(&mut r, 0.02),
                    interact: press(&mut r, 0.03),
                    slot: press(&mut r, 0.03).then(|| r.index(4) as u8),
                    build: press(&mut r, 0.03).then(|| pieces[r.index(4)]),
                    edit: press(&mut r, 0.02).then(|| [511, 493, 15, 216, 3][r.index(5)]),
                    ..*h
                }
            })
            .collect();
        out.push(w.step(&inputs));
    }
    (out, w.state_hash())
}

fn play(mode: &str, world_seed: u64, input_seed: u64, ticks: usize) -> (Vec<Vec<SimEvent>>, u64) {
    play_restoring(mode, world_seed, input_seed, ticks, None)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn restoring_the_state_changes_nothing() {
    // A world rebuilt from `state()` (pieces' colliders included) plays on exactly the same.
    let a = play("Practice", 42, 7, 1500);
    let b = play_restoring("Practice", 42, 7, 1500, Some(37));
    assert_eq!(a, b);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn long_random_match_is_deterministic() {
    let (a, ha) = play("Practice", 42, 7, 3000);
    let (b, hb) = play("Practice", 42, 7, 3000);
    assert_eq!(a, b);
    assert_eq!(ha, hb);
    // the run must actually exercise the rules
    let all: Vec<&SimEvent> = a.iter().flatten().collect();
    let count = |f: fn(&SimEvent) -> bool| all.iter().filter(|e| f(e)).count();
    assert!(count(|e| matches!(e, SimEvent::ShotFired { .. })) > 50);
    assert!(count(|e| matches!(e, SimEvent::PieceBuilt { .. })) > 20);
    assert!(count(|e| matches!(e, SimEvent::Jumped { .. })) > 20);
    assert!(count(|e| matches!(e, SimEvent::Hit { .. })) > 20);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn match_modes_are_deterministic_too() {
    // Fall damage, the match flow, scores; and a box map with its own colliders and clamp.
    for mode in ["1v1_Competitive", "BoxFight_1v1"] {
        let (a, ha) = play(mode, 9, 3, 1500);
        let (b, hb) = play(mode, 9, 3, 1500);
        assert_eq!((a, ha), (b, hb), "{mode}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn world_seed_changes_the_outcome() {
    // only the spread RNG and respawn points depend on the world seed
    let (_, ha) = play("Practice", 1, 7, 1500);
    let (_, hb) = play("Practice", 2, 7, 1500);
    assert_ne!(ha, hb);
}
