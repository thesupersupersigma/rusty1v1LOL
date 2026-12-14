//! `maps/*.ron`: the playable map scenes. `maps/practice.ron` is NormalMap (mode `Practice`,
//! `docs/map/modes.md` §8.1 and `docs/map/README.md` §4); the others are `maps/<Scene>.ron`
//! (Task 11, `docs/port/modes-plan.md` §3).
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
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MapLayout {
    /// Unity scene, relative to `Assets/Scenes` without extension (`Maps/NormalMap`).
    pub scene: String,
    /// `ModeInfo` name that loads this layout (`Practice`; `RE/modes/modes_decoded.csv` `ScenePool` `NormalMap:1`).
    pub mode: String,
    /// NormalMap's `GroundFloor`, drawn with its own ground material. Other maps keep their ground
    /// boxes in `colliders` and draw them as `props`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Ground>,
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
    /// Active `MeshCollider`s (world space), ordered by path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meshes: Vec<MeshCollider>,
    /// `Map._spawnHeight`: the height of a respawn point inside the zone (`ZoneCircle.GetRandomSpawnPoint`).
    #[serde(default)]
    pub spawn_height: f32,
    /// `Map._spawnEdgeOffset`: random spawn points keep this far inside the bounds on X and Z
    /// (`Map.OffsettedMin/MaxGroundSize`, `Map.cs:97-98`).
    #[serde(default)]
    pub spawn_edge_offset: f32,
    /// `GameManager._gameStartDelay` of the scene when it is not NormalMap's (`modes.ron`
    /// `game_start_delay`): 1 s in most scenes, 3 s in NormalMap and the BR maps (`modes.md` §3.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_start_delay: Option<f32>,
    /// The scene's `ZoneCircle` (every map scene has one, `docs/map/modes.md` §5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<ZoneDef>,
    /// What to draw (active `MeshRenderer`s, ordered by path); the art itself is not in git.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<Prop>,
    /// The props' materials, each once, in order of first use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<MapMaterial>,
    /// Active `SphereCollider`s and `CapsuleCollider`s (a sphere is a capsule of height `2 * radius`),
    /// ordered by path; those of moving things (players and bots, crates, pickups, balls) are left out:
    /// their own code places them. Task 12.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capsules: Vec<CapsuleCollider>,
    /// `Map._glideStartingHeight`: a diving player glides below it (BR maps, `docs/map/modes.md` §3.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glide_height: Option<f32>,
    /// Weapon pickups, supply crates and their loot tables (`WeaponPickupRandomizer`, `WeaponPickup`,
    /// `SupplyCrate`, `docs/map/modes.md` §6). `None` without any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loot: Option<Loot>,
    /// The bots' waypoint graph (`JustPlay.Bots.Graph` and its `Node`s, `RE/modes/bots.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_graph: Option<BotGraph>,
    /// The scene's `PickupableSpawner`s (LOLBall_Arena's 18), ordered by path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pickup_spawners: Vec<PickupSpawnerDef>,
    /// The scene-placed buildings (`BuildingNetworkController._sceneBuildings`, `docs/map/building.md` §3.3),
    /// in list order (`InitializeSceneBuildings` gives entry `i` the id `i`). Their colliders and props are in
    /// `colliders`, `meshes`, `capsules` and `props` with `build: Some(i)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scene_builds: Vec<SceneBuild>,
    /// How the scene is lit and what is behind it (Task 20, `docs/port/client.md` "Rendering"). Drawing only.
    /// `None`: a pack made before Task 20; the client then keeps its old fixed light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render: Option<SceneRender>,
}

/// A scene's `RenderSettings` and sun, from the build's level file (`RE/render/scenes.json`,
/// `tools/scripts/render_tables.py`). The original renders in gamma space (`ProjectSettings.asset`
/// `m_ActiveColorSpace: 0`), so every colour here is the authored value, used as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneRender {
    /// The ambient probe the shaders sample (`SampleSH`): 27 numbers, the nine spherical-harmonics
    /// coefficients of red, then green, then blue (Unity's `SphericalHarmonicsL2`), in **Unity's axes** and in
    /// **linear** space, the one colour here that is: the shaders turn the sampled light back into gamma
    /// (`SampleSH9`, `UNITY_COLORSPACE_GAMMA`). `m_AmbientMode` 0 (skybox): the build's `m_AmbientProbe` times
    /// `m_AmbientIntensity`; 3 (flat): the constant `m_AmbientSkyColor`, made linear, as coefficient 0 of each
    /// channel.
    pub ambient: Vec<f32>,
    /// The scene's active directional light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun: Option<Sun>,
    /// The sky behind everything (`m_SkyboxMaterial`; every map camera clears to the skybox): the file
    /// `render20/sky/<name>.png` of the asset folder, baked by `tools/scripts/render_assets.py`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<String>,
}

