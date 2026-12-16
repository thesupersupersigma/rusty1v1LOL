//! Task 26: one scenario per player hook in a `WorldSetup` world (a plane): the state before, the hook, the state
//! some ticks after. Hooks change nothing until used: the scenario and pinned hashes elsewhere stay as they were.
#![cfg_attr(not(game_data), allow(unused))]
mod common;

use common::{data, run};
use glam::{Quat, Vec3};
use rusty1v1_sim::collide::{Obb, Solid};
use rusty1v1_sim::hooks::{Bounce, Locomotion, PlayerHook, Push};
use rusty1v1_sim::player::Dive;
use rusty1v1_sim::{EntityId, PlayerInput, SimEvent, World, WorldSetup};

/// A 200 m plane (top at y = 0, group 0) and a box on it (group 1); one player standing at the origin.
fn plane() -> (World, EntityId) {
    let setup = WorldSetup {
        solids: vec![
            (
                0,
                Solid::Box(Obb::new(
                    Vec3::new(0.0, -0.5, 0.0),
                    Vec3::new(100.0, 0.5, 100.0),
                    Quat::IDENTITY,
                )),
            ),
            (
                1,
                Solid::Box(Obb::new(
                    Vec3::new(20.0, 1.0, 20.0),
                    Vec3::ONE,
                    Quat::IDENTITY,
                )),
            ),
        ],
        spawns: vec![(Vec3::new(0.0, 0.2, 0.0), 0.0)],
        ..Default::default()
    };
    let mut w = World::with_setup(data(), "Practice", 0, &setup).unwrap();
    let p = w.add_player(&mut Vec::new());
    run(&mut w, idle(p), 20);
    assert!(w.avatars[p as usize].grounded);
    (w, p)
}

fn idle(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        ..Default::default()
    }
}

fn forward(p: EntityId) -> PlayerInput {
    PlayerInput {
        player: p,
        move_y: 1.0,
        ..Default::default()
    }
}

/// Hooks apply at the start of a tick (`Room::hook` calls `World::hook` before `World::step`).
fn hook(w: &mut World, p: EntityId, h: PlayerHook) {
    w.hook(Some(p), h);
}

fn at(w: &World, p: EntityId) -> &rusty1v1_sim::player::Avatar {
    &w.avatars[p as usize]
}

