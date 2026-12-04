//! Build pieces on the 5 m x 3.5 m lattice (`docs/map/building.md`): facing quantisation, snap
//! formulas, slot identity, colliders (also for edited shapes), support and collapse.
//!
//! The original aims every preview with Unity raycasts against "virtual plane" helpers and falls
//! back through a cascade of alternatives (`building.md` §4). The sim keeps the planes and the snap
//! formulas exactly, and replaces the cascade with one fallback slot in front of the player
//! (`docs/port/sim.md` "Building").
use glam::{Quat, Vec3};
use rusty1v1_data::building::{BuildPieceDef, BuildingConstants, BuildingType};

use crate::collide::Obb;
use crate::world::{EntityId, Hasher, PieceId};

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub id: PieceId,
    pub kind: BuildingType,
    /// Pivot (grid slot position), Bevy space.
    pub pos: Vec3,
    /// Yaw in degrees, Bevy convention (0 faces -Z); 0/90/180/270 (+ the ramp's Rotate turns).
    pub yaw_deg: f32,
    pub creator: EntityId,
    pub health: i32,
    pub max_health: i32,
    /// Current edit mask (see `BuildPieceDef::mask_slots`) and the shape option it selects.
    pub mask: u32,
    pub option: u8,
    /// Tick the piece was created (`TimeCreated`: the older piece wins a slot).
    pub created: u64,
    /// Ticks until an unsupported piece collapses (`neighborsTimeToDie`).
    pub collapse_ticks: Option<u32>,
}

impl Piece {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.id as u64);
        h.u64(kind_index(self.kind) as u64);
        h.vec3(self.pos);
        h.f32(self.yaw_deg);
        h.u64(self.creator as u64);
        h.u64(self.health as u64);
        h.u64(self.mask as u64);
        h.u64(self.option as u64);
        h.u64(self.created);
        h.u64(self.collapse_ticks.map_or(u64::MAX, |t| t as u64));
    }
}

/// `BuildingType` as its Unity value.
pub fn kind_index(k: BuildingType) -> i32 {
    match k {
        BuildingType::Wall => 0,
        BuildingType::Floor => 1,
        BuildingType::Ramp => 2,
        BuildingType::Roof => 3,
        BuildingType::Unknown(v) => v,
    }
}

/// `Mathf.Round`: half to even.
fn round(x: f32) -> f32 {
    x.round_ties_even()
}

/// `BuildingUtils.GetAngles` (`building.md` §4): the look yaw quantised to the four grid
/// directions. Returns (unit direction, Bevy yaw degrees). The Unity rule is applied to the
/// Unity-space yaw (Z mirrored, `docs/port/coordinates.md`) so the boundary cases match.
pub fn facing(forward: Vec3) -> (Vec3, f32) {
    let a = forward.x.atan2(-forward.z).to_degrees().rem_euclid(360.0); // Unity yaw, clockwise from +Z
    let unity_yaw = if a > 315.0 || a <= 45.0 {
        0.0
    } else if a <= 135.0 {
        90.0
    } else if a <= 225.0 {
        180.0
    } else {
        270.0
    };
    let r = (unity_yaw as f32).to_radians();
    let d = Vec3::new(r.sin(), 0.0, -r.cos()); // Unity (sin, 0, cos) mirrored in Z
    let d = Vec3::new(round(d.x), 0.0, round(d.z));
    (d, (-unity_yaw as f32).rem_euclid(360.0) + 0.0)
}

/// Grid-aligned position of `p` (`gridAligned` in `building.md` §4).
pub fn grid_aligned(c: &BuildingConstants, p: Vec3) -> Vec3 {
    Vec3::new(
        round(p.x / c.size_x) * c.size_x,
        round(p.y / c.size_y) * c.size_y,
        round(p.z / c.size_x) * c.size_x,
    )
}

/// Snap formulas (`WallManager` / `FloorManager` / `RampManager`, `building.md` §4) from an aim
/// point `h` and facing `d`. Walls sit on cell edges along the facing axis.
pub fn snap(c: &BuildingConstants, def: &BuildPieceDef, h: Vec3, d: Vec3) -> Vec3 {
    let (s, hh, off) = (c.size_x, c.size_y, def.grid_y_offset);
    let y = round((h.y - off) / hh) * hh + off;
    if def.building_type == BuildingType::Wall {
        let x = round((h.x - d.x * s / 2.0) / s) * s + d.x * s / 2.0;
        let z = round((h.z - d.z * s / 2.0) / s) * s + d.z * s / 2.0;
        Vec3::new(x, y, z)
    } else {
        Vec3::new(round(h.x / s) * s, y, round(h.z / s) * s)
    }
}

