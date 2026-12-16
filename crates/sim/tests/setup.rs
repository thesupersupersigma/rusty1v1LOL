//! Task 26: a world built from a `WorldSetup` (no 1v1.LOL map), its step height, and the broadphase over a
//! big list of solids.
#![cfg_attr(not(game_data), allow(unused))]
mod common;

use common::{data, run};
use glam::{Quat, Vec3};
use rusty1v1_sim::broadphase::Solids;
use rusty1v1_sim::collide::{Obb, Solid, TriMesh};
use rusty1v1_sim::{PlayerInput, SimError, World, WorldSetup};

fn boxed(c: Vec3, half: Vec3) -> Solid {
    Solid::Box(Obb::new(c, half, Quat::IDENTITY))
}

/// A 200 m plane (top at y = 0), a 40 m long step of `rise` along -Z from z = -2, the spawn at the origin.
fn stepped(rise: f32, step_height: Option<f32>) -> WorldSetup {
    WorldSetup {
        solids: vec![
            (
                0,
                boxed(Vec3::new(0.0, -0.5, 0.0), Vec3::new(100.0, 0.5, 100.0)),
            ),
            (
                1,
                boxed(
                    Vec3::new(0.0, rise / 2.0, -22.0),
                    Vec3::new(3.0, rise / 2.0, 20.0),
                ),
            ),
        ],
        spawns: vec![(Vec3::new(0.0, 0.3, 0.0), 0.0)],
        step_height,
        ..Default::default()
    }
}

/// Walks forward (-Z) for `ticks` after landing; the feet.
fn walk(setup: &WorldSetup, ticks: usize) -> Vec3 {
    let (pos, rest) = walk_rest(setup, ticks);
    pos - Vec3::Y * rest
}

