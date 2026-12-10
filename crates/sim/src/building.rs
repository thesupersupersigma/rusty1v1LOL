//! Build pieces on the 5 m x 3.5 m lattice (`docs/map/building.md`): facing quantisation, snap
//! formulas, slot identity, the colliders of every shape (with doors), support and collapse.
//!
//! The original aims every preview with Unity raycasts against "virtual plane" helpers and falls
//! back through a cascade of alternatives (`building.md` §4). The sim keeps the planes and the snap
//! formulas exactly, and replaces the cascade with one fallback slot in front of the player
//! (`docs/port/sim.md` "Building").
use glam::{Mat3, Quat, Vec3};
use rusty1v1_data::building::{
    BoxShape, BuildPieceDef, BuildingConstants, BuildingType, ColliderShape,
};

use crate::collide::{Obb, Solid, TriMesh};
use crate::world::{EntityId, Hasher, PieceId};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// Door options: the panel's swing about its hinge, degrees about +Y; 0 is closed.
    pub door_deg: f32,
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
        h.f32(self.door_deg);
    }
}

/// The creator of a scene build (`RegisterSceneBuilding` initializes it with `creatorId` -1,
/// `BuildingNetworkController.cs:303`): nobody's, so nobody edits it.
pub const SCENE: EntityId = EntityId::MAX;

impl Piece {
    /// A scene build ([`ScenePiece`]); its id is its index in `MapLayout::scene_builds`.
    pub fn is_scene(&self) -> bool {
        self.creator == SCENE
    }
}

/// A scene-placed building (`Building` with `IsSceneBuilding`, `docs/map/building.md` §3.3) as the sim keeps
/// it: its own colliders from the scene (not a prefab shape), and whether they hold it up.
#[derive(Debug, Clone, PartialEq)]
pub struct ScenePiece {
    pub shape: Shape,
    /// One of its colliders is on layer `Ground` or `InvisibleWall`: `IsTouchingAnything` always finds it,
    /// because `GetCollidingNeighbors` skips only colliders on the building's own GameObject
    /// (`BuildingManager.cs:254`) and a scene build's are on its children (LongTutorial's house walls).
    pub grounded: bool,
}

