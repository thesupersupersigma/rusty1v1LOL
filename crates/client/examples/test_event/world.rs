//! The test event's world (our own, made here): a flat plane, a ramp, steps for a 0.45 m step height, a field of
//! boxes and a hill of small triangle-mesh tiles: a few thousand solids in switchable groups. Shared by the example
//! and `tests/test_event.rs`.
use bevy::math::{Quat, Vec3};
use rusty1v1_sim::collide::{Obb, Solid, TriMesh};
use rusty1v1_sim::{GroupId, WorldSetup};

/// The plane, the ramp and the steps.
pub const BASE: GroupId = 0;
/// The field of boxes.
pub const FIELD: GroupId = 1;
/// The hill of mesh tiles.
pub const HILL: GroupId = 2;

pub const STEP_HEIGHT: f32 = 0.45;
/// Each step's rise: under the step height.
pub const RISE: f32 = 0.4;
pub const SPAWN: Vec3 = Vec3::new(0.0, 0.5, 0.0);
/// The steps run along -Z from here, the first one's near edge.
pub const STEPS_AT: Vec3 = Vec3::new(0.0, 0.0, -4.0);
pub const STEPS: usize = 6;
/// The field's boxes: a grid of `FIELD_SIDE` x `FIELD_SIDE` 1 m boxes every 2 m from `FIELD_AT`.
pub const FIELD_AT: Vec3 = Vec3::new(40.0, 0.0, 40.0);
pub const FIELD_SIDE: usize = 50;
/// The hill: `HILL_SIDE` x `HILL_SIDE` tiles of 1 m from `HILL_AT`, each two triangles.
pub const HILL_AT: Vec3 = Vec3::new(-100.0, 0.0, 40.0);
pub const HILL_SIDE: usize = 30;

/// The hill's height at `(x, z)` (metres, from `HILL_AT`): a gentle dome, at most 3 m.
pub fn hill_height(x: f32, z: f32) -> f32 {
    let c = HILL_SIDE as f32 / 2.0;
    let d = ((x - c).powi(2) + (z - c).powi(2)).sqrt() / c;
    0.05 + 3.0 * (1.0 - d.min(1.0)).powi(2)
}

/// One tile of the hill: two triangles, front faces up.
pub fn hill_tile(i: usize, j: usize) -> [[Vec3; 3]; 2] {
    let p = |x: usize, z: usize| {
        let (x, z) = (x as f32, z as f32);
        HILL_AT + Vec3::new(x, hill_height(x, z), z)
    };
    let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
    // Counter-clockwise seen from above (+Y): a, d, c and a, c, b.
    [[a, d, c], [a, c, b]]
}

/// Every solid: (group, solid, what it looks like: a box's centre, half size and turn).
pub fn solids() -> Vec<(GroupId, Solid)> {
    let boxed = |c: Vec3, half: Vec3, rot: Quat| Solid::Box(Obb::new(c, half, rot));
    let mut v = vec![
        // The plane: 400 m square, its top at y = 0.
        (
            BASE,
            boxed(
                Vec3::new(0.0, -0.5, 0.0),
                Vec3::new(200.0, 0.5, 200.0),
                Quat::IDENTITY,
            ),
        ),
        // A 20 degree ramp to the east, 10 m long.
        (
            BASE,
            boxed(
                Vec3::new(10.0, 1.0, 0.0),
                Vec3::new(5.0, 0.2, 2.0),
                Quat::from_rotation_z(20f32.to_radians()),
            ),
        ),
    ];
    for k in 0..STEPS {
        let top = RISE * (k + 1) as f32;
        let c = STEPS_AT + Vec3::new(0.0, top / 2.0, -(k as f32 + 0.5));
        v.push((
            BASE,
            boxed(c, Vec3::new(1.5, top / 2.0, 0.5), Quat::IDENTITY),
        ));
    }
    for i in 0..FIELD_SIDE {
        for j in 0..FIELD_SIDE {
            let c = FIELD_AT + Vec3::new(2.0 * i as f32, 0.5, 2.0 * j as f32);
            v.push((FIELD, boxed(c, Vec3::splat(0.5), Quat::IDENTITY)));
        }
    }
    for i in 0..HILL_SIDE {
        for j in 0..HILL_SIDE {
            v.push((HILL, Solid::Mesh(TriMesh::new(hill_tile(i, j).to_vec()))));
        }
    }
    v
}

/// The test event's `ExternalMode::world`.
pub fn world(s: &mut WorldSetup) {
    s.solids = solids();
    s.spawns = vec![(SPAWN, 0.0)];
    s.step_height = Some(STEP_HEIGHT);
}