/// Where the view ray from `origin` along `look` meets the type's virtual plane
/// (`CreatePlaneWall/FloorBottom/FloorTop/Ramp`): walls: vertical plane through
/// `gridAligned(feet) + d*S/2`; floors/roofs: the storey at the feet (looking down; one lower if
/// that is above the player's `centre_y`) or the one above `gridAligned(feet)` (looking up);
/// ramps: a plane through the wall edge rising along `d` by one storey per cell (35 deg).
/// `None` if the ray misses within `max`.
#[allow(clippy::too_many_arguments)]
pub fn aim_point(
    c: &BuildingConstants,
    kind: BuildingType,
    feet: Vec3,
    centre_y: f32,
    origin: Vec3,
    look: Vec3,
    d: Vec3,
    max: f32,
) -> Option<Vec3> {
    let g = grid_aligned(c, feet);
    let edge = g + d * c.size_x / 2.0;
    let (point, normal) = match kind {
        BuildingType::Wall => (edge, d),
        BuildingType::Ramp => (edge, (Vec3::Y * c.size_x - d * c.size_y).normalize()),
        _ => {
            let y = if look.y > 0.0 {
                g.y + c.size_y
            } else if g.y > centre_y {
                g.y - c.size_y
            } else {
                g.y
            };
            (Vec3::new(g.x, y, g.z), Vec3::Y)
        }
    };
    let den = look.dot(normal);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (point - origin).dot(normal) / den;
    (t >= 0.0 && t <= max).then(|| origin + look * t)
}

/// Fallback slot aim point when the plane hit is unusable: the cell in front of the player, on
/// the current storey (walls: its front edge).
pub fn fallback_point(c: &BuildingConstants, kind: BuildingType, feet: Vec3, d: Vec3) -> Vec3 {
    let g = grid_aligned(c, feet);
    match kind {
        BuildingType::Wall => g + d * c.size_x / 2.0 + Vec3::Y * c.size_y / 2.0,
        BuildingType::Ramp => g + d * c.size_x + Vec3::Y * c.size_y / 2.0,
        _ => g + d * c.size_x,
    }
}

/// Slot identity: type + lattice position in half-cells (`BuildingNetworkController._buildingsGrid`
/// keys are the exact positions; `building.md` §4 last bullet).
pub fn slot_key(c: &BuildingConstants, kind: BuildingType, pos: Vec3) -> (i32, i32, i32, i32) {
    let h = |v: f32, s: f32| (v * 2.0 / s).round() as i32;
    (
        kind_index(kind),
        h(pos.x, c.size_x),
        h(pos.y, c.size_y),
        h(pos.z, c.size_x),
    )
}

/// Same slot, or the Roof/Ramp pair rule: a roof at `y` conflicts with a ramp at `y + H/2`.
pub fn conflicts(c: &BuildingConstants, a: (BuildingType, Vec3), b: (BuildingType, Vec3)) -> bool {
    if slot_key(c, a.0, a.1) == slot_key(c, b.0, b.1) {
        return true;
    }
    let pair = |roof: Vec3, ramp: Vec3| {
        slot_key(c, BuildingType::Roof, roof + Vec3::Y * c.size_y / 2.0)
            == slot_key(c, BuildingType::Roof, ramp)
    };
    match (a.0, b.0) {
        (BuildingType::Roof, BuildingType::Ramp) => pair(a.1, b.1),
        (BuildingType::Ramp, BuildingType::Roof) => pair(b.1, a.1),
        _ => false,
    }
}

/// The edit tiles of a wall (3 x 3) or a floor/roof (2 x 2) as boxes, in `mask_slots` order,
/// solid or not. Ramps have arrow tiles instead and return none.
pub fn tiles(c: &BuildingConstants, def: &BuildPieceDef, p: &Piece) -> Vec<Obb> {
    let rot = Quat::from_rotation_y(p.yaw_deg.to_radians());
    let (s, h) = (c.size_x, c.size_y);
    let slab = 0.05; // half of the 0.1 m floor slab (`Floor` box 5 x 0.1 x 5)
    let side = match p.kind {
        BuildingType::Wall => 3u32,
        BuildingType::Floor | BuildingType::Roof => 2,
        _ => return Vec::new(),
    };
    (0..side * side)
        .map(|i| {
            let (row, col) = ((i / side) as f32, (i % side) as f32);
            if p.kind == BuildingType::Wall {
                let local = Vec3::new((col - 1.0) * s / 3.0, (1.0 - row) * h / 3.0, 0.0);
                Obb::new(
                    p.pos + rot * local,
                    Vec3::new(s / 6.0, h / 6.0, def.size.z / 2.0),
                    rot,
                )
            } else {
                let local = Vec3::new((col - 0.5) * s / 2.0, slab, (row - 0.5) * s / 2.0);
                Obb::new(p.pos + rot * local, Vec3::new(s / 4.0, slab, s / 4.0), rot)
            }
        })
        .collect()
}

