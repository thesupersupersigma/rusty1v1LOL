//! `maps/practice.ron`: the Practice arena (mode `Practice`, scene `Maps/NormalMap`),
//! `docs/map/modes.md` §8.1 and `docs/map/README.md` §4.
//!
//! Every position/rotation is **already in Bevy space** (`crate::coords`,
//! `docs/port/coordinates.md`): world transforms were composed from the scene's
//! local transforms in Unity space, then converted. Sources: the Unity scene
//! `Scenes/Maps/NormalMap.unity` (transforms, colliders), `ignored/re/modes/
//! scene_components/Maps__NormalMap.jsonl` (`Map` component refs),
//! `ignored/re/player/layers.csv`, `ignored/re/modes/offline_scene_objects.csv`.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MapLayout {
    /// Unity scene, relative to `Assets/Scenes` without extension (`Maps/NormalMap`).
    pub scene: String,
    /// `ModeInfo` name that loads this layout (`Practice`; `RE/modes/modes_decoded.csv` `ScenePool` `NormalMap:1`).
    pub mode: String,
    pub ground: Ground,
    pub bounds: Bounds,
    /// Children of the `Map` component's spawn parents (`Map.cs` `_singleSpawnPoints` /
    /// `_ffaSpawnPoints` / `_teamSpawnPoints`, iterated with `foreach (Transform item in parent)`).
    pub spawns: SpawnSets,
    /// Boxes on layer `NonBuildable` (29); building is refused within `sizeXY/3` of them
    /// (`docs/map/building.md`). Empty for NormalMap: `RE/building/nonbuildable_*.csv` has no row for it.
    /// Ordered by GameObject path.
    pub non_buildable: Vec<BoxCollider>,
    /// Unity physics layers relevant here: the layers of this scene's colliders, the player
    /// ground-check mask (`vThirdPersonMotor.groundLayer`: Default, BuildingCulling, Wall, Ramp,
    /// Floor, Roof, Ground; `docs/map/player.md`), Player/OurPlayer/BotPlayer and NonBuildable.
    /// From `RE/player/layers.csv` (TagManager.asset + DynamicsManager.asset). Ordered by index.
    pub layers: Vec<Layer>,
    /// Every other collider active at scene load (active in hierarchy and enabled), excluding the
    /// ground and `non_buildable`. Empty for NormalMap: its only other colliders are the 320
    /// sphere/capsule hit colliders of the 16 inactive `PolyPlayer` preview rigs under
    /// `PauseCanvas/{ResultsScreens,ClashScreen}` (UI, never in the play area). Ordered by path.
    pub colliders: Vec<BoxCollider>,
    /// Static target dummies. Not in the original Practice scene: borrowed by choice from
    /// `Maps/Offline/AimTrainer` (`docs/map/modes.md` §8.2, `RE/modes/offline_scene_objects.csv`).
    /// Order as chosen in `tools/datagen/src/map.rs`.
    pub dummies: Vec<Dummy>,
}

/// `Map/GroundFloor`: Unity's built-in unit cube (MeshFilter fileID 10202) scaled to a 100 x 1 x 100
/// slab whose top face is at y 0, with a zero-height BoxCollider floating at y 0.09.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Ground {
    /// World position of `Map/GroundFloor` (render a 1 x 1 x 1 cuboid with this transform).
    pub position: Vec3,
    pub rotation: Quat,
    /// World (lossy) scale.
    pub scale: Vec3,
    pub collider: BoxCollider,
    /// Height players stand on: collider centre y + half height (`docs/map/modes.md` §8.1: ~0.09).
    pub walkable_y: f32,
}