/// The scene builds of a map, in order: their pieces as they start (`Health = MaxHealth`,
/// `AwakeInternal`, `Building.cs:273`; `placeAtStart` false, so no initial-health regen) and their shapes.
pub fn scene_pieces(map: &rusty1v1_data::map::MapLayout) -> (Vec<Piece>, Vec<ScenePiece>) {
    let mut solids: Vec<Vec<PieceSolid>> = vec![Vec::new(); map.scene_builds.len()];
    for (build, solid) in crate::collide::map_solids(map, |_, b| b.is_some()) {
        if let Some(i) = build {
            // Shots and pickaxes hit them, as every map solid (`Building.TakeHit` through the hit collider's
            // `Building` parent).
            solids[i as usize].push(PieceSolid {
                solid,
                blocks_shots: true,
                door: false,
            });
        }
    }
    let ground_layer = |l: &str| l == "Ground" || l == "InvisibleWall";
    let mut grounded = vec![false; map.scene_builds.len()];
    let layers = map
        .colliders
        .iter()
        .filter(|c| !c.is_trigger)
        .map(|c| (c.build, &c.layer))
        .chain(
            map.meshes
                .iter()
                .filter(|m| !m.is_trigger)
                .map(|m| (m.build, &m.layer)),
        )
        .chain(
            map.capsules
                .iter()
                .filter(|c| !c.is_trigger)
                .map(|c| (c.build, &c.layer)),
        );
    for (b, l) in layers {
        if let Some(b) = b.filter(|_| ground_layer(l)) {
            grounded[b as usize] = true;
        }
    }
    let pieces = map
        .scene_builds
        .iter()
        .enumerate()
        .map(|(i, b)| Piece {
            id: i as PieceId,
            kind: b.kind,
            pos: b.position,
            yaw_deg: crate::world::yaw_of(b.rotation)
                .to_degrees()
                .rem_euclid(360.0),
            creator: SCENE,
            health: b.max_health,
            max_health: b.max_health,
            mask: 0,
            option: 0,
            created: 0,
            collapse_ticks: None,
            door_deg: 0.0,
        })
        .collect();
    let shapes = solids
        .into_iter()
        .zip(grounded)
        .map(|(solids, grounded)| {
            let aabb = solids
                .iter()
                .map(|s| s.solid.aabb())
                .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), (a, b)| {
                    (lo.min(a), hi.max(b))
                });
            ScenePiece {
                shape: Shape {
                    solids,
                    aabb,
                    edit_box: None,
                },
                grounded,
            }
        })
        .collect();
    (pieces, shapes)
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
    let a = crate::math::atan2(forward.x, -forward.z)
        .to_degrees()
        .rem_euclid(360.0); // Unity yaw, clockwise from +Z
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
    let (s, c) = crate::math::sin_cos(r);
    let d = Vec3::new(s, 0.0, -c); // Unity (sin, 0, cos) mirrored in Z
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
/// solid or not; a ramp's 8 tiles in `RampEdit` order.
pub fn tiles(c: &BuildingConstants, def: &BuildPieceDef, p: &Piece) -> Vec<Obb> {
    let rot = Quat::from_rotation_y(p.yaw_deg.to_radians());
    let (s, h) = (c.size_x, c.size_y);
    let slab = 0.05; // half of the 0.1 m floor slab (`Floor` box 5 x 0.1 x 5)
    let side = match p.kind {
        BuildingType::Wall => 3u32,
        BuildingType::Floor | BuildingType::Roof => 2,
        // `Ramp.prefab` `EditLayout`: a flat 3 x 3 grid 1.5 m below the pivot without its centre,
        // tiles 1.55 m apart, 1.8 m wide (corners) or 1.2 m (the arrow tiles' short side), 0.1 thick.
        BuildingType::Ramp => {
            let half = |i: f32| if i == 1.0 { 0.6 } else { 0.9 };
            return (0..9u8)
                .filter(|&g| g != 4)
                .map(|g| {
                    let (row, col) = (f32::from(g / 3), f32::from(g % 3));
                    let local = Vec3::new((col - 1.0) * 1.55, -1.5, (row - 1.0) * 1.55);
                    Obb::new(
                        p.pos + rot * local,
                        Vec3::new(half(col), slab, half(row)),
                        rot,
                    )
                })
                .collect();
        }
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

/// One solid collider of a placed piece.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceSolid {
    pub solid: Solid,
    /// `false`: on layer `BuildingEdit`, which only players collide with.
    pub blocks_shots: bool,
    /// The door panel (`TouchDoor`).
    pub door: bool,
}

/// The colliders of a piece in its current shape and door state, world space.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub solids: Vec<PieceSolid>,
    /// Bounds of all solids.
    pub aabb: (Vec3, Vec3),
    /// The box on layer `BuildingEdit` covering the whole piece (walls, floors): a trigger the
    /// edit ray hits when it passes every solid collider.
    pub edit_box: Option<Obb>,
}

/// The option node of a shape: where its local space is in the world. `SetShapeState` replaces
/// the authored rotation and scale with the edit pattern's.
#[derive(Debug, Clone, Copy)]
pub struct OptionNode {
    pub option: usize,
    origin: Vec3,
    /// World rotation of the node (yaw only).
    pub rot: Quat,
    pub scale: Vec3,
}

impl OptionNode {
    pub fn of(def: &BuildPieceDef, p: &Piece) -> Option<Self> {
        let pattern = def.edit_patterns.iter().find(|e| e.mask == p.mask);
        let option = pattern.map_or(0, |e| usize::from(e.option));
        let o = def.options.get(option)?;
        let piece = Quat::from_rotation_y(p.yaw_deg.to_radians());
        let local = pattern.map_or(o.local_rot, |e| {
            Quat::from_rotation_y(e.rotation_y_deg.to_radians())
        });
        Some(Self {
            option,
            origin: p.pos + piece * o.local_pos,
            rot: piece * local,
            scale: pattern.map_or(Vec3::ONE, |e| e.scale),
        })
    }

    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// A point of the node's local space in the world.
    pub fn point(&self, v: Vec3) -> Vec3 {
        self.origin + self.rot * (self.scale * v)
    }

