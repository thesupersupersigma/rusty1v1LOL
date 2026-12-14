//! Building against docs/map/building.md (grid, snapping, validation, damage, edit, collapse).
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::building::{facing, snap};
use rusty1v1_sim::data::building::BuildingType::{self, *};
use rusty1v1_sim::event::{BuildReject, PieceEnd, Target};
use rusty1v1_sim::{PlayerInput, SimEvent, World};

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn worked_example_snaps() {
    // building.md §4 worked example, Unity P = (12.3, 7.2, -3.9) facing +X; Bevy mirrors z.
    let w = World::new(data(), "Practice", 0).unwrap();
    let c = &w.cfg.building.constants;
    let (d, yaw) = facing(Vec3::X);
    assert_eq!((d, yaw), (Vec3::X, 270.0)); // Unity yaw 90
    let wall = snap(c, w.cfg.piece(Wall).unwrap(), Vec3::new(12.5, 8.4, 4.2), d);
    assert_eq!(wall, Vec3::new(12.5, 8.75, 5.0)); // Unity (12.5, 8.75, -5)
    let h = Vec3::new(13.7, 7.1, 8.2); // Unity (13.7, 7.1, -8.2)
    assert_eq!(
        snap(c, w.cfg.piece(Floor).unwrap(), h, d),
        Vec3::new(15.0, 7.0, 10.0)
    );
    assert_eq!(
        snap(c, w.cfg.piece(Ramp).unwrap(), h, d),
        Vec3::new(15.0, 8.75, 10.0)
    );
}

/// Practice player standing at cell centre (40, -50), facing +X, AR in hand.
fn builder() -> (World, u32) {
    let (mut w, p) = world_with_player("Practice", 2);
    place(&mut w, p, 40.0, -50.0);
    let yaw = w.avatar(p).unwrap().yaw;
    w.step(&[PlayerInput {
        player: p,
        yaw,
        slot: Some(2),
        ..Default::default()
    }]);
    (w, p)
}

/// Selects `kind` and places once looking along `yaw`/`pitch`; returns the step's events.
fn build(w: &mut World, p: u32, kind: BuildingType, yaw: f32, pitch: f32) -> Vec<SimEvent> {
    let i = PlayerInput {
        player: p,
        yaw,
        pitch,
        build: Some(kind),
        place: true,
        ..Default::default()
    };
    w.step(&[i])
}

fn built(ev: &[SimEvent]) -> Option<(u32, Vec3)> {
    ev.iter().find_map(|e| match e {
        SimEvent::PieceBuilt { piece, pos, .. } => Some((*piece, *pos)),
        _ => None,
    })
}