/// The `Map` component's boundary box (`_mapMin*` / `_mapMax*`, `Map.cs:95-96`
/// `MinGroundSize` / `MaxGroundSize`, world space), used by `PlayerBoundaries`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// A Unity `BoxCollider` in world space as an oriented box.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BoxCollider {
    /// GameObject path in the scene hierarchy (`Map/GroundFloor`).
    pub path: String,
    /// GameObject `m_Layer` by name (must be in `MapLayout::layers`).
    pub layer: String,
    /// GameObject `m_TagString` (building placement looks for colliders tagged `Ground`).
    pub tag: String,
    /// `BoxCollider.m_IsTrigger`.
    pub is_trigger: bool,
    /// World centre: GameObject world transform applied to `m_Center`.
    pub center: Vec3,
    /// `|m_Size * lossyScale| / 2` (Unity box sizes are full extents).
    pub half_extents: Vec3,
    /// GameObject world rotation.
    pub rotation: Quat,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpawnSets {
    /// `SingleSpawnPoints` children, sibling order (mode `SpawnPointsType::Single`, used by Practice).
    pub single: Vec<SpawnPoint>,
    /// `FFASpawnPoints` children, sibling order.
    pub ffa: Vec<SpawnPoint>,
    /// `TeamsSpawnPoints` children (one per team), sibling order; each team's children are its points.
    pub teams: Vec<SpawnTeam>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpawnTeam {
    /// GameObject name (`Team4`, `Team2`, ...; sibling order, not name order).
    pub name: String,
    pub points: Vec<SpawnPoint>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpawnPoint {
    /// GameObject name (`point1`).
    pub name: String,
    /// World position.
    pub position: Vec3,
    /// World rotation; the player faces `rotation * Vec3::NEG_Z` (Bevy forward).
    pub rotation: Quat,
}

/// One Unity physics layer and the layers it collides with (Physics layer collision matrix),
/// restricted to the layers listed in `MapLayout::layers`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Layer {
    pub index: u8,
    pub name: String,
    pub collides_with: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Dummy {
    /// AimTrainer GameObject path of the borrowed `BotController` (`_isStaticBot` 1, `_path` none,
    /// animator off), e.g. `Map/Props/Moving Bots (2)/Bot (1)/PolyPlayer`.
    pub source: String,
    /// World position of the dummy's root (feet). AimTrainer is a different scene; placing these
    /// in Practice is our choice, and they fit inside the 100 x 100 ground (inferred).
    pub position: Vec3,
    /// `BotController._shouldRespawn` / respawn delay in seconds (`None` = stays dead).
    /// `RE/modes/offline_scene_objects.csv` flags `respawn=1/5s` (`docs/map/modes.md` §8.2).
    pub respawn_delay: Option<f32>,
    /// `BotController._shouldDieInOneHit` (`IsTargetMode`, `docs/map/player.md` §6.1). csv flag `oneHit`.
    pub die_in_one_hit: bool,
}

fn vec_ok(v: Vec3, what: impl Fn() -> String) -> Result<(), DataError> {
    for c in v.to_array() {
        ensure_finite(c, &what)?;
    }
    Ok(())
}

fn quat_ok(q: Quat, what: impl Fn() -> String) -> Result<(), DataError> {
    for c in q.to_array() {
        ensure_finite(c, &what)?;
    }
    ensure((q.length() - 1.0).abs() < 1e-3, || {
        format!("{} is not a unit quaternion ({q})", what())
    })
}

impl MapLayout {
    pub fn validate(&self) -> Result<(), DataError> {
        let t = "maps/practice.ron";
        ensure(!self.scene.is_empty() && !self.mode.is_empty(), || {
            format!("{t}: scene/mode empty")
        })?;

        // Layers: unique, in range, matrix symmetric and closed over the table.
        let mut by_name = HashMap::new();
        let mut idx = HashSet::new();
        for l in &self.layers {
            ensure(l.index < 32, || {
                format!("{t}: layer {} index {} >= 32", l.name, l.index)
            })?;
            ensure(idx.insert(l.index), || {
                format!("{t}: duplicate layer index {}", l.index)
            })?;
            ensure(by_name.insert(l.name.as_str(), l).is_none(), || {
                format!("{t}: duplicate layer {}", l.name)
            })?;
        }
        for l in &self.layers {
            for o in &l.collides_with {
                let other = by_name.get(o.as_str()).ok_or_else(|| {
                    DataError::Invalid(format!(
                        "{t}: layer {} collides_with unknown layer {o}",
                        l.name
                    ))
                })?;
                ensure(other.collides_with.contains(&l.name), || {
                    format!("{t}: collision matrix not symmetric ({} -> {o})", l.name)
                })?;
            }
        }

        let boxes = std::iter::once(&self.ground.collider)
            .chain(&self.non_buildable)
            .chain(&self.colliders);
        let mut paths = HashSet::new();
        for b in boxes {
            let w = || format!("{t}: collider {}", b.path);
            vec_ok(b.center, w)?;
            vec_ok(b.half_extents, w)?;
            quat_ok(b.rotation, w)?;
            ensure(b.half_extents.min_element() >= 0.0, || {
                format!("{}: negative half extent", w())
            })?;
            ensure(by_name.contains_key(b.layer.as_str()), || {
                format!("{}: layer {} not in layers", w(), b.layer)
            })?;
            ensure(paths.insert(b.path.as_str()), || {
                format!("{}: duplicate path", w())
            })?;
        }
        for b in &self.non_buildable {
            ensure(b.layer == "NonBuildable", || {
                format!("{t}: non_buildable {} on layer {}", b.path, b.layer)
            })?;
        }

        let g = &self.ground;
        vec_ok(g.position, || format!("{t}: ground position"))?;
        vec_ok(g.scale, || format!("{t}: ground scale"))?;
        quat_ok(g.rotation, || format!("{t}: ground rotation"))?;
        ensure_finite(g.walkable_y, || format!("{t}: ground walkable_y"))?;
        let top = g.collider.center.y + g.collider.half_extents.y;
        ensure((g.walkable_y - top).abs() < 1e-3, || {
            format!(
                "{t}: ground walkable_y {} != collider top {top}",
                g.walkable_y
            )
        })?;
        // Footprint test in the ground collider's frame.
        let on_ground = |p: Vec3| {
            let l = g.collider.rotation.inverse() * (p - g.collider.center);
            l.x.abs() <= g.collider.half_extents.x && l.z.abs() <= g.collider.half_extents.z
        };

        let Bounds { min, max } = self.bounds;
        vec_ok(min, || format!("{t}: bounds min"))?;
        vec_ok(max, || format!("{t}: bounds max"))?;
        ensure(min.cmplt(max).all(), || {
            format!("{t}: bounds min {min} not below max {max}")
        })?;

        let s = &self.spawns;
        ensure(!s.single.is_empty(), || {
            format!("{t}: no single spawn points")
        })?;
        let team_points = s
            .teams
            .iter()
            .flat_map(|tm| tm.points.iter().map(move |p| (tm.name.as_str(), p)));
        let all = s
            .single
            .iter()
            .map(|p| ("single", p))
            .chain(s.ffa.iter().map(|p| ("ffa", p)))
            .chain(team_points);
        let mut names = HashSet::new();
        for (set, p) in all {
            let w = || format!("{t}: spawn {set}/{}", p.name);
            ensure(
                p.position.cmpge(min).all() && p.position.cmple(max).all(),
                || format!("{}: outside the map bounds", w()),
            )?;
            vec_ok(p.position, w)?;
            quat_ok(p.rotation, w)?;
            ensure(names.insert((set, p.name.as_str())), || {
                format!("{}: duplicate name", w())
            })?;
            ensure(on_ground(p.position) && p.position.y > g.walkable_y, || {
                format!("{}: {} is not above the ground", w(), p.position)
            })?;
        }
        let mut teams = HashSet::new();
        for tm in &s.teams {
            ensure(!tm.points.is_empty(), || {
                format!("{t}: team {} has no points", tm.name)
            })?;
            ensure(teams.insert(tm.name.as_str()), || {
                format!("{t}: duplicate team {}", tm.name)
            })?;
        }

        let mut src = HashSet::new();
        for d in &self.dummies {
            vec_ok(d.position, || format!("{t}: dummy {}", d.source))?;
            ensure(src.insert(d.source.as_str()), || {
                format!("{t}: duplicate dummy {}", d.source)
            })?;
            ensure(on_ground(d.position), || {
                format!(
                    "{t}: dummy {} at {} is off the ground",
                    d.source, d.position
                )
            })?;
            ensure(
                d.respawn_delay.is_none_or(|s| s.is_finite() && s >= 0.0),
                || format!("{t}: dummy {} respawn_delay", d.source),
            )?;
        }
        Ok(())
    }
}
