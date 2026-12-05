//! `building.ron`: build pieces (wall/floor/ramp/roof), their edit shapes, probe points,
//! the build grid and the player-side building tunables. See `docs/map/building.md`.
//!
//! Sources (Task 01, `ignored/re/building/`): `pieces.csv`, `piece_options.csv`,
//! `edit_patterns.csv`, `intersection_points.csv`, `constants.csv`, `prefab_*.json`.
//! Per-weapon damage to buildings lives in the combat tables; non-buildable volumes are
//! scene data (`maps/*.ron`).
//!
//! Coordinates: every position/rotation here is piece-local and already converted from
//! Unity to Bevy with [`crate::coords`] (Z mirrored, Unity yaw `+t` becomes `-t`).
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingFile {
    /// Grid and player-side tunables (`constants.csv`).
    pub constants: BuildingConstants,
    /// Unity layers used by building, ordered by layer index (`constants.csv`,
    /// `ProjectSettings/TagManager.asset`).
    pub layers: Vec<Layer>,
    /// The four pieces, ordered by `BuildingType` value (= `pieces.csv` row order).
    pub pieces: Vec<BuildPieceDef>,
}

/// `constants.csv`; mostly `PlayerBuildingManager` / `BuildingManager` / `BuildingsSettings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingConstants {
    /// Cell width in x and z, metres (`PlayerBuildingManager.sizeX`, static, not serialized).
    pub size_x: f32,
    /// Storey height, metres (`PlayerBuildingManager.sizeY`, static).
    pub size_y: f32,
    /// `(size_x + size_y) / 2`, the unit of every range factor (`PlayerBuildingManager.sizeXY`, set in `Awake`).
    pub size_xy: f32,
    /// Sphere radius tested against layer `NonBuildable` around a slot: `sizeXY / 3`
    /// (`PlayerBuildingManager`; computed by datagen, `constants.csv` lists it rounded).
    pub non_buildable_overlap_radius: f32,
    /// Probe radius used with edge points (`BuildingManager.GetCollidingNeighbors` default `r`).
    pub neighbor_probe_radius_edges: f32,
    /// Probe radius for non-edge intersection points (`BuildingManager.GetCollidingNeighbors`).
    pub neighbor_probe_radius: f32,
    /// `PlayerBuildingManager.timeBetweenBuilds` as serialized on `PolyPlayer.prefab`: the ACTk
    /// `ObscuredFloat` `fakeValue` (its hidden word does not decode with a plain xor).
    pub time_between_builds_serialized: f32,
    /// `PlayerBuildingManager.timeBetweenBuilds` C# field initialiser.
    pub time_between_builds_code_default: f32,
    /// Which of the two values the sim uses. (inferred) `Serialized`: the fakeValue is
    /// assumed to equal the real value (docs/map/building.md §12 q1, README §6 Building).
    pub time_between_builds_used: BuildRateSource,
    /// `PlayerBuildingManager.neighborsTimeToDie` (prefab; code default 1.0): delay before an
    /// unsupported piece collapses, seconds.
    pub collapse_delay: f32,
    /// `PlayerBuildingManager.animationDuration` (prefab): cosmetic preview slide, seconds.
    pub preview_slide_time: f32,
    /// `PlayerBuildingManager.controllerEditDelay` (prefab), seconds.
    pub controller_edit_delay: f32,
    /// `PlayerBuildingManager.rayCastMaxDistance` (prefab): build/edit ray length, metres.
    pub ray_cast_max_distance: f32,
    /// `BuildingManager.TIME_BETWEEN_ERRORS`: "not enough materials" toast throttle, seconds.
    pub place_failed_toast_interval: f32,
    /// `BuildingsSettings._initialHealthPercentage`: fraction of max health a new piece starts with.
    pub initial_health_fraction: f32,
    /// `BuildingsSettings._initialHealthRegenDuration`, seconds (no effect at fraction 1).
    pub initial_health_regen_duration: f32,
    /// `BuildingsSettings._initialHealthRegenInterval`, seconds.
    pub initial_health_regen_interval: f32,
    /// `BuildsMaterialStatsDatabase._defaultBuildsMaterial`.
    pub default_material: String,
    /// `PlayerBuildingManager.HPMultiplier` prefab default (City Of Gold raises it).
    pub hp_multiplier: f32,
    /// `PlayerBuildingManager` `BuildingAmmo` on `PolyPlayer.prefab` (ACTk `ObscuredInt`, decoded);
    /// replaced by the mode's `StartingBuildingMaterialAmount` when ammo is not unlimited.
    pub prefab_building_ammo: i32,
    /// `BuildingMaterialPickupable.prefab` `_defaultBuildingMaterialAmount` (ObscuredInt fakeValue; code default 250).
    pub material_pickup_amount: i32,
    /// `BuildingMaterialPickupable.prefab` `_pickUpOnTouch`.
    pub material_pickup_on_touch: bool,
    /// `BuildingMaterialPickupable.prefab` `_pickupDelay`, seconds.
    pub material_pickup_delay: f32,
    /// `BuildingMaterialPickupable.prefab` `_pickupAnimationTime`, seconds (cosmetic).
    pub material_pickup_animation_time: f32,
    /// `Building` death fade before `SetActive(false)`, seconds (the kill RPC is sent first).
    pub destroy_fade_time: f32,
    /// `Building` health-bar alpha at full damage / no damage (cosmetic).
    pub health_alpha_min: f32,
    pub health_alpha_max: f32,
    /// `BuildingPart`: delay before a new piece's collider turns solid, seconds.
    pub collider_activate_delay: f32,
    /// `BuildingPart`: required time without player overlap before the collider turns solid, seconds.
    pub collider_no_touch_time: f32,
}