/// [`walk`]'s feet and how high they rest above a surface.
fn walk_rest(setup: &WorldSetup, ticks: usize) -> (Vec3, f32) {
    let mut w = World::with_setup(data(), "Practice", 0, setup).unwrap();
    let p = w.add_player(&mut Vec::new());
    run(
        &mut w,
        PlayerInput {
            player: p,
            ..Default::default()
        },
        20,
    );
    let forward = PlayerInput {
        player: p,
        move_y: 1.0,
        ..Default::default()
    };
    run(&mut w, forward, ticks);
    let rest = rusty1v1_sim::player::rest_height(&w.cfg, 0.0);
    (w.avatars[p as usize].pos, rest)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_setup_world_has_its_solids_spawns_and_kit() {
    let setup = stepped(0.4, None);
    let mut w = World::with_setup(data(), "Practice", 0, &setup).unwrap();
    assert_eq!(w.cfg.static_solids.len(), 2);
    assert!(w.cfg.map.dummies.is_empty() && w.cfg.map.props.is_empty());
    assert_eq!(w.cfg.kit.len(), 0, "no weapons asked for");
    let p = w.add_player(&mut Vec::new());
    assert!(w.avatars[p as usize]
        .pos
        .abs_diff_eq(Vec3::new(0.0, 0.3, 0.0), 1e-6));
    run(
        &mut w,
        PlayerInput {
            player: p,
            ..Default::default()
        },
        30,
    );
    let a = &w.avatars[p as usize];
    assert!(a.grounded, "landed on the plane");
    let rest = rusty1v1_sim::player::rest_height(&w.cfg, 0.0);
    assert!((a.pos.y - rest).abs() < 0.01, "{}", a.pos.y);

    let none = WorldSetup {
        spawns: Vec::new(),
        ..stepped(0.4, None)
    };
    assert_eq!(
        World::with_setup(data(), "Practice", 0, &none).unwrap_err(),
        SimError::NoSpawn
    );
    let bad = WorldSetup {
        kit: vec!["no.such.weapon".into()],
        ..stepped(0.4, None)
    };
    assert!(matches!(
        World::with_setup(data(), "Practice", 0, &bad),
        Err(SimError::UnknownWeapon(_))
    ));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn the_step_height_climbs_low_steps_only() {
    // Feet heights are above the surface stood on. Without a step height the body stops at the step, as 1v1.LOL
    // (no step-up).
    let blocked = walk(&stepped(0.4, None), 40);
    assert!(blocked.z > -2.0 && blocked.y.abs() < 0.01, "{blocked}");
    // With 0.45 m it walks up 0.4 m and on.
    let up = walk(&stepped(0.4, Some(0.45)), 40);
    assert!(up.z < -3.0 && (up.y - 0.4).abs() < 0.01, "{up}");
    // Not 0.6 m.
    let high = walk(&stepped(0.6, Some(0.45)), 40);
    assert!(high.z > -2.0 && high.y.abs() < 0.01, "{high}");
}

/// 18,000 solids: boxes, capsules, small triangle meshes and heightmap tiles over a 1.2 km square.
fn many() -> Vec<Solid> {
    let mut rng = rusty1v1_sim::rng::Rng::new(18);
    let mut f = |a: f32, b: f32| a + (b - a) * rng.next_f32();
    let mut v = vec![boxed(
        Vec3::new(0.0, -0.5, 0.0),
        Vec3::new(600.0, 0.5, 600.0),
    )];
    for i in 0..17_999 {
        let c = Vec3::new(f(-590.0, 590.0), f(0.0, 4.0), f(-590.0, 590.0));
        v.push(match i % 4 {
            0 => boxed(c, Vec3::new(f(0.3, 3.0), f(0.3, 2.0), f(0.3, 3.0))),
            1 => Solid::Capsule {
                a: c,
                b: c + Vec3::Y * f(0.5, 3.0),
                r: f(0.2, 0.8),
            },
            2 => Solid::Mesh(TriMesh::new(vec![
                [
                    c,
                    c + Vec3::new(1.0, 1.0, 0.0),
                    c + Vec3::new(0.0, 0.5, 1.0),
                ],
                [
                    c,
                    c + Vec3::new(0.0, 0.5, 1.0),
                    c + Vec3::new(-1.0, 1.0, 0.0),
                ],
            ])),
            _ => {
                // A 4 m heightmap tile: 4 x 4 quads.
                let c = Vec3::new(c.x, 0.0, c.z);
                let h = |x: usize, z: usize| {
                    c + Vec3::new(x as f32, 0.05 * ((x * 3 + z * 5) % 7) as f32, z as f32)
                };
                let tris = (0..16)
                    .flat_map(|k| {
                        let (x, z) = (k % 4, k / 4);
                        let (a, b, cc, d) = (h(x, z), h(x + 1, z), h(x + 1, z + 1), h(x, z + 1));
                        [[a, d, cc], [a, cc, b]]
                    })
                    .collect();
                Solid::Mesh(TriMesh::new(tris))
            }
        });
    }
    v
}

/// Ticks per second with 18,000 solids, a flat list against the grid: `cargo test --release -p rusty1v1-sim
/// --test setup -- --ignored --nocapture broadphase`. Ten players walk and turn; every tick moves them and
/// casts their camera rays.
#[test]
#[ignore = "a benchmark: run it with --ignored --nocapture"]
fn broadphase_benchmark() {
    for grid in [false, true] {
        let setup = WorldSetup {
            spawns: (0..10)
                .map(|i| (Vec3::new(50.0 * i as f32 - 250.0, 1.0, 0.0), 0.0))
                .collect(),
            ..Default::default()
        };
        let mut w = World::with_setup(data(), "Practice", 0, &setup).unwrap();
        w.cfg.static_solids = if grid {
            many().into()
        } else {
            Solids::flat(many())
        };
        let players: Vec<_> = (0..10).map(|_| w.add_player(&mut Vec::new())).collect();
        let ticks = 400;
        let start = std::time::Instant::now();
        let mut h = 0u64;
        for t in 0..ticks {
            let inputs: Vec<_> = players
                .iter()
                .map(|&p| PlayerInput {
                    player: p,
                    move_y: 1.0,
                    yaw: t as f32 * 0.02 + p as f32,
                    jump: t % 30 == 0,
                    ..Default::default()
                })
                .collect();
            w.step(&inputs);
            for &p in &players {
                h ^= w.camera(p).map_or(0, |c| c.position.x.to_bits() as u64);
            }
        }
        let secs = start.elapsed().as_secs_f64();
        println!(
            "broadphase: {} with {} solids: {ticks} ticks in {secs:.2} s = {:.0} ticks/s (state {:016x}, cameras {h:x})",
            if grid { "grid" } else { "flat list" },
            w.cfg.static_solids.len(),
            ticks as f64 / secs,
            w.state_hash()
        );
    }
}