/// A `Light` of type directional (`Map/Light/Directional Light` in most scenes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sun {
    /// `m_Color` (red, green, blue).
    pub color: [f32; 3],
    /// `m_Intensity`.
    pub intensity: f32,
    /// World rotation (Bevy space): the light shines along its forward, `-Z`.
    pub rotation: Quat,
    /// `None`: `m_Shadows.m_Type` 0, the light casts none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadows: Option<SunShadows>,
}

/// The sun's shadows at the High quality (`UniversalRP-HighQuality.asset`, the one of the three pipeline
/// assets with `m_MainLightShadowsSupported: 1`). The light uses the pipeline's biases
/// (`UniversalAdditionalLightData.m_UsePipelineSettings: 1` in every map scene).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SunShadows {
    /// `m_Shadows.m_Strength`: how much of the light a shadow takes away (0.4 in the maps).
    pub strength: f32,
    /// `m_Shadows.m_Type` 2 (soft) instead of 1 (hard).
    pub soft: bool,
    /// `m_ShadowDistance`, metres from the camera.
    pub distance: f32,
    /// `m_ShadowCascadeCount`.
    pub cascades: u32,
    /// `m_Cascade2Split`: the first of two cascades ends at this share of `distance`.
    pub cascade_split: f32,
    /// `m_CascadeBorder`: shadows fade out over this last share of `distance`.
    pub cascade_border: f32,
    /// `m_MainLightShadowmapResolution`: the atlas all cascades share.
    pub resolution: u32,
    /// `m_ShadowDepthBias`, `m_ShadowNormalBias` (in shadow-map texels).
    pub depth_bias: f32,
    pub normal_bias: f32,
}

/// A `PickupableSpawner` (`DEC/PickupableSpawner.cs`): its pickup appears at `position`, again `respawn_time`
/// seconds after it was taken.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PickupSpawnerDef {
    pub path: String,
    /// `_pickupablePrefab`: `HealthPickupable`, `ArmorPickupable`, `BuildingMaterialPickupable` or
    /// `WeaponLevelBoosterPickupable` (`EXP/GameObject/<name>.prefab`).
    pub prefab: String,
    /// `_pickupablePosition`'s world position.
    pub position: Vec3,
    /// `_respawnTime`.
    pub respawn_time: f32,
    /// The prefab's `RestorativePickup._healthHealPercentage` / `_armorHealPercentage` (0 when it has none).
    pub health_percent: f32,
    pub armor_percent: f32,
}

/// A `Building` placed in the scene with `IsSceneBuilding` (`Building.cs` fields): a piece of the world with
/// health that breaks like a player's build. Only those registered by `InitializeSceneBuildings` and active at
/// load are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneBuild {
    /// GameObject path of the `Building` (`Map/Walls/Exterior_Wall_Fixed_Brown_House (32) - destroy`).
    pub path: String,
    /// `BuildingType`.
    pub kind: crate::building::BuildingType,
    /// `GetGridSnappedPosition`: the world position rounded to the millimetre (`BuildingNetworkController.cs:403`).
    pub position: Vec3,
    pub rotation: Quat,
    /// `MaxHealth` (scene buildings keep it: `Initialize` skips `SetBuildingMaterial`, `Building.cs:230`).
    pub max_health: i32,
    /// `AmountOfMaterialInBuilding`: a melee hit's material budget; 0 = the mode's
    /// `DefaultBuildingMaterialsPerBuilding` (`Building.TakeHit`, `Building.cs:980`).
    pub material: i32,
    /// `IsProp`: its death does not check its neighbours' support (`DestroyBuildingRemote`).
    pub is_prop: bool,
    /// `DropsBuildingMaterialsOnHit`.
    pub drops_materials: bool,
}