/// Solid colliders of a piece in its current shape. Full shapes: wall = 5 x 3.5 x thickness slab;
/// floor and roof = 5 x 0.1 x 5 slab on the pivot ((inferred) for the roof: the pyramid mesh
/// collider is not in the pack); ramp = 0.2 m slab tilted 35 deg through the cell centre (its edit
/// box, `building.md` §3.1). Edited walls and floors keep one box per solid tile of the mask
/// (3 x 3 / 2 x 2), which approximates each option's mesh; edited ramps and roofs keep the full
/// collider (inferred).
pub fn colliders(c: &BuildingConstants, def: &BuildPieceDef, p: &Piece) -> Vec<Obb> {
    let rot = Quat::from_rotation_y(p.yaw_deg.to_radians());
    let (s, h) = (c.size_x, c.size_y);
    let slab = 0.05;
    let n = def.mask_slots.len() as u32;
    let bit = |i: u32| p.mask >> (n - 1 - i) & 1 == 1;
    match p.kind {
        BuildingType::Wall | BuildingType::Floor => tiles(c, def, p)
            .into_iter()
            .zip(0..)
            .filter(|&(_, i)| bit(i))
            .map(|(b, _)| b)
            .collect(),
        BuildingType::Ramp => {
            let tilt = Quat::from_rotation_x(h.atan2(s));
            vec![Obb::new(
                p.pos,
                Vec3::new(s / 2.0, 0.1, (s * s + h * h).sqrt() / 2.0),
                rot * tilt,
            )]
        }
        _ => vec![Obb::new(
            p.pos + Vec3::Y * slab,
            Vec3::new(s / 2.0, slab, s / 2.0),
            Quat::IDENTITY,
        )],
    }
}

/// World bounds of the full shape (support/adjacency tests use the full piece, like the
/// prefab-level intersection points mostly do).
pub fn bounds(
    c: &BuildingConstants,
    def: &BuildPieceDef,
    kind: BuildingType,
    pos: Vec3,
    yaw_deg: f32,
) -> (Vec3, Vec3) {
    let full = Piece {
        id: 0,
        kind,
        pos,
        yaw_deg,
        creator: 0,
        health: 0,
        max_health: 0,
        mask: u32::MAX,
        option: 0,
        created: 0,
        collapse_ticks: None,
    };
    colliders(c, def, &full)
        .iter()
        .map(Obb::aabb)
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), (a, b)| {
            (lo.min(a), hi.max(b))
        })
}

/// Two bounds share an edge or face: they touch within `eps` and the contact is at least
/// `min_len` long on some axis (a corner-to-corner touch does not count). The sim's stand-in for
/// the original's probe spheres at `IntersectionPoints` (`GetCollidingNeighbors`, r 0.2/0.47,
/// which sit on edge midpoints and near corners): (inferred) equivalence.
pub fn touching(a: (Vec3, Vec3), b: (Vec3, Vec3), eps: f32, min_len: f32) -> bool {
    let overlap = a.1.min(b.1) - a.0.max(b.0);
    overlap.cmpge(Vec3::splat(-eps)).all() && overlap.max_element() >= min_len
}

/// The full-shape mask (option 0, no rotation) of a piece type.
pub fn full_mask(def: &BuildPieceDef) -> u32 {
    def.edit_patterns
        .iter()
        .find(|e| e.option == 0 && e.rotation_y_deg == 0.0)
        .map_or(u32::MAX, |e| e.mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facing_quadrants() {
        // Bevy forward -Z = Unity +Z = yaw 0; +X = Unity yaw 90 -> Bevy yaw 270
        assert_eq!(facing(Vec3::NEG_Z), (Vec3::NEG_Z, 0.0));
        assert_eq!(facing(Vec3::X), (Vec3::X, 270.0));
        assert_eq!(facing(Vec3::Z), (Vec3::Z, 180.0));
        assert_eq!(facing(Vec3::NEG_X), (Vec3::NEG_X, 90.0));
        // exactly 45 deg (Unity) belongs to +Z: `a <= 45`
        assert_eq!(facing(Vec3::new(1.0, 0.0, -1.0)).0, Vec3::NEG_Z);
    }
}