impl BuildingConstants {
    /// `timeBetweenBuilds` the sim applies, per `time_between_builds_used`.
    pub fn time_between_builds(&self) -> f32 {
        match self.time_between_builds_used {
            BuildRateSource::Serialized => self.time_between_builds_serialized,
            BuildRateSource::CodeDefault => self.time_between_builds_code_default,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildRateSource {
    /// `BuildingConstants::time_between_builds_serialized` (prefab fakeValue).
    Serialized,
    /// `BuildingConstants::time_between_builds_code_default`.
    CodeDefault,
}

/// Unity layer (`TagManager.asset`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub index: u8,
}

/// Layer name of the no-build volumes (index 29); the volumes themselves are map data.
pub const NON_BUILDABLE_LAYER: &str = "NonBuildable";

/// `BuildingType` (`ignored/decompiled/1v1/BuildingType.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildingType {
    Wall,
    Floor,
    Ramp,
    Roof,
    /// Any other Unity value, preserved.
    Unknown(i32),
}

impl BuildingType {
    pub fn from_unity(v: i32) -> Self {
        match v {
            0 => Self::Wall,
            1 => Self::Floor,
            2 => Self::Ramp,
            3 => Self::Roof,
            v => Self::Unknown(v),
        }
    }
}

/// One build piece (`pieces.csv`; prefab `Resources/<name>.prefab`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildPieceDef {
    /// Prefab / tag name (`Wall`, `Floor`, `Ramp`, `Roof`).
    pub name: String,
    /// `Building.BuildingType` (`pieces.csv` `BuildingType_enum`).
    pub building_type: BuildingType,
    /// Mesh of the full shape (option 0), `Mesh/<mesh>.asset`.
    pub mesh: String,
    /// Mesh extents x, y, z in metres (`m_LocalAABB`; sizes, so unaffected by the Z mirror).
    pub size: Vec3,
    /// Grid y offset of the pivot: slot y = `size_y * k + grid_y_offset`
    /// (`pieces.csv` `grid_center_y_rule`; `WallManager`/`FloorManager`/`RampManager`).
    pub grid_y_offset: f32,
    /// Layer once placed (`Building.SetBuildingLayer`); while previewing every part is on layer `Building` (14).
    pub layer: u8,
    /// Max health with the default material (`MonoBehaviour/Default_0.asset` `Health`).
    pub health_default: i32,
    /// Max health with the golden material (`MonoBehaviour/Golden.asset` `Health`).
    pub health_golden: i32,
    /// Materials per placed piece (`BuildingManager.AMMO_PER_BUILD`).
    pub cost: i32,
    /// Placement range = factor x `size_xy`, from the player's feet
    /// (`PlayerBuildingManager.{wall,floor,ramp}MaxDistance`; roof placement uses the floor factor).
    pub place_max_dist_factor: f32,
    /// Edit range = factor x `size_xy`, from the player's centre (`PlayerBuildingManager.IsCloseToBuilding`).
    pub edit_max_dist_factor: f32,
    /// Number of edit tiles (`Toggleables`) on the prefab.
    pub edit_tiles: u8,
    /// Slots of the edit mask, slot 0 = highest bits. Names as authored in Unity piece space;
    /// "Left/Right" keep their meaning for a viewer facing the piece's forward, since the Z
    /// mirror keeps local X (inferred: which side the editing player stands on is not checked).
    /// Wall/Floor/Roof: one slot per tile. Ramp: the four arrow tiles only.
    pub mask_slots: Vec<String>,
    /// Bits per mask slot: 1 = tile solid (1) / removed (0); 3 = ramp arrow value
    /// 0 off, 1 LEFT, 2 RIGHT, 3 UP, 4 DOWN (`RampBuilding.GetStateByToggled`).
    pub bits_per_slot: u8,
    /// `BuildingPart.CheckDistanceUp`: a player the new shape overlaps is lifted out (floor,
    /// ramp, roof) instead of pushed back (wall).
    pub reposition_up: bool,
    /// The root collider on layer `BuildingEdit` (wall `Collider`, floor `EditCollider`): a
    /// trigger covering the whole piece, openings included, that the edit ray hits when it hits
    /// no solid collider. Piece space (Bevy).
    pub edit_box: Option<BoxShape>,
    /// Shapes, ordered by `BuildingShapeState.ChildIndex` (`piece_options.csv`).
    pub options: Vec<PieceOption>,
    /// Edit table `toggled_to_state` (`WallBuilding`/`FloorBuilding`/`RoofBuilding`/`RampBuilding`),
    /// ordered by `mask` ascending. A mask not listed is an invalid edit.
    pub edit_patterns: Vec<EditPattern>,
}

