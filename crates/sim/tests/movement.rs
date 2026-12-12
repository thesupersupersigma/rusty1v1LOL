//! Movement step against documented values (docs/map/player.md §3, §14).
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::player::rest_height;
use rusty1v1_sim::{PlayerInput, SimEvent, World};

/// Player standing on the Practice ground after the spawn drop.
fn settled() -> (World, u32, PlayerInput) {
    let (mut w, p) = world_with_player("Practice", 3);
    let yaw = w.avatar(p).unwrap().yaw;
    let idle = PlayerInput {
        player: p,
        yaw,
        ..Default::default()
    };
    // hold the AR (slot 2): no move-speed bonus; the pickaxe has +25 %
    w.step(&[PlayerInput {
        slot: Some(2),
        ..idle
    }]);
    let ev = run(&mut w, idle, 40);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Landed { .. })));
    (w, p, idle)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn spawn_drop_lands_on_the_walkable_plane() {
    let (w, p, _) = settled();
    let a = w.avatar(p).unwrap();
    // modes.md §8.1: walkable plane y 0.09; capsule bottom = feet + (0.6963 - 1.5026/2) * 0.95
    let rest = rest_height(&w.cfg, w.cfg.map.ground.as_ref().unwrap().walkable_y);
    assert!((a.pos.y - rest).abs() < 1e-3, "{} vs {rest}", a.pos.y);
    assert!((rest - 0.1422).abs() < 1e-3);
    assert!(a.grounded);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn run_speed_is_6_m_per_s() {
    // player.md §3.2: sprint always on, strafeSprintSpeed 6.0; ground lerp 20*dt = 1 at 0.05 s
    let (mut w, p, idle) = settled();
    let x0 = w.avatar(p).unwrap().pos;
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle
        },
        20,
    );
    let d = w.avatar(p).unwrap().pos - x0;
    assert!(
        (d.x - 6.0).abs() < 1e-3 && d.z.abs() < 1e-3 && d.y.abs() < 1e-3,
        "{d}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn pickaxe_runs_25_percent_faster() {
    // player.md §3.2: pickaxe BonusMoveSpeedMultiplier 0.25 -> channelSpeedMultiplier 1.25: 6 * 1.25
    let (mut w, p, idle) = settled();
    w.step(&[PlayerInput {
        slot: Some(0),
        ..idle
    }]);
    let x0 = w.avatar(p).unwrap().pos;
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle
        },
        20,
    );
    assert!((w.avatar(p).unwrap().pos.x - x0.x - 7.5).abs() < 1e-3);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn crouch_speed_is_4_5_m_per_s() {
    // player.md §3.2: crouched tier factor 0.75 -> strafeRunningSpeed 4.5
    let (mut w, p, idle) = settled();
    let ev = run(
        &mut w,
        PlayerInput {
            crouch: true,
            ..idle
        },
        1,
    );
    assert!(ev.contains(&SimEvent::CrouchChanged {
        player: p,
        crouched: true
    }));
    run(&mut w, idle, 10); // crouch collider is higher: settle again
    let x0 = w.avatar(p).unwrap().pos;
    run(
        &mut w,
        PlayerInput {
            move_x: -1.0,
            ..idle
        },
        20,
    );
    let d = w.avatar(p).unwrap().pos - x0;
    // move_x -1 = strafe left = +Z when facing +X
    assert!((d.z + 4.5).abs() < 1e-3 && d.x.abs() < 1e-3, "{d}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn diagonal_input_is_normalised() {
    let (mut w, p, idle) = settled();
    let x0 = w.avatar(p).unwrap().pos;
    run(
        &mut w,
        PlayerInput {
            move_x: 1.0,
            move_y: 1.0,
            ..idle
        },
        20,
    );
    let d = w.avatar(p).unwrap().pos - x0;
    assert!(
        (Vec3::new(d.x, 0.0, d.z).length() - 6.0).abs() < 1e-3,
        "{d}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn jump_apex_and_landing() {
    // player.md §3.2: 5.5 m/s held 0.2 s, then gravity -9.81 + extra -10 (about 1.9 m apex,
    // (inferred) continuous estimate); at 20 Hz: 4 ticks x 0.275 m + 5 ticks of semi-implicit fall.
    let (mut w, p, idle) = settled();
    let y0 = w.avatar(p).unwrap().pos.y;
    let mut apex: f32 = 0.0;
    let mut ev = Vec::new();
    for t in 0..40 {
        ev.extend(w.step(&[PlayerInput {
            jump: t == 0,
            ..idle
        }]));
        apex = apex.max(w.avatar(p).unwrap().pos.y - y0);
    }
    assert!(ev.contains(&SimEvent::Jumped { player: p }));
    assert!((apex - 1.732).abs() < 0.01, "apex {apex}");
    let landed = ev.iter().find_map(|e| match e {
        SimEvent::Landed { drop, .. } => Some(*drop),
        _ => None,
    });
    assert!(landed.unwrap().abs() < 1e-3, "{landed:?}");
    assert!(w.avatar(p).unwrap().grounded);
    assert!((w.avatar(p).unwrap().pos.y - y0).abs() < 1e-3);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn air_control_pulls_toward_jump_forward() {
    // player.md §3.2: in the air, Lerp(v, dir * jumpForward 4, airTime * 0.15)
    let (mut w, p, idle) = settled();
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle
        },
        5,
    );
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            jump: true,
            ..idle
        },
        1,
    );
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle
        },
        6,
    );
    let v = w.avatar(p).unwrap().vel;
    assert!(!w.avatar(p).unwrap().grounded);
    assert!(v.x < 6.0 && v.x > 4.0, "{v}");
}

