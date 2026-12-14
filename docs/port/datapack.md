# Data pack (`data/original/*.ron`)

All runtime game data is human-editable RON, typed by `crates/data` (`rusty1v1-data`) and generated
by `tools/datagen` from the Task 01 tables in `ignored/re/` (plus a few original YAML files where no
table had the value). **Since v0.19.0 it is not in git** (it is the original game's data): everyone makes it from
their own copy of the game with `tools/gen-data.sh` (next section). Values and their meaning are documented in `docs/map/*`; each struct field's
doc comment names the original C# class/field and the source column.

Paths below: `RE` = `ignored/re`, `YAML` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets`.
Coordinates in the data are already Bevy space (right-handed, Y up); see [coordinates.md](coordinates.md).
Art/audio is not in the pack; see [assets.md](assets.md).

## Files

| File | Top struct (`rusty1v1_data::…`) | Source | Order |
|---|---|---|---|
| `modes.ron` | `modes::ModesFile { min_respawn_time, loadout: LoadoutRule, modes: Vec<ModeInfo> }` | `RE/modes.csv`, `RE/modes/modes_decoded.csv` (cross-checked against `RE/player/mode_player_params.csv`, `RE/building/mode_building_params.csv`, weapon ids against `RE/combat/weapons.csv`); `YAML/Resources/WeaponStatsDatabase.asset` (loadout lists), `YAML/Scenes/Maps/NormalMap.unity` (`_minimumRespawnTime`) | `modes.csv` row order (= asset order); `mode_name` unique |
| `weapons.ron` | `combat::WeaponsFile { starting_weapons, default_loadout, loadout_melee_weapon, weapons: Vec<WeaponDef> }` | `RE/combat/weapons.csv`, `RE/combat/weapon_levels.csv` (cross-checked against `RE/building/weapon_building_damage.csv`); `YAML/Resources/WeaponStatsDatabase.asset` | `weapons.csv` row order (asset name); `levels[i]` = level i+1 |
| `armor.ron` | `combat::ArmorFile` (10 `ArmorDef` × 50 levels) | `RE/combat/armor.csv`, `RE/combat/armor_levels.csv` (cross-checked against `RE/player/armor_levels.csv`) | CSV order; `levels[i]` = level i+1 |
| `abilities.ron` | `combat::AbilitiesFile` (26 `AbilityDef`) | `RE/combat/abilities.csv`, `RE/combat/ability_levels.csv`; `YAML/Resources/Abilities.asset` + ability `.meta` guids | CSV order; maps are `BTreeMap` (key order); `levels[i]` = champion level i |
| `building.ron` | `building::BuildingFile { constants, layers, pieces: Vec<BuildPieceDef> }` | `RE/building/{constants,pieces,piece_options,edit_patterns,intersection_points}.csv` (+ prefab json named by them); every option's colliders, door panel and hinge, and edit box from `RE/building/prefab_<piece>.json` and the collision `Mesh` assets they name; `YAML/Resources/<Piece>.prefab` (`CheckDistanceUp`, `rotateAngle`) | pieces by `BuildingType`, options by child index, points by point index, edit patterns by mask, layers by index |
| `player.ron` | `player::PlayerFile` (time, body, movement, dive, knockback, health, fall_damage, look_acceleration, aim_assist, aim, camera, hit; curves are `curve::Curve`) | `RE/player/player_params.csv`, `RE/player/PolyPlayer_components.txt`, `RE/player/curves.json`; curve wrap modes from the curve's source YAML; aim-ray offsets, melee origin and boxes, short press from `NormalMap.unity`, `PolyPlayer.prefab`, melee and input prefabs; `aim.melee_hit_time` from `AnimationClip/swing left.anim`'s `MeleeSwingHit` event; `hit` (the hit colliders per stance) and the placement of `body.legs_capsule` / `crawl_capsule` from `RE/hitboxes/colliders.json` (`tools/scripts/player_hit_colliders.py`: `PolyPlayer.prefab`, the skin packs, `DynamicsManager.asset`, the Unity bake); two constants only in decompiled code, checked against its text | fixed struct order |
| `input_actions.ron` | `input::InputActionsFile { actions: Vec<InputAction> }` (49 Rewired actions) | `RE/player/rewired_actions.csv` | CSV order (ascending id) |
| `maps/practice.ron` | `map::MapLayout` (ground, bounds, spawns single/FFA/team, non_buildable, layers, colliders, dummies) | `RE/modes/scene_components/Maps__NormalMap.jsonl` (`Map` refs and `_mapMin*`/`_mapMax*`) → the `NormalMap.unity` scene it names; `RE/player/layers.csv`; `RE/building/nonbuildable_boxes.csv`; `RE/modes/offline_scene_objects.csv` (AimTrainer dummies); `RE/modes/modes_decoded.csv` | spawn lists in Unity sibling order (`Map.cs` iteration order), layers by index |
| `maps/<Scene>.ron` (Task 11: NormalMapZone, Custom1v1Map, BoxFight, BoxFight_Teams, BoxFight_Big, Cubes; `files::MAPS`) | the same `MapLayout` without a ground or dummies, plus `meshes` (mesh colliders, world space), `zone` (`ZoneCircle` values), `props` (drawn meshes: `Cube`/`Plane` or a mesh name, colour, texture, tiling), `spawn_height`, `game_start_delay` | `RE/modes/scene_components/<dump>.jsonl` (`Map`, `ZoneCircle`, `GameManager`) → the scene YAML; mesh assets and materials by guid (`.meta` files of `Mesh/`, `Material/`, `Texture2D/`) | by GameObject path; repeated paths get ` #2`... |
| `animator.ron` | `animator::AnimatorFile { controller, parameters, layers: Vec<AnimatorLayer> }` (PlayerAnimator: 47 parameters, 6 layers with body masks and state names). Client-only: not in `DataPack` or `files::ALL`. Task 09 added `ik: PlayerIk` (the numbers of `PlayerIK` on `PolyPlayer.prefab`) and `grips: Vec<WeaponGrip>` (per weapon prefab: `_aimReference`, `_handIKTarget`, where the weapon sits in the hand) | `RE/character/avatar_masks.json` (`tools/scripts/extract_avatar_masks.py`, read straight from the build with UnityPy, not from the AssetRipper export); body-mask bits decoded in `tools/datagen/src/animator.rs`; `RE/character/weapon_grips.json` (`tools/scripts/extract_weapon_grips.py`) | `m_Values` / `m_LayerArray` / `m_StateConstantArray` order; `body_mask` in `BodyPart` order |
| `hit_poses.ron` (Task 23, 2 MB) | `hit_poses::HitPosesFile { scale, fps, bones, colliders, clips }`: the 24 bones from the hips to the hit colliders and the weapon's socket, the 13 bone colliders in their bones' frames, and the rotations of those bones (the hips' place too) in every clip of `animator.ron` as key frames (flat integer lists, 1/10000 and 1/10 mm, within 0.5 degrees and 1 mm of the bake); GLB space (X mirrored) | the Unity bake (`ignored/unity-bake-output`, read by `datagen` with the `charbake` library), `RE/hitboxes/colliders.json` | `animator.ron`'s clip order, a mirrored copy after its clip |
| `skins.ron` | `skins::SkinsFile { default, skins: Vec<Skin> }` (27 skins: id, name, pack, label, body mesh, thumbnail, rarity, rig kind, ground offset, extra meshes; no art, [skins.md](skins.md)) | `RE/skins/inventory.json` (`tools/scripts/extract_skins.py`: `LocalProductsData._skinPackProducts`, the skin pack prefabs, `GameProperties._startingDefaultSkins`); names and rarity are **(inferred)** (they are remote data in the original) | `LocalProductsData` order |

| `../inferred/rewards.ron` (Task 18) | `rewards::RewardsFile { match_rewards, battle_pass, spins, event, quests }`; also the shared `Reward`, `RewardType`, `QuestType` | **none**: every value is (inferred), the original's were remote config (`backend.md` §13). Hand-written, **not** generated by datagen and not in `DataPack`; embedded by `rusty1v1_protocol::api::rewards()`, which also checks the battle pass has 31 tiers. Edit, then `cargo test -p rusty1v1-data --test rewards` | struct order |

**Every map's `render` block** (Task 20, `map::SceneRender`; drawing only, `client.md` "Rendering (Task 20)"): the
scene's ambient probe (27 numbers, linear, Unity's axes: `m_AmbientProbe` × `m_AmbientIntensity` for a skybox
ambient, the flat `m_AmbientSkyColor` made linear otherwise), its one active directional light (`sun`: colour,
intensity, world rotation in our axes, and `shadows` when `m_Shadows.m_Type` is not 0: the light's strength and
soft/hard with the distance, cascades, split, border, atlas size and biases of `UniversalRP-HighQuality.asset`), and
`sky`, the name of the baked sky file. Source: `RE/render/scenes.json`, written by `tools/scripts/render_tables.py`
straight from the build's level files (the AssetRipper export lacks the ambient probe Unity computed); `datagen`
refuses a scene with fog on, another ambient mode or more than one directional light. Packs without the block
load (the client keeps its old fixed light).

All files are written by `rusty1v1_data::io::to_ron` (2-space indent, `\n`, trailing newline, f32 shortest
round-trip floats), so load → save is byte-identical. Unknown C# enum ints are kept as `Unknown(i32)`.
A C# enum variant called `None` is written `r#None` (RON raw identifier).

## Making it: `tools/gen-data.sh`

One command makes `data/original/` on a fresh clone, from the game's install folder (the Steam build of 1v1.LOL is
free) and the Unity bake's output (`character.md`, "the bake": how fast each animation walks; the same bake gives the
character art):

