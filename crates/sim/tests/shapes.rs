//! Colliders of the build pieces and their edits, doors and the placement push-out, against the
//! original prefabs (`docs/map/building.md` §3.1, §6; `Resources/{Wall,Floor,Ramp,Roof}.prefab`,
//! `DoorOption`, `BuildingPart`).
mod common;
use common::*;
use glam::Vec3;
use rusty1v1_sim::building::{reset_mask, tiles, RampEdit};
use rusty1v1_sim::data::building::BuildingType::{self, *};
use rusty1v1_sim::event::Target;
use rusty1v1_sim::player::{body_spheres, rest_height};
use rusty1v1_sim::{PlayerInput, SimEvent, World};
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

const EAST: f32 = -FRAC_PI_2;
const WEST: f32 = FRAC_PI_2;
const AR: u8 = 2;

/// Practice player standing at cell centre (40, -50) facing +X, AR in hand.
fn builder() -> (World, u32) {
    let (mut w, p) = world_with_player("Practice", 6);
    place(&mut w, p, 40.0, -50.0);
    w.step(&[PlayerInput {
        player: p,
        yaw: EAST,
        slot: Some(AR),
        ..Default::default()
    }]);
    (w, p)
}

fn idle(p: u32, yaw: f32) -> PlayerInput {
    PlayerInput {
        player: p,
        yaw,
        ..Default::default()
    }
}

/// Places `kind` looking along `yaw` / `pitch`; returns the piece and its slot.
fn build(w: &mut World, p: u32, kind: BuildingType, yaw: f32, pitch: f32) -> (u32, Vec3) {
    let ev = w.step(&[PlayerInput {
        player: p,
        yaw,
        pitch,
        build: Some(kind),
        place: true,
        ..Default::default()
    }]);
    let built = ev.iter().find_map(|e| match e {
        SimEvent::PieceBuilt { piece, pos, .. } => Some((*piece, *pos)),
        _ => None,
    });
    // back to the rifle
    w.step(&[PlayerInput {
        slot: Some(AR),
        ..idle(p, yaw)
    }]);
    built.unwrap_or_else(|| panic!("{kind:?} not built: {ev:?}"))
}

/// Edits piece `id` to `mask` while looking at `at`.
fn edit(w: &mut World, p: u32, id: u32, mask: u32, at: Vec3) {
    let i = PlayerInput {
        edit: Some(mask),
        ..aim_input(w, p, at)
    };
    let ev = w.step(&[i]);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::PieceEdited { piece, .. } if *piece == id)),
        "edit {mask}: {ev:?}"
    );
}

/// Is there an opening in the wall at (42.5, -50) at `side` metres to the right of its middle
/// (+Z, seen from the west) and `height` above its foot?
fn open(w: &World, id: u32, side: f32, height: f32) -> bool {
    let shape = w.piece_shape(id).unwrap();
    let from = Vec3::new(41.0, height, -50.0 + side);
    shape
        .solids
        .iter()
        .filter(|s| s.blocks_shots)
        .all(|s| s.solid.ray(from, Vec3::X, 3.0).is_none())
}

/// A wall east of the builder, edited to `mask`.
fn wall(mask: u32) -> (World, u32, u32) {
    let (mut w, p) = builder();
    let (id, pos) = build(&mut w, p, Wall, EAST, 0.0);
    assert_eq!(pos, Vec3::new(42.5, 1.75, -50.0));
    if mask != 511 {
        edit(&mut w, p, id, mask, pos);
    }
    (w, p, id)
}