/// One shape child of the piece prefab (`piece_options.csv`, transform from `prefab_<piece>.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceOption {
    /// GameObject name.
    pub name: String,
    pub kind: OptionKind,
    /// Mesh asset name (`Mesh/<mesh>.asset`).
    pub mesh: String,
    /// Mesh extents x, y, z in metres.
    pub mesh_size: Vec3,
    /// Colliders under the option, by type (`piece_options.csv` `colliders_under_option`).
    pub mesh_colliders: u8,
    pub box_colliders: u8,
    /// Authored local position in the piece root, Bevy space (`coords::pos`).
    pub local_pos: Vec3,
    /// Authored local rotation, Bevy space (`coords::rot`). An edit pattern replaces it
    /// (`Building.SetShapeState` sets `localEulerAngles`). Authored scale is 1 for every option.
    pub local_rot: Quat,
    /// `IntersectionPoints.Points` in order: support/overlap probes.
    pub intersection_points: Vec<IntersectionPoint>,
    /// Solid colliders of this shape, in the option node's space (Bevy): those the placed piece
    /// enables, without the zero-thickness `InsideCollider` stuck detectors. A door's panel is
    /// in `door`.
    pub colliders: Vec<Collider>,
    /// `DoorOption` shapes only.
    pub door: Option<DoorShape>,
}

/// One solid collider of a shape option (prefab YAML).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collider {
    /// GameObject path below the option node.
    pub path: String,
    /// `false`: on layer `BuildingEdit`, which players collide with but shots and the camera
    /// pass through.
    pub blocks_shots: bool,
    pub shape: ColliderShape,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape {
    /// `BoxCollider` (also a `MeshCollider` whose mesh is a plain box).
    Cuboid(BoxShape),
    /// `MeshCollider`.
    Mesh(MeshShape),
}