```sh
cd rusty1v1LOL
tools/gen-data.sh --game <install folder with 1v1_LOL.exe> --bake <bake output with character.json>
cargo test --workspace
```

It needs bash, curl, tar with xz, Python 3.8+ with `venv`, a .NET SDK 8 or later and Rust, checks them first and
stops with a message naming what is missing. It downloads, once: **AssetRipper 2.0.0** from
`github.com/AssetRipper/AssetRipper/releases` (checksum checked) into `tools/AssetRipper_<os>_<arch>/`;
**ICSharpCode.Decompiler 11.2.0.10050** (ILSpy's engine, the version of the first decompile) from nuget.org, through
`dotnet`; **UnityPy 1.25.4** and its dependencies from pypi.org into `target/venv/`. Then (about 15 minutes, 6 GB):

1. AssetRipper exports the game as a Unity project, headless, with its default settings (those of the first export)
   → `ignored/ripped/unity/AssetRipper_export_20261111_234728/` (the name every script expects). Skipped when it
   exists; `--fresh` redoes it and step 2.
2. The game's assemblies are decompiled (`tools/scripts/decompile.cs`) → `ignored/decompiled/`, and their type list
   is written (`tools/scripts/list_types.cs`) → `ignored/re/types_all.csv`.
3. The scripts in `tools/scripts/` make the tables in `ignored/re/` in dependency order, and the curve test's samples
   (`crates/data/tests/fixtures/curve_samples.ron`, also not in git).
4. `datagen` writes `data/original/` and `datagen --check` confirms it.

`--game` and `--bake` are linked as `ignored/1v1.LOL` and `ignored/unity-bake-output` (the scripts read those).

**Reproducing Super's pack exactly.** From the export Super's pack was made from, every later step is deterministic:
`tools/gen-data.sh` writes all 40 files byte for byte the same (checked in Task 19 in a scratch clone; the scripts'
directory walks follow the Windows order of the first run). **A new AssetRipper export is not the same export**:
AssetRipper 2.0.0 gives every exported asset a random GUID on each run (`AssetExportCollection.GUID =
UnityGuid.NewGuid()`), and on a case-sensitive file system (Linux) it keeps `pickaxe.asset` and `Pickaxe.asset` apart
where Windows named one `Pickaxe_3.asset`. Measured in Task 19 with a fresh Linux export of the same install: 39 of the
68 tables `datagen` reads differ (GUIDs and such names; the numbers agree), and `datagen` stops twice: Super's bake
names the clip `idle_0` where the new export says `idle`, and `datagen` itself names `Sprite/Pickaxe_3.asset`
(`tools/datagen/src/ui.rs`), which a Linux export does not have. So today a usable pack comes only from Super's
export; making the pipeline work from any export means replacing such names and GUIDs with something AssetRipper
keeps stable (an open task: `datagen`, the art scripts, the bake and a few constants in the client use them).

## Regenerate

```sh
cargo run -p datagen                 # writes changed files, prints wrote/unchanged per file
cargo run -p datagen -- --check      # exit 1 if any file would change (writes nothing)
cargo run -p datagen -- --re <dir> --out <dir>   # defaults: ignored/re, data/original
```

datagen needs `ignored/re/` **and** its sibling `ignored/ripped/unity/...` (modes, combat, player and map
read original YAML). It validates every table before writing and stops with file:line on any source
disagreement. The curve test fixture is separate:
`python -I tools/scripts/curve_samples.py ignored/re/player/curves.json crates/data/tests/fixtures/curve_samples.ron`.

**Without the data** (CI, a fresh clone) everything builds and `cargo test --workspace` passes: each crate's
`build.rs` sets `cfg(game_data)` only when `data/original/modes.ron` exists, and the tests that need the pack are
ignored without it ("needs data/original (tools/gen-data.sh)"). `crates/data/tests/fixtures/pack/` is a
small made-up pack (every list one entry long, made-up numbers and names, nothing from the game) that
`tests/fixture_pack.rs` loads and validates everywhere. At runtime the sim's and the backend's tables that have no
`DataPack` in hand (bots, training, props, zombies, progression) are those of the pack the program loaded
(`DataPack::share`, called by the server and the client); tests and tools without one read the source tree's
`data/original`.

## Modding

1. Edit the RON (copy `data/original/` to your own folder to keep the original intact).
2. Validate: `cargo test -p rusty1v1-data` for `data/original`, or from code
   `DataPack::load_dir(dir)?.validate()?`.

`validate()` runs each table's own rules (finite floats, ranges, unique ids, sorted keys, dangling indexes,
unit quaternions, …) and then the cross-file rules in `DataPack::validate`:

- every weapon in `modes.ron` (`ModeInfo.starting_weapons`, `loadout.default_loadout`, `loadout.default_kit`,
  `loadout.loadout_melee_weapon`) is a weapon **`id`** in `weapons.ron` (`lol.1v1.weapons.*`). The asset-name
  family (`"Default Assault Rifle"`, `"SCAR"`) is only a display/file name and is rejected here;
- `modes.loadout` and the `WeaponStatsDatabase` lists in `weapons.ron` are equal (both mirror the same asset
  fields, so an edit must go to both);
- `modes.min_respawn_time == player.health.min_respawn_time`;
- the map's `mode` exists and its scene (`Maps/NormalMap` → `NormalMap`) is in that mode's `scene_pool`;
- a layer named in both `maps/*.ron` and `building.ron` has the same index; map `non_buildable` volumes are
  on layer `NonBuildable`.

Tests: `crates/data/tests/golden_*.rs` (known values from `docs/map`), `curve.rs` (Unity Hermite vs the
Python reference), `pack.rs` (whole pack loads, validates, every file round-trips, cross rules reject edits).

## (inferred) values

- `data/inferred/rewards.ron`: all of it (match coins and shards, battle-pass tier XP, placement XP and free track,
  daily spin and wheel, weekly event XP and tiers, quest lists and daily bonus); what was searched and why each
  stays inferred: `backend.md` §13. Its `validate()`: battle-pass tier 0 at 0 XP and rising, two placement-XP
  entries or more, a refresh time above 0, a wheel slice with weight, event tiers rising from above 0, every tier's
  shards naming a champion, three daily quests or more, quest ids unique and targets above 0.