use std::f32::consts::{FRAC_PI_2, PI};
const EAST: f32 = -FRAC_PI_2; // +X

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn box_1x1_blocks_and_door_edit_opens_it() {
    let (mut w, p) = builder();
    // walls on the 4 edges of the player's cell: grid(P) + d * 2.5, y 1.75
    let mut walls = Vec::new();
    for yaw in [EAST, 0.0, FRAC_PI_2, PI] {
        let ev = build(&mut w, p, Wall, yaw, 0.0);
        walls.push(built(&ev).unwrap_or_else(|| panic!("{ev:?}")));
    }
    let pos: Vec<Vec3> = walls.iter().map(|w| w.1).collect();
    assert_eq!(
        pos,
        [
            Vec3::new(42.5, 1.75, -50.0),
            Vec3::new(40.0, 1.75, -52.5),
            Vec3::new(37.5, 1.75, -50.0),
            Vec3::new(40.0, 1.75, -47.5)
        ]
    );
    // same slot again: occupied
    let ev = build(&mut w, p, Wall, EAST, 0.0);
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::BuildRejected {
                reason: BuildReject::Occupied,
                ..
            }
        )),
        "{ev:?}"
    );
    // the piece has 150 HP (building.md §3.2)
    assert_eq!(w.pieces[&walls[0].0].health, 150);

    // walk east into the wall: stopped by its 0.099 m slab and the 0.285 m capsule
    let walk = PlayerInput {
        player: p,
        yaw: EAST,
        move_y: 1.0,
        slot: Some(2),
        ..Default::default()
    };
    run(&mut w, walk, 30);
    let x = w.avatar(p).unwrap().pos.x;
    assert!((x - (42.5 - 0.0495 - 0.285)).abs() < 0.01, "{x}");

    // edit the east wall into CenterDoor (mask 493: middle-centre and bottom-centre tiles removed)
    let ev = w.step(&[PlayerInput {
        edit: Some(493),
        ..walk
    }]);
    assert!(
        ev.contains(&SimEvent::PieceEdited {
            piece: walls[0].0,
            mask: 493,
            option: 1
        }),
        "{ev:?}"
    );
    let ev = w.step(&[PlayerInput {
        edit: Some(12345),
        ..walk
    }]);
    assert!(ev
        .iter()
        .any(|e| matches!(e, SimEvent::EditRejected { .. })));
    run(&mut w, walk, 20);
    assert!(
        w.avatar(p).unwrap().pos.x > 44.0,
        "walked through the door: {}",
        w.avatar(p).unwrap().pos
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn pickaxe_breaks_a_wall_in_2_hits() {
    // building.md §3.2: Default Pickaxe 75 vs 150 HP -> 2 swings, 0.6 s apart
    let (mut w, p) = builder();
    let (wid, wpos) = built(&build(&mut w, p, Wall, EAST, 0.0)).unwrap();
    let swing = PlayerInput {
        slot: Some(0),
        fire: true,
        ..aim_input(&w, p, wpos)
    };
    let mut hits = Vec::new();
    for t in 0..60 {
        for e in w.step(&[swing]) {
            match e {
                SimEvent::PieceDamaged {
                    piece,
                    damage,
                    health,
                    ..
                } if piece == wid => hits.push((t, damage, health)),
                SimEvent::PieceRemoved { piece, why } if piece == wid => {
                    assert_eq!(why, PieceEnd::Destroyed);
                    // first swing after the 0.35 s equip delay (tick 7), its hit 3 ticks later (the swing's
                    // `MeleeSwingHit` event at 0.13 s, Task 20); the next 0.6 s after the first
                    assert_eq!(hits, [(10, 75, 75), (22, 75, 0)]);
                    return;
                }
                _ => {}
            }
        }
    }
    panic!("wall survived: {hits:?}");
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn sniper_one_shots_and_shotgun_pellets_sum() {
    // building.md §3.2: Default Sniper 1000 vs buildings; Default Shotgun 5 per pellet x 10
    let (mut w, p) = builder();
    let (_, wpos) = built(&build(&mut w, p, Wall, EAST, 0.0)).unwrap();
    w.step(&[PlayerInput {
        slot: Some(1),
        ..aim_input(&w, p, wpos)
    }]);
    {
        let i = aim_input(&w, p, wpos);
        run(&mut w, i, 5)
    };
    let ev = {
        let i = PlayerInput {
            fire: true,
            ..aim_input(&w, p, wpos)
        };
        run(&mut w, i, 1)
    };
    let dmg: Vec<i32> = ev
        .iter()
        .filter_map(|e| {
            if let SimEvent::PieceDamaged { damage, .. } = e {
                Some(*damage)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(dmg, [50]);
    w.step(&[PlayerInput {
        slot: Some(3),
        ..aim_input(&w, p, wpos)
    }]);
    {
        let i = aim_input(&w, p, wpos);
        run(&mut w, i, 5)
    };
    let ev = {
        let i = PlayerInput {
            fire: true,
            aim: true,
            ..aim_input(&w, p, wpos)
        };
        run(&mut w, i, 1)
    };
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Hit {
            target: Target::Piece(_),
            damage: 1000,
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::PieceRemoved {
            why: PieceEnd::Destroyed,
            ..
        }
    )));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn ramp_rush_climbs() {
    // Ramp ahead (cell (45, -50), y 1.75); walk up and place the next ramp from near the top of
    // the current one: the 35 deg virtual plane (building.md §4) puts it one cell on, one storey up.
    let (mut w, p) = builder();
    let ev = build(&mut w, p, Ramp, EAST, 0.0);
    assert_eq!(built(&ev).unwrap().1, Vec3::new(45.0, 1.75, -50.0));
    let mut ramps = Vec::new();
    for _ in 0..80 {
        let a = w.avatar(p).unwrap();
        // place once the feet are in the top 40 % of the newest ramp's storey
        let top = 3.5 * (ramps.len() as f32 + 1.0);
        let i = PlayerInput {
            player: p,
            yaw: EAST,
            move_y: 1.0,
            place: a.pos.y > top - 1.4,
            ..Default::default()
        };
        let ev = w.step(&[i]);
        if let Some((_, pos)) = built(&ev) {
            ramps.push(pos);
        }
    }
    assert!(ramps.len() >= 3, "{ramps:?}");
    for (i, r) in ramps.iter().take(3).enumerate() {
        assert_eq!(
            *r,
            Vec3::new(50.0 + 5.0 * i as f32, 5.25 + 3.5 * i as f32, -50.0)
        );
    }
    let a = w.avatar(p).unwrap();
    assert!(a.pos.y > 7.0 && a.grounded, "climbed: {}", a.pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn unsupported_floor_collapses_after_0_3_s() {
    // building.md §5.1: pieces cut off from the ground die after neighborsTimeToDie 0.3 s (6 ticks)
    let (mut w, p) = builder();
    let (ramp, rpos) = built(&build(&mut w, p, Ramp, EAST, 0.0)).unwrap();
    let up = aim_input(&w, p, Vec3::new(45.0, 3.5, -50.0));
    let ev = build(&mut w, p, Floor, up.yaw, up.pitch);
    let (floor, fpos) = built(&ev).unwrap_or_else(|| panic!("{ev:?}"));
    assert_eq!(fpos, Vec3::new(45.0, 3.5, -50.0));
    // a floor in mid-air with nothing to touch is refused
    let far = aim_input(&w, p, Vec3::new(40.0, 3.5, -55.0));
    let ev = build(&mut w, p, Floor, far.yaw, far.pitch);
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::BuildRejected {
                reason: BuildReject::Unsupported,
                ..
            }
        )),
        "{ev:?}"
    );
    // sniper the ramp: the floor goes 6 ticks later
    w.step(&[PlayerInput {
        slot: Some(3),
        ..aim_input(&w, p, rpos)
    }]);
    {
        let i = aim_input(&w, p, rpos);
        run(&mut w, i, 5)
    };
    let shot = PlayerInput {
        fire: true,
        aim: true,
        ..aim_input(&w, p, rpos - Vec3::Y * 1.0)
    };
    let mut gone = None;
    for t in 0..20 {
        for e in w.step(&[PlayerInput {
            fire: t == 0,
            ..shot
        }]) {
            match e {
                SimEvent::PieceRemoved {
                    piece,
                    why: PieceEnd::Destroyed,
                } if piece == ramp => gone = Some(t),
                SimEvent::PieceRemoved {
                    piece,
                    why: PieceEnd::Collapsed,
                } if piece == floor => {
                    assert_eq!(t - gone.unwrap(), 6);
                    return;
                }
                _ => {}
            }
        }
    }
    panic!("floor did not collapse");
}