/// Player of a `mode` world 2 m inside the west edge of the map, facing out of it, walking.
fn walking_off(fall_damage: bool) -> (World, u32, PlayerInput) {
    let (mut w, p) = world_with_player("Practice", 5);
    w.cfg.mode.is_fall_damage_enabled = fall_damage;
    place(&mut w, p, 2.0, -50.0);
    let i = PlayerInput {
        player: p,
        yaw: std::f32::consts::FRAC_PI_2,
        move_y: 1.0,
        ..Default::default()
    };
    (w, p, i)
}

fn left_to(ev: &[SimEvent]) -> Option<Vec3> {
    ev.iter().find_map(|e| match e {
        SimEvent::LeftBoundaries { to, .. } => Some(*to),
        _ => None,
    })
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn falling_off_the_map_brings_the_player_back() {
    // `PlayerBoundaries.cs`: below `_mapMinY` (-1) the player is put back where it appeared;
    // velocity and the fall-damage start height stay, nothing is damaged
    let (mut w, p, walk) = walking_off(true);
    let spawn = w.avatar(p).unwrap().spawn;
    let health = w.avatar(p).unwrap().health;
    let mut ev = Vec::new();
    for _ in 0..60 {
        ev = w.step(&[walk]);
        if left_to(&ev).is_some() {
            break;
        }
    }
    assert_eq!(left_to(&ev), Some(spawn), "{ev:?}");
    let a = w.avatar(p).unwrap();
    assert_eq!(a.pos, spawn);
    assert!(a.vel.y < -3.0, "{}", a.vel.y);
    // it falls on from the spawn point, lands and takes no damage
    let ev = run(
        &mut w,
        PlayerInput {
            move_y: 0.0,
            ..walk
        },
        60,
    );
    let drop = ev.iter().find_map(|e| match e {
        SimEvent::Landed { drop, .. } => Some(*drop),
        _ => None,
    });
    assert!(drop.is_some_and(|d| d.abs() < 0.1), "{drop:?}");
    assert_eq!(w.avatar(p).unwrap().health, health);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn box_modes_keep_players_inside_the_map() {
    // The `IsBoxMode` clamp on the Practice map (the box maps have their own test).
    let (mut w, p, walk) = walking_off(true);
    w.cfg.mode.is_box_mode = true;
    let ev = run(&mut w, walk, 60);
    assert_eq!(left_to(&ev), None);
    let a = w.avatar(p).unwrap();
    assert_eq!(a.pos.x, w.cfg.map.bounds.min.x);
    assert!(a.pos.y > 0.0, "{}", a.pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn team_modes_without_score_on_death_use_a_random_spawn() {
    // every such mode is a box mode, so only a drop below the map gets there
    let (mut w, p, idle) = walking_off(true);
    (w.cfg.mode.is_teams, w.cfg.mode.should_raise_score_on_death) = (true, false);
    let idle = PlayerInput {
        move_y: 0.0,
        ..idle
    };
    w.avatars[p as usize].pos.y = -3.0;
    let ev = w.step(&[idle]);
    let to = left_to(&ev).expect("left the map");
    assert!(w.cfg.map.spawns.single.iter().any(|s| s.position == to));
}

/// A walks east (+X) for 3 s towards B, who stands 3 m ahead; returns A's and B's final x.
fn walk_into(race: bool) -> (f32, f32) {
    let (mut w, a) = world_with_player("Practice", 3);
    if race {
        w.cfg.mode.win_condition_type = rusty1v1_data::modes::WinConditionType::Race;
    }
    let b = w.add_player(&mut Vec::new());
    place(&mut w, a, 40.0, -50.0);
    place(&mut w, b, 43.0, -50.0);
    let east = -std::f32::consts::FRAC_PI_2;
    let input = |p, move_y| PlayerInput {
        player: p,
        yaw: east,
        slot: Some(2),
        move_y,
        ..Default::default()
    };
    for _ in 0..60 {
        w.step(&[input(a, 1.0), input(b, 0.0)]);
    }
    (w.avatar(a).unwrap().pos.x, w.avatar(b).unwrap().pos.x)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn players_block_each_other() {
    // `DynamicsManager.asset` m_LayerCollisionMatrix: `OurPlayer`/`BotPlayer` collide with `Player`, so A stops with
    // the two capsules touching: radius 0.3 x root scale 0.95 = 0.285 each, centres 0.57 apart. B (standing, no
    // input) is pushed by nobody: the original's bodies are moved only by their own controller.
    let (a, b) = walk_into(false);
    assert!((b - 43.0).abs() < 1e-3, "{b}");
    assert!((b - a - 0.57).abs() < 0.01, "{a} {b}");
    // Race modes put the others on `PlayerNoCollision` (`PlayerController.cs:412-415`): 6 m/s x 3 s = 18 m on.
    let (a, _) = walk_into(true);
    assert!(a > 55.0, "{a}");
}