/// A `CapsuleCollider` (or `SphereCollider`) in world space: a segment from `a` to `b` swept by `radius`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CapsuleCollider {
    pub path: String,
    pub layer: String,
    pub tag: String,
    pub is_trigger: bool,
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
    /// Part of scene build `i` ([`MapLayout::scene_builds`]): it goes with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u32>,
}

/// The scene's loot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Loot {
    /// `WeaponPickupRandomizer._possibleWeapons`: a pool by `DropRate` (cumulative over a 0-100 roll), then a
    /// weapon of it uniformly (`GenerateRandomWeaponPickups`). Empty without a randomizer.
    pub weapon_pools: Vec<WeaponPool>,
    /// The `WeaponPickup`s placed in the scene, ordered by path.
    pub weapon_pickups: Vec<WeaponPickupDef>,
    /// The `SupplyCrate`s, ordered by path.
    pub crates: Vec<CrateDef>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WeaponPool {
    pub drop_rate: f32,
    /// Weapon ids (`lol.1v1.weapons.<id>`).
    pub weapons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WeaponPickupDef {
    pub path: String,
    pub position: Vec3,
    pub rotation: Quat,
    /// `_defaultWeapon` (hand-placed weapons, WeaponTest): its id; `None` = rolled from `weapon_pools`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<String>,
    pub level: i32,
    /// `_pickUpOnTouch` (0: the interact key), `_pickupDelay`, the detection sphere's world radius.
    pub pick_up_on_touch: bool,
    pub pickup_delay: f32,
    pub radius: f32,
}

/// A `SupplyCrate` and its drop settings (`SupplyCrate.GenerateCrateDrops` / `CreateItemDrops`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CrateDef {
    pub path: String,
    pub position: Vec3,
    pub rotation: Quat,
    /// The open range: the crate's smaller child sphere (its larger one, `_proximityDetectionCollider`, only
    /// drives the HUD's direction indicator), world radius **(inferred: which trigger calls
    /// `OnEnteredOpenCrateRange` is set in the prefab's detector scripts)**.
    pub open_radius: f32,
    pub proximity_radius: f32,
    pub time_to_open: f32,
    pub time_until_drops: f32,
    pub delay_despawn: f32,
    /// `_dropForce`: (0, up, out) of each drop's impulse on a ring.
    pub drop_force: Vec3,
    pub weapon_pool: Vec<WeaponPool>,
    pub restoratives: Vec<String>,
    /// (min, max) inclusive counts, and the drop chances in percent.
    pub weapons: [i32; 2],
    pub restorative_count: [i32; 2],
    pub ammo_chance: f32,
    pub ammo_count: [i32; 2],
    pub materials_chance: f32,
    pub materials_count: [i32; 2],
    pub materials_amount: i32,
    pub power_cube_chance: f32,
    pub power_cube_count: [i32; 2],
}

/// The bots' waypoint graph: nodes at world positions, each with the nodes it connects to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotGraph {
    pub nodes: Vec<BotNode>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotNode {
    pub name: String,
    pub position: Vec3,
    /// Indices into `BotGraph::nodes` (`Node._connections`).
    pub links: Vec<u32>,
}

/// A material of the scene's renderers (`Assets/Material/<name>.mat`): its shader and the numbers the
/// client's drawing reads.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MapMaterial {
    pub name: String,
    /// The shader asset's name (`BasicToonShader`, `FadeToonShader`, `Universal Render Pipeline_Lit`...;
    /// AssetRipper's numbered copies `_0`, `_1` are the same shader).
    pub shader: String,
    /// `_BaseColor` (else `_Color`), sRGB, and the `_BaseMap` (else `_MainTex`) texture's file stem with its
    /// tiling and offset (`_BaseMap_ST`).
    pub color: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(default = "unit_st")]
    pub texture_st: [f32; 4],
    /// `_Emission` (toon) or `_EmissionMap` (URP) texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emission_texture: Option<String>,
    /// The `m_Floats` and `m_Colors` (sRGB) the drawing reads, by property name ([`MATERIAL_FLOATS`],
    /// [`MATERIAL_COLORS`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub floats: BTreeMap<String, f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, [f32; 4]>,
}