    /// A box of the node's local space in the world. Mirrored and axis-aligned scales keep it a
    /// box (every scaled prefab collider is aligned with its node).
    fn cuboid(&self, b: &BoxShape) -> Obb {
        let axes = [
            Vec3::X * b.half_extents.x,
            Vec3::Y * b.half_extents.y,
            Vec3::Z * b.half_extents.z,
        ]
        .map(|a| self.rot * (self.scale * (b.rotation * a)));
        let half = Vec3::new(axes[0].length(), axes[1].length(), axes[2].length());
        let [x, y, mut z] = axes.map(Vec3::normalize);
        if x.cross(y).dot(z) < 0.0 {
            z = -z; // a box is symmetric
        }
        let rot = Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize();
        Obb::new(self.point(b.center), half, rot)
    }

    fn solid(&self, shape: &ColliderShape) -> Solid {
        match shape {
            ColliderShape::Cuboid(b) => Solid::Box(self.cuboid(b)),
            ColliderShape::Mesh(m) => {
                let flip = self.scale.x * self.scale.y * self.scale.z < 0.0;
                Solid::Mesh(TriMesh::new(
                    m.triangles
                        .iter()
                        .map(|t| {
                            let [a, b, c] = t.map(|i| self.point(m.vertices[usize::from(i)]));
                            if flip {
                                [a, c, b]
                            } else {
                                [a, b, c]
                            }
                        })
                        .collect(),
                ))
            }
        }
    }
}

/// The colliders of a piece: those of its shape option (`building.md` §3.1, prefab colliders),
/// plus the door panel, turned about its hinge by `door_deg`.
pub fn shape(def: &BuildPieceDef, p: &Piece) -> Shape {
    let piece = Quat::from_rotation_y(p.yaw_deg.to_radians());
    let edit_box = def
        .edit_box
        .map(|b| Obb::new(p.pos + piece * b.center, b.half_extents, piece * b.rotation));
    let mut solids = Vec::new();
    if let Some((node, o)) = OptionNode::of(def, p).map(|n| (n, &def.options[n.option])) {
        solids.extend(o.colliders.iter().map(|c| PieceSolid {
            solid: node.solid(&c.shape),
            blocks_shots: c.blocks_shots,
            door: false,
        }));
        if let Some(d) = &o.door {
            let mut panel = node.cuboid(&d.panel);
            if p.door_deg != 0.0 {
                let turn = Quat::from_rotation_y(p.door_deg.to_radians());
                let hinge = node.point(d.pivot);
                panel.center = hinge + turn * (panel.center - hinge);
                panel.rot = turn * panel.rot;
            }
            solids.push(PieceSolid {
                solid: Solid::Box(panel),
                blocks_shots: true,
                door: true,
            });
        }
    }
    let aabb = solids
        .iter()
        .map(|s| s.solid.aabb())
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), (a, b)| {
            (lo.min(a), hi.max(b))
        });
    Shape {
        solids,
        aabb,
        edit_box,
    }
}

/// World bounds of the full shape (support/adjacency tests use the full piece, like the
/// prefab-level intersection points mostly do).
pub fn bounds(def: &BuildPieceDef, kind: BuildingType, pos: Vec3, yaw_deg: f32) -> (Vec3, Vec3) {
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
        door_deg: 0.0,
    };
    shape(def, &full).aabb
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

/// What RMB (`ResetEdit`) turns a ramp of `mask` into: the full ramp along the current shape's
/// rotation (`DirectionalEditableBuilding.ResetToggling`, `DirectionalEditableBuilding.cs:394-413`);
/// other pieces: the full shape.
pub fn reset_mask(def: &BuildPieceDef, mask: u32) -> u32 {
    if def.building_type != BuildingType::Ramp {
        return full_mask(def);
    }
    let rot = def.edit_patterns.iter().find(|e| e.mask == mask);
    let rot = rot.map_or(0.0, |e| e.rotation_y_deg);
    def.edit_patterns
        .iter()
        .find(|e| e.option == 0 && e.rotation_y_deg == rot)
        .map_or(full_mask(def), |e| e.mask)
}