/// An oriented box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoxShape {
    pub center: Vec3,
    pub half_extents: Vec3,
    pub rotation: Quat,
}

/// The triangles of a collision mesh (`Mesh/<name>.asset`), vertices welded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshShape {
    pub name: String,
    pub vertices: Vec<Vec3>,
    /// Counter-clockwise seen from outside.
    pub triangles: Vec<[u16; 3]>,
}

/// A `DoorOption`'s door (`DoorOption.Interact`): the solid panel (`TouchDoor`), turned about
/// the vertical through `Pivot`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DoorShape {
    /// Closed pose, option node space.
    pub panel: BoxShape,
    /// Option node space.
    pub pivot: Vec3,
    /// `DoorOption.rotateAngle`, degrees.
    pub swing_deg: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptionKind {
    /// `BuildingOption`.
    Building,
    /// `DoorOption` (has an interactable door).
    Door,
}

/// `IntersectionPoint` (`intersection_points.csv`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntersectionPoint {
    /// Position in the piece root's local space with the option's authored transform applied
    /// (as in the CSV), Bevy space (`coords::pos`). For option-local, undo `local_pos`/`local_rot`.
    pub pos: Vec3,
    /// `IntersectionPoint.IsEdge`.
    pub is_edge: bool,
}

/// One `toggled_to_state` entry: mask -> `BuildingShapeState(ChildIndex, Rotation, Scale)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditPattern {
    /// Toggled mask, see `BuildPieceDef::mask_slots` / `bits_per_slot`.
    pub mask: u32,
    /// Index into `BuildPieceDef::options`.
    pub option: u8,
    /// Yaw of the option child, degrees, Bevy space (= -Unity `Rotation.y`; 0/90/180/270 in Unity).
    pub rotation_y_deg: f32,
    /// Local scale of the option child (`(-1,1,1)` = mirrored; unchanged by the Z mirror).
    pub scale: Vec3,
}

fn finite3(v: Vec3, what: impl Fn() -> String) -> Result<(), DataError> {
    ensure(v.is_finite(), || format!("{} is not finite ({v})", what()))
}

impl BoxShape {
    fn validate(&self, what: impl Fn() -> String) -> Result<(), DataError> {
        finite3(self.center, &what)?;
        finite3(self.half_extents, &what)?;
        ensure(self.half_extents.min_element() > 0.0, || {
            format!("{}: empty box", what())
        })?;
        ensure(
            self.rotation.is_finite() && self.rotation.is_normalized(),
            || format!("{}: rotation is not a unit quaternion", what()),
        )
    }
}

impl ColliderShape {
    fn validate(&self, what: impl Fn() -> String) -> Result<(), DataError> {
        match self {
            Self::Cuboid(b) => b.validate(what),
            Self::Mesh(m) => {
                ensure(!m.triangles.is_empty(), || {
                    format!("{}: mesh without triangles", what())
                })?;
                for v in &m.vertices {
                    finite3(*v, &what)?;
                }
                ensure(
                    m.triangles
                        .iter()
                        .flatten()
                        .all(|&i| usize::from(i) < m.vertices.len()),
                    || format!("{}: triangle index out of range", what()),
                )
            }
        }
    }
}

