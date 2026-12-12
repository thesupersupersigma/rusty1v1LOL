use glam::{Quat, Vec3};
use rusty1v1_data::building::{
    BuildRateSource, BuildingFile, BuildingType, ColliderShape, OptionKind,
};
use rusty1v1_data::io;
use std::path::Path;

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/original/building.ron"
);

fn load() -> (String, BuildingFile) {
    let text = std::fs::read_to_string(PATH).expect("run `cargo run -p datagen` first");
    let file: BuildingFile = io::from_ron(&text, Path::new(PATH)).unwrap();
    file.validate().unwrap();
    (text, file)
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn round_trip_is_byte_identical() {
    let (text, file) = load();
    assert_eq!(io::to_ron(&file).unwrap(), text);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn golden_values() {
    let (_, b) = load();
    let c = &b.constants;
    // docs/map/building.md §3.1 / §11: grid 5.0 x 3.5, sizeXY 4.25
    assert_eq!((c.size_x, c.size_y, c.size_xy), (5.0, 3.5, 4.25));
    // docs/map/building.md §3.3: no-build overlap radius sizeXY/3
    assert!((c.non_buildable_overlap_radius - 4.25 / 3.0).abs() < 1e-6);
    // docs/map/building.md §3.2 table + §12 q1: 0.01 (prefab fakeValue) and 0.1 (code default), 0.01 used (inferred)
    assert_eq!(c.time_between_builds_serialized, 0.01);
    assert_eq!(c.time_between_builds_code_default, 0.1);
    assert_eq!(c.time_between_builds_used, BuildRateSource::Serialized);
    assert_eq!(c.time_between_builds(), 0.01);
    // docs/map/building.md §3.2 table / §11: collapse delay 0.3 s
    assert_eq!(c.collapse_delay, 0.3);
    // docs/map/building.md §3.2: initial health fraction 1, pickup 100
    assert_eq!(c.initial_health_fraction, 1.0);
    assert_eq!(c.material_pickup_amount, 100);
    // docs/map/building.md §3.1 / §11: layer ids
    let layer = |n: &str| b.layers.iter().find(|l| l.name == n).unwrap().index;
    assert_eq!(
        (layer("Wall"), layer("Ramp"), layer("Floor"), layer("Roof")),
        (9, 10, 11, 12)
    );
    assert_eq!(layer("NonBuildable"), 29);

    // docs/map/building.md §3.1: 4 pieces in BuildingType order
    let types: Vec<_> = b.pieces.iter().map(|p| p.building_type).collect();
    assert_eq!(
        types,
        [
            BuildingType::Wall,
            BuildingType::Floor,
            BuildingType::Ramp,
            BuildingType::Roof
        ]
    );
    for p in &b.pieces {
        // docs/map/building.md §3.2 / §11: 150 HP default and golden, cost 10
        assert_eq!(
            (p.health_default, p.health_golden, p.cost),
            (150, 150, 10),
            "{}",
            p.name
        );
    }
    let [wall, floor, ramp, roof] = &b.pieces[..] else {
        panic!()
    };
    // docs/map/building.md §3.1 table: placed layers and grid y offsets
    assert_eq!(
        (wall.layer, floor.layer, ramp.layer, roof.layer),
        (9, 11, 10, 12)
    );
    assert_eq!(
        (
            wall.grid_y_offset,
            floor.grid_y_offset,
            ramp.grid_y_offset,
            roof.grid_y_offset
        ),
        (1.75, 0.0, 1.75, 0.0)
    );
    // docs/map/building.md §3.2 table: range factors (roof places with the floor factor, edits with 2.5)
    assert_eq!(
        (
            wall.place_max_dist_factor,
            floor.place_max_dist_factor,
            ramp.place_max_dist_factor
        ),
        (1.3, 1.75, 2.1)
    );
    assert_eq!(
        (roof.place_max_dist_factor, roof.edit_max_dist_factor),
        (1.75, 2.5)
    );

    // docs/map/building.md §6 table: options 18 / 5 / 4 / 5, edit table rows 28 / 15 / 28 / 15
    let counts = |f: fn(&rusty1v1_data::building::BuildPieceDef) -> usize| {
        b.pieces.iter().map(f).collect::<Vec<_>>()
    };
    assert_eq!(counts(|p| p.options.len()), [18, 5, 4, 5]);
    assert_eq!(counts(|p| p.edit_patterns.len()), [28, 15, 28, 15]);
    // ignored/re/building/intersection_points.csv (docs/map/building.md §3.1 lists 6-12 per option): 103 / 43 / 21 / 38 points, 205 total
    assert_eq!(
        counts(|p| p.options.iter().map(|o| o.intersection_points.len()).sum()),
        [103, 43, 21, 38]
    );
    // docs/map/building.md §6: wall 9 one-bit tiles TL..BR, ramp 4 three-bit arrow slots
    assert_eq!((wall.mask_slots.len(), wall.bits_per_slot), (9, 1));
    assert_eq!(wall.mask_slots[0], "TopLeft");
    assert_eq!(
        ramp.mask_slots,
        ["TopCenter", "MiddleLeft", "MiddleRight", "BottomCenter"]
    );
    assert_eq!(ramp.bits_per_slot, 3);

    // docs/map/building.md §6: mask 511 -> FullWall (option 0), unrotated
    let full = wall.edit_patterns.iter().find(|e| e.mask == 511).unwrap();
    assert_eq!(
        (full.option, full.rotation_y_deg, full.scale),
        (0, 0.0, Vec3::ONE)
    );
    assert_eq!(wall.options[0].name, "FullWall");
    // ignored/re/building/edit_patterns.csv (docs/map/building.md §6): floor mask 14 -> 3/4 floor, Unity yaw 180 -> Bevy -180
    let f14 = floor.edit_patterns.iter().find(|e| e.mask == 14).unwrap();
    assert_eq!((f14.option, f14.rotation_y_deg), (1, -180.0));
    // ignored/re/building/edit_patterns.csv (docs/map/building.md §6 HalfWall scale y 0.8): wall mask 63 -> HalfWall
    let half = wall.edit_patterns.iter().find(|e| e.mask == 63).unwrap();
    assert_eq!((half.option, half.scale), (5, Vec3::new(1.0, 0.8, 1.0)));
    // docs/map/building.md §6: CenterDoor is a door option
    assert_eq!(wall.options[1].kind, OptionKind::Door);

    // docs/map/building.md §3.1: full wall bottom-centre probe, Unity (0,-1.75,-0.05) -> Bevy z mirrored
    assert_eq!(
        wall.options[0].intersection_points[0].pos,
        Vec3::new(0.0, -1.75, 0.05)
    );
    assert_eq!(wall.options[0].local_pos, Vec3::new(0.0, -1.75, 0.05));
    // ignored/re/building/prefab_Wall.json (docs/map/building.md §6): LeftDoorRightWindow Euler(180,0,180) = yaw 180.
    // q and -q are the same rotation, so compare by |dot|.
    let yaw180 = Quat::from_rotation_y(std::f32::consts::PI);
    assert!(wall.options[13].local_rot.dot(yaw180).abs() > 1.0 - 1e-6);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shape_colliders_match_the_prefabs() {
    let (_, b) = load();
    let [wall, floor, ramp, roof] = &b.pieces[..] else {
        panic!("four pieces")
    };
    // BuildingPart.CheckDistanceUp: walls push a player back, the others lift
    assert_eq!(
        b.pieces.iter().map(|p| p.reposition_up).collect::<Vec<_>>(),
        [false, true, true, true]
    );
    let option = |p: &rusty1v1_data::building::BuildPieceDef, name: &str| {
        p.options.iter().find(|o| o.name == name).unwrap().clone()
    };
    // FullWall: the `Wall` collision mesh is a plain 5 x 3.5 x 0.099 box
    let full = option(wall, "FullWall");
    let [c] = &full.colliders[..] else {
        panic!("{full:?}")
    };
    let ColliderShape::Cuboid(c) = &c.shape else {
        panic!("{c:?}")
    };
    assert!(c
        .half_extents
        .abs_diff_eq(Vec3::new(2.5, 1.75, 0.0495), 1e-3));
    // the five door options: solid frame boxes plus a swinging TouchDoor panel (90 degrees)
    let doors: Vec<_> = wall
        .options
        .iter()
        .filter_map(|o| Some((o.name.as_str(), o.door?, o.colliders.len())))
        .collect();
    assert_eq!(
        doors.iter().map(|d| (d.0, d.2)).collect::<Vec<_>>(),
        [
            ("CenterDoor", 3),
            ("RightDoor", 3),
            ("CenterHalfFloorDoor", 3),
            ("LeftHalfFloorDoor", 3),
            ("LeftDoorRightWindow", 5),
        ]
    );
    for (name, d, _) in &doors {
        assert_eq!(d.swing_deg, 90.0, "{name}");
        // about 1.66 x 2.33 x 0.1, hinged on one side
        assert!((d.panel.half_extents.x * 2.0 - 1.66).abs() < 0.04, "{name}");
        assert!((d.panel.half_extents.y * 2.0 - 2.34).abs() < 0.02, "{name}");
        assert!((d.panel.center.x - d.pivot.x).abs() > 0.7, "{name}");
    }
    // the roof and the sloped shapes are the real meshes
    let pyramid = option(roof, "Roof");
    let [c] = &pyramid.colliders[..] else {
        panic!("{pyramid:?}")
    };
    let ColliderShape::Mesh(m) = &c.shape else {
        panic!("{c:?}")
    };
    assert_eq!((m.name.as_str(), m.triangles.len()), ("Pyramid", 16));
    let top = m.vertices.iter().map(|v| v.y).fold(0.0, f32::max);
    assert!((top - 1.8214).abs() < 1e-3);
    // the full ramp also has a box on layer BuildingEdit that only players collide with
    let r = option(ramp, "FullRamp");
    assert_eq!(
        r.colliders
            .iter()
            .map(|c| c.blocks_shots)
            .collect::<Vec<_>>(),
        [true, false]
    );
    // edited floors keep their rims: the right half floor has a floor box and a 1 m wall
    let half = option(floor, "RightHalfFloor");
    assert_eq!(half.colliders.len(), 2);
    // the root edit boxes of wall and floor cover openings
    assert!(wall.edit_box.is_some() && floor.edit_box.is_some());
    assert!(ramp.edit_box.is_none() && roof.edit_box.is_none());
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn validate_rejects_bad_data() {
    let (_, good) = load();
    let mut b = good.clone();
    b.pieces[0].edit_patterns[0].option = 99; // dangling option index
    assert!(b.validate().is_err());
    let mut b = good.clone();
    let dup = b.pieces[1].edit_patterns[0].clone();
    b.pieces[1].edit_patterns.insert(0, dup); // duplicate mask
    assert!(b.validate().is_err());
    let mut b = good.clone();
    b.pieces[2].edit_patterns.last_mut().unwrap().mask = 5 << 9; // ramp arrow value 5 (still the largest mask)
    assert!(b.validate().is_err());
    let mut b = good;
    b.constants.size_xy = f32::NAN;
    assert!(b.validate().is_err());
}