/// The grid of a wall's 3 x 3 tile centres: (side, height).
const TILES: [(f32, f32); 9] = [
    (-1.667, 2.92),
    (0.0, 2.92),
    (1.667, 2.92),
    (-1.667, 1.75),
    (0.0, 1.75),
    (1.667, 1.75),
    (-1.667, 0.58),
    (0.0, 0.58),
    (1.667, 0.58),
];

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn wall_edits_open_where_the_shape_is_open() {
    // (mask, openings by tile, row by row) with doors still closed
    let cases: [(u32, &str); 8] = [
        (511, "### ### ###"), // full
        (495, "### #.# ###"), // centre window
        (479, "### .## ###"), // left window
        (471, "### .#. ###"), // double window
        (63, "... ### ###"),  // half wall: scaled to 1.87 m
        (7, "... ... ###"),   // low wall: 1.0 m
        (493, "### ### ###"), // centre door, shut
        (45, "... ### ###"),  // half wall with a door, shut
    ];
    for (mask, want) in cases {
        let (w, _, id) = wall(mask);
        let got: Vec<bool> = TILES.iter().map(|&(s, h)| open(&w, id, s, h)).collect();
        let want: Vec<bool> = want
            .chars()
            .filter(|c| *c != ' ')
            .map(|c| c == '.')
            .collect();
        assert_eq!(got, want, "mask {mask}");
    }
    // arch (488): curved opening with legs at the sides; the tile approximation of v0.4 had
    // open corners here
    let (w, _, id) = wall(488);
    for (side, h, is_open) in [
        (0.0, 0.6, true),
        (1.2, 1.0, true),
        (2.35, 0.6, false), // leg
        (0.0, 2.9, true),   // the arch is high in the middle
        (0.0, 3.35, false), // the lintel above it
    ] {
        assert_eq!(open(&w, id, side, h), is_open, "arch at {side} {h}");
    }
    // half arch (484): solid left column and top, the rest curves away
    let (w, _, id) = wall(484);
    for (side, h, is_open) in [(-2.3, 0.6, false), (0.0, 3.3, false), (0.5, 1.5, true)] {
        assert_eq!(open(&w, id, side, h), is_open, "half arch at {side} {h}");
    }
    // triangle (95, bottom right): open top left
    let (w, _, id) = wall(95);
    assert!(open(&w, id, -1.5, 2.5) && !open(&w, id, 1.5, 0.8));
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn doors_open_and_close_with_interact_swinging_away() {
    // `DoorOption.Interact`: 90 degrees about the hinge, away from the player
    let (mut w, p, id) = wall(493);
    let panel = |w: &World| {
        let s = w.piece_shape(id).unwrap();
        let door = s.solids.iter().find(|s| s.door).unwrap();
        let (lo, hi) = door.solid.aabb();
        (lo + hi) / 2.0
    };
    assert!(!open(&w, id, 0.0, 1.2));
    let shut = panel(&w);
    let interact = PlayerInput {
        interact: true,
        ..aim_input(&w, p, Vec3::new(42.5, 1.2, -50.0))
    };
    let ev = w.step(&[interact]);
    let angle = ev.iter().find_map(|e| match e {
        SimEvent::DoorToggled {
            piece, angle_deg, ..
        } if *piece == id => Some(*angle_deg),
        _ => None,
    });
    assert_eq!(angle.map(f32::abs), Some(90.0), "{ev:?}");
    // opened from the west: the panel swings east, and the doorway is clear
    assert!(panel(&w).x > shut.x + 0.7, "{} {}", shut, panel(&w));
    assert!(open(&w, id, 0.0, 1.2));
    // looking through the open doorway still reaches the door (the wall's edit box): close it
    let ev = w.step(&[interact]);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::DoorToggled { angle_deg, .. } if *angle_deg == 0.0)),
        "{ev:?}"
    );
    assert!(panel(&w).abs_diff_eq(shut, 1e-4));
    // from the east it swings west
    place(&mut w, p, 45.0, -50.0);
    w.step(&[idle(p, WEST)]);
    let interact = PlayerInput {
        interact: true,
        ..aim_input(&w, p, Vec3::new(42.5, 1.2, -50.0))
    };
    w.step(&[interact]);
    assert!(panel(&w).x < shut.x - 0.7, "{}", panel(&w));
    // out of the edit range nothing happens
    place(&mut w, p, 52.0, -50.0);
    w.step(&[idle(p, WEST)]);
    let far = PlayerInput {
        interact: true,
        ..aim_input(&w, p, Vec3::new(42.5, 1.2, -50.0))
    };
    assert!(!w
        .step(&[far])
        .iter()
        .any(|e| matches!(e, SimEvent::DoorToggled { .. })));
    // editing to another shape resets the door
    place(&mut w, p, 45.0, -50.0);
    w.step(&[idle(p, WEST)]);
    edit(&mut w, p, id, 511, Vec3::new(42.5, 2.9, -50.0));
    assert_eq!(w.pieces[&id].door_deg, 0.0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn walking_into_a_door_opens_it() {
    // `Door.OnCollisionEnter` with `AutoOpenDoors` (on by default)
    let (mut w, p, id) = wall(493);
    let walk = PlayerInput {
        move_y: 1.0,
        ..idle(p, EAST)
    };
    let ev = run(&mut w, walk, 30);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::DoorToggled { piece, player, .. } if *piece == id && *player == p)),
        "{ev:?}"
    );
    assert!(
        w.avatar(p).unwrap().pos.x > 44.0,
        "{}",
        w.avatar(p).unwrap().pos
    );
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn shots_pass_openings_and_hit_frames() {
    let (mut w, p, id) = wall(495); // centre window
    for (at, hits_wall) in [
        (Vec3::new(42.5, 1.75, -50.0), false),
        (Vec3::new(42.5, 0.5, -50.0), true),
    ] {
        run(&mut w, idle(p, EAST), 6);
        let i = PlayerInput {
            fire: true,
            ..aim_input(&w, p, at)
        };
        let ev = w.step(&[i]);
        // the AR scatters a little: aim from 2.5 m is within the 1.67 m window
        let hit = ev
            .iter()
            .any(|e| matches!(e, SimEvent::Hit { target: Target::Piece(h), .. } if *h == id));
        assert_eq!(hit, hits_wall, "aimed at {at}: {ev:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn low_walls_can_be_jumped_full_walls_cannot() {
    for (mask, over) in [(7, true), (511, false)] {
        let (mut w, p, _) = wall(mask);
        let walk = PlayerInput {
            move_y: 1.0,
            ..idle(p, EAST)
        };
        run(&mut w, walk, 3);
        w.step(&[PlayerInput { jump: true, ..walk }]);
        run(&mut w, walk, 30);
        assert_eq!(
            w.avatar(p).unwrap().pos.x > 43.0,
            over,
            "mask {mask}: {}",
            w.avatar(p).unwrap().pos
        );
    }
}

/// A piece of `kind` on the ground in the cell ahead (45, -50).
fn ahead(kind: BuildingType) -> (World, u32, u32) {
    let (mut w, p) = builder();
    let pitch = if kind == Ramp { 0.0 } else { -0.3 };
    let (id, pos) = build(&mut w, p, kind, EAST, pitch);
    assert_eq!((pos.x, pos.z), (45.0, -50.0), "{kind:?}");
    (w, p, id)
}

/// Height of the highest shot collider of `id` under (x, z).
fn top(w: &World, id: u32, x: f32, z: f32) -> Option<f32> {
    let from = Vec3::new(x, 20.0, z);
    w.piece_shape(id)
        .unwrap()
        .solids
        .iter()
        .filter(|s| s.blocks_shots)
        .filter_map(|s| s.solid.ray(from, Vec3::NEG_Y, 40.0))
        .min_by(f32::total_cmp)
        .map(|t| 20.0 - t)
}

/// Drops the player from above (x, z) and lets it settle.
fn drop_at(w: &mut World, p: u32, x: f32, z: f32, from: f32) {
    let a = &mut w.avatars[p as usize];
    a.pos = Vec3::new(x, from, z);
    a.vel = Vec3::ZERO;
    a.grounded = false;
    run(w, idle(p, EAST), 40);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn the_roof_is_the_pyramid_and_can_be_stood_on() {
    // `Pyramid` mesh: base edge 0.12 above the pivot, apex 1.82
    let (mut w, p, id) = ahead(Roof);
    let face = |dx: f32| 0.1215 + (1.8214 - 0.1215) * (1.0 - dx.abs() / 2.5);
    assert!((top(&w, id, 43.8, -49.8).unwrap() - face(1.2)).abs() < 2e-3);
    assert!((top(&w, id, 45.0, -50.0).unwrap() - 1.8214).abs() < 2e-3);
    drop_at(&mut w, p, 43.8, -49.8, 4.0);
    let a = w.avatar(p).unwrap();
    assert!(a.grounded, "{}", a.pos);
    // the bottom sphere rests on the 34 degree face
    let (spheres, r) = body_spheres(&w.cfg, false);
    let slope = (1.8214f32 - 0.1215) / 2.5;
    let want =
        face(w.avatar(p).unwrap().pos.x - 45.0) + r * (1.0 + slope * slope).sqrt() - spheres[0].y;
    assert!((a.pos.y - want).abs() < 0.02, "{} vs {want}", a.pos.y);
    // walking up the face climbs
    let y0 = a.pos.y;
    run(
        &mut w,
        PlayerInput {
            move_y: 1.0,
            ..idle(p, EAST)
        },
        3,
    );
    assert!(w.avatar(p).unwrap().pos.y > y0 + 0.2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn roof_edits_use_their_own_shapes() {
    // mask 10 (`LeftHalfPyramidRamp`): a 35 degree slab rising towards the builder's right (+Z)
    let (mut w, p, id) = ahead(Roof);
    edit(&mut w, p, id, 10, Vec3::new(45.0, 1.0, -50.0));
    let (low, high) = (
        top(&w, id, 45.0, -52.0).unwrap(),
        top(&w, id, 45.0, -48.0).unwrap(),
    );
    assert!(high - low > 2.5 && low < 0.6 && high > 3.0, "{low} {high}");
    drop_at(&mut w, p, 45.0, -50.0, 5.0);
    let a = w.avatar(p).unwrap();
    assert!(a.grounded && (1.6..2.2).contains(&a.pos.y), "{}", a.pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ramp_edits_use_their_own_meshes() {
    // full ramp: 35 degrees, rising east; half ramp (mask 24): only one side, with a rim
    let (mut w, p, id) = ahead(Ramp);
    let h = |x: f32| (x - 42.5) * 0.7;
    assert!((top(&w, id, 44.0, -51.0).unwrap() - h(44.0)).abs() < 0.12);
    assert!(top(&w, id, 44.0, -49.0).is_some());
    edit(&mut w, p, id, 24, Vec3::new(45.0, 1.75, -50.0));
    let sides = [top(&w, id, 44.0, -51.0), top(&w, id, 44.0, -49.0)];
    assert_eq!(sides.iter().filter(|s| s.is_some()).count(), 1, "{sides:?}");
    // the U shape (mask 282) and the L shape (mask 26) keep rims about 1 m above the slope
    for mask in [282, 26] {
        let (mut w, p, id) = ahead(Ramp);
        edit(&mut w, p, id, mask, Vec3::new(45.0, 1.75, -50.0));
        let tops: Vec<f32> = (0..100)
            .filter_map(|i| {
                let (x, z) = (
                    42.6 + 0.48 * (i % 10) as f32,
                    -52.4 + 0.48 * (i / 10) as f32,
                );
                top(&w, id, x, z).map(|t| t - h(x))
            })
            .collect();
        assert!(tops.iter().any(|d| *d > 0.8), "mask {mask}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn edited_floors_keep_their_rims() {
    // mask 5 (`RightHalfFloor`): a 1 m rim along the cut, here along X at z = -50
    let (mut w, p, id) = ahead(Floor);
    edit(&mut w, p, id, 5, Vec3::new(45.0, 0.1, -50.0));
    assert!(top(&w, id, 45.0, -49.0).is_some() && top(&w, id, 45.0, -51.0).is_none());
    assert!(top(&w, id, 45.0, -49.95).unwrap() > 0.9);
    drop_at(&mut w, p, 45.0, -48.8, 1.5);
    let north = PlayerInput {
        move_y: 1.0,
        ..idle(p, 0.0)
    };
    run(&mut w, north, 20);
    let a = w.avatar(p).unwrap();
    assert!(a.pos.z > -49.7, "walked through the rim: {}", a.pos);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_wall_pushes_the_player_back_a_ramp_lifts() {
    // `BuildingPart.RepositionPlayer`: walls push back in 0.3 m steps ...
    let (mut w, p) = builder();
    place(&mut w, p, 42.4, -50.0);
    w.step(&[idle(p, EAST)]);
    let (_, pos) = build(&mut w, p, Wall, EAST, 0.0);
    assert_eq!(pos.x, 42.5);
    let x = w.avatar(p).unwrap().pos.x;
    assert!((42.0..42.15).contains(&x), "pushed to {x}");
    // ... floors, ramps and roofs lift. A second player stands in the low end of the new ramp.
    let (mut w, p) = builder();
    let mut ev = Vec::new();
    let other = w.add_player(&mut ev);
    place(&mut w, other, 43.5, -50.0);
    w.step(&[idle(other, EAST)]);
    build(&mut w, p, Ramp, EAST, 0.0);
    let y = w.avatar(other).unwrap().pos.y;
    assert!(y > 0.5, "not lifted: {y}");
    run(&mut w, idle(other, EAST), 20);
    let a = w.avatar(other).unwrap();
    assert!(a.grounded && a.pos.y > 0.6, "{}", a.pos);
    assert!(a.pos.y > rest_height(&w.cfg, 0.09) + 0.4);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_opening_does_not_stop_an_edit() {
    // the edit ray misses every solid in a window and hits the wall's `BuildingEdit` box
    let (mut w, p, id) = wall(495);
    place(&mut w, p, 40.0, -50.0);
    w.step(&[idle(p, EAST)]);
    let through = Vec3::new(45.0, 1.75, -50.0);
    assert!(w.edit_target(p) == Ok(id), "{:?}", w.edit_target(p));
    edit(&mut w, p, id, 511, through);
}

/// Ramp edits drawn the original's way (`DirectionalEditableBuilding.HandleToggle`), tiles TL 0,
/// TC 1, TR 2, ML 3, MR 4, BL 5, BC 6, BR 7: the path, the mask `GetStateByToggled` makes of it
/// and the shape `RampBuilding.toggled_to_state` gives (option, Bevy yaw, x mirrored;
/// `RampBuilding.cs:18-132`). Options: 0 FullRamp, 1 Half Ramp, 2 "1 Shaped" (L), 3 U Shaped.
const RAMP_DRAGS: [(&[usize], u32, u8, f32, bool); 28] = [
    // an arrow tile, then any tile that is off: a full ramp rising away from that edge
    (&[6, 1], 216, 0, 0.0, false),
    (&[1, 6], 288, 0, -180.0, false),
    (&[3, 4], 1026, 0, -90.0, false),
    (&[4, 3], 513, 0, -270.0, false),
    // two corners: a half ramp rising from the first to the second
    (&[0, 2], 1024, 1, -90.0, true),
    (&[0, 5], 256, 1, -180.0, false),
    (&[2, 7], 32, 1, -180.0, true),
    (&[2, 0], 512, 1, -270.0, false),
    (&[7, 5], 1, 1, -270.0, true),
    (&[7, 2], 24, 1, 0.0, false),
    (&[5, 0], 192, 1, 0.0, true),
    (&[5, 7], 2, 1, -90.0, false),
    // three corners: the L ramp
    (&[0, 2, 7], 1056, 2, -90.0, true),
    (&[0, 5, 7], 258, 2, -180.0, false),
    (&[2, 7, 5], 33, 2, -180.0, true),
    (&[2, 0, 5], 768, 2, -270.0, false),
    (&[7, 5, 0], 193, 2, -270.0, true),
    (&[7, 2, 0], 536, 2, 0.0, false),
    (&[5, 0, 2], 1216, 2, 0.0, true),
    (&[5, 7, 2], 26, 2, -90.0, false),
    // four corners: the U ramp (up, a landing, up)
    (&[0, 2, 7, 5], 1057, 3, -90.0, true),
    (&[0, 5, 7, 2], 282, 3, -180.0, false),
    (&[2, 7, 5, 0], 225, 3, -180.0, true),
    (&[2, 0, 5, 7], 770, 3, -270.0, false),
    (&[7, 5, 0, 2], 1217, 3, -270.0, true),
    (&[7, 2, 0, 5], 792, 3, 0.0, false),
    (&[5, 0, 2, 7], 1248, 3, 0.0, true),
    (&[5, 7, 2, 0], 538, 3, -90.0, false),
];

/// The mask a drag over `path` leaves on a full ramp.
fn drag(path: &[usize]) -> u32 {
    let mut r = RampEdit::new(216);
    for &t in path {
        r.toggle(t);
        r.toggle(t); // the pointer stays on a tile for several frames
    }
    r.finish();
    r.mask()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn ramp_drags_reach_exactly_the_edit_table() {
    // every drag over up to 4 tiles: the masks are the 28 of `RampBuilding`, no more, no less
    let w = World::new(data(), "Practice", 1).unwrap();
    let table: HashSet<u32> = w
        .cfg
        .piece(Ramp)
        .unwrap()
        .edit_patterns
        .iter()
        .map(|e| e.mask)
        .collect();
    assert_eq!(table.len(), 28);
    let mut seen = HashSet::new();
    for n in 1..=4u32 {
        for k in 0..8usize.pow(n) {
            let path: Vec<usize> = (0..n).map(|i| k / 8usize.pow(i) % 8).collect();
            seen.insert(drag(&path));
        }
    }
    assert_eq!(seen, table);
    // one tile and release: nothing changes (`FinishToggling`)
    assert_eq!(drag(&[0]), 216);
    assert_eq!(drag(&[3]), 216);
    // RMB resets to the full ramp along the shape's rotation (`ResetToggling`)
    let def = w.cfg.piece(Ramp).unwrap();
    for (path, mask, _, yaw, _) in RAMP_DRAGS {
        let full = RAMP_DRAGS[..4].iter().find(|d| d.3 == yaw).unwrap().1;
        assert_eq!(reset_mask(def, mask), full, "{path:?}");
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_ramp_edit_takes_the_shape_of_its_drag() {
    for (path, mask, option, yaw, mirrored) in RAMP_DRAGS {
        assert_eq!(drag(path), mask, "{path:?}");
        let (mut w, p, id) = ahead(Ramp);
        if mask != 216 {
            edit(&mut w, p, id, mask, Vec3::new(45.0, 1.75, -50.0));
        }
        let def = w.cfg.piece(Ramp).unwrap();
        let piece = &w.pieces[&id];
        assert_eq!(piece.option, option, "{path:?}");
        let e = def.edit_patterns.iter().find(|e| e.mask == mask).unwrap();
        assert_eq!(
            (e.rotation_y_deg, e.scale.x < 0.0),
            (yaw, mirrored),
            "{path:?}"
        );
        // heights over the tiles: up along the path, nothing over the corners it left out
        let tiles = tiles(&w.cfg.building.constants, def, piece);
        let h = |t: usize| top(&w, id, tiles[t].center.x, tiles[t].center.z);
        if option == 0 {
            let (low, high) = (h(path[0]).unwrap(), h(7 - path[0]).unwrap());
            assert!(low < 1.0 && high > 1.5, "{path:?}: {low} {high}");
            continue;
        }
        let ys: Vec<f32> = path.iter().map(|&t| h(t).unwrap()).collect();
        assert!(
            ys.windows(2).all(|y| y[1] > y[0] - 0.05),
            "{path:?}: {ys:?}"
        );
        assert!(ys[0] < 1.0 && ys[ys.len() - 1] > 2.5, "{path:?}: {ys:?}");
        for c in [0, 2, 5, 7].into_iter().filter(|c| !path.contains(c)) {
            assert_eq!(h(c), None, "{path:?}: corner {c}");
        }
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn every_edited_ramp_can_be_walked_up() {
    // from the ground at the low end, walk the path (a full ramp: across it) to the high end
    for (path, mask, option, ..) in RAMP_DRAGS {
        let (mut w, p, id) = ahead(Ramp);
        if mask != 216 {
            edit(&mut w, p, id, mask, Vec3::new(45.0, 1.75, -50.0));
        }
        let def = w.cfg.piece(Ramp).unwrap();
        let tiles = tiles(&w.cfg.building.constants, def, &w.pieces[&id]);
        let mut route: Vec<Vec3> = if option == 0 {
            vec![tiles[path[0]].center, tiles[7 - path[0]].center]
        } else {
            path.iter().map(|&t| tiles[t].center).collect()
        };
        // from the ground 0.65 m outside the low edge
        let start = route[0] - (route[1] - route[0]).normalize() * 1.6;
        route.insert(0, start);
        place(&mut w, p, start.x, start.z);
        run(&mut w, idle(p, EAST), 15);
        let y0 = w.avatar(p).unwrap().pos.y;
        for to in &route[1..] {
            for _ in 0..90 {
                let a = w.avatar(p).unwrap().pos;
                let d = Vec3::new(to.x - a.x, 0.0, to.z - a.z);
                if d.length() < 0.3 {
                    break;
                }
                w.step(&[PlayerInput {
                    move_y: 1.0,
                    ..idle(p, f32::atan2(-d.x, -d.z))
                }]);
            }
        }
        run(&mut w, idle(p, EAST), 10);
        let a = w.avatar(p).unwrap();
        let end = route[route.len() - 1];
        let off = Vec3::new(end.x - a.pos.x, 0.0, end.z - a.pos.z).length();
        assert!(
            a.grounded && off < 0.6 && a.pos.y > y0 + 1.5,
            "{path:?}: {} from {y0}",
            a.pos
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn an_edit_confirms_on_the_ramps_tiles() {
    // B4: an edited ramp seen from its low side shows no front face over most of its tiles; the
    // edit still confirms there (`Building.ConfirmEdit` changes the piece being edited), but a
    // new edit cannot start there (`EditingManager.CheckInitiated` rays the solid layers only)
    let (mut w, p, id) = ahead(Ramp);
    edit(&mut w, p, id, 1057, Vec3::new(45.0, 1.75, -50.0));
    let def = w.cfg.piece(Ramp).unwrap();
    let tile = tiles(&w.cfg.building.constants, def, &w.pieces[&id])[5].center;
    w.step(&[aim_input(&w, p, tile)]);
    assert!(w.edit_target(p).is_err());
    assert_eq!(w.edit_confirm_target(p), Ok(id));
    edit(&mut w, p, id, 216, tile);
    assert_eq!(w.pieces[&id].option, 0);
    // not someone else's piece
    let (mut w, p, id) = ahead(Ramp);
    edit(&mut w, p, id, 1057, Vec3::new(45.0, 1.75, -50.0));
    w.pieces.get_mut(&id).unwrap().creator = p + 1;
    w.step(&[aim_input(&w, p, tile)]);
    assert!(w.edit_confirm_target(p).is_err());
}
