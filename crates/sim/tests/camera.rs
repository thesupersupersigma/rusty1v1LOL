//! Aiming from the camera (docs/map/player.md §4, combat.md §3.4; `CameraManager`,
//! `RangedWeaponModel.GetSpreadShotRay`, `WeaponsController.UpdateZoomState`, `MeleeWeaponModel`).
mod common;
use common::*;
use glam::{Quat, Vec3};
use rusty1v1_sim::collide::{Obb, Solid};
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::event::Target;
use rusty1v1_sim::{PlayerInput, SimEvent, World};

const DUMMY: u32 = 0;
const PICKAXE: u8 = 0;
const AR: u8 = 2;
const SNIPER: u8 = 3;
const EAST: f32 = -std::f32::consts::FRAC_PI_2;

/// Player settled at (x, -50) facing +X with `slot` in hand.
fn standing(x: f32, slot: u8) -> (World, u32) {
    let (mut w, p) = world_with_player("Practice", 4);
    place(&mut w, p, x, -50.0);
    let i = PlayerInput {
        player: p,
        yaw: EAST,
        slot: Some(slot),
        ..Default::default()
    };
    w.step(&[i]);
    run(&mut w, PlayerInput { slot: None, ..i }, 10);
    (w, p)
}

/// Holds aim on `to` until the zoom has arrived.
fn aim_at(w: &mut World, p: u32, to: Vec3) -> PlayerInput {
    for _ in 0..12 {
        let i = PlayerInput {
            aim: true,
            ..aim_input(w, p, to)
        };
        w.step(&[i]);
    }
    PlayerInput {
        aim: true,
        ..aim_input(w, p, to)
    }
}

