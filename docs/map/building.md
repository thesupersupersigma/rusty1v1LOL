# Building map (walls, floors, ramps, roofs, edit mode, destruction, networking)

Area owner: building. Everything below was read from `ignored/` (decompiled C#, AssetRipper YAML); claims cite a path, guesses are marked **(inferred)**.
Short paths: `DEC/` = `ignored/decompiled/1v1/` · `EXP/` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/` · `RE/` = `ignored/re/building/` (bulk data, gitignored).
Reproduce with `tools/scripts/building_*.py` (list at the bottom).

## 0. One-paragraph summary

Building is a fortnite-style system on a fixed grid: **5 m x 5 m horizontal cells, 3.5 m storeys**. A local player presses a hotkey (Wall Z / Floor X / Ramp C / Roof V by default), a client-side preview piece follows the crosshair and snaps to the grid, left-click sends **one RPC to everyone** (`CreateBuildingRemote`), and every client spawns the same pooled piece. There is **no server validation at all**: cost, range, placement legality, edit shapes and even damage are all decided by the acting client; the only "authority" code is run by the **master client** (collapse of unsupported pieces, wiping builds between rounds). Pieces have 150 HP (flat, whatever the piece type), cost 10 materials, can be reshaped in edit mode (tile toggling -> one of a fixed list of shapes), and are destroyed by weapons (per-weapon `DamageToBuildings`) or collapse when no longer connected to ground.

## 1. Key classes and how they connect

```mermaid
flowchart LR
  subgraph Player["local player GameObject (PolyPlayer prefab)"]
    PBM["PlayerBuildingManager (MonoBehaviourPun)\nstate NONE/BUILDING/EDITING/TRAP\nammo, hotkeys, masks"]
    BM["BuildingManager (plain class)\npreview + placement"]
    EM["EditingManager (plain class)\ntile editing"]
    TM["TrappingManager (plain class)\nunreachable"]
    PBM --> BM
    PBM --> EM
    PBM --> TM
    BM --> CALC["WallManager / FloorManager / RampManager\n(: BuildingCalculation)\nsnap maths"]
  end
  BM -- "CreateBuilding()" --> BNC
  EM -- "BuildingShapeChanged()" --> BNC
  subgraph Scene["scene GameManager object (PhotonView sceneViewId 1)"]
    BNC["BuildingNetworkController\nid map + position grid + all building RPCs"]
  end
  BNC -- "MF_AutoPool.Spawn + Initialize" --> B["Building (abstract MonoBehaviour, IDamageable)\nWallBuilding/FloorBuilding/RoofBuilding : SimpleEditableBuilding\nRampBuilding : DirectionalEditableBuilding"]
  B --> OPT["BuildingOption (shape child)\nBuildingPart (colliders)\nIntersectionPoints\nToggleableBuildingPart (edit tiles)\nDoorOption"]
  W["weapons / explosions / abilities\nCombatHelper -> IDamageable.TakeDamage"] --> B
  B -- "HitBuilding / KillBuilding" --> BNC
  PICK["BuildingMaterialPickup (Pickupable)\nWeaponsController death drop, SupplyCrate"] --> PBM
```

| Class (file in `DEC/`) | Role |
|---|---|
| `PlayerBuildingManager.cs` | Per-player component, **enabled only for the local human player** (`Awake` disables it for remote players and bots, and when `ModeInfo.BuildsDisabled`). Owns sizes (`sizeX=5`, `sizeY=3.5`), layer masks, hotkey->type map, ammo mirror, the three state managers, `IsCloseToBuilding` (edit range), `HPMultiplier`, `BuildingMaterial` id, `MaterialHarvestMultiplier`. |
| `BuildingStateManager.cs`, `PlayerBuildingState.cs` | Base class and enum (`NONE, BUILDING, EDITING, TRAP`). |
| `BuildingManager.cs` | Preview object, hotkey handling, `Calculate()` per frame, placement (`StartPlaceBuilding` -> `PlaceBuildingRemote`), ammo (`AMMO_PER_BUILD = 10`), `IsOk()` placement validity, `GetCollidingNeighbors()` (probe-sphere adjacency used by placement *and* by the collapse check). |
| `BuildingCalculation.cs`, `WallManager.cs`, `FloorManager.cs`, `RampManager.cs`, `IBuildingCalculation.cs` | Grid snapping and the "where does the preview go" fallbacks (raycast cascades). Roof reuses `FloorManager`. |
| `BuildingUtils.cs` | `GetAnglesForBuilding` (yaw quantised to 0/90/180/270), `IsBuildingPositionOverlapsNonBuildableArea`, ray from screen centre. |
| `Building.cs` (+ `WallBuilding/FloorBuilding/RoofBuilding/RampBuilding.cs`, `SimpleEditableBuilding.cs`, `DirectionalEditableBuilding.cs`) | The placed piece: health, material, shape state (which `BuildingOption` child is active), edit toggling, destroy/collapse logic, damage (`IDamageable`), traps, effects hooks. The four subclasses only hold the **edit-mask -> shape tables**. |
| `BuildingNetworkController.cs` | One per map scene (on the `GameManager` object). Id map `string -> Building`, position grid `Vector3 -> List<Building>`, scene-building registration, **all building RPCs** (see section 5). |
| `BuildingOption.cs`, `BuildingPart.cs`, `BuildingInsideCollider.cs`, `IntersectionPoints.cs`/`IntersectionPoint.cs` | Prefab child per shape; solid-collider activation delay and push-out; probe points. |
| `ToggleableBuildingPart.cs`, `PyramidToggleableBuildingPart.cs`, `EditCanvas.cs` | Edit tiles (layer `ToggleableBuilding` 18) and the edit HUD helper. |
| `EditingManager.cs` | Edit-state input handling (raycasts, confirm / reset / cancel, touch variants). |
| `BuildingEffects.cs`, `DissolveEffect` | Pure visuals (colour/alpha, shake animation, particle effects). |
| `BuildingsSettings.cs`, `BuildsMaterialStatsDatabase.cs`, `Justplay/Equipment/BuildsMaterials/*.cs` | ScriptableObject data: initial health fraction, materials (health per level). |
| `BuildingMaterialPickup.cs` | Pickup that adds materials. |
| `DoorOption.cs`, `Door.cs` | The only interactive shape (doors) - replicated through `ExecuteGenericRemote`. |
| `NetworkBuildingManager.cs`, `TrappingManager.cs`, `Trap.cs` | **Legacy / unreachable** (see 5.4, 8). |
| `EditMenuManager.cs`, `EditHudScene` (`Other/EditHud`) | **Not building edit**: this is the mobile HUD *button layout* editor (see 7). |

## 2. Per-frame / per-tick flow

All of it is `Update`-driven on the **local human player**. There is no `FixedUpdate`, no network tick; buildings carry no per-tick network state.

**`PlayerBuildingManager.Update`** (`PlayerBuildingManager.cs`): returns early when `GameManager.IsPaused`, not my player, `!playerController.CanAct`, free-cursor mode, or an ability is channelling. Then `UpdateScrollPosition()` (mouse wheel cycles `buildingTypeIndex` through the 4 types, Rewired action `ScrollBuildings`) and, for each state manager: if it is the active state -> `UpdateState()`, otherwise `CheckInitiated()` can switch state (e.g. pressing a build hotkey enters BUILDING, hovering an own piece while pressing Edit enters EDITING).

**BUILDING state, each frame** (`BuildingManager.UpdateState`):
1. `CheckInitiated()` - hotkey (Wall/Floor/Ramp/Roof) -> `SelectBuilding(type)`; one-tap-build option (mobile) places immediately.
2. `timeFromLastBuild += dt`.
3. `UpdateBuilding()` -> `Calculate(type)` runs the snap cascade for the current type (a handful of `Physics.Raycast` + `OverlapSphere` calls), activates/deactivates the preview object, colours it right/wrong, and `MoveRenderer` lerps only the *visual* child over `animationDuration` (0.04 s) so the preview "slides" between slots.
4. `RotateBuilding()` - `Rotate` key (R) adds 90 deg to `rotationModifier`, **ramps only**.
5. If `Place` (left mouse) is held -> `StartPlaceBuilding()`: blocked when the game is in the pre-start wait with movement allowed, player frozen, preview inactive, preview red, or `timeFromLastBuild < timeBetweenBuilds` (**0.01 s** in the prefab, not the 0.1 s code default). Holding the button repeats placement every `timeBetweenBuilds`.
6. `BuildingNetworkController.LateUpdate`: `Physics.SyncTransforms()` when dirty (pieces moved/spawned this frame).

**EDITING state** (`EditingManager`): `CheckInitiated()` runs every frame in any non-editing state: ray from screen centre, up to `rayCastMaxDistance` (100 m) against layers Ramp|Floor|Wall|Roof, then BuildingEdit (27); if the hit piece is within edit range and mine (or a teammate's in team modes - client-side check only), the edit prompt shows and pressing Edit (default G) calls `StartEditing`. While editing, `UpdateState` each frame: leave if out of range (`IsCloseToBuilding`), ResetEdit (right mouse) resets all tiles, Place held + ray against layer ToggleableBuilding (18) toggles the tile under the crosshair, release / Edit-again confirms.

**Coroutines on a `Building`**: `DieAnimationCoroutine` (fade 0.1 s then `SetActive(false)`; it sends the kill RPC *first*), `DestroyBuildingIfNeededCoroutine` (waits `neighborsTimeToDie` = **0.3 s** in the prefab, then kills and recurses into neighbours), `InitialHealthRegenCoroutine` (no-op with the shipped asset, see 3.3), `DummyCoroutine` (10 s lifetime for "dummy" pieces, unused path), `MoveRenderer/RotateRenderer` (cosmetic), `BuildingPart.ActivateColliderDelayedCoroutine` (async `UniTask`: collider turns solid after 0.05 s with no player body/head overlapping).

## 3. Data (real values)

### 3.1 Grid and dimensions (all from `RE/pieces.csv`, `RE/piece_options.csv`, `RE/prefab_*.txt`)

* `PlayerBuildingManager.sizeX = 5` (cell width in x and z), `sizeY = 3.5` (storey height). Both are **static field initialisers, not serialized** (`PlayerBuildingManager.cs`). `sizeXY = (5 + 3.5)/2 = 4.25` (computed in `Awake`).
* Prefabs: `EXP/Resources/{Wall,Floor,Ramp,Roof}.prefab` (prefab roots at arbitrary scene positions; ignore). Real mesh extents come from `EXP/Mesh/*.asset` `m_LocalAABB`:

| Piece | `BuildingType` | Mesh | Size x,y,z (m) | Pivot / grid centre | Placed layer | Solid collider | Edit trigger collider (layer BuildingEdit 27) |
|---|---|---|---|---|---|---|---|
| Wall | 0 | `Wall_New` | 5.0 x 3.5 x 0.099 | centre of the wall face; centre y = 3.5k + 1.75; stands on a cell **edge** | Wall (9) | `MeshCollider` (`Mesh/Wall`) | Box 5.15 x 3.5 x 0.06 |
| Floor | 1 | `Floor_New` | 5.0 x 0.099 x 5.0 | centre of cell, y = 3.5k (slab spans y 0..0.1 above it) | Floor (11) | Box 5 x 0.1 x 5 (+ inner Box 4.8 x 0.01 x 4.8) | Box 5 x 0.1 x 5 |
| Ramp | 2 | `Ramp_New` | 5.0 x 3.56 x 5.05 | centre of cell, y = 3.5k + 1.75; slope rises 3.5 over 5.0 (35 deg; edit box is tilted -35 deg) | Ramp (10) | `MeshCollider` (`Mesh/Ramp`) | Box 5 x 0.2 x 6 tilted -35 deg |
| Roof | 3 | `Pyramid_New` | 5.0 x 1.82 x 5.0 | centre of cell, y = 3.5k (same call as floor); pyramid apex 1.82 above | Roof (12) | `MeshCollider` (`Mesh/Pyramid`) + 4 flat boxes | (none) |

* While previewing, the whole piece is on layer **Building (14)**; `PlaceBuilding` calls `SetBuildingLayer` which re-layers every child still on layer 14 to the type layer. Tags `Wall/Floor/Ramp/Roof` are used by raycast hit tests (`CompareTag`). Layer indices from `EXP/../ProjectSettings/TagManager.asset`: Wall 9, Ramp 10, Floor 11, Roof 12, Trap 13, Building 14, Plane 15, Ground 16, BuildingIgnoreRaycast 17, ToggleableBuilding 18, OurPlayer 19, Prop 26, BuildingEdit 27, NonBuildable 29, InvisibleWall 30.
* `IntersectionPoints` (support / overlap probes): every option lists 6-12 child transforms flagged `IsEdge`; piece-root-local coordinates in `RE/intersection_points.csv` (e.g. full wall: bottom-centre (0,-1.75), top-centre (0,1.75), mid-left/right (+-2.5,0), centre, plus 2 *edge* points near the top corners; full floor: 4 edge midpoints + 8 *edge* points near the corners).
* The `Plane` helper (an invisible 100 x 100 m `MeshCollider`, layer Plane 15, tag Plane, `EXP/GameObject/Plane.prefab`; two are instantiated per map by `Map.Awake`) is repositioned each frame to a "virtual slot" so that aiming at empty air still gets a raycast hit (see 4.1).

### 3.2 Materials, health, cost

* `EXP/Resources/BuildsMaterialStatsDatabase.asset` -> two materials, `_defaultBuildsMaterial: lol.1v1.buildsmaterial.default`:
  * `EXP/MonoBehaviour/Default_0.asset` (`lol.1v1.buildsmaterial.default`): **Health 150**, 1 level.
  * `EXP/MonoBehaviour/Golden.asset` (`lol.1v1.buildsmaterial.golden`): **Health 150**, 1 level (only the render material differs).
  So **piece health is 150 for every piece type** (no per-piece multipliers anywhere). `BuildsMaterialStatsDatabase._csvPath` (editor CSV import) is not used at runtime.
* `Building.MaxHealth = round(material.Health x creator.HPMultiplier)` (`Building.SetBuildingMaterial`). `HPMultiplier` defaults to 1; `CityOfGoldPassive` (champion Caesar, `EXP/MonoBehaviour/City Of Gold.asset`) switches the player's material to Golden and sets `HPMultiplier = 1 + BonusHPPercentage/100` with `BonusHPPercentage` = 20 (levels 1-7), 40 (8-9), 60 (10-11) -> 180 / 210 / 240 HP.
* `EXP/Resources/BuildingsSettings.asset`: `_initialHealthPercentage: 1`, `_initialHealthRegenDuration: 3.5`, `_initialHealthRegenInterval: 0.25`. With percentage 1 a placed piece starts at **full health** and the regen coroutine restores 0 (the "build up from 50 %" feature exists in code but is configured off).
* **Cost**: `BuildingManager.AMMO_PER_BUILD = 10` materials per placed piece, any type. Skipped when `ModeInfo.IsBuildingAmmoUnlimited`.
* Per-mode parameters (`RE/mode_building_params.csv`, from `ignored/re/modes.csv`, 85 modes): `IsBuildingAmmoUnlimited / StartingBuildingMaterialAmount / DefaultBuildingMaterialsPerBuilding / BuildsDisabled / DoAmmoAndMaterialsDropOnDeath`:

| Profile | Modes (count) |
|---|---|
| unlimited, start 150, 50 per building, builds on | 56 modes: all 1v1/2v2/..., Clash, BoxFight, Zone wars, Farm, Practice, WeaponTest, AimTrainer, tutorials, Zombies, Teams, Pumpkin... |
| unlimited, builds **disabled** | 6: `Gulag`, `Gulag_2v2`, `Gulag_Custom`, `PipeRun`, `PipeRun_Custom`, `PipeRun_Race` |
| **limited**, start 0, 20 per building, drop on death | 12 BR-type: `BattleRoyaleFirstMatch`, `BotsPracticeMatch(FTUE)`, `GrandBattleRoyale`, `GrandBattleRoyale_Duos`, `Showdown`, `_Duos`, `_Trios`, `_Squads`, `_FTUE`, `_Custom`, `_Offline` |
| limited, start 0, 20 per building, no drop | 4: `MiniBattleRoyale`, `MiniBattleRoyaleBots`, `MiniBattleRoyaleBotsTeams`, `MiniBattleRoyale_Duos` |
| limited, builds disabled ("zero builds") | 3: `GrandBattleRoyaleZeroBuilds`, `ShowdownZeroBuilds`, `ShowdownZeroBuilds_Duos` |
| limited, start 100, 50 per building | `LOLBall`, `LOLBall_Custom` |
| limited, start 0, 50 per building | `GrandBattleRoyale_Custom` (drop on death), `MiniBattleRoyale_Custom` |

  The prefab default `BuildingAmmo` is 1500 (ObscuredInt, `fakeValue: 1500` = real value `1962799682 xor 1962801054`, verified); `PlayerBuildingManager.Start` replaces it with `StartingBuildingMaterialAmount` when the mode is not ammo-unlimited.
* Tunables serialized on the player prefab (`EXP/Resources/PolyPlayer.prefab`, the only prefab with `PlayerBuildingManager`; `PUN2Player.prefab` has none) - these **override** the code defaults:

| Field | Prefab value | Code default |
|---|---|---|
| `timeBetweenBuilds` | 0.01 s (ObscuredFloat `fakeValue`, see open questions) | 0.1 |
| `neighborsTimeToDie` | 0.3 s | 1.0 |
| `animationDuration` | 0.04 s | 0.1 |
| `trapAmmo` | 2 | 4 |
| `controllerEditDelay` | 0.15 s | 0.15 |
| `rayCastMaxDistance` | 100 m | 100 |
| `wallMaxDistance / floorMaxDistance / rampMaxDistance / roofMaxDistance` | 1.3 / 1.75 / 2.1 / 2.5 (x `sizeXY` 4.25) | same |
| `HPMultiplier` | 1 | 1 |
| `isRemote` | 1 | true |

  -> placing range limits: wall 5.525 m, floor 7.44 m, ramp 8.93 m (all from the player's feet position, `FloorManager`/`WallManager`/`RampManager`); roof placement uses the floor range (1.75), but **edit range** uses roof 2.5 x 4.25 = 10.6 m from the player's centre (`feet + 0.9 m`) to the piece pivot (`IsCloseToBuilding`).
* **Damage to buildings per weapon** (`RE/weapon_building_damage.csv`, 96 weapon assets, source `EXP/MonoBehaviour/<weapon>.asset` `_statsByLevel/*/DamageSettings/DamageToBuildings`). Building damage is **flat across levels** (it does not scale with weapon level, unlike player damage):

| Weapon asset | Attack | `DamageToBuildings` | pellets | notes |
|---|---|---:|---:|---|
| Default Pickaxe / BR / Loadout / Zombie Pickaxe | Melee | 75 | 1 | `PlayHitAnimationForBuildings: 1`, harvests materials |
| Pickaxe (levelled) | Melee | 30 | 1 | |
| Default Assault Rifle | Hitscan | 30 | 1 | |
| 9mm Pistol / MK-7 / Plasma Rifle | Hitscan/Proj | 24 | 1 | |
| Auto Pistol 15, Burst AR 22, SCAR 22, Micro SMG 16, Tactical SMG 20, Spec Ops AR 37 | Hitscan | as listed | 1 | |
| Pump Shotgun 5, Automatic Shotgun 4, The Shorty 6, Default Shotgun 5, Hellfire Shotgun 15 | Hitscan | per pellet | 10 / 10 / 10 / 10 / 5 | pellets sum on one building (`ShotsCounter`) |
| Automatic Sniper 38, Military Sniper 70, Desert Eagle 90, Railgun 140, **Default Sniper 1000** | Hitscan | | 1 | 1000 one-shots any piece |
| RPG 120, Grenade Launcher 70 | Projectile (explosive) | 120 / 70 | 1 | `WeaponBaseData` copies `DamageToBuildings` into `ExplosionData.DamageToBuildings` |
| Healing/Shield Potion, LOLBall | SelfUse | 0 | | |

  Per-hit formula (`CombatHelper.CalculateDamageResult/CalculateHitResult`): `round(DamageToBuildings x shotsHit x distanceMultiplier)` (`ceil` if < 1), times the attacker's `OffenceMultiplier` (applies to non-self `IDamageable`s, so also buildings). No headshots on buildings (`isHeadShot: false`). Abilities use per-ability fields (`ExplosionDamageToBuildings` on Snowball etc.; Aqua Cannon checks `HitType.Building`) - combat map.
* **Material pickup** (`EXP/GameObject/BuildingMaterialPickupable.prefab`): `_defaultBuildingMaterialAmount` = **100** (ObscuredInt, `fakeValue 100`; code default 250), `_pickUpOnTouch 1`, `_pickupDelay 0.5 s`, `_pickupAnimationTime 0.1 s`. Spawned data `[droppedById, dropForce, amount]` (amount at `InstantiationData[2]`; `amount <= 0` -> 100). `SupplyCrate` has `_buildingAmmoToDrop = 50` (code) but `_buildingAmmoDropChance: 0` in every `BR_City` crate -> crates there never drop materials (`BR_City.unity`).
* **Harvest bonus**: `Construction Armor` (`EXP/MonoBehaviour/Construction Armor.asset`, `lol.1v1.armors.body.construction`) has `BonusMaterialHarvestMultiplier: 0.25` at every level; `AddBuildingAmmo` does `ceil(amount x MaterialHarvestMultiplier)`.

### 3.3 Scene-placed buildings and no-build volumes

* 13 map scenes contain pre-placed `WallBuilding/FloorBuilding/RampBuilding/RoofBuilding` objects registered at load as "scene buildings" (`BuildingNetworkController.InitializeSceneBuildings`): 7,279 pieces in total (`RE/scene_buildings.csv`; e.g. `BR_City` 1,015 = 643 wall + 305 floor + 66 roof + 1 ramp, `Clash_City` 72, `BR_Mega` 1,629, `LongTutorial` 247). Serialized `MaxHealth` values on them: 150 (6,827), 75 (312), 300 (110), 225 (26), 450 (4) - **scene buildings keep their serialized health; the material only applies to player-built pieces** (`Initialize` skips `SetBuildingMaterial` for `IsSceneBuilding`). `AmountOfMaterialInBuilding` (melee harvest budget) is 10/20/30/40/60 on destructible ones (4,742 pieces have 0 -> use the mode default). `IsProp` is true for roughly 40-50 % of the walls (props ignore edit RPCs, skip the collapse check and keep their scale).
* **No-build volumes** = GameObjects on layer `NonBuildable` (29) with BoxColliders (`RE/nonbuildable_volumes.csv` counts, `RE/nonbuildable_boxes.csv` world-space centre/size/scale/rotation of all 503 boxes). Counts: BR maps 35-127 (most are the zone around golden loot boxes), BoxFight 5, Zombies 4, ZoneWars/Cubes 58, LOLBall_Arena 2 (`NoBuildsZone`), tutorials 1. Test: `Physics.OverlapSphere(position, sizeXY/3 = 1.4167, layer 29) > 0` -> invalid. There is **no storm/zone rule and no `GameProtectionManager` rule** for building (`GameProtectionManager` is only a speed-hack detector that leaves the room).
* `InvisibleWall` (30) volumes act as "ground" for support/adjacency tests and are part of the placement raycast mask.

## 4. Grid / snapping maths (with a worked example)

Let `Round` be `Mathf.Round` (banker's rounding on exact .5), `S = 5`, `H = 3.5`, player feet `P`, camera-ray hit `h`.

**Facing direction** (`BuildingUtils.GetAngles`, `PlayerBuildingManager.GetPlayerDirection`): yaw `a` in [0,360): `a > 315 or a <= 45` -> +Z (building yaw 0); `45 < a <= 135` -> +X (yaw 90); `135 < a <= 225` -> -Z (yaw 180); `225 < a <= 315` -> -X (yaw 270). The preview yaw is that building yaw (+ `rotationModifier` for ramps, in 90 deg steps via the Rotate key).

**Per type** (`WallManager`, `FloorManager`, `RampManager`, `BuildingCalculation`):

| Type | Position from hit `h` (direction `d` = facing unit vector) |
|---|---|
| Wall | `x = Round((h.x - d.x*S/2)/S)*S + d.x*S/2`, `y = Round((h.y - H/2)/H)*H + H/2`, `z = Round((h.z - d.z*S/2)/S)*S + d.z*S/2` (cell **edges** on the facing axis, cell centres on the other) |
| Floor / Roof | `x = Round(h.x/S)*S`, `y = Round(h.y/H)*H`, `z = Round(h.z/S)*S` |
| Ramp | `x = Round(h.x/S)*S`, `y = Round((h.y - H/2)/H)*H + H/2`, `z = Round(h.z/S)*S` |

* The "virtual slot" planes: `CreatePlaneWall` puts the 100 m plane vertically at `gridAligned(P) + d*S/2` (grid-aligned = same Round on `P`, y with `H`); `CreatePlaneFloorBottom/Top` put it horizontally at the floor under / above the player (`y_top = Round(P.y/H)*H + H`); `CreatePlaneRamp` tilts it -35 deg. They give the crosshair something to hit in mid-air. If the preferred slot fails (too far, touching an existing piece, `IsOk()` false), each calculator falls back through up to 3 alternatives (e.g. wall: one storey lower `y -= H`, or the plane position; ramp: `Ramp1/2/3`; floor: `CalculateFloor2` with `hit + d/2`). Constants: `DISTANCE_FROM_CAMERA 2.5`, `BUILDING_OFFSET 0.2` (ground-align raycast from 2.5 m ahead of the camera on the Ground layer, +0.2 m hit offset).
* Range checks (feet-to-slot distance): wall `< 1.3 x 4.25 = 5.525`, floor/roof `< 1.75 x 4.25 = 7.4375`, ramp `<= 2.1 x 4.25 = 8.925`; wall must also not be behind the player (`dot(slot_xz - P_xz, forward) >= 0`).
* **Placement validity** (`BuildingManager.IsOk`, `PutAtPlanePosition`, `IsTouchingSomething`): (1) `IsBuildingPositionOverlapsNonBuildableArea` is false; (2) either any collider tagged `Ground` lies within `OverlapSphere(position, sizeXY/2 = 2.125)` **or** `GetCollidingNeighbors(preview, physicalLayerMask, r)` is non-empty - i.e. a probe point of the preview (non-edge points, `r = 0.47`; `IsOk(3f)` is the "red but allowed" probe for floors) touches Ground/Floor/Wall/Ramp/Roof/BuildingIgnoreRaycast/InvisibleWall colliders; (3) no existing building in the same slot: `BuildingNetworkController.GetTouchingSomething(position, building)` looks up the **exact `Vector3` key** in `_buildingsGrid` for the same `BuildingType` (wall rotation does not matter: one wall per edge slot), plus the Roof<->Ramp special case (a roof at `y` conflicts with a ramp at `y + 1.75`, and vice versa). Ramp-vs-ramp contacts with the same yaw and the same `y` are ignored as neighbours.
* Layer masks (`PlayerBuildingManager.Awake`): placement/edit raycast `Plane|Ramp|Floor|Wall|Roof|InvisibleWall` (**not Ground**; ground is only raycast in the wall/ramp "align to ground" step with mask Ground), edit `Ramp|Floor|Wall|Roof`, physical `Ground|Floor|Wall|Ramp|Roof|BuildingIgnoreRaycast|InvisibleWall`, physicalNoGround the same without Ground.

**Worked example** (player feet `P = (12.3, 7.2, -3.9)`, yaw 100 deg -> facing +X, building yaw 90):
* `gridAligned(P) = (Round(2.46)*5, Round(2.057)*3.5, Round(-0.78)*5) = (10, 7, -5)`.
* **Wall**: the wall plane sits at `(10,7,-5) + (1,0,0)*2.5 = (12.5, 7, -5)`. Crosshair ray hits it at `h = (12.5, 8.4, -4.2)` -> `x = Round((12.5-2.5)/5)*5 + 2.5 = 12.5`; `y = Round((8.4-1.75)/3.5)*3.5 + 1.75 = Round(1.9)*3.5 + 1.75 = 8.75`; `z = Round(-4.2/5)*5 = Round(-0.84)*5 = -5`. Wall centre `(12.5, 8.75, -5)`, yaw 90 (its 5 m width runs along z, on the cell edge x = 12.5, spanning y 7.0..10.5). Distance from `P` = 1.91 m < 5.525 -> allowed if not in a no-build zone and ground/neighbour contact exists.
* **Floor** for a hit `h = (13.7, 7.1, -8.2)`: `(Round(2.74)*5, Round(2.03)*3.5, Round(-1.64)*5) = (15, 7, -10)`; distance 6.67 m < 7.44 -> ok. **Ramp** at the same hit: `(15, Round((7.1-1.75)/3.5)*3.5 + 1.75, -10) = (15, 8.75, -10)`, distance 8.14 < 8.925.
* Keys in the position grid are the exact float vectors above, so a Rust port can use integer lattice coordinates: floor/roof `(i, k, j) = (x/5, y/3.5, z/5)`, wall = two half-integer edge axes, ramp `y = 3.5k + 1.75`. Slot identity = `(BuildingType, position)` (plus the roof/ramp offset rule).

## 5. Networking

Nothing about buildings uses `OnPhotonSerializeView`, room/player custom properties or `RaiseEvent`. Everything is **RPCs on the PhotonView of the scene `GameManager` object** (`sceneViewId: 1` in `NormalMap.unity`, owned by the master client; `BuildingNetworkController` is `MonoBehaviourPun`), plus normal pickup instantiation. Full table with args/targets/sources: `RE/building_rpcs.csv`. Summary:

| RPC | Sent by | Target | Carries | Receiver behaviour |
|---|---|---|---|---|
| `CreateBuildingRemote` | placing client | All (unbuffered) | type (enum), position (Vector3), rotation (Quaternion), **id = `Guid.NewGuid().ToString()`**, creatorId (ActorNumber), materialId string, material level (always 1), creation time (`PhotonNetwork.Time`) | every client spawns the piece from `MF_AutoPool` (**not** `PhotonNetwork.Instantiate`; no PhotonView per piece), sets material/HP, registers id + grid slot, decrements the *creator's* mirrored ammo by 10 (if not unlimited) |
| `HitBuildingRemote` (5-arg) | shooter client | All | id, damage (already final), playAnimation, hitWithMelee, playerId (+info) | every client `TakeHit`; the **attacker's** client alone (`info.Sender.IsLocal`) runs the kill check |
| `HitBuildingRemote` (3-arg) | master client (explosions without a player source) | All | id, damage, playAnimation | `isLocal = IsMasterClient`, so the master runs the kill check |
| `DestroyBuildingRemote` | whoever notices `Health <= 0`, or master (collapse / clear) | All | id | everyone removes it from id-map and grid; **master** then runs the support flood-fill on the neighbours |
| `BuildingShapeChangedRemote` | editing client on confirm | All | id, childIndex, rotation (Vector3? or null), scale (Vector3? or null), forceValid | everyone switches the active option child; master checks unsupported neighbours |
| `KillAllBuildingsRemote` | `ClashModeManager` at round reset (`shouldKillSceneBuildings: false`) | All | bool | only the master executes: kills every player-built id |
| `ExecuteGenericRemote` | `DoorOption.Interact` | Others | id, method name (`ChangeDoorRotation`), params (door position, rotation, angle) | reflection call on a registered method |
| `PickUpRemote` (on the pickup's own view) | picker | All | PlayerId, pickup mode | each client adds materials to that player's mirrored ammo |
| `PhotonNetwork.InstantiateRoomObject` (pickups) | master (death drop, supply crate) | room object | `[droppedById, dropForce, amount]` | spawns `BuildingMaterialPickupable` |

### 5.1 Who decides what (all "authority" in the shipped client)

* **Creation**: the placing client. Nothing re-checks ammo, range, ground contact, no-build zone, rate (`timeBetweenBuilds`) or slot occupancy on any other machine. A cheating client can create anywhere for free; the only deterministic protection is the duplicate rule below.
* **Duplicate slot / simultaneous placement**: in `Building.Initialize`, *before* the new piece is registered, `GetTouchingSomething` looks for an existing piece in the same slot; the one with the **smaller `TimeCreated` wins**, the loser is `SetActive(false)` and the master tries `KillBuilding(loser.ID)`. Quirk: for the new piece the id is not yet in `_buildingsIdMapping`, so that kill call is a no-op and the deactivated duplicate stays registered (`CreateBuildingRemote` registers it right after). **(inferred from code order, not run.)**
* **Damage**: computed by the shooter's client (weapon stats, falloff, offence multiplier) and applied by everybody as received. Building health is therefore **replicated by replaying every hit RPC**; there is no health snapshot.
* **Destruction**: `Building.TakeHit` on the attacker's client clamps health to 0 and queues `Die()` at end of frame; `DieAnimationCoroutine` calls `KillBuilding(ID)` immediately (visual fade is local). So the kill is client-triggered, not master-decided (except for explosions with no player source).
* **Chain collapse (the only master-authoritative rule)**: on `DestroyBuildingRemote` the master collects the destroyed piece's `GetAdjacentBuildings` (probe spheres incl. edge points, radius 0.2, mask physicalNoGround). If every neighbour `IsTouchingGround()` (probe non-edge points r 0.47 vs layer Ground) nothing more happens; otherwise for each neighbour `DestroyBuildingIfNeeded`: `CheckIfNeedsToBeDestroyed()` does an iterative DFS over adjacent buildings (adjacency with `includeEdges: false`, r 0.47, mask NoGround); if **no** building in the connected component `IsTouchingAnything()` (Ground or InvisibleWall) the piece is marked dead, waits `neighborsTimeToDie` (0.3 s), calls `KillBuilding`, and recurses on its own neighbours. Static (`IsStatic`) / `IsUnchangeable` pieces are never killed by collapse. Edit confirmation runs the same logic for pieces that lost adjacency because of the new shape.
* **Edit validity**: only the editing client's lookup `toggled mask -> BuildingShapeState` (`edit_patterns.csv`); an invalid mask cancels locally (`CancelEdit`). The RPC carries just `(childIndex, rotation, scale)`, so **a server must re-validate the triple** against that table (and that the sender is the creator / a teammate; the "owner or teammate" rule is only enforced in `EditingManager.HandleEditRay`).
* **Ammo accounting**: authoritative on the owner only (`BuildingManager._ammo`, an `ObscuredInt` anti-cheat wrapper). Remote observers keep a *mirror* (`PlayerBuildingManager._currentAmmo`) updated by the RPCs above (`-10` on create, `+ceil(amount x harvest)` on melee hits and pickups); it is only used for the **death drop amount** (the master drops `CurrentAmmo` as one pickup when `DoAmmoAndMaterialsDropOnDeath`).

### 5.2 Id scheme

* Player-built: 36-char GUID string made on the placing client. Scene-placed: **decimal index `i` of the building in `BuildingNetworkController._sceneBuildings`** (serialized list in the scene YAML; only entries with `IsSceneBuilding && !Initialized` are registered), so ids are identical on all clients because every client loads the same scene. `BuildingNetworkController.OnValidate` rebuilds the list with `FindObjectsOfType<Building>` when it is empty (editor only), hence list order = editor discovery order and must be read from the YAML, not recomputed.
* Position grid key: `GetGridSnappedPosition` rounds each coordinate to 1e-3 for scene pieces and on removal; newly created pieces are keyed by the *exact* RPC `position`.

### 5.3 Late join / reconnect

No code replays existing buildings to a joiner: builds are **not** buffered RPCs (`RpcTarget.All`, not `AllBuffered`; the only `AllBuffered` in the game are skins and party-room setup) and no `OnPlayerEnteredRoom` handler sends them. This is consistent with the room being closed after the game starts (`PhotonNetwork.CurrentRoom.IsOpen = false` in `GameStarter`/`InGameGameStarter`) and `Assets/Scripts/GameManager.cs:550-562` kicking players that join later than `FirebaseGameModesData.LateJoinKickDelay` after `gameStartTimestamp`. **A replacement server that allows reconnect must snapshot all buildings (id, type, position, rotation, shape state, material, creator, health, creation time, door angle).**

### 5.4 Legacy / dev-only RPCs

`NetworkBuildingManager.ActivateBuilding/BuildingStatusUpdate` and `BuildingManager.ActivateBuilding/BuildingStatusUpdate` are an older master-instantiates-room-object path with no call site in the shipped code (`PlaceBuildingRemote` uses `CreateBuildingRemote`) - dead **(inferred)**. `SetBuildingInfinityHealthRpc` / `SetBuildingsInfinityHealthRpc` live only in the dev menu (`ignored/decompiled/1v1.DevSettings/DEVMenu/Remote/PlayerRemoteTools.cs`): set `Health = int.MaxValue` (or `MaxHealth`) on one building / all of an actor's buildings on every client. Not part of normal play.

## 6. Edit mode (patterns, tiles, shapes)

Edit mode is **tile-toggling inside the 3x3 (wall), 2x2 (floor, roof) or arrow-ramp grid of a piece**; confirming picks a pre-authored shape (a child "option" of the prefab) from a lookup table keyed by the bitmask of still-solid tiles. All four tables are data in code (`toggled_to_state` dictionaries) and are extracted to **`RE/edit_patterns.csv`** (86 rows: 28 wall, 15 floor, 15 roof, 28 ramp; columns piece, mask, option index/name, rotation y, scale, tiles kept). Prefab option lists (`RE/piece_options.csv`):

| Piece | Tiles (`Toggleables` order) | Options (child index -> name) | Table rows |
|---|---|---|---|
| Wall (9 bits, tile 0 = MSB, 1 = solid) | TL, TC, TR, ML, MC, MR, BL, BC, BR | 0 FullWall, 1 CenterDoor, 2 RightDoor, 3 CenterWindow, 4 LeftWindow, 5 HalfWall (scale y 0.8), 6 LowWall (scale y 0.6), 7 BottomRightTriangle, 8 TopLeftTriangle, 9 DoubleWindow, 10 CenterHalfFloorDoor, 11 LeftHalfFloorDoor, 12 RightSmallLowWall, 13 LeftDoorRightWindow, 14 LeftSideWall, 15 RightSmallSideWall, 16 Arch, 17 LeftHalfArch | 28 (mask 511 -> 0) |
| Floor (4 bits) | TL, TR, BL, BR | 0 FullFloor, 1 3/4Floor, 2 RightHalfFloor, 3 TopLeftCorner, 4 TopLeftBridge | 15 (mask 15 -> 0) |
| Roof (4 bits, tiles move 1 m on toggle) | TL, TR, BL, BR | 0 Roof (pyramid), 1 LeftHalfPyramidRamp, 2 TopLeft1/4thInvertedPyramid, 3 BottomLeft1/4thPyramid, 4 TopRightHalfInvertedPyramid | 15 |
| Ramp (arrow slots) | TL, TC(arrow), TR, ML(arrow), MR(arrow), BL, BC(arrow), BR; GetStateByToggled sums the 4 arrow tiles: 3 bits each (LEFT 1, RIGHT 2, UP 3, DOWN 4, in order TC, ML, MR, BC) | 0 FullRamp, 1 Half Ramp, 2 "1 Shaped" (L) Ramp, 3 U Shaped Ramp | 28 |

* Rotations in the tables: `defRot` 0, `rightToLeftRot` 90, `topToBotRot` 180, `leftToRightRot` 270 (y axis, applied to the option child's local euler); scales `(1,1,1)`, flipped `(-1,1,1)`, wall `halfWall (1,0.8,1)`, `lowWall (1,0.6,1)`. Any mask **not in the table** is invalid (tiles shown red, confirm cancels).
* Interaction: Edit (default G) starts; Place (LMB) + dragging over tiles toggles them - `SimpleEditableBuilding.HandleToggle` locks the drag to "turn off" or "turn on" for the first tile touched; ramps use `DirectionalEditableBuilding.HandleToggle` (pick a start tile, extend through arrows) which only allows connected shapes; ResetEdit (RMB) restores the full piece; confirm on release (`EditOnRelease`), Edit-again, or `ConfirmEdit`. Edit range: `IsCloseToBuilding`. Pieces with traps, dummies, or not yet placed cannot be edited. Door options (`DoorOption`) are interactable with E (`Interact`, action 9): `door.transform.RotateAround(pivot, up, +-90)` and the new pose is sent via `ExecuteGenericRemote` (`Others`); `GetRotationAngle` picks the swing direction away from the player; walking into a door auto-opens it when the `AutoOpenDoors` setting is on.
* `OriginalShapeState` always holds the last confirmed shape; `CancelEdit` restores it.
* **"Full floor" `BuildingOption`**: scenes `Maps/1v1_Clash/Clash_Western` and `Maps/LOL_Ball/LOLBall_Western` have a root object `FullFloor` carrying a bare `BuildingOption` (a decorative copy, **(inferred)** - not a separate edit pattern). `FullFloor` is also simply option 0 of the Floor prefab.
* `EditHud` (`Other/EditHud`) and `EditMenuManager` are **not** a building feature: they are the mobile on-screen button layout editor (`GameProperties._hudEditSceneName`, saves `ControlsPreset` JSON via `SettingsManager`, returns through `ClearMemorySceneMove`). `BuildingStyleOptions` (5 cosmetic styles in `PlayerPrefs` key `SelectedOption`) is a UI toggle with no gameplay effect **(inferred)**.

## 7. Input / HUD

Rewired actions (`DEC/RewiredConsts/Action.cs`): `Wall=2, Floor=3, Ramp=4, Roof=5, Trap=6, Edit=7, ResetEdit=8, Interact=9, Rotate=10, ScrollBuildings=11, Place=16, Shoot=18, ChangeControllerState=25, ScrollWheel=28`. Default PC bindings from `EXP/GameObject/Input Manager.prefab` (keyboard map 0): **Wall Z, Floor X, Ramp C, Roof V, Trap Y, Edit G, Interact E, Rotate R** (keyCodes 122/120/99/118/121/103/101/114); mouse map: **Place = mouse element 3 (left button, same as Shoot) , ResetEdit = element 4 (right button)**, wheel = ScrollBuildings / ScrollWheel (**(inferred)** standard Rewired mouse ids). Mobile / controller variants exist (`UseOneTapBuild`, `SettingsPanel.TouchEdit/EditOnRelease/ResetEditWithoutConfirm/ScrollWheelReset`, `ControllerSettings.*`, controller delayed press `controllerEditDelay`). HUD: `HudManager.SetBuildingAmmo`, `SelectBuilding`; red toast `OnPlayerPlaceBuildingFailed` when ammo `< 10` (throttled to every 2 s). Preview colours (`PolyPlayer.prefab`): right (0.48,0.52,0.97,a 0.43), wrong (0.8,0,0,a 0.43), editing (1,1,1,a 0.24), hit (1,1,1,a 0.30); health alpha lerps 0.4 -> 0.8.

## 8. Unreachable / special features

* **Traps** (`TrappingManager`, `Trap`, `floorTrapPrefab/wallTrapPrefab`, `Trap.Damage = 150`, `trapAmmo 2`): `TrappingManager.CheckInitiated()` always returns false and nothing sets `PlayerBuildingState.TRAP`; only a HUD stub `SelectTrap()` and the Rewired `Trap` action (Y) exist. Dead in the shipped build **(inferred)**; trap prefabs would be spawned with `PhotonNetwork.Instantiate(..., [CreatorId, position])`.
* **Create mode / `CreationManager` + `BuildingData`** (`BuildingData.Compress/Decompress` serialises position, yaw, toggle mask, unchangeable flag, type, colour into ints/strings): sets `IsOneHitBuildings`/`IsUnchangeableBuildings` statics; `CreationManager` is not referenced by any of the 34 scenes (script-histogram, `ignored/re/scenes/*.json`) -> leftover **(inferred)**.
* `LOLBall` hands (`LOLBallHandBall`, `LOLBallManager`) and `PumpkinBallGameManager` toggle `PlayerBuildingManager.enabled` (no building while holding the ball); `LOLBallArena` has `BuildingMatsSpawner` objects.
* Bots never build: `PlayerBuildingManager` is disabled for bots; `BotController.UpdateClosestBuilding` only targets pieces to hit (`GetBuildingsOnHeight(y, threshold)` over the position grid).

## 9. Unity-dependent vs pure logic

| Depends on Unity | How |
|---|---|
| `Physics.Raycast` from the camera through screen centre | all preview placement and edit-tile picking (layers 15,9-12,30 / 18 / 27) |
| `Physics.OverlapSphereNonAlloc` (buffer 16) | non-buildable test, ground contact (tag `Ground`), neighbour/support probes (`GetCollidingNeighbors`), collapse flood fill |
| Colliders: `MeshCollider` (non-convex for solid, **convex + trigger** for the first 0.05 s after placement so overlapping players are pushed out with `RepositionPlayer`), `BoxCollider` | hit detection for weapons (`CombatHelper` raycasts/overlaps reach `Building` via `GetComponentInParent<IDamageable>`), player collision |
| Layers/tags (`Layer.*`, `Tag.*`) | piece type identity and every mask |
| `MonoBehaviour` lifecycle + coroutines + `UniTask.NextFrame` | timers (0.3 s collapse delay, 0.1 s death fade, 0.05 s collider settle) |
| Photon PUN RPC / `PhotonNetwork.Time` / master-client | replication, creation timestamp, collapse authority |
| `MF_AutoPool` | piece pooling (not a gameplay concern) |
| Transform hierarchy | option children (shape = which child is active), intersection point positions, door pivot |
| Materials/`DissolveEffect`/particles/`Animation` | purely visual |

| Pure logic (ports straight across) |
|---|
| Grid quantisation, facing quantisation, per-type snap formulas, range factors (section 4) |
| Slot identity and duplicate resolution by `TimeCreated` |
| HP / material / HPMultiplier / cost / harvest formulas, per-mode parameters, per-weapon `DamageToBuildings` |
| Edit tables (`edit_patterns.csv`): mask -> `(option, yaw, scale)`; validity = membership |
| Support graph: adjacency (probe points vs. neighbour colliders) + "connected to ground" flood fill with the 0.3 s delay (the *geometry test* needs a replacement, the rule is pure) |
| Door state, ammo mirror accounting, pickup amounts |

## 10. Rust / Bevy port notes (building)

* **`rusty1v1-sim` (engine-free)**: `BuildSlot { kind, pos }` on an integer lattice (x,z in 5 m, y in 3.5 m units; wall = half-integer edge coordinate); `Piece { id: u128/Guid, kind, pos, yaw, shape: ShapeState{option, yaw, scale}, material, creator, health, created_at, door_angle }`; pure functions: `facing_quadrant(yaw)`, `snap(kind, hit, facing)`, `in_range(kind, feet, slot)`, `validate_edit(kind, option, yaw, scale)` (table from `edit_patterns.csv` -> `include_bytes!`/generated Rust), `damage_to_building(weapon, pellets, distance, offence)`, `harvest(amount_in_building, health_lost, max_health, mode_default, harvest_mult)`, support flood fill, round-reset clear (`KillAll`). Put the CSVs/RON of pieces, options, intersection points and no-build boxes in `rusty1v1-assets` as build-time data.
* **Server-authoritative upgrade** (original has none): server owns the piece map, validates every create (ammo >= 10 unless unlimited, rate limit, range from the player's server position, `NonBuildable` boxes, ground/neighbour contact, slot free, mode `BuildsDisabled`), applies damage and runs collapse itself (no 0.3 s client coroutine: schedule a server timer), re-validates every edit triple and ownership/team, and snapshots all pieces to joiners/reconnecters.
* **Needs engine/physics replacement**: sphere-vs-collider overlap queries. Because pieces are grid-aligned, the probe test can be analytic: probe points (`intersection_points.csv`) against the other piece's collider boxes/meshes and the map ground collider (`Ground` layer/tag, needs the map static collision from the assets agent); precompute adjacency per piece shape. Hitscan/ray queries against pieces need box/mesh colliders in the physics crate (option colliders listed in `piece_options.csv` / `prefab_*.txt`; floors/ramps/roofs also have thin boxes); the preview raycast is client-only (Bevy picking against the same collider set). Option visuals: use the 5/4/4/18 option meshes (`Mesh/*_New.asset`).
* **Client**: preview entity + slot-fallback cascade is UX and can be simplified (nearest valid slot), but keep the snapping formulas so server and client agree. The ghost "slide" (0.04 s) and dissolve effects are cosmetic.
* **Offline slice (Practice/NormalMap)**: single-player local master; the same sim runs, `IsBuildingAmmoUnlimited` true, 150 HP pieces, pickaxe (75) / weapons break them, edit shapes work - no RPC layer needed.

## 11. Facts other areas must agree with

| Fact | Value | Source |
|---|---|---|
| Grid | 5.0 m (x,z) x 3.5 m (y); sizeXY 4.25 | `PlayerBuildingManager.cs` |
| Piece sizes | wall 5 x 3.5 x 0.099; floor 5 x 0.099 x 5; ramp 5 x 3.56 x 5.05 (35 deg); roof pyramid 5 x 1.82 x 5 | `RE/pieces.csv` |
| Piece health | 150 for every piece, default and golden material; scene pieces keep serialized 75/150/225/300/450 | `Default_0.asset`, `Golden.asset`, `RE/scene_buildings.csv` |
| Initial health fraction | 1.0 (regen disabled in effect) | `BuildingsSettings.asset` |
| City of Gold HP | +20 / +40 / +60 % (levels 1-7 / 8-9 / 10-11) | `City Of Gold.asset` |
| Cost per piece | 10 materials (free in 56+6 ammo-unlimited modes) | `BuildingManager.AMMO_PER_BUILD`, `modes.csv` |
| Start materials | 0 (BR), 100 (LOLBall), 150-but-unlimited (everything else) | `RE/mode_building_params.csv` |
| Per-hit material refund | `ceil(budget x hpLost / maxHp)`, budget = `AmountOfMaterialInBuilding` or mode default (20 BR / 50 other); then x `MaterialHarvestMultiplier` (Construction Armor 1.25) and `ceil` | `Building.TakeHit`, `PlayerBuildingManager.AddBuildingAmmo` |
| Pickaxe vs buildings | Default Pickaxe 75, levelled Pickaxe 30 | `RE/weapon_building_damage.csv` |
| Default sniper vs buildings | 1000 | same |
| Material pickup | 100 (prefab) | `BuildingMaterialPickupable.prefab` |
| Place rate | one piece per 0.01 s while held (prefab `timeBetweenBuilds`) | `PolyPlayer.prefab` |
| Collapse delay | 0.3 s (prefab) | `PolyPlayer.prefab` |
| Layer ids | Wall 9, Ramp 10, Floor 11, Roof 12, Building 14, Plane 15, Ground 16, ToggleableBuilding 18, BuildingEdit 27, NonBuildable 29, InvisibleWall 30 | `TagManager.asset` |
| Authority | creation / damage / edit are client-decided; collapse, clear-all and `HitBuilding(3-arg)` kills are master-decided | `BuildingNetworkController.cs`, `Building.cs` |
| Builds disabled modes | `Gulag*`, `PipeRun*`, `GrandBattleRoyaleZeroBuilds`, `ShowdownZeroBuilds(_Duos)` (and `LOLBall` while holding the ball) | `modes.csv` |
| Hotkeys (default PC) | Wall Z, Floor X, Ramp C, Roof V, Edit G, Interact E, Rotate R, LMB place, RMB reset edit | `Input Manager.prefab` |
| Rooms close at start; late joiners are kicked after `LateJoinKickDelay` | `GameStarter.cs`, `GameManager.cs:550-562` | |

## 12. Open questions

1. `timeBetweenBuilds` / `AMMO` are ACTk Obscured values; ints decode exactly (`hidden xor key`), but the float's hidden word does not decode with a plain xor (`0.0144`), so **0.01 s uses the serialized `fakeValue` (inferred = real value while the ACTk detector was running when the prefab was saved)**. If wrong, the effective rate is 0.1 s (code default).
2. How Photon serialises the `BuildingType` enum and `Vector3?` arguments on the wire (network map); a Rust server must read the actual protocol bytes. No custom type is registered for them (`PhotonCustomTypeRegister` only registers ExplosionData/PUNPlayerLoadoutSlot/HomingProjectileLockOnEvent).
3. The duplicate-placement quirk (5.1) was derived from code order only; needs a runtime test or a decision to simply reject duplicates server-side.
4. Weapon hit raycast layer masks that include building layers (`WeaponsController.DamageableLayerMask`) and per-weapon building-hit VFX belong to the combat map; `OffenceMultiplier` sources are there too.
5. `Justplay/Gameplay/Props` (`DestructibleProp`, `IsProp` walls) share `IDamageable` but are not part of this map.
6. Whether ramp edit paths (directional arrows) need to be reproduced: server only needs the final `(option, yaw, scale)` triple from `edit_patterns.csv`; the arrow-path UI is a client matter.
7. The exact scene `_sceneBuildings` order and positions per map (ids "0".."N-1") are in each scene YAML (`BuildingNetworkController._sceneBuildings` file ids); a map importer must preserve that order if ids must match recorded data. Not extracted here (7,279 pieces).
8. `NonBuildable` volumes were dumped as world-space boxes assuming no scaled-parent skew; check a couple against the editor if precision matters.

## 13. Files produced

* Committed: this document; scripts `tools/scripts/building_prefab_dump.py`, `building_edit_tables.py`, `building_intersection_points.py`, `building_scene_scan.py`, `building_nonbuildable_boxes.py`, `building_weapon_damage.py`, `building_tables.py` (no decompiled code inside).
* Bulk data `ignored/re/building/`: `pieces.csv`, `piece_options.csv`, `edit_patterns.csv`, `building_rpcs.csv`, `constants.csv`, `mode_building_params.csv`, `intersection_points.csv`, `weapon_building_damage.csv`, `scene_buildings.csv`, `nonbuildable_volumes.csv`, `nonbuildable_boxes.csv`, `prefab_{Wall,Floor,Ramp,Roof}.{txt,json}` (full prefab trees with world transforms, colliders, mesh bounds). No secrets were found in this area (nothing to put in `secrets_not_committed.md`).
