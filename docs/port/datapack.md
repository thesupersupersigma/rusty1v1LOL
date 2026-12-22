# Data pack (`data/original/*.ron`)

All runtime game data is human-editable RON, typed by `crates/data` (`rusty1v1-data`) and generated
by `tools/datagen` from the Task 01 tables in `ignored/re/` (plus a few original YAML files where no
table had the value). **Since v0.19.0 it is not in git** (it is the original game's data): everyone makes it from
their own copy of the game with the setup (the game's first start, or `tools/gen-data.sh`), which makes the art too (next section). Values and their meaning are documented in `docs/map/*`; each struct field's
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
| `hit_poses.ron` (Task 23, 2 MB) | `hit_poses::HitPosesFile { scale, fps, bones, colliders, clips }`: the 24 bones from the hips to the hit colliders and the weapon's socket, the 13 bone colliders in their bones' frames, and the rotations of those bones (the hips' place too) in every clip of `animator.ron` as key frames (flat integer lists, 1/10000 and 1/10 mm, within 0.5 degrees and 1 mm of the bake); GLB space (X mirrored) | the bone poses of step 3 below (`ignored/unity-bake-output`: `bake_character.py`'s, or a Unity bake given with `--bake`; read by `datagen` with the `charbake` library), `RE/hitboxes/colliders.json` | `animator.ron`'s clip order, a mirrored copy after its clip |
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

## Making it: the setup (`crates/setup`)

**Players** do nothing: on its first start the game (a release package) finds 1v1.LOL on the computer and makes its
data and art itself, without a terminal; a server does the same with `rusty1v1-server --setup "<game folder>"
[--data <dir>]` (data only). **Developers** run one command in a checkout, which makes `data/original/` **and the
art** (`ignored/assets/`, [assets.md](assets.md)). All three are the same code, `crates/setup` (`rusty1v1-setup`):

1. **Get the game.** The Steam build of 1v1.LOL is free: install it, then Steam → right-click the game → Manage →
   Browse local files. That folder holds `1v1_LOL.exe` and `1v1_LOL_Data/`. The game is a Windows program; on Linux
   Steam installs it with Proton, on macOS copy the folder over. It is never started, only read: nothing is written
   into it.
2. **Developers install** [Rust](https://rustup.rs) and a [.NET SDK](https://dotnet.microsoft.com/download) 8 or later
   (it builds `tools/dotnet/*`); nothing else. Python, its packages and AssetRipper are downloaded like a player's.
3. **Run it** in your checkout (the path to the script may be given from any other folder too):

   ```sh
   tools/gen-data.sh --game "<the folder with 1v1_LOL.exe>"                       # Linux, macOS, Git Bash
   cargo run --release -p rusty1v1-setup -- --game "<the folder with 1v1_LOL.exe>"  # Windows PowerShell
   ```
4. **Check it:** `cargo test --workspace` and `cargo run -p assetcheck`.
5. **Use it:** a source checkout finds both by itself (`cargo run --release -p rusty1v1-client`). A server needs only
   `data/`.

**Keep the result to yourself:** it is the original game's data and art. Git ignores both folders.

**Finding the game** (`find`, `check`; fast and offline): the remembered folder (`setup.ron` in the player folder:
`%LOCALAPPDATA%\rusty1v1LOL`, `~/Library/Application Support/rusty1v1LOL`, `$XDG_DATA_HOME/rusty1v1LOL` or
`~/.local/share/rusty1v1LOL`) first, then every Steam library: Steam's folder from the registry (`reg query`:
`HKCU\Software\Valve\Steam` `SteamPath`, `HKLM\SOFTWARE\WOW6432Node\Valve\Steam` `InstallPath`) and
`C:\Program Files (x86)\Steam`, `C:\Program Files\Steam` on Windows; `~/Library/Application Support/Steam` on macOS;
`~/.steam/steam`, `~/.steam/root`, `~/.local/share/Steam`, Flatpak's and snap's on Linux; and the libraries each
`libraryfolders.vdf` names (old and new format). In each library the app manifest named `1v1.LOL`, then
`common/1v1.LOL`, then every folder of `common/`. A folder is the game by its contents only: `1v1_LOL.exe`,
`1v1_LOL_Data/Managed/1v1.dll` and a `globalgamemanagers` of Unity 2022.3.53f1 (another version: "wrong build").
A folder the player picks may be the game's, its `1v1_LOL_Data`, or up to two levels above it.

**What it downloads** (only when the setup starts, each from its own official source, pinned with size and SHA-256 in
`crates/setup/src/pins.rs`, written by `tools/setup_pins.py`; checked before anything is unpacked): **Python 3.12.16**
(`astral-sh/python-build-standalone` 20261215, `install_only_stripped`), **UnityPy 1.25.4** and its 12 packages
(wheels from files.pythonhosted.org; `tpk_ar` has none and is built with the pinned setuptools), **AssetRipper 2.0.0**
(its GitHub release), and for players the **.NET runtime 10.0.16** (builds.dotnet.microsoft.com), which runs the
packaged `decompile.dll` and `list_types.dll`. 93 to 120 MB per platform. Supported: Windows x64 (and ARM, with the
x64 tools), macOS Intel and Apple silicon, Linux x86-64 (glibc 2.28 or later). Not Linux on ARM: UnityPy has no
build for it. No ffmpeg: the two WAV clips stay WAV, the clips' lengths are read from their headers.

**Time and disk** (v0.27.0, 2026-12-22, a Windows 11 laptop, i7-1265U, 32 GB): **10.9 minutes** from nothing with the art
(v0.26.1 on the same laptop: 22.7): downloads 0.4, the export 4.4, the code 0.5, the bone poses 0.2, the tables 2.5, the
data 0.6, the art 1.1, the sounds 0.7. What changed: the export's two passes run side by side when 16 GB of memory are
free (they take 9 GB together), else one after the other; the second loads no code, which it only decompiled; the scene
dumps, the art scripts and the sounds run side by side (half the processor's threads, 4 at most). The export says how far
it is (`@progress` lines, from AssetRipper's log), so the time left on the screen follows the computer it runs on.

**A zip of the finished files** (`pack.rs`, v0.27.0): the setup screens (Settings, "Game files", or the first start) and
`rusty1v1 --save-zip <file>` write `data/` and `assets/` into one with a note (`rusty1v1-files.ron`: the format, how many
files and bytes), about 157 MB; "Choose a zip" and `rusty1v1 --setup <file.zip>` put it in place on another computer of
the player's. 1v1.LOL has to be installed there too: the zip saves the setup, it does not replace the game. A player
folder zipped by hand works as well (`setup.ron` says the format). Everything in it is checked before anything is
unpacked: only our kinds of files below `data/` and `assets/`, no path that leaves the folder, no program, the right
format, nothing missing, no damage (CRC); a refused zip changes nothing. **It is the original game's art: for your own
computers, never for others.**

**Before v0.27.0** (Task 28, 2026-12-18, tsss-server, two Xeon E5620 from 2010, other builds sharing the machine; a
player's run from a package with the art): **50 minutes**: downloads 24 s (119.5 MB), the export 26.1 min, the code
1.4, the bone poses 0.4, the tables 11.0, the data 2.1, the art 5.1, the sounds 3.7. **7.4 GB** at the peak (the
export 5.7 GB, the tools 1.1 GB, tables, art 354 MB, data 29 MB); afterwards only the data and the art stay (the
temporary folder is deleted unless kept). A server's setup skips the art: `rusty1v1-server --setup` right after,
with the machine less busy, took **24 minutes** (the export 13.7, the tables 7.6, the data 1.4) and 7.0 GB at the peak. The release check (the Linux package's `rusty1v1 --setup` into an empty player folder):
**47.5 minutes**; its `data/` equal to `data/original/` (`compare_data.py`: 41 files, 0 differences), its `assets/`
to `ignored/assets/` but for the two clips now WAV (1631 files, `audio18/audio.ron` names them `.wav`); the game then
booted from that folder and played Practice offline. A developer's run keeps everything in
`ignored/` and `target/setup-tools/`; a second run skips the export and the decompiling (`--fresh` repeats them).

What it does (`crates/setup/src/run.rs`; a player's finished step is not repeated after a stop, and Cancel stops the
running step and every program it started):

| # | Step | Writes |
|---|---|---|
| 1 | download and unpack the tools; `pip install` the packages | `<work>/tools/` (developers: `target/setup-tools/`, `tools/AssetRipper_<os>_<cpu>/`) |
| 2 | `tools/scripts/export_game.py`: AssetRipper exports the game twice, as a Unity project and (without its code) as plain meshes, pictures and sounds | `ignored/ripped/` |
| 3 | `decompile`, `list_types` (`tools/dotnet/`, the code of `tools/scripts/*.cs`): the game's code decompiled, its types listed | `ignored/decompiled/`, `ignored/re/types_all.csv` |
| 4 | `bake_character.py`: the 104 humanoid animations turned into bone poses ([character.md](character.md) §4) | `ignored/unity-bake-output/` |
| 5 | the table scripts, in dependency order (developers: and the curve test's samples) | `ignored/re/`, `crates/data/tests/fixtures/curve_samples.ron` |
| 6 | `datagen` (developers: then `datagen --check`); `hit_poses.ron` comes from step 4's bone poses | `data/original/` (a player's: the data folder) |
| 7 | `charbake` and the art scripts (`select_assets.py`, `*_assets.py`, `extract_locker_art.py`), then the sounds (`audio_assets.py`, `audio20_assets.py`) | `ignored/assets/` (a player's: moved to the art folder at the end) |

A player's work folder is laid out like the repository (the scripts are copied to `<work>/tools/scripts/`, so their
`ROOT` is the work folder; the game is linked as `<work>/ignored/1v1.LOL`, a symlink or, on Windows, a junction,
which needs no administrator). Before starting it checks the free disk space and names the drive.

**Checked (Task 28):** the package run's `data/` (and the server's) against `data/original/` of the main checkout: `compare_data.py`
0 differences (41 files); its `assets/` against `ignored/assets/`: the same 1631 files, the only differences the two
WAV clips (`Rifle_Reload`, `Rifle_EmptyClip`, `.wav` instead of `.ogg`, and their two names in `audio18/audio.ron`);
`audio20/audio.ron` unchanged (each clip's length read without ffprobe equals ffprobe's, all 162 clips). A
developer's run (`tools/gen-data.sh` in a scratch checkout): the same, and the same curve samples. Nothing was written
into the game's folder; a cancel during the export leaves no AssetRipper running, and the next start resumes.
**Where it runs:** run on Linux x86-64 and, since v0.26.1, on Windows 11 x64 (a laptop with an i7-1265U: **23 minutes** from
nothing with the art, the export about 10 of them; the data equal to `data/original/`, the art to `ignored/assets/` but
for the two WAV clips and `\` in `ui/manifest.ron`'s notes). v0.26.0 could not finish there: `mklink` took the `/` in
`ignored/1v1.LOL` for a switch, and `weapon_fx_assets.py` compared a path with `/` to one with `\`. In a script, compare
paths through `os.path.normpath`, and find the root with `absolute()`, not `resolve()`, which undoes the drive letter
below. macOS is written for, not run (inferred). On Windows the
work folder gets a drive letter of its own with `subst` for the run, as the export's deepest file is 224 characters
below it and Python cannot open paths over 260 characters there unless long paths are on; the table scripts' text
files get `\r\n` line ends on Windows (they are read line by line; `datagen` writes with `\n`).

**The Unity bake is optional:** step 3 computes it
([character.md](character.md) §4). Who has a bake from the Unity editor (§7 there) can pass `--bake <dir>`: the data
then matches it to the last digit, where the computed one differs by 10 µm in 8 hit-collider numbers (below).

### Any export: what an asset is called

**The rule: an asset is its folder and name in the export** (`Sprite/Pickaxe_3`, `AnimationClip/idle_0`). A GUID is only
good inside one export: a script may follow it to a path, never store or compare it. In `data/original/` no
AssetRipper GUID is left.

AssetRipper 2.0.0 has no setting for stable GUIDs or names (its source was read: `AssetExportCollection.GUID =
UnityGuid.NewGuid()`), but its names only depend on two things, and `export_game.py` pins both:

* **The order of the files.** A name that is taken gets `_0`, `_1`, ... in the order the assets come, which is the order
  the game's files are loaded in, which is the order the file system lists them: alphabetical on NTFS, arbitrary on
  ext4. The script gives AssetRipper every file by name (`/LoadFile` with a list, not `/LoadFolder`), sorted as Windows
  sorts. `AuxiliaryFiles/path_id_map.json` (every mesh, texture, sound and text by bundle and Unity path id, in load
  order) of a fresh Linux export is then identical to that of the first export, made on Windows.
* **Upper and lower case.** Windows and macOS say `Pickaxe.asset` is taken when `pickaxe.asset` is there; Linux does
  not. After the export the script renames the files, in the order they were written, to what a case-insensitive
  system would have called them, and replaces the characters Windows does not allow. The export's log tells a number
  AssetRipper added (`Gold_0`, the second `Gold`) from one the asset has itself.

`path_id_map.json` would have been the other choice of identity (bundle + path id, which UnityPy shows too), but
AssetRipper lists only those four asset types in it, and the names were already what the code and the data use.

**What keyed on the export** (the inventory, Task 22) and what it does now:

| Where | Keyed on | Now |
|---|---|---|
| `modes.ron` `score_icon_guid` (4 modes; nothing reads it yet) | a sprite's random GUID | `score_icon`, the sprite's name |
| `ability_assets.py` `TEXTURES`, `LINES` | two random GUIDs | export paths |
| `datagen` (`ui.rs`, `ui_clips.rs`, `progression.rs`, `map.rs`, `combat.rs`, `zombies.rs`, `locker.rs`), the table and art scripts, `make_kit.py` | GUIDs, each resolved to a path within one export; `ignored/re/*.csv` and `*.json` hold some, so a table belongs to the export it was made from | unchanged |
| `datagen` `map.rs`, `training.rs` `GAME_GUID`, `building_weapon_damage.py`: `9df183ff…` | the GUID of `1v1.dll` | unchanged: AssetRipper derives an assembly's GUID from its name, the same in every export |
| `ui.ron` `table`, client `choose_mode.rs` `LOCKED`, `menu.rs` `BOOT_TEXTS`, `matchui.rs` `PLACEMENTS` | string-table GUIDs | unchanged: Unity's own, stored as text in the game |
| Scene `fileID`s: `ui.ron` node ids, `datagen` `ui.rs`, client constants | object ids within a scene | unchanged: the same in every export (compared) |
| Numbered names: `Pickaxe_0`, `Pickaxe_3`, `pickaxe_2`, `shotgun_1`, `rifle_1`, `sniper_1`, `Default_*_Hotbar_Icon_1` (`ui.rs`, `locker.rs`, `player.rs`, the client), `Snowball_0`, `BarrierShockwave_0`, `RoyalDecree_0`, `ShadowCloneDissipateFX_0`, `PlayerDissolve_0`, `SentinelShield_0`, `HexShield_0`, `Default_0`, `Golden_0` (scripts), the clips `idle_0`, `Falling_0`, `mixamo.com_0` | the numbering | unchanged: the numbering is the same everywhere now |
| Directory walks where the first of two files wins (`ui_assets.py`'s skin pictures: three are in two folders) | the file system's order | sorted; the table scripts already walked in Windows order |

**Checking two outputs against each other:** `tools/scripts/compare_data.py <old> <new>` compares two `data/original/`
trees (numbers and names apart, and whether a renamed id was renamed everywhere alike) or two `ignored/assets/` trees
(file lists; pictures by their pixels, GLB files without the writer's name, OGG files without their stream numbers,
Unity YAML without GUIDs, the rest by their bytes).

**Checked (Task 22, 2026-12-15, tsss-server):** two fresh exports of the same install in two scratch checkouts, each
through the whole pipeline (the second with the one command, from nothing, in 53 minutes):

* **The exports** against the first one (Windows, 2026-11-11): the same 17,890 Unity project files and 6,249 primary
  files under the same names; contents the same but for the GUIDs, `timeCreated`, line ends, and six references
  to font textures the export does not contain (random GUIDs in the first export too).
* **`data/original/`, run 1 against run 2:** all 40 files byte for byte the same (`compare_data.py`: 0 differences).
* **Against the pack of the first export** (made with the same code): the same, except 8 numbers of `player.ron`
  `hit` (the hit colliders' places in a stance), each by 0.00001 m, from the bake computed without Unity (above).
  With them in place of `data/original/`: `cargo test --workspace` passes (764 tests), the 30 `simcli` scenarios give
  the same state hashes, `datagen --check` passes. The pack made by the new scripts from the first export is byte for
  byte today's pack, except `modes.ron` `score_icon` (was `score_icon_guid`).
* **`ignored/assets/`:** run 1 against run 2 the same 1616 files, 0 differences; against the art of the first export
  only `player/character.glb` differs (the computed bake). The two sounds `audio_assets.py` re-encodes (now with
  ffmpeg's `bitexact` flags, so every run writes the same bytes) decode to the same samples as today's. `assetcheck`:
  200 entries, 0 missing.
* **Playing it:** a Practice screenshot with the fresh art against one with today's: 121 of 921,600 pixels differ, by
  at most 13 of 255 (the character's pose), the same state hash. With the fresh data and art two native clients (Xvfb)
  played a scripted `1v1` against a local server, 0 of 515 and 0 of 513 snapshots mispredicted; the web smoke test
  (`tools/web-smoke.mjs` on a web build of the fresh art) passed all nine runs (boot, offline, online, the menus' flow,
  party, friendly match ...).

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
small made-up pack (lists one entry long, made-up numbers and names, nothing from the game) that
`tests/fixture_pack.rs` loads and validates everywhere. Since Task 26 it can also build a `World` (the animator's six
layer names and the arm bones the sim's code names, two modes: `x245` and an offline `Practice`), so the external-mode
tests and the headless test event run in CI on it ([external-modes.md](external-modes.md)). At runtime the sim's and the backend's tables that have no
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
  from the bake (`IdleUnarmed`, `Crouch_Idle`, `crawling_idle`, `DiveFast`, `Gliding`): since Task 23 only a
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