- ~~`modes.loadout.loadouts_enabled = true`~~ decided `false` (`brainstorm.md` §1.16, Task 03): the client default with
  no remote config, so Practice starts with the classic pickaxe/shotgun/AR/sniper kit; `true` gives pickaxe + 9mm + SCAR.
- `modes.loadout.default_kit` as the last fallback of `starting_weapons()` (`PUNPlayerLoadoutSlot.ToLoadoutSlotArray(null)` not decompiled).
- `building.constants.time_between_builds_used = Serialized` (0.01 s) instead of the 0.1 s code default; both are stored. The serialized value overrides the field initializer and the ACTk hiddenValue decodes to 0.01 as well (bytes 2/3 swapped, then xor key; Task 02 verify pass), so only the runtime use is still (inferred).
- `BuildPieceDef.mask_slots` left/right tile names after the Z mirror (which side the editing player stands on was not checked).
- `curve::Curve::evaluate` with an infinite tangent steps to the left key (no such key in the data).
- `maps/practice.ron` dummies: 5 static bots borrowed from the AimTrainer scene; their feet at y 0 sit slightly below the 0.09 walkable plane.
- `maps/practice.ron` layer set ("relevant" layers) and leaving out colliders inactive at scene load.
- `player.hit` (Task 20, in place of the invented head sphere `player.aim.head_radius` / `head_center_y`): the
  colliders a shot can hit, per stance. Shapes, sizes, layers and the `Head` tag are the prefab's; the bone colliders' places are the first frame of the stance's base-layer clip
  from the Unity bake (`IdleUnarmed`, `Crouch_Idle`, `crawling_idle`, `DiveFast`, `Gliding`): since Task 23 only a
  reference, in play they follow the animation (`hit_poses.ron`, `docs/port/sim.md` "Hitboxes").
  The table is `PolyPlayer.prefab`'s own (the QUICK pack): APOCALYPSE's three arm capsules sit 3 to 5 cm further
  along the arm and FANG's and POSEIDON's left hand carries a 5 cm sphere (`Bats Emmiter`, layer 24); the script
  lists them (`differences` in `RE/hitboxes/colliders.json`), the pack does not carry them.