/// Material floats kept in [`MapMaterial::floats`]: the toon ramp, specular and rim (Toony Colors Pro 2),
/// URP's surface (`_Surface` 1 = transparent), metal and smoothness.
pub const MATERIAL_FLOATS: &[&str] = &[
    "_RampThreshold",
    "_RampSmoothing",
    "_LightWrapFactor",
    "_SpecularRoughnessPBR",
    "_SpecularShadowAttenuation",
    "_UseRim",
    "_RimMin",
    "_RimMax",
    "_Surface",
    "_Metallic",
    "_Smoothness",
];
/// Material colours kept in [`MapMaterial::colors`].
pub const MATERIAL_COLORS: &[&str] = &[
    "_HColor",
    "_SColor",
    "_SpecularColor",
    "_RimColor",
    "_Emission1",
    "_EmissionColor",
];

/// A `MeshCollider` in world space.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MeshCollider {
    pub path: String,
    pub layer: String,
    pub tag: String,
    pub is_trigger: bool,
    pub vertices: Vec<Vec3>,
    /// Counter-clockwise seen from outside (Bevy space).
    pub triangles: Vec<[u32; 3]>,
    /// `m_Convex` (with a volume): Unity collides with the convex hull of the mesh, so `vertices` and
    /// `triangles` are that hull (computed by the datagen), not the mesh's own triangles.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convex: bool,
    /// Part of scene build `i` ([`MapLayout::scene_builds`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u32>,
}

/// `ZoneCircle`'s scene values (`ZoneCircle.cs`, `docs/map/modes.md` §5). Positions in Bevy space.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ZoneDef {
    /// The `ZoneWall` object: its world position is the starting centre.
    pub center: Vec3,
    /// `_radius`: the starting `localScale.x`; the trigger is 0.995 of it (`collider_radius`).
    pub radius: f32,
    /// The trigger `CapsuleCollider`'s radius in the wall's local space (0.995).
    pub collider_radius: f32,
    pub tick_rate: f32,
    /// Percent of max health per tick.
    pub tick_damage: f32,
    pub tick_damage_increment_per_wave: f32,
    pub is_speed_based: bool,
    pub time_until_closing_starts: f32,
    pub time_to_shrink: f32,
    pub time_between_shrinks: f32,
    pub shrink_speed: f32,
    pub shrink_percentage: f32,
    pub is_zone_visible_on_start: bool,
    pub zone_fade_in_duration: f32,
    pub fade_in_offset_time: f32,
    pub minimum_radius: f32,
    pub primary_target_point: Vec3,
    pub randomize_secondary_points: bool,
}

/// One drawn mesh of the scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    pub path: String,
    /// `Cube` = Unity's built-in cube (fileID 10202); otherwise the mesh asset's name
    /// (`Assets/Mesh/<name>.glb` in the rip, copied to `ignored/assets/maps/meshes/`).
    pub mesh: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    /// A statically batched renderer (`m_StaticBatchInfo`): `mesh` is the scene's combined mesh, in world
    /// space (the prop's transform is then the identity), and this renderer draws its sub-meshes `[first,
    /// first + count)` (AssetRipper writes one glTF mesh per sub-mesh, in order).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submeshes: Option<[u32; 2]>,
    /// The renderer's first material (index into `MapLayout::materials`); `None` without one.
    /// shortcut: other sub-mesh materials are not kept; keep them when a map shows the difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<u32>,
    /// Drawn by scene build `i` ([`MapLayout::scene_builds`]): hidden once it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u32>,
}