/// A ramp edit tile's arrow (`ToggleDirection`); the corner tiles have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    None,
    Empty,
    Left,
    Right,
    Up,
    Down,
}

/// The arrow tiles (TC, ML, MR, BC) among the 8, in mask order (`mask_slots`).
const ARROW_TILES: [usize; 4] = [1, 3, 4, 6];

/// Ramp tile picking, a port of `DirectionalEditableBuilding.cs` (`HandleToggle` 157-270,
/// `GetStateByToggled` 274-310, `FinishToggling` 361-377). Tiles are row-major over the 3 x 3 grid
/// without its centre: TL TC TR ML MR BL BC BR (`building::tiles`). Press a corner and drag
/// through the next corners for a half, L or U ramp (2, 3, 4 corners); press an arrow tile and
/// drag onto any other tile for a full ramp across it. Releasing after one tile undoes the drag.
#[derive(Debug, Clone, PartialEq)]
pub struct RampEdit {
    pub on: [bool; 8],
    pub dir: [Arrow; 8],
    saved: ([bool; 8], [Arrow; 8]),
    first: usize,
    last: usize,
    count: u32,
    avail: Vec<usize>,
}

impl RampEdit {
    /// The tiles of a ramp of shape `mask` (as the last confirmed edit left them).
    pub fn new(mask: u32) -> Self {
        let mut e = Self {
            on: [false; 8],
            dir: [Arrow::None; 8],
            saved: ([false; 8], [Arrow::None; 8]),
            first: 0,
            last: 0,
            count: 0,
            avail: Vec::new(),
        };
        for (k, &t) in ARROW_TILES.iter().enumerate() {
            let v = mask >> (3 * (3 - k)) & 7;
            e.dir[t] = [
                Arrow::Empty,
                Arrow::Left,
                Arrow::Right,
                Arrow::Up,
                Arrow::Down,
            ][(v as usize).min(4)];
            e.on[t] = v != 0;
        }
        for c in [0, 2, 5, 7] {
            e.on[c] = [Arrow::Left, Arrow::Right, Arrow::Up, Arrow::Down]
                .into_iter()
                .any(|d| e.arrow(c, d, Arrow::None).is_some_and(|a| e.on[a]));
        }
        // a full ramp (two opposite arrows): every tile on, as `ResetToggling` leaves it
        let arrows = ARROW_TILES.iter().filter(|&&t| e.on[t]).count();
        if arrows == 2 && ((e.on[1] && e.on[6]) || (e.on[3] && e.on[4])) {
            e.on = [true; 8];
        }
        e.saved = (e.on, e.dir);
        e
    }

    /// The edit mask of the tiles (`GetStateByToggled`): 3 bits per arrow tile.
    pub fn mask(&self) -> u32 {
        ARROW_TILES.iter().fold(0, |m, &t| {
            let v = match (self.on[t], self.dir[t]) {
                (true, Arrow::Left) => 1,
                (true, Arrow::Right) => 2,
                (true, Arrow::Up) => 3,
                (true, Arrow::Down) => 4,
                _ => 0,
            };
            m << 3 | v
        })
    }

    fn is_arrow(&self, t: usize) -> bool {
        self.dir[t] != Arrow::None
    }

    /// `GetByAdd`: the tile `rows`/`cols` away from `t`, if inside the grid and not the centre.
    fn by_add(t: usize, rows: i32, cols: i32) -> Option<usize> {
        let g = if t >= 4 { t + 1 } else { t } as i32;
        let (r, c) = (g / 3 + rows, g % 3 + cols);
        let n = r * 3 + c;
        ((0..3).contains(&r) && (0..3).contains(&c) && n != 4)
            .then(|| (n - i32::from(n > 4)) as usize)
    }