impl BuildingFile {
    pub fn validate(&self) -> Result<(), DataError> {
        let c = &self.constants;
        for (v, n) in [
            (c.size_x, "size_x"),
            (c.size_y, "size_y"),
            (c.size_xy, "size_xy"),
            (
                c.non_buildable_overlap_radius,
                "non_buildable_overlap_radius",
            ),
            (c.neighbor_probe_radius_edges, "neighbor_probe_radius_edges"),
            (c.neighbor_probe_radius, "neighbor_probe_radius"),
            (
                c.time_between_builds_serialized,
                "time_between_builds_serialized",
            ),
            (
                c.time_between_builds_code_default,
                "time_between_builds_code_default",
            ),
            (c.collapse_delay, "collapse_delay"),
            (c.ray_cast_max_distance, "ray_cast_max_distance"),
            (c.initial_health_fraction, "initial_health_fraction"),
            (c.hp_multiplier, "hp_multiplier"),
        ] {
            ensure_finite(v, || format!("building.constants.{n}"))?;
            ensure(v > 0.0, || {
                format!("building.constants.{n} must be > 0 ({v})")
            })?;
        }
        for (v, n) in [
            (c.preview_slide_time, "preview_slide_time"),
            (c.controller_edit_delay, "controller_edit_delay"),
            (c.place_failed_toast_interval, "place_failed_toast_interval"),
            (
                c.initial_health_regen_duration,
                "initial_health_regen_duration",
            ),
            (
                c.initial_health_regen_interval,
                "initial_health_regen_interval",
            ),
            (c.material_pickup_delay, "material_pickup_delay"),
            (
                c.material_pickup_animation_time,
                "material_pickup_animation_time",
            ),
            (c.destroy_fade_time, "destroy_fade_time"),
            (c.health_alpha_min, "health_alpha_min"),
            (c.health_alpha_max, "health_alpha_max"),
            (c.collider_activate_delay, "collider_activate_delay"),
            (c.collider_no_touch_time, "collider_no_touch_time"),
        ] {
            ensure_finite(v, || format!("building.constants.{n}"))?;
            ensure(v >= 0.0, || {
                format!("building.constants.{n} must be >= 0 ({v})")
            })?;
        }
        ensure(
            (c.size_xy - (c.size_x + c.size_y) / 2.0).abs() < 1e-5,
            || {
                format!(
                    "building.constants.size_xy {} != (size_x + size_y) / 2",
                    c.size_xy
                )
            },
        )?;
        ensure(c.initial_health_fraction <= 1.0, || {
            "building.constants.initial_health_fraction > 1".into()
        })?;
        ensure(
            c.health_alpha_min <= c.health_alpha_max && c.health_alpha_max <= 1.0,
            || "building.constants.health_alpha_min/max out of order or > 1".into(),
        )?;
        ensure(
            c.prefab_building_ammo >= 0 && c.material_pickup_amount >= 0,
            || "building.constants: negative material amount".into(),
        )?;
        ensure(!c.default_material.is_empty(), || {
            "building.constants.default_material is empty".into()
        })?;

        let mut names = HashSet::new();
        let mut idx = HashSet::new();
        for l in &self.layers {
            ensure(l.index < 32, || {
                format!("building.layers {}: index {} >= 32", l.name, l.index)
            })?;
            ensure(names.insert(&l.name), || {
                format!("building.layers: duplicate name {}", l.name)
            })?;
            ensure(idx.insert(l.index), || {
                format!("building.layers: duplicate index {}", l.index)
            })?;
        }
        ensure(names.contains(&NON_BUILDABLE_LAYER.to_string()), || {
            format!("building.layers: no {NON_BUILDABLE_LAYER} layer")
        })?;

        ensure(!self.pieces.is_empty(), || {
            "building.pieces is empty".into()
        })?;
        let mut types = HashSet::new();
        let mut piece_names = HashSet::new();
        for p in &self.pieces {
            let w = |f: &str| format!("building.pieces.{}.{f}", p.name);
            ensure(types.insert(p.building_type), || {
                w("building_type duplicated")
            })?;
            ensure(piece_names.insert(&p.name), || w("name duplicated"))?;
            finite3(p.size, || w("size"))?;
            ensure(p.size.min_element() > 0.0, || w("size must be > 0"))?;
            ensure_finite(p.grid_y_offset, || w("grid_y_offset"))?;
            ensure(idx.contains(&p.layer), || {
                w(&format!("layer {} not in building.layers", p.layer))
            })?;
            ensure(p.health_default > 0 && p.health_golden > 0, || {
                w("health must be > 0")
            })?;
            ensure(p.cost >= 0, || w("cost must be >= 0"))?;
            for (v, n) in [
                (p.place_max_dist_factor, "place_max_dist_factor"),
                (p.edit_max_dist_factor, "edit_max_dist_factor"),
            ] {
                ensure_finite(v, || w(n))?;
                ensure(v > 0.0, || w(&format!("{n} must be > 0")))?;
            }
            ensure(p.edit_tiles > 0, || w("edit_tiles must be > 0"))?;
            ensure(matches!(p.bits_per_slot, 1 | 3), || {
                w("bits_per_slot must be 1 or 3")
            })?;
            let mask_bits = p.mask_slots.len() as u32 * p.bits_per_slot as u32;
            ensure(!p.mask_slots.is_empty() && mask_bits <= 32, || {
                w("mask_slots empty or mask wider than 32 bits")
            })?;
            ensure(p.mask_slots.len() <= p.edit_tiles as usize, || {
                w("more mask slots than edit tiles")
            })?;
            ensure(
                p.mask_slots.iter().collect::<HashSet<_>>().len() == p.mask_slots.len(),
                || w("duplicate mask slot"),
            )?;

            if let Some(b) = &p.edit_box {
                b.validate(|| w("edit_box"))?;
            }
            ensure(!p.options.is_empty(), || w("options is empty"))?;
            let mut opt_names = HashSet::new();
            for (i, o) in p.options.iter().enumerate() {
                let wo = |f: &str| w(&format!("options[{i}] {}: {f}", o.name));
                ensure(opt_names.insert(&o.name), || wo("duplicate option name"))?;
                finite3(o.mesh_size, || wo("mesh_size"))?;
                finite3(o.local_pos, || wo("local_pos"))?;
                ensure(
                    o.local_rot.is_finite() && o.local_rot.is_normalized(),
                    || wo("local_rot not a unit quaternion"),
                )?;
                ensure(o.mesh_colliders + o.box_colliders > 0, || {
                    wo("no colliders")
                })?;
                ensure(!o.colliders.is_empty(), || wo("no solid colliders"))?;
                for c in &o.colliders {
                    c.shape.validate(|| wo(&format!("collider {}", c.path)))?;
                }
                ensure((o.kind == OptionKind::Door) == o.door.is_some(), || {
                    wo("door data must match the option kind")
                })?;
                if let Some(d) = &o.door {
                    d.panel.validate(|| wo("door panel"))?;
                    finite3(d.pivot, || wo("door pivot"))?;
                    ensure_finite(d.swing_deg, || wo("door swing"))?;
                }
                ensure(!o.intersection_points.is_empty(), || {
                    wo("no intersection points")
                })?;
                for (k, ip) in o.intersection_points.iter().enumerate() {
                    finite3(ip.pos, || wo(&format!("intersection_points[{k}]")))?;
                }
            }

            ensure(!p.edit_patterns.is_empty(), || w("edit_patterns is empty"))?;
            let mut last = None;
            for e in &p.edit_patterns {
                let we = |f: &str| w(&format!("edit_patterns mask {}: {f}", e.mask));
                ensure(last.is_none_or(|l| e.mask > l), || {
                    we("masks must be unique and ascending")
                })?;
                last = Some(e.mask);
                ensure(mask_bits == 32 || e.mask >> mask_bits == 0, || {
                    we("mask wider than mask_slots")
                })?;
                if p.bits_per_slot == 3 {
                    for s in 0..p.mask_slots.len() as u32 {
                        ensure((e.mask >> (3 * s)) & 7 <= 4, || we("ramp arrow value > 4"))?;
                    }
                }
                ensure((e.option as usize) < p.options.len(), || {
                    we("option index out of range")
                })?;
                ensure_finite(e.rotation_y_deg, || we("rotation_y_deg"))?;
                finite3(e.scale, || we("scale"))?;
                ensure(e.scale.abs().min_element() > 0.0, || we("zero scale"))?;
            }
        }
        Ok(())
    }
}
