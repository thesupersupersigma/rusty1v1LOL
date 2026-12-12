//! Golden values of `data/original/maps/practice.ron` (Task 01: `docs/map/modes.md` §8.1).
use glam::{Quat, Vec3};
use rusty1v1_data::{coords, io, map::MapLayout};
use std::path::Path;

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/original/maps/practice.ron"
);

fn load() -> (String, MapLayout) {
    let text = std::fs::read_to_string(FILE).expect("run `cargo run -p datagen` first");
    let map: MapLayout = io::from_ron(&text, Path::new(FILE)).unwrap();
    map.validate().unwrap();
    (text, map)
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-4
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn round_trip_is_byte_identical() {
    let (text, map) = load();
    assert_eq!(io::to_ron(&map).unwrap(), text);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn practice_layout() {
    let (_, m) = load();
    // docs/map/modes.md §8.1: Practice = mode Practice on scene Maps/NormalMap.
    assert_eq!(
        (m.scene.as_str(), m.mode.as_str()),
        ("Maps/NormalMap", "Practice")
    );

    // docs/map/modes.md §8.1: single spawns Unity (40,5,50) / (60,5,50) -> Bevy z mirrored.
    let s = &m.spawns;
    assert_eq!(s.single.len(), 2);
    assert!(close(
        s.single[0].position,
        coords::pos(Vec3::new(40.0, 5.0, 50.0))
    ));
    assert_eq!(s.single[0].position, Vec3::new(40.0, 5.0, -50.0));
    assert_eq!(s.single[1].position, Vec3::new(60.0, 5.0, -50.0));

    // docs/map/modes.md §8.1 spawn points; rotation converts consistently: NormalMap.unity `point1` m_LocalRotation (0, 0.7071068, 0, 0.7071068)
    // is yaw +90 in Unity, so Unity forward (+Z) points to +X, towards the arena centre x 50.
    // In Bevy, Transform::forward() (-Z local) must point the same way after the mirror.
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let unity_q = Quat::from_xyzw(0.0, h, 0.0, h);
    assert!(close(unity_q * Vec3::Z, Vec3::X));
    let fwd = s.single[0].rotation * Vec3::NEG_Z;
    assert!(close(fwd, coords::pos(unity_q * Vec3::Z)) && close(fwd, Vec3::X));
    // point2 at x 60 faces back towards the centre (-X).
    assert!(close(s.single[1].rotation * Vec3::NEG_Z, Vec3::NEG_X));

    // docs/map/modes.md §8.1: 10 FFA; teams 4 x 8 = 32 (§8.1 corrected in Task 02; README §4 still says 36).
    assert_eq!(s.ffa.len(), 10);
    assert_eq!(s.teams.len(), 4);
    assert!(s.teams.iter().all(|t| t.points.len() == 8));
    // Every team spawn faces the centre (TeamsSpawnPoints at (50,0,50) Unity -> (50,0,-50) Bevy).
    for t in &s.teams {
        for p in &t.points {
            let to_centre = (Vec3::new(50.0, p.position.y, -50.0) - p.position).normalize();
            assert!(
                (p.rotation * Vec3::NEG_Z).dot(to_centre) > 0.5,
                "{}/{}",
                t.name,
                p.name
            );
        }
    }

    // docs/map/modes.md §8.1: GroundFloor = unit cube scaled (100,1,100) at (50,-0.5,50), layer Ground,
    // BoxCollider size (1,0,1) centre y 0.59 -> walkable plane at y ~0.09.
    let g = m.ground.as_ref().unwrap();
    assert_eq!(g.scale, Vec3::new(100.0, 1.0, 100.0));
    assert_eq!(g.position, Vec3::new(50.0, -0.5, -50.0));
    assert_eq!(g.collider.half_extents, Vec3::new(50.0, 0.0, 50.0));
    assert_eq!(
        (g.collider.layer.as_str(), g.collider.tag.as_str()),
        ("Ground", "Ground")
    );
    assert!((g.walkable_y - 0.09).abs() < 1e-6);

    // docs/map/building.md §3.1/§11: layer ids Ground 16, NonBuildable 29; docs/map/player.md §8: Player (8)
    // does not collide with Player, OurPlayer (19) collides with Player.
    let layer = |n: &str| m.layers.iter().find(|l| l.name == n).unwrap();
    assert_eq!(
        (layer("Ground").index, layer("NonBuildable").index),
        (16, 29)
    );
    assert!(!layer("Player").collides_with.iter().any(|o| o == "Player"));
    assert!(layer("OurPlayer")
        .collides_with
        .iter()
        .any(|o| o == "Player"));

    // ignored/re/modes/scene_components/Maps__NormalMap.jsonl, Map: _mapMin (0, -1, 0),
    // _mapMax (100, 500, 100); Z mirrored.
    assert_eq!(m.bounds.min, Vec3::new(0.0, -1.0, -100.0));
    assert_eq!(m.bounds.max, Vec3::new(100.0, 500.0, 0.0));

    // docs/map/building.md §3.3: NormalMap has no NonBuildable volumes; modes.md §8.1: no props.
    assert!(m.non_buildable.is_empty() && m.colliders.is_empty());

    // docs/map/README.md §4: 3-5 static dummies borrowed from AimTrainer (modes.md §8.2).
    assert!((3..=5).contains(&m.dummies.len()));
    // ignored/re/modes/offline_scene_objects.csv, AimTrainer Moving Bots (2) row, Z mirrored
    assert_eq!(m.dummies[0].position, Vec3::new(67.68, 0.0, -50.0));
    // modes.md §8.2: AimTrainer dummies respawn after 5 s; the ring we borrow is not one-hit.
    assert!(m
        .dummies
        .iter()
        .all(|d| d.respawn_delay == Some(5.0) && !d.die_in_one_hit));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn validate_rejects_broken_edits() {
    let (_, m) = load();
    let bad = |f: fn(&mut MapLayout)| {
        let mut x = m.clone();
        f(&mut x);
        assert!(x.validate().is_err());
    };
    bad(|x| x.spawns.single[0].position.z = 50.0); // forgot the Z mirror: off the ground
    bad(|x| x.spawns.single[0].position.x = f32::NAN);
    bad(|x| x.spawns.ffa[1].name = x.spawns.ffa[0].name.clone());
    bad(|x| x.ground.as_mut().unwrap().walkable_y = 0.5);
    bad(|x| x.ground.as_mut().unwrap().collider.layer = "Gorund".into());
    bad(|x| x.layers[1].collides_with.push("Ground".into())); // asymmetric matrix
    bad(|x| x.dummies[0].position.z = 10.0);
    bad(|x| x.bounds.min.y = 600.0);
    bad(|x| x.bounds.max.x = 30.0); // a spawn point outside
}