- `player.camera.aspect` 16:9 (near-plane corners of the camera collision) and `player.aim.muzzle` (a fixed
  stand-in for the animated gun's muzzle) (Task 05).
- `maps/practice.ron` dummies' `respawn_delay`/`die_in_one_hit` are read from the AimTrainer flags (`respawn=1/5s`,
  `oneHit=0`); only their use in Practice is our choice.

## Deferred (decoded by Task 01, not in the pack yet)

- `WeaponsController._autoShootDelay` 0.2 / `_autoShootGracePeriod` 0.1 (`player_params.csv`). (The bone hit
  colliders came with Task 20: `player.hit`.)
- `DashPhysicMaterial` (Dash, Slice abilities) friction/bounce: an asset reference, not decoded.
- Dummy facing in `maps/practice.ron` (AimTrainer bots face Unity yaw -90): only positions (+ respawn flags) are stored.
- `MapLayout.colliders` holds boxes only; NormalMap's 320 sphere/capsule colliders all sit on inactive PolyPlayer preview rigs, so the list is empty.
- `(inferred)` markers live on the Rust field docs and in this file, not as comments inside the RON (serde output carries no comments, and the round-trip test is byte-exact).
- Zone phases, loot tables, champions, `WeaponModifier` values, `weapon_camera_move.csv`.