    fn step(d: Arrow) -> (i32, i32) {
        match d {
            Arrow::Left => (0, -1),
            Arrow::Right => (0, 1),
            Arrow::Up => (-1, 0),
            Arrow::Down => (1, 0),
            _ => (0, 0),
        }
    }

    /// `GetNonArrow`: the next corner along `d` (two tiles from a corner, one from an arrow).
    fn non_arrow(&self, t: usize, d: Arrow) -> Option<usize> {
        let (r, c) = Self::step(d);
        let k = if self.is_arrow(t) { 1 } else { 2 };
        Self::by_add(t, r * k, c * k)
    }

    /// `GetArrow`: the tile one step along `d1` (and `d2`).
    fn arrow(&self, t: usize, d1: Arrow, d2: Arrow) -> Option<usize> {
        let ((r1, c1), (r2, c2)) = (Self::step(d1), Self::step(d2));
        Self::by_add(t, r1 + r2, c1 + c2)
    }

    /// `UpdateAvailableArrows`: the arrows a drag from corner `t` may take point their way.
    fn update_avail(&mut self, t: usize) {
        self.avail.clear();
        for d in [Arrow::Left, Arrow::Right, Arrow::Up, Arrow::Down] {
            let Some(a) = self.arrow(t, d, Arrow::None).filter(|&a| !self.on[a]) else {
                continue;
            };
            if self.non_arrow(a, d).is_some_and(|n| !self.on[n]) {
                self.avail.push(a);
                self.dir[a] = d;
            }
        }
    }

    /// The pointer is (still) on tile `part` with the place button held (`HandleToggle`).
    pub fn toggle(&mut self, part: usize) {
        use Arrow::*;
        if self.count == 0 {
            self.on = [false; 8];
            for d in self.dir.iter_mut().filter(|d| **d != None) {
                *d = Empty;
            }
            self.on[part] = true;
            self.count = 1;
            (self.first, self.last) = (part, part);
            if !self.is_arrow(part) {
                self.update_avail(part);
                return;
            }
            let corners = |a, b| Some((self.non_arrow(part, a)?, self.non_arrow(part, b)?));
            if let Some((a, b)) = corners(Left, Right).or_else(|| corners(Up, Down)) {
                self.on[a] = !self.on[a];
                self.on[b] = !self.on[b];
            }
            let arrows = |a, b, c, d| Some((self.arrow(part, a, b)?, self.arrow(part, c, d)?));
            let pair = [
                (arrows(Left, Down, Left, Up), Left),
                (arrows(Right, Down, Right, Up), Right),
                (arrows(Left, Up, Right, Up), Up),
                (arrows(Left, Down, Right, Down), Down),
            ]
            .into_iter()
            .find_map(|(p, d)| Some((p?, d)));
            if let Some(((a, b), d)) = pair {
                self.dir[a] = d;
                self.dir[b] = d;
            }
        } else if self.on[part] {
        } else if !self.is_arrow(self.first) {
            let via = [Left, Right, Up, Down]
                .into_iter()
                .find(|&d| self.non_arrow(self.last, d) == Some(part))
                .and_then(|d| self.arrow(self.last, d, None));
            let Some(via) = via else {
                return;
            };
            self.on[part] = true;
            self.count += 1;
            self.last = part;
            self.on[via] = !self.on[via];
            for &a in self.avail.iter().filter(|&&a| a != via) {
                self.dir[a] = Empty;
            }
            self.update_avail(part);
        } else {
            self.count += 1;
            self.last = part;
            self.on = [true; 8];
        }
    }

    /// The place button went up (`FinishToggling`): keep a drag over two tiles or more, undo one
    /// that touched a single tile.
    pub fn finish(&mut self) {
        if self.count > 1 {
            for &a in &self.avail {
                self.dir[a] = Arrow::Empty;
            }
            self.saved = (self.on, self.dir);
        } else {
            (self.on, self.dir) = self.saved;
        }
        self.count = 0;
        self.avail.clear();
    }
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