/// Distance of `point` from the camera's view axis (the screen centre).
fn off_centre(w: &World, p: u32, point: Vec3) -> f32 {
    let c = w.camera(p).unwrap();
    let v = point - c.position;
    (v - c.forward * v.dot(c.forward)).length()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn camera_sits_on_the_original_rig() {
    // defaultDistance 2.57, rightOffset 0.2 as a weight: 2.52 behind, 0.504 right of the pivot
    let (w, p) = standing(40.0, AR);
    let a = w.avatar(p).unwrap();
    let off = w.camera(p).unwrap().position - a.eye(&w.cfg);
    // facing +X: behind is -X, right is +Z
    assert!(
        off.abs_diff_eq(Vec3::new(-2.5201, 0.0, 0.5040), 1e-3),
        "{off}"
    );
    // the aim ray starts 1.65 m in front of the camera on the view axis (`ShootRay`)
    let (origin, dir) = w.shot_ray(p).unwrap();
    let c = w.camera(p).unwrap();
    assert!(origin.abs_diff_eq(c.position + dir * 1.65, 1e-5) && dir == c.forward);
    let (origin, _) = w.view_ray(p).unwrap();
    assert!(origin.abs_diff_eq(c.position + dir * 0.5, 1e-5));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shots_land_under_the_crosshair_at_1_5_and_50_m() {
    // A wall east of the cell at x 52.5; the player stands 1, 5 and 50 m from its face and puts a
    // point of it in the screen centre. The sniper has no spread while aiming.
    let face = 52.5 - 0.0495;
    for dist in [1.0, 5.0, 50.0] {
        let (mut w, p) = standing(50.0, AR);
        let ev = w.step(&[PlayerInput {
            player: p,
            yaw: EAST,
            build: Some(BuildingType::Wall),
            place: true,
            ..Default::default()
        }]);
        let (wall, pos) = ev
            .iter()
            .find_map(|e| match e {
                SimEvent::PieceBuilt { piece, pos, .. } => Some((*piece, *pos)),
                _ => None,
            })
            .expect("wall built");
        assert_eq!(pos, Vec3::new(52.5, 1.75, -50.0));
        place(&mut w, p, face - dist, -50.0);
        let idle = PlayerInput {
            player: p,
            yaw: EAST,
            ..Default::default()
        };
        w.step(&[PlayerInput {
            slot: Some(SNIPER),
            ..idle
        }]);
        run(&mut w, idle, 20);
        let to = Vec3::new(face, 1.2, -49.7);
        let i = aim_at(&mut w, p, to);
        let ev = w.step(&[PlayerInput { fire: true, ..i }]);
        let hit = ev
            .iter()
            .find_map(|e| match e {
                SimEvent::Hit {
                    target: Target::Piece(id),
                    point,
                    ..
                } if *id == wall => Some(*point),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{dist} m: {ev:?}"));
        let off = off_centre(&w, p, hit);
        assert!(off < 2e-3, "{dist} m: {off} off the screen centre");
        assert!(hit.distance(to) < 5e-3, "{dist} m: hit {hit}, aimed {to}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn something_close_to_the_muzzle_stops_the_shot() {
    // `GetSpreadShotRay`: the camera looks over a low obstacle the gun cannot shoot over, if it is
    // within `_minDistanceForCrosshairRay` (3 m) of the muzzle; farther away the camera ray wins.
    for (ahead, blocked) in [(1.0, true), (4.0, false)] {
        let (mut w, p) = standing(57.0, SNIPER);
        let dummy = w.avatar(DUMMY).unwrap().pos;
        let to = dummy + Vec3::Y * 0.66;
        let i = aim_at(&mut w, p, to);
        let (cam, muzzle) = (w.camera(p).unwrap(), w.avatar(p).unwrap().muzzle(&w.cfg));
        let x = w.avatar(p).unwrap().pos.x + ahead;
        // a bar across the muzzle's line to the aim point, under the view axis
        let on_line = |from: Vec3| from + (to - from) * ((x - from.x) / (to.x - from.x));
        let (low, high) = (on_line(muzzle), on_line(cam.position));
        assert!(high.y - low.y > 0.05, "view {high} muzzle {low}");
        let half = Vec3::new(0.02, (high.y - low.y) / 2.0 - 0.01, 1.0);
        let bar = Obb::new(Vec3::new(x, low.y, low.z), half, Quat::IDENTITY);
        w.cfg.static_solids.push(Solid::Box(bar));
        let ev = w.step(&[PlayerInput { fire: true, ..i }]);
        let target = ev.iter().find_map(|e| match e {
            SimEvent::Hit { target, .. } => Some(*target),
            _ => None,
        });
        let want = if blocked {
            Target::World
        } else {
            Target::Avatar(DUMMY)
        };
        assert_eq!(target, Some(want), "obstacle {ahead} m ahead: {ev:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn aiming_zooms_to_the_weapon_and_back() {
    // combat.md §3.2: Default Sniper scope FOV 15, distance 1, rightOffset 0.5, 0.4 s; letting go
    // zooms back over CameraManager's default 0.5 s.
    let (mut w, p) = standing(40.0, SNIPER);
    let idle = PlayerInput {
        player: p,
        yaw: EAST,
        ..Default::default()
    };
    let aim = PlayerInput { aim: true, ..idle };
    w.step(&[aim]);
    let a = w.avatar(p).unwrap();
    // aiming starts at once (spread, shot origin); the camera follows
    assert!(a.aim.aiming && a.aim.zoom.fov_deg > 50.0);
    let c = w.camera(p).unwrap();
    assert!(w
        .shot_ray(p)
        .unwrap()
        .0
        .abs_diff_eq(c.position + c.forward * 1.15, 1e-5));
    let def = w.cfg.kit[3].clone();
    run(&mut w, aim, 3);
    assert!(w.avatar(p).unwrap().aim.scoped(&def, &w.cfg.player.camera));
    run(&mut w, aim, 6);
    let z = w.avatar(p).unwrap().aim.zoom;
    assert_eq!((z.distance, z.right_offset, z.fov_deg), (1.0, 0.5, 15.0));
    w.step(&[idle]);
    assert!(!w.avatar(p).unwrap().aim.aiming);
    run(&mut w, idle, 8);
    assert!(w.avatar(p).unwrap().aim.zoom.distance < 2.57);
    run(&mut w, idle, 3);
    let z = w.avatar(p).unwrap().aim.zoom;
    assert_eq!((z.distance, z.right_offset), (2.57, 0.2));
    assert!((z.fov_deg - 50.53402).abs() < 1e-5);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_tap_aims_for_the_short_press_time_and_reloads_interrupt() {
    // Rewired short press 0.25 s = 5 ticks (`UpdateZoomState`)
    let (mut w, p) = standing(40.0, AR);
    let idle = PlayerInput {
        player: p,
        yaw: EAST,
        ..Default::default()
    };
    let aim = PlayerInput { aim: true, ..idle };
    w.step(&[aim]);
    let on: Vec<bool> = (0..7)
        .map(|_| {
            w.step(&[idle]);
            w.avatar(p).unwrap().aim.aiming
        })
        .collect();
    assert_eq!(on, [true, true, true, true, false, false, false]);
    // reloading stops aiming; a held button aims again when the reload is done
    run(&mut w, PlayerInput { fire: true, ..aim }, 2);
    w.step(&[PlayerInput {
        reload: true,
        ..aim
    }]);
    assert!(!w.avatar(p).unwrap().aim.aiming);
    run(&mut w, aim, 20);
    assert!(!w.avatar(p).unwrap().aim.aiming);
    run(&mut w, aim, 30);
    assert!(w.avatar(p).unwrap().aim.aiming);
    // building and the pickaxe do not aim
    w.step(&[PlayerInput {
        build: Some(BuildingType::Wall),
        ..aim
    }]);
    assert!(!w.avatar(p).unwrap().aim.aiming);
    run(
        &mut w,
        PlayerInput {
            slot: Some(PICKAXE),
            ..aim
        },
        8,
    );
    assert!(!w.avatar(p).unwrap().aim.aiming);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn pickaxe_box_cast_reaches_past_its_range() {
    // `CastHit`: pyramid lines to 1.2 m, then a box cast over `range` 3 from `MeleeHitOrigin`
    // (0.32 m behind the player), so a swing connects well beyond 3 m but not at 4.6 m.
    for (dist, hits) in [(1.5, true), (3.5, true), (4.8, false)] {
        let (mut w, p) = world_with_player("Practice", 4);
        let d = w.avatar(DUMMY).unwrap().pos;
        place(&mut w, p, d.x - dist, d.z);
        run(
            &mut w,
            PlayerInput {
                player: p,
                yaw: EAST,
                ..Default::default()
            },
            12,
        );
        let i = PlayerInput {
            fire: true,
            slot: Some(PICKAXE),
            ..aim_input(&w, p, d + Vec3::Y * 0.66)
        };
        let ev = w.step(&[i]);
        let hit = ev.iter().any(|e| {
            matches!(
                e,
                SimEvent::Hit {
                    target: Target::Avatar(DUMMY),
                    ..
                }
            )
        });
        assert_eq!(hit, hits, "dummy {dist} m away: {ev:?}");
    }
}

/// A closed 1x1 around the cell (40, -50), the player in it facing +X with the AR.
fn boxed() -> (World, u32, Vec<u32>) {
    let (mut w, p) = standing(40.0, AR);
    let walls = [EAST, 0.0, -EAST, std::f32::consts::PI]
        .map(|yaw| {
            let ev = w.step(&[PlayerInput {
                player: p,
                yaw,
                build: Some(BuildingType::Wall),
                place: true,
                ..Default::default()
            }]);
            ev.iter()
                .find_map(|e| match e {
                    SimEvent::PieceBuilt { piece, .. } => Some(*piece),
                    _ => None,
                })
                .expect("wall built")
        })
        .to_vec();
    w.step(&[PlayerInput {
        player: p,
        yaw: EAST,
        slot: Some(AR),
        ..Default::default()
    }]);
    (w, p, walls)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn camera_stays_inside_a_1x1() {
    // player.md §4: the camera is pulled in before whatever is behind the pivot
    let (mut w, p, walls) = boxed();
    // back up against the west wall
    let back = PlayerInput {
        player: p,
        yaw: EAST,
        move_y: -1.0,
        ..Default::default()
    };
    run(&mut w, back, 20);
    let a = w.avatar(p).unwrap();
    assert!(
        (a.pos.x - (37.5 + 0.0495 + 0.285)).abs() < 0.02,
        "{}",
        a.pos
    );
    for (yaw, pitch) in [
        (EAST, 0.0),
        (EAST, -0.6),
        (EAST + 0.8, -0.2),
        (EAST - 0.8, 0.4),
    ] {
        w.step(&[PlayerInput {
            player: p,
            yaw,
            pitch,
            ..Default::default()
        }]);
        let c = w.camera(p).unwrap().position;
        assert!(
            c.x > 37.5495 && c.x < 42.4505 && c.z > -52.4505 && c.z < -47.5495,
            "camera {c} outside the box (yaw {yaw}, pitch {pitch})"
        );
    }
    // with the camera pulled in, a shot still ends on the wall the screen centre is on
    let to = Vec3::new(42.4505, 1.2, -50.3);
    let i = aim_input(&w, p, to);
    let ev = w.step(&[PlayerInput { fire: true, ..i }]);
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::Hit { target: Target::Piece(id), .. } if *id == walls[0]
        )),
        "{ev:?}"
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ground_pulls_the_camera_in_when_looking_up() {
    let (mut w, p) = standing(40.0, AR);
    let look = |w: &mut World, pitch: f32| {
        w.step(&[PlayerInput {
            player: p,
            yaw: EAST,
            pitch,
            ..Default::default()
        }]);
        let a = w.avatar(p).unwrap();
        let c = w.camera(p).unwrap().position;
        (c.y, c.distance(a.eye(&w.cfg)))
    };
    let (_, open) = look(&mut w, 0.0);
    assert!((open - 2.57).abs() < 1e-4, "{open}");
    let (y, near) = look(&mut w, 1.2);
    assert!(y > 0.09 && near < 2.0, "y {y}, distance {near}");
}

/// A world whose loadout kit is the pickaxe plus `weapons`, with `p` standing facing +X and the
/// first of them in hand.
fn armed(weapons: &[&str]) -> (World, u32) {
    let mut d = data().clone();
    d.modes.loadout.loadouts_enabled = true;
    d.modes.loadout.default_loadout = weapons.iter().map(|w| w.to_string()).collect();
    let mut w = World::new(&d, "Practice", 8).unwrap();
    let p = w.add_player(&mut Vec::new());
    place(&mut w, p, 40.0, -50.0);
    let i = PlayerInput {
        player: p,
        yaw: EAST,
        slot: Some(1),
        ..Default::default()
    };
    w.step(&[i]);
    run(&mut w, PlayerInput { slot: None, ..i }, 20);
    (w, p)
}

fn shot_dirs(ev: &[SimEvent]) -> Vec<Vec3> {
    ev.iter()
        .filter_map(|e| match e {
            SimEvent::ShotFired { dir, .. } => Some(*dir),
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn recoil_moves_the_aim_and_returns() {
    // combat.md §3.4: 9mm recoil force 0.7, duration 0.1 s, return 2.6; the shot rays come from
    // the kicked camera (`vThirdPersonCamera.CameraMovement`, `UpdateAimPoint`)
    let (mut w, p) = armed(&["lol.1v1.weapons.9mmpistol", "lol.1v1.weapons.scar"]);
    let idle = PlayerInput {
        player: p,
        yaw: EAST,
        ..Default::default()
    };
    let fire = PlayerInput { fire: true, ..idle };
    let first = shot_dirs(&w.step(&[fire]));
    assert!(first[0].y.abs() < 1e-5, "{first:?}");
    // 250 RPM: the next shot comes 0.24 s later, aimed higher by the recoil still left
    run(&mut w, idle, 4);
    let second = shot_dirs(&w.step(&[fire]));
    let up = second[0].y.asin().to_degrees();
    assert!((0.2..0.7).contains(&up), "second shot {up} deg up");
    assert_eq!(w.avatar(p).unwrap().pitch, 0.0); // the look itself does not move
    run(&mut w, idle, 60);
    assert!(w.avatar(p).unwrap().kick.recoil.length() < 0.02);
    // the classic kit has no recoil
    let (mut w, p) = standing(40.0, AR);
    let ev = run(
        &mut w,
        PlayerInput {
            player: p,
            yaw: EAST,
            fire: true,
            ..Default::default()
        },
        10,
    );
    assert!(shot_dirs(&ev).iter().all(|d| d.y.abs() < 1e-6));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_silver_bullet_hits_harder_while_aiming() {
    // combat.md §3.1: `HybridHitscanWeaponModel`: aiming: 80 RPM, damage 15 x 2, 2 ammo per shot
    let (mut w, p) = armed(&["lol.1v1.weapons.silver_bullet"]);
    place(&mut w, p, 62.0, -50.0);
    run(
        &mut w,
        PlayerInput {
            player: p,
            yaw: EAST,
            ..Default::default()
        },
        5,
    );
    let to = w.avatar(DUMMY).unwrap().pos + Vec3::Y * 0.66;
    let i = aim_at(&mut w, p, to);
    let before = w.avatar(p).unwrap().weapons[1].magazine;
    let ev = w.step(&[PlayerInput { fire: true, ..i }]);
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::Hit {
                target: Target::Avatar(DUMMY),
                damage: 30,
                ..
            }
        )),
        "{ev:?}"
    );
    assert_eq!(w.avatar(p).unwrap().weapons[1].magazine, before - 2);
}