fn unit_st() -> [f32; 4] {
    [1.0, 1.0, 0.0, 0.0]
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
    /// Part of scene build `i` ([`MapLayout::scene_builds`]): it goes with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u32>,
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
        let t = format!("maps ({})", self.scene);
        let t = t.as_str();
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

        let boxes = self
            .ground
            .iter()
            .map(|g| &g.collider)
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

        if let Some(g) = &self.ground {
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
        }
        // Footprint test in the ground collider's frame (maps without one: anywhere).
        let on_ground = |p: Vec3| {
            self.ground.as_ref().is_none_or(|g| {
                let l = g.collider.rotation.inverse() * (p - g.collider.center);
                l.x.abs() <= g.collider.half_extents.x && l.z.abs() <= g.collider.half_extents.z
            })
        };
        let walkable_y = self
            .ground
            .as_ref()
            .map_or(f32::NEG_INFINITY, |g| g.walkable_y);
        for m in &self.meshes {
            let w = || format!("{t}: mesh collider {}", m.path);
            ensure(by_name.contains_key(m.layer.as_str()), || {
                format!("{}: layer {} not in layers", w(), m.layer)
            })?;
            for v in &m.vertices {
                vec_ok(*v, w)?;
            }
            ensure(
                m.triangles
                    .iter()
                    .flatten()
                    .all(|&i| (i as usize) < m.vertices.len()),
                || format!("{}: triangle index out of range", w()),
            )?;
        }
        if let Some(z) = &self.zone {
            vec_ok(z.center, || format!("{t}: zone centre"))?;
            ensure(z.radius > 0.0 && z.tick_rate > 0.0, || {
                format!("{t}: zone radius/tick rate must be > 0")
            })?;
        }
        for c in &self.capsules {
            let w = || format!("{t}: capsule {}", c.path);
            vec_ok(c.a, w)?;
            vec_ok(c.b, w)?;
            ensure(c.radius >= 0.0, || format!("{}: negative radius", w()))?;
        }
        if let Some(g) = &self.bot_graph {
            let n = g.nodes.len() as u32;
            ensure(
                g.nodes.iter().flat_map(|x| &x.links).all(|&l| l < n),
                || format!("{t}: bot graph link out of range"),
            )?;
        }
        for p in &self.props {
            let w = || format!("{t}: prop {}", p.path);
            vec_ok(p.position, w)?;
            vec_ok(p.scale, w)?;
            quat_ok(p.rotation, w)?;
            ensure(!p.mesh.is_empty(), || format!("{}: no mesh", w()))?;
            ensure(
                p.material
                    .is_none_or(|m| (m as usize) < self.materials.len()),
                || format!("{}: material index out of range", w()),
            )?;
        }

        let n = self.scene_builds.len() as u32;
        let tags = self
            .colliders
            .iter()
            .map(|c| c.build)
            .chain(self.meshes.iter().map(|m| m.build))
            .chain(self.capsules.iter().map(|c| c.build))
            .chain(self.props.iter().map(|p| p.build));
        for b in tags.flatten() {
            ensure(b < n, || format!("{t}: scene build {b} out of range"))?;
        }
        for b in &self.scene_builds {
            vec_ok(b.position, || format!("{t}: scene build {}", b.path))?;
            quat_ok(b.rotation, || format!("{t}: scene build {}", b.path))?;
            ensure(b.max_health > 0, || {
                format!("{t}: scene build {} has no health", b.path)
            })?;
        }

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
            // The original has spawn points outside their map's bounds (BoxFight_Teams
            // `BlueSpawn/point3`); only NormalMap is held to it.
            ensure(
                self.ground.is_none() || p.position.cmpge(min).all() && p.position.cmple(max).all(),
                || format!("{}: outside the map bounds", w()),
            )?;
            vec_ok(p.position, w)?;
            quat_ok(p.rotation, w)?;
            ensure(names.insert((set, p.name.as_str())), || {
                format!("{}: duplicate name", w())
            })?;
            ensure(on_ground(p.position) && p.position.y > walkable_y, || {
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
        if let Some(r) = &self.render {
            ensure(
                r.ambient.len() == 27 && r.ambient.iter().all(|v| v.is_finite()),
                || format!("{t}: render.ambient must be 27 finite numbers"),
            )?;
            // The name becomes a file path under the asset folder.
            let plain = |n: &String| {
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            };
            ensure(r.sky.as_ref().is_none_or(plain), || {
                format!("{t}: render.sky must be a plain file name")
            })?;
            if let Some(sun) = &r.sun {
                ensure(
                    sun.intensity.is_finite()
                        && sun.color.iter().all(|c| c.is_finite())
                        && sun.rotation.is_normalized(),
                    || format!("{t}: render.sun"),
                )?;
                if let Some(sh) = &sun.shadows {
                    ensure(
                        (0.0..=1.0).contains(&sh.strength)
                            && sh.distance > 0.0
                            && (1..=4).contains(&sh.cascades)
                            && sh.cascade_split > 0.0
                            && sh.cascade_split < 1.0
                            && (0.0..1.0).contains(&sh.cascade_border)
                            && sh.resolution.is_power_of_two(),
                        || format!("{t}: render.sun.shadows"),
                    )?;
                }
            }
        }
        Ok(())
    }
}