/// Drop of a body let go at 30 m, after `n` ticks.
fn fall(scale: Option<f32>, n: usize) -> f32 {
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 30.0, 0.0)));
    if let Some(s) = scale {
        hook(&mut w, p, PlayerHook::GravityScale(s));
    }
    run(&mut w, idle(p), n);
    30.0 - at(&w, p).pos.y
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn gravity_scale() {
    let (normal, half, none) = (fall(None, 10), fall(Some(0.5), 10), fall(Some(0.0), 10));
    assert!(normal > 1.0, "{normal}");
    assert!((half / normal - 0.5).abs() < 0.01, "{half} of {normal}");
    assert_eq!(none, 0.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn speed_scale() {
    let walked = |s: f32| {
        let (mut w, p) = plane();
        hook(&mut w, p, PlayerHook::SpeedScale(s));
        run(&mut w, forward(p), 20);
        -at(&w, p).pos.z
    };
    let (one, two) = (walked(1.0), walked(2.0));
    assert!(one > 2.0 && (two / one - 2.0).abs() < 0.01, "{one} {two}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn jump_speed() {
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::JumpSpeed(Some(12.0)));
    let jump = PlayerInput {
        jump: true,
        ..idle(p)
    };
    let ev = run(&mut w, jump, 1);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Jumped { .. })));
    assert_eq!(at(&w, p).vel.y, 12.0);
    let peak = (0..40)
        .map(|_| {
            w.step(&[idle(p)]);
            at(&w, p).pos.y
        })
        .fold(0.0f32, f32::max);
    // The normal jump peaks near 1.4 m.
    assert!(peak > 3.0, "{peak}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn set_vertical_velocity_and_velocity() {
    let (mut w, p) = plane();
    run(&mut w, forward(p), 10);
    let vh = at(&w, p).vel.z;
    hook(&mut w, p, PlayerHook::SetVerticalVelocity(9.0));
    run(&mut w, forward(p), 1);
    let a = at(&w, p);
    assert!(!a.grounded && a.vel.y > 8.0 && a.pos.y > 0.3, "{a:?}");
    assert!(
        (a.vel.z - vh).abs() < 0.5,
        "horizontal kept: {} {vh}",
        a.vel.z
    );

    let (mut w, p) = plane();
    hook(
        &mut w,
        p,
        PlayerHook::SetVelocity(Vec3::new(10.0, 6.0, 0.0)),
    );
    run(&mut w, idle(p), 5);
    let a = at(&w, p);
    assert!(!a.grounded && a.pos.x > 2.0 && a.pos.y > 0.5, "{a:?}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn locomotion_fly_swim_glide() {
    // Fly: along the look at `fly_speed`, no gravity.
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 10.0, 0.0)));
    hook(&mut w, p, PlayerHook::Locomotion(Locomotion::Fly));
    run(&mut w, forward(p), 20);
    let a = at(&w, p);
    let fly = w.cfg.player.movement.fly_speed;
    assert!(
        (a.pos.y - 10.0).abs() < 1e-4 && (a.vel.length() - fly).abs() < 1e-3,
        "{a:?}"
    );

    // Swim with no gravity: steers up to its speed, drifts to a stop.
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 10.0, 0.0)));
    hook(&mut w, p, PlayerHook::Locomotion(Locomotion::Swim));
    hook(&mut w, p, PlayerHook::GravityScale(0.0));
    run(&mut w, forward(p), 60);
    let speed = w.cfg.swim.speed;
    assert!(
        (at(&w, p).vel.length() - speed).abs() < 0.1,
        "{:?}",
        at(&w, p).vel
    );
    run(&mut w, idle(p), 60);
    assert!(at(&w, p).vel.length() < 0.2 && (at(&w, p).pos.y - 10.0).abs() < 0.01);
    // A little gravity: it sinks slowly.
    hook(&mut w, p, PlayerHook::GravityScale(0.05));
    run(&mut w, idle(p), 40);
    let a = at(&w, p);
    assert!(a.pos.y < 9.9 && a.vel.y > -2.0, "{a:?}");

    // Glide: the BR glide whenever in the air; a landing ends it.
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 40.0, 0.0)));
    hook(&mut w, p, PlayerHook::Locomotion(Locomotion::Glide));
    run(&mut w, idle(p), 30);
    // At most the glide's fall speed, and the engine's gravity step after it (`player::move_avatar`).
    let max =
        w.cfg.player.dive.glide_max_vertical_velocity - w.cfg.player.time.gravity_y * w.cfg.dt;
    let a = at(&w, p);
    assert!(a.dive == Dive::Gliding && a.vel.y >= -max - 1e-3, "{a:?}");
    run(&mut w, idle(p), 200);
    assert!(at(&w, p).grounded && at(&w, p).dive == Dive::None);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn bounce() {
    let (mut w, p) = plane();
    let b = Bounce {
        up: 10.0,
        decay: 0.5,
        rearm: 0.2,
        gravity: 1.0,
    };
    hook(&mut w, p, PlayerHook::Bounce(Some(b)));
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 3.0, 0.0)));
    let mut ups = Vec::new();
    for _ in 0..120 {
        let ev = w.step(&[idle(p)]);
        if ev.iter().any(|e| matches!(e, SimEvent::Landed { .. })) {
            ups.push(at(&w, p).vel.y);
        }
    }
    assert!(ups.len() >= 3, "{ups:?}");
    assert_eq!(&ups[..3], &[10.0, 5.0, 2.5]);
    hook(&mut w, p, PlayerHook::Bounce(None));
    run(&mut w, idle(p), 60);
    assert!(at(&w, p).grounded);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn push() {
    let (mut w, p) = plane();
    let push = Push {
        acceleration: 4.0,
        direction: Vec3::X,
        secs: 2.0,
        friction: 1.0,
        max_acceleration: 10.0,
    };
    hook(&mut w, p, PlayerHook::Push(Some(push)));
    run(&mut w, idle(p), 30);
    let a = at(&w, p);
    // The push speed tends to acceleration / friction (4 m/s) with the time constant 1 / friction.
    assert!(
        a.grounded && a.vel.x > 3.0 && a.vel.x < 4.0 && a.pos.x > 2.0,
        "{a:?}"
    );
    run(&mut w, idle(p), 10);
    // Over after 2 s: on the ground the walking controller takes the kept speed away at once.
    assert!(at(&w, p).hooks.push.is_none() && at(&w, p).vel.x.abs() < 1e-3);
    // In the air the kept speed carries on.
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 30.0, 0.0)));
    hook(
        &mut w,
        p,
        PlayerHook::Push(Some(Push { secs: 0.5, ..push })),
    );
    run(&mut w, idle(p), 12);
    assert!(
        at(&w, p).hooks.push.is_none() && at(&w, p).vel.x > 1.0,
        "{:?}",
        at(&w, p).vel
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn input_lock() {
    let (mut w, p) = plane();
    hook(
        &mut w,
        p,
        PlayerHook::InputLock {
            jump: true,
            crouch: true,
            steer: true,
            fire: true,
        },
    );
    let all = PlayerInput {
        jump: true,
        crouch: true,
        fire: true,
        ..forward(p)
    };
    let ev = run(&mut w, all, 10);
    let a = at(&w, p);
    assert!(a.pos.z.abs() < 1e-4 && !a.crouched, "{a:?}");
    assert!(!ev.iter().any(|e| matches!(
        e,
        SimEvent::Jumped { .. } | SimEvent::CrouchChanged { .. } | SimEvent::ShotFired { .. }
    )));
    hook(
        &mut w,
        p,
        PlayerHook::InputLock {
            jump: false,
            crouch: false,
            steer: false,
            fire: false,
        },
    );
    run(&mut w, forward(p), 10);
    assert!(at(&w, p).pos.z < -1.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn collision_off_and_solid_groups() {
    // Half a second through everything: through the 1 m plane, and still falling after.
    let (mut w, p) = plane();
    hook(&mut w, p, PlayerHook::CollisionOff(0.5));
    run(&mut w, idle(p), 10);
    let below = at(&w, p).pos.y;
    assert!(below < -1.5 && !at(&w, p).grounded, "{below}");
    assert_eq!(at(&w, p).hooks.collision_off, 0, "over by itself");
    run(&mut w, idle(p), 5);
    assert!(at(&w, p).pos.y < below);
    // Back above the plane it lands again; 0 switches collisions back on at once.
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 1.0, 0.0)));
    run(&mut w, idle(p), 20);
    assert!(at(&w, p).grounded);
    hook(&mut w, p, PlayerHook::CollisionOff(10.0));
    hook(&mut w, p, PlayerHook::CollisionOff(0.0));
    run(&mut w, idle(p), 5);
    assert!(at(&w, p).grounded);

    // Switching the plane off drops everyone; on again holds them.
    let (mut w, p) = plane();
    let before = w.state_hash();
    w.hook(None, PlayerHook::SolidGroup(0, false));
    assert_eq!(w.cfg.static_solids.len(), 1);
    assert_ne!(w.state_hash(), before, "a group off is in the hash");
    run(&mut w, idle(p), 5);
    assert!(at(&w, p).pos.y < -0.1);
    w.hook(None, PlayerHook::SolidGroup(0, true));
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(0.0, 1.0, 0.0)));
    run(&mut w, idle(p), 20);
    assert!(at(&w, p).grounded && w.cfg.static_solids.len() == 2);
    assert!(w.solid_groups_off.is_empty());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn teleport_and_reset() {
    let (mut w, p) = plane();
    let quiet = w.state_hash();
    hook(&mut w, p, PlayerHook::Teleport(Vec3::new(5.0, 2.0, -3.0)));
    let a = at(&w, p);
    assert_eq!(
        (a.pos, a.vel, a.grounded),
        (Vec3::new(5.0, 2.0, -3.0), Vec3::ZERO, false)
    );
    assert!(a.hooks.is_default(), "a teleport leaves no hook state");
    assert_ne!(w.state_hash(), quiet);

    let (mut w, p) = plane();
    let quiet = w.state_hash();
    for h in [
        PlayerHook::GravityScale(0.2),
        PlayerHook::SpeedScale(3.0),
        PlayerHook::JumpSpeed(Some(1.0)),
        PlayerHook::Locomotion(Locomotion::Swim),
        PlayerHook::CollisionOff(5.0),
    ] {
        hook(&mut w, p, h);
    }
    assert_ne!(w.state_hash(), quiet, "hook state is in the hash");
    hook(&mut w, p, PlayerHook::Reset);
    assert!(at(&w, p).hooks.is_default());
    assert_eq!(
        w.state_hash(),
        quiet,
        "back to normal hashes as never hooked"
    );
}
