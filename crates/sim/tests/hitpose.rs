//! Task 23: the hit colliders follow the animation (`rig.rs`, `docs/port/sim.md` "Hitboxes").
mod common;

use common::data;
use glam::Vec3;
use rusty1v1_sim::player::{Dive, HitCapsule};
use rusty1v1_sim::{EntityId, PlayerInput, World};

/// Two players on Practice; the second stands 8 m in front of the first. Both settled.
fn pair() -> (World, EntityId, EntityId) {
    let mut w = World::new(data(), "Practice", 7).unwrap();
    let mut ev = Vec::new();
    let (p, q) = (w.add_player(&mut ev), w.add_player(&mut ev));
    for _ in 0..40 {
        w.step(&[]);
    }
    (w, p, q)
}

/// A collider of `id` relative to its transform, by its place in the list (the body's own come first).
fn mid(c: &HitCapsule) -> Vec3 {
    (c.a + c.b) / 2.0
}

fn head(w: &World, id: EntityId) -> Vec3 {
    let a = w.avatar(id).unwrap();
    mid(w.hit_colliders(a).iter().find(|c| c.head).unwrap()) - a.pos
}

/// How far each bone collider (trigger capsules, layer 24) travels over `ticks` ticks of `input`.
fn sway(w: &mut World, id: EntityId, input: PlayerInput, ticks: usize) -> f32 {
    let mut lo = vec![Vec3::INFINITY; 32];
    let mut hi = vec![Vec3::NEG_INFINITY; 32];
    for _ in 0..ticks {
        w.step(&[PlayerInput {
            player: id,
            ..input
        }]);
        let a = w.avatar(id).unwrap();
        for (i, c) in w.hit_colliders(a).iter().enumerate() {
            let at = mid(c) - a.pos;
            (lo[i], hi[i]) = (lo[i].min(at), hi[i].max(at));
        }
    }
    (0..32)
        .filter(|&i| hi[i].is_finite())
        .map(|i| (hi[i] - lo[i]).length())
        .fold(0.0, f32::max)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_runners_legs_swing_and_a_standing_body_barely_moves() {
    let (mut w, p, _) = pair();
    let still = sway(&mut w, p, PlayerInput::default(), 20);
    let run = PlayerInput {
        move_y: 1.0,
        ..PlayerInput::default()
    };
    let running = sway(&mut w, p, run, 20);
    println!("sway: still {still}, running {running}");
    assert!(still < 0.1, "{still}");
    assert!(running > 0.4, "{running}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_head_follows_the_crouch_and_the_dive() {
    let (mut w, p, _) = pair();
    let up = head(&w, p);
    println!("standing {up}");
    assert!((up.y - 1.45).abs() < 0.12, "{up}");
    let crouch = PlayerInput {
        player: p,
        crouch: true,
        ..PlayerInput::default()
    };
    w.step(&[crouch]);
    let first = head(&w, p);
    for _ in 0..20 {
        w.step(&[]);
    }
    let low = head(&w, p);
    println!("crouching {first} .. {low}");
    assert!(low.y < up.y - 0.35, "{low}");
    assert!(
        first.y > low.y + 0.1,
        "it goes down with the animation, not at once"
    );
    // A diver hangs head down, a glider upright.
    let a = &mut w.avatars[p as usize];
    (a.crouched, a.grounded) = (false, false);
    (a.pos.y, a.dive) = (60.0, Dive::Diving { strength: 1.0 });
    for _ in 0..12 {
        w.avatars[p as usize].pos.y = 60.0;
        w.avatars[p as usize].dive = Dive::Diving { strength: 1.0 };
        w.step(&[]);
    }
    let dive = head(&w, p);
    println!("diving {dive}");
    assert!(dive.y < 0.0, "{dive}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_arms_follow_the_aim_up_and_down() {
    let hands = |pitch: f32| {
        let (mut w, p, _) = pair();
        w.avatars[p as usize].slot = 2;
        for _ in 0..30 {
            w.step(&[PlayerInput {
                player: p,
                pitch,
                aim: true,
                ..PlayerInput::default()
            }]);
        }
        let a = w.avatar(p).unwrap();
        // The order of the table: the two `Hand_*` capsules are the thinnest of the body's.
        let all = w.hit_colliders(a);
        let thin = all.iter().filter(|c| c.layer == 24).map(|c| c.r);
        let r = thin.fold(f32::MAX, f32::min);
        let hands: Vec<f32> = (all.iter().filter(|c| c.r == r))
            .map(|c| mid(c).y - a.pos.y)
            .collect();
        assert_eq!(hands.len(), 2);
        hands[0].max(hands[1])
    };
    let (down, level, up) = (hands(-0.7), hands(0.0), hands(0.7));
    println!("hands {down} {level} {up}");
    assert!((up - down).abs() > 0.2, "{down} {level} {up}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_replayed_tick_animates_once() {
    // A client's prediction: the same ticks again from an older state.
    let (mut w, p, _) = pair();
    let run = [PlayerInput {
        player: p,
        move_y: 1.0,
        ..PlayerInput::default()
    }];
    let before = w.state();
    for _ in 0..5 {
        w.step(&run);
    }
    let once = w.hit_colliders(w.avatar(p).unwrap());
    w.set_state(before);
    for _ in 0..5 {
        w.step(&run);
    }
    assert_eq!(w.hit_colliders(w.avatar(p).unwrap()), once);
}
