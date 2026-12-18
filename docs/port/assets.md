# Assets for the first playable (Task 02, step 4)

Game art/audio lives only in `ignored/assets/` (gitignored, never committed). This page says what is there, where it came from and what is still missing.

- **Make all of it** (this folder and the optional ones below) from a copy of the game: `tools/gen-data.sh`
  ([datapack.md](datapack.md), "Making it").
- **Rebuild it:** `python -I tools/scripts/select_assets.py`. It copies from `ignored/ripped/{primary,unity}` (read-only) and writes `ignored/assets/manifest.ron`. Re-running overwrites the copies.
- **Check it:** `cargo run -p assetcheck`. Add `--dir <path>` for another folder and `--allow-missing` to warn and exit 0 when the folder is missing (clean clone, CI).

## Manifest

`ignored/assets/manifest.ron` is a list of `(name, path, source, kind, note)`, sorted by `name`. It uses the same RON layout as `rusty1v1_data::io::to_ron`. A check confirmed that re-serialising it gives the same bytes.

| Field | Meaning |
|---|---|
| `name` | Logical name, `<group>/<thing>`, e.g. `building/wall/Wall_New`, `player/anim/Jump`, `audio/shot_ar` |
| `path` | Relative to `ignored/assets/` |
| `source` | Relative to `ignored/ripped/primary/`. Unity-YAML files from the full export start with `../unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/` |
| `kind` | `Mesh`, `SkinnedMesh`, `Animation`, `Texture`, `Audio`, `UnityYaml` (YAML kept as input for a later conversion) |
| `note` | Why this file was picked, which original asset uses it, and whether its AssetRipper `_0/_1` siblings are byte-identical |
| `optional` | `true` for a file built later (default `false`): `assetcheck` lets it be missing and checks it like any other once it exists |

`assetcheck` rejects a manifest with any of these mistakes:

- an unknown field
- names that are unsorted or duplicated
- a path that is absolute or contains `..`
- an empty `source`
- a `kind` that does not match the file extension (only `Mesh`/`SkinnedMesh` may be `.glb`/`.gltf`)
- a missing file, unless the entry is `optional`
- a GLB that does not parse

## What was found

The counts come from `assetcheck` (`gltf::Gltf::open`): 172 entries, 0 missing, 0 errors; 42 glTF files with meshes=137, skins=0, joints=0, animations=0, channels=0. Task 06a added a 173rd, optional entry (`player/character`), which does not exist until the Unity bake has been run. Task 09 added 27 more optional entries, `player/skin/<id>` (below): 200 entries, 0 missing, 0 errors; 70 glTF files with meshes=184, skins=28, joints=1593, animations=134, channels=7199, and a lineup of the skins.

### Player

| Logical name | File | Source | Format | Counts / notes |
|---|---|---|---|---|
| `player/character` | `player/character.glb` | `../../unity-bake-output/character.json` | GLB | **Optional.** The default skin with skeleton and all clips, written by `tools/charbake` from the Unity bake ([character.md](character.md)) |
| `player/skin/<id>` ×27 | `player/skins/<id>.glb` | `ignored/re/skins/<id>/` ([skins.md](skins.md)) | GLB | **Optional.** One per skin of `skins.ron`, bound to the shared skeleton by `charbake skin --all`: 23.3 MB in all, 0.3-1.1 MB each; copied by the build scripts with the character, never in releases |
| `player/polyplayer` | `player/PolyPlayer.glb` | `Assets/Resources/PolyPlayer.glb` | GLB | meshes=8, skins=0, anims=0. The `QUICK` skeleton (Root/Hips/...) is plain nodes. Also holds the face meshes, jetpack and immunity sphere. The 10 body SkinnedMeshRenderers were inactive in the prefab, so they are absent |
| `player/body_quick` | `player/SM_Chr_Quick_01.glb` | `Assets/Mesh/SM_Chr_Quick_01.glb` | GLB | meshes=1, skins=0. Has `JOINTS_0`/`WEIGHTS_0` attributes but **no glTF skin**. Default body of the QUICK SkinPack; which part is the default is **(inferred)** (the plain "Quick" one) |
| `player/body_quick_albedo`, `player/body_quick_specular` | `player/Quick_Albedo.png`, `player/Quick_Specular.png` | `Assets/Texture2D/` | PNG | `Quick.mat` `_BaseMap` / `_SpecularColor2` |
| `player/body_quick_mesh_yaml` | `player/SM_Chr_Quick_01.asset` | unity `Mesh/` | Unity YAML | `m_BindPose` (65), `m_BoneNameHashes`, `m_RootBoneNameHash` |
| `player/prefab_yaml` | `player/PolyPlayer.prefab` | unity `Resources/` | Unity YAML | SkinnedMeshRenderer `m_Bones` order (65 for `SM_Chr_Quick_01`), Animator refs |
| `player/avatar_quick` | `player/QuickAvatar.asset` | unity `Avatar/` | Unity YAML | Humanoid avatar (`SkinPack.PackAvatar` of the default skin pack) |
| `player/animator_controller` | `player/PlayerAnimator.controller` | unity `AnimatorController/` | Unity YAML | The prefab's Animator controller. `QuickAnimator.overrideController` overrides no clips. State dump: `ignored/re/player/animator_states_PlayerAnimator.txt` |
| `player/anim/<clip>` x104 | `player/anim/<clip>.anim` | unity `AnimationClip/` | Unity YAML | Every motion `PlayerAnimator.controller` references, resolved by guid. Some referenced files carry AssetRipper suffixes (`Falling_0`, `idle_0`, `mixamo.com_0`); those exact files are the right ones. Total 130 MB |

How the player was traced: `ignored/re/player/PolyPlayer_components.txt` → the `PolyPlayer.prefab` YAML. The SkinnedMeshRenderer `m_Mesh` guid points to `Mesh/SM_Chr_*.asset`. `PlayerSkinManager._defaultSkinPack` points to the QUICK `SkinPack`, which points to `QuickAvatar` + `QuickAnimator`.

### Building

| Logical name | File | Source | Format | Counts / notes |
|---|---|---|---|---|
| `building/wall_prefab` | `building/Wall.glb` | `Assets/Resources/Wall.glb` | GLB | meshes=34. Every edit option + the 9 edit-layout tiles + health bar as nodes. Textures embedded |
| `building/floor_prefab` | `building/Floor.glb` | `Assets/Resources/Floor.glb` | GLB | meshes=10 |
| `building/ramp_prefab` | `building/Ramp.glb` | `Assets/Resources/Ramp.glb` | GLB | meshes=17 |
| `building/roof_prefab` | `building/Roof.glb` | `Assets/Resources/Roof.glb` | GLB | meshes=10 |
| `building/wall/<mesh>` x17 | `building/wall/<mesh>.glb` | `Assets/Mesh/<mesh>.glb` | GLB | meshes=1 each: Wall_New, Door_New, Door_Only, Window_New, Window_Side_New, Half_Wall_New, Low_Wall_New, Triangle_New (options 7 and 8), Double_Window_New, Half_Wall_Door_New, Half_Wall_Door_Side_New, Small_Low_Wall_New, Door_Window, Side_Wall_New, Small_Side_Wall_New, Arch_New, Half_Arch_New |
| `building/floor/<mesh>` x5 | same | same | GLB | Floor_New, Floor_3_4_New, Floor_Half_New, Floor_Corner_New, Floor_Bridge_New |
| `building/ramp/<mesh>` x4 | same | same | GLB | Ramp_New, Ramp_Half_New, Ramp_L_shaped_New, Ramp_U_shaped_New |
| `building/roof/<mesh>` x5 | same | same | GLB | Pyramid_New, Pyramid_Ramp_New, Pyramid_075_New, Pyramid_025_New, Pyramid_Half_New |
| `building/brick_albedo` | `building/Brick_builds_color_map.png` | `Assets/Texture2D/` | PNG | `Builds_Brick.mat` `_BaseMap`. The standalone meshes are untextured (`DefaultMaterial`) |

The meshes are those named in `ignored/re/building/piece_options.csv`; each entry's `note` lists the option index and name. **The `*_0.glb` duplicates:** every `X.glb` / `X_0.glb` pair is byte-identical (md5). Each also matches the vertex count of the Unity `Mesh/X.asset` that the `Resources/{Wall,Floor,Ramp,Roof}.prefab` MeshFilters reference. AssetRipper wrote the same mesh twice (two bundles), so the unsuffixed file is used.

### Weapons (`ignored/re/combat/weapons.csv`, column `model_prefab`)

| Logical name | File | Source | Format | Counts / used by |
|---|---|---|---|---|
| `weapons/pickaxe` | `weapons/Pickaxe_0.glb` | `Assets/PrefabHierarchyObject/Pickaxe_0.glb` | GLB | meshes=18. `defaultpickaxe` (+`_br`, `_loadout`) and `melee.pickaxe`. Every pickaxe skin is a child node; default = `Pickaxe_Default` **(inferred)**. Identical to `Pickaxe.glb` |
| `weapons/pistol_9mm` | `weapons/9mmPistol.glb` | `.../9mmPistol.glb` | GLB | meshes=1. `9mmpistol`, `9mmpistol_br_*` |
| `weapons/assault_rifle` | `weapons/ARPoly.glb` | `.../ARPoly.glb` | GLB | meshes=1. `scar`, `ak_br_*` **and** `ar.default`: SCAR and Default Assault Rifle share one model |
| `weapons/shotgun` | `weapons/ShotgunPoly.glb` | `.../ShotgunPoly.glb` | GLB | meshes=1. `shotgun.default`, `pump_shotgun`, `shotgun_br_*` |
| `weapons/sniper` | `weapons/Sniper.glb` | `.../Sniper.glb` | GLB | meshes=5. `sniper.default` (the BR `sniper_br_*` use `SemiAutoSniper`, not copied) |

Weapon textures are embedded in the GLBs (one image each, the pickaxe has 13), so no external copies are needed.

### Ground texture

| Logical name | File | Source | Notes |
|---|---|---|---|
| `textures/ground` | `textures/new_ground.png` | `Assets/Texture2D/new_ground.png` | NormalMap `GroundFloor` MeshRenderer → `Material/Ground08.mat` → `_BaseMap`, tiling (10, 10), offset (0.25, 0.25). The mesh is Unity's built-in cube (fileID 10202) scaled to (100, 1, 100), so it is not exported; build a box in code |

### Audio

`weapons.csv` `Sound/*` columns hold `AudioClipType` enum values (`ignored/decompiled/1v1/AudioClipType.cs`). `Resources/audio/AudioClipsMapping.asset` maps each value to clip(s) and a volume. All files are OGG Vorbis.

| Logical name | File (`audio/`) | AudioClipType (value), volume |
|---|---|---|
| `audio/shot_pistol` | `Pistol_SingleShot.ogg` | **(inferred)** by name: the 9mm `ShootSound` = 55 has no mapping entry |
| `audio/shot_ar` | `Rifle_SingleShot.ogg` | SingleShotAssaultRifle (7), 0.2 |
| `audio/shot_shotgun` | `Shotgun_SingleShot.ogg` | SingleShotShotgun (9), 0.2 |
| `audio/shot_sniper` | `Sniper_SingleShot.ogg` | SingleShotSniper (5), 0.2 |
| `audio/melee_swing_1`, `_2` | `woosh1.ogg`, `woosh2.ogg` | MeleeSwing (44), 0.65, random of 2 |
| `audio/melee_hit` | `Axe Body Hit.ogg` | MeleeHit (45), 0.65 |
| `audio/hit_body` | `Bullet Hit Enemy_Body.ogg` | BulletHitEffect (12), 0.45 |
| `audio/hit_head` | `Bullet Hit Enemy_Headshot.ogg` | HeadShotEffect (13), 0.45 |
| `audio/hit_building_1`, `_2` | `Bullet Hit Building 1.ogg`, `2.ogg` | BulletHitBuilding (11), 0.35 |
| `audio/hit_me_1`, `_2` | `Bullet Hit Me_1.ogg`, `_2.ogg` | BulletHitMe (14), 0.35 |
| `audio/build_place` | `IMPACT_Wood_Plank_On_Wood_Pile_13_mono.ogg` | BuildingPlace (15), 1.0 |
| `audio/build_destroy` | `Building_Destruction.ogg` | BuildingDestruction (17), 0.25 |
| `audio/edit_start` / `edit_tile` / `edit_finish` | `Edit Building Tiles_Pressing G.ogg` / `Selecting Individual Building Tiles.ogg` / `Execute Edit.ogg` | EditStart (20) 0.3 / EditTile (21) 0.1 / EditFinish (22) 0.15 |

## Game sounds and music (Task 18)

`ignored/assets/audio18/` (`tools/scripts/audio_assets.py`, about 7 minutes): `audio.ron` (every sound group of the
match, ball and menu scenes, the two playlists, each weapon's sound settings, the footstep triggers), `sfx/` (99
clips, 7.0 MB) and `music/` (3 songs, 2.0 MB). With it the client plays every weapon's own sounds, footsteps, UI
sounds and music; without it the classic kit above. What plays when: [client.md](client.md) "Audio (Task 18)".

## Skies and the dissolve noise (Task 20)

`ignored/assets/render20/` (`tools/scripts/render_assets.py`, `RENDER_ASSETS_OUT` for another folder; run after
`tools/gen-data.sh`, about 7 minutes: the procedural skies are baked pixel by pixel in Python): `sky/<name>.png`, one per sky the maps of `data/original/maps/` name (7 today,
1.5 MB), six cube faces stacked +X −X +Y −Y +Z −Z in Unity's axes; and `death_texture.png`, the BR platform
dissolve's noise. The procedural skies are computed with Unity's `Skybox/Procedural` sums for the scene's sun;
`--test` checks them against Unity's own renders of them (the scenes' reflection probes in `EXP/Assets/Cubemap/`).
The client loads a sky when its match starts (`client.md` "Rendering (Task 20)"); without the folder the maps show
the old clear colour and the log says so. `tools/dist-common.sh` copies the folder into the web and native packages.

## Weapon effects and sound rules (Task 20)

Two more optional folders, each written by its script (the repo venv; `--test` runs the self-checks only; copied by
`tools/dist-common.sh` when they exist):

- `ignored/assets/fx_weapons/` (`tools/scripts/weapon_fx_assets.py`, about 15 s; `WEAPON_FX_OUT=<dir>` writes
  elsewhere; prints `97 weapons, 31 prefabs, 69 effects (176 emitters), 3 lines, 27 textures, 3 models`, about
  3.5 MB, 41 files): `fx.ron` (the muzzle, swing, trail, hit, explosion and projectile particle systems, the three
  `RailgunShotFX` lines, their textures and models, in `abilities.ron`'s layout: `ability_art.rs` loads it as a
  pack), `weapons.ron` (per weapon id: its prefab, bullet, trail, projectile and hit effects; per prefab its
  `WeaponEffects` class, fire origin, `_shotParticles` per skin and hitscan settings; the bullets' speed, life and
  `TrailRenderer`; the projectiles' trails and model; the player's three hit effects; the explosions; the damage
  numbers' style), `textures/`, `meshes/`, `models/` (`PrefabHierarchyObject/<projectile>.glb`), `fonts/`
  (`LuckiestGuy-Regular.ttf`). Sources: `ignored/re/combat/weapons.csv`, `GameObject/<weapon>.prefab`,
  `MonoBehaviour/<weapon>.asset` (`EffectsSettings`), `GameObject/PolyPlayer.prefab` (`PlayerEffects`),
  `Scenes/Maps/NormalMap.unity` (`ExplosionSpawner`, `FloatingIconManager`), `GameObject/DamageNumber.prefab`,
  `Resources/GameProperties.asset`. What plays when: [client.md](client.md) "Weapon effects (Task 20)".
- `ignored/assets/audio20/` (`tools/scripts/audio20_assets.py`, about 2 minutes: it reads each clip's length from its
  header, as `ffprobe` gives it; `AUDIO20_OUT=<dir>`; prints `123 groups' rules (8 variations with a random pitch), 7 buses, 2 new groups,
  97 weapons`): `audio.ron` (every group's MasterAudio rules and linked groups, its variations' weights, random pitch and volume,
  probability and clip length; the buses' voice limits; the railgun's two groups; per weapon the continuous, trail
  shot and railgun sounds; the Seeker lock-on HUD's groups; the footstep spheres' centres and step layers) and
  `sfx/` (`RailgunCharge`, `RailgunFire`'s clips). What it changes: [client.md](client.md) "Audio (Task 18)".

## Ability sounds, effects and models (Task 17)

`ignored/assets/abilities/` is its own folder with its own index, so the main manifest stays as it is:

- **Rebuild it:** `target/venv/bin/python -I tools/scripts/ability_assets.py` (the repo venv of
  [skins.md](skins.md): Pillow, UnityPy). It reads the AssetRipper export, the primary export and (for Unity's
  built-in `Default-Particle` texture only) the build's `abilitiesuxdata` bundle, overwrites the folder's files and
  prints `38 sound groups, 30 effects (115 emitters), 50 textures` (Task 18; layout `version: 2`, which the Task 18
  client needs: an older file is not used). `--test` runs its parser's self-checks
  only; `ABILITY_ASSETS_OUT=<dir>` writes elsewhere.
- **Optional:** without the folder the game runs as before: the abilities are silent and draw Task 16's stand-in
  shapes, and the log says `no abilities/abilities.ron (tools/scripts/ability_assets.py): abilities are silent and
  draw stand-ins`. `tools/dist-common.sh` `copy_payload` copies the folder when it exists (also from
  `RUSTY1V1_ASSETS`), so local Linux, Windows and web builds carry it.

| File | What | Source |
|---|---|---|
| `abilities.ron` | `sounds` (group name -> clips, volume = `groupMasterVolume` x the variation's `m_Volume`, looped, spatial blend, the `AudioSource`'s min/max distance and rolloff with its custom curve), `effects` (prefab, or `prefab#GameObject` for a part a behaviour switches on, -> one entry per `ParticleSystem`: transform in the prefab (Bevy space), every module as Unity serializes it: curves with their keys and tangents, gradients, min/max modes (Task 18), the renderer, the material as its shader draws it (texture, tint, blending, emission) and the trail's material, the mesh), `lines` (`DragonsGraspChainSnapVFX`: the `LineRenderer`, its material and its clip's curves), `textures`, `models` | the MasterAudio groups of the abilities' `*SFX.prefab`s and of `Scenes/Maps/NormalMap.unity`; `GameObject/<effect>.prefab` and their materials (`Material/*.mat`) |
| `audio/*.ogg` | the 38 groups' clips (1.2 MB) | `Assets/AudioClip/` |
| `textures/*.png` | the particle textures, halved until no side is over 1024 px (6.7 MB); `gold_builds.png` (City Of Gold) | `Assets/Texture2D/` via the materials; `Builds_Golden_0.mat` `_BaseMap` |
| `meshes/*.glb` | mesh particles' meshes (laser, cone, chain, dragon head ...) | `primary/Assets/Mesh/` |
| `models/{barrier,snowball,goo,javelin}.glb` | the barrier's shield, the snowball, Frosty Goo's snow mound, the soldier's javelin | `primary/Assets/PrefabHierarchyObject/<prefab>.glb` |

Which ability plays which: [abilities.md](abilities.md) "Sounds and effects (Task 17)".

## Building and skin effects (Task 20), UI particles (Task 23)

Three more folders in the same way, each optional (without it the pieces, the skins or the HUD look as before), each copied
by `tools/dist-common.sh` `copy_payload` when it exists. Their `fx.ron` has `abilities.ron`'s layout (`version: 2`;
only `effects`, `lines`, `textures` and `repeat` are read) and `ability_art.rs` loads it next to `abilities.ron`.

| Folder | Script (`--test`: self-checks; `<X>_ASSETS_OUT=<dir>`: elsewhere) | Files | Source |
|---|---|---|---|
| `fx_building/` | `tools/scripts/building_fx_assets.py` (`BUILDING_FX_ASSETS_OUT`); prints `4 pieces, 4 effects, 2 textures` | `building.ron` (opacity, fade, shake clip, health bar, creation effect, edit tiles and arrows per piece; the preview's colours and slide), `fx.ron` (the creation effects), `textures/` (their texture, `arrow.png`) | `Resources/Wall|Floor|Ramp|Roof.prefab`, `GameObject/PolyPlayer.prefab` (`PlayerBuildingManager`) |
| `fx_skins/` | `tools/scripts/skin_fx_assets.py` (`SKIN_FX_ASSETS_OUT`); prints `10 skin parts, 23 effects (56 emitters), 2 lines, 16 textures` | `skins.ron` (each skin part's effects on its bones, the Jade dragon's path, the body dissolve, the tints, Combust's ticks and `Burning` HUD effect), `fx.ron`, `textures/`, `meshes/` | `Prefabs/SkinPacks/*.prefab`, `PolyPlayer.prefab` (`PlayerEffects`, `PlayerDissolve_0.mat`), `Combust UX.asset`, `Dash UX.asset`, `Scenes/Maps/NormalMap.unity` (`HUDEffects/Burning`) |
| `fx_hud/` | `tools/scripts/ui_particle_assets.py` (`UI_PARTICLE_ASSETS_OUT`); prints `8 UI nodes, 10 emitters, 9 textures` | `fx.ron` (the systems, and `ui`: which converted node of which `ui.ron` screen draws which, its scale and prewarm), `textures/` | `Scenes/Maps/NormalMap.unity` (`HUDEffects`), `Prefabs/GachaSkins/Canvas_Roullete.prefab` |
| `fx_special/` (Task 23) | `tools/scripts/special_weapon_assets.py` (`SPECIAL_WEAPON_ASSETS_OUT`); prints `2 emitters, 3 lines, 4 textures` | `fx.ron` (the railgun's charge particles and beam, the Tesla Cannon's standing bolt and fork with its shader's flipbook), `textures/` | `GameObject/RailGun.prefab`, `GameObject/Tesla Cannon.prefab`, `Material/TeslaCannonBolt.mat` |

Task 20 also extends `ability_assets.py` (force over lifetime, rotation by speed, collision, lights, the noise's
quality and remap): rerun it into `abilities/` at release.

## Formats

- **Meshes:** GLB (glTF 2.0 binary) from AssetRipper's Primary Content export. All 1951 GLBs in `ignored/ripped/primary` were scanned: **none has a `skins` or `animations` entry**. AssetRipper writes skinned meshes as static meshes that keep only their `JOINTS_0`/`WEIGHTS_0` vertex attributes.
- **Textures:** PNG. They are embedded in the prefab GLBs; external textures are copied only for the standalone meshes, the player body and the ground.
- **Audio:** OGG Vorbis (Bevy reads it with its default `vorbis` feature).
- **Animations:** Unity `AnimationClip` YAML only. The primary export has no `AnimationClip` folder. These are **humanoid (Mecanim muscle) clips**: `m_FloatCurves` on muscle attributes (`Left Arm Down`, `Chest Front`, ...) plus `RootT.*`/`RootQ.*`. `m_RotationCurves` is empty in 101 of 104 clips; `Falling_0`, `JumpMove` and `SprintUnarmed` also carry some transform rotation curves. Sample rates are 24, 30 or 60 Hz.

## Missing / needs conversion

Items 1 and 2 are settled by Task 06a ([character.md](character.md)): a one-time bake in the Unity editor and `tools/charbake` produce one skinned, animated GLB. The options below are kept as the record.

1. **Player skin.** No GLB has a glTF skin. Bevy-side fix, nothing to install: load `SM_Chr_Quick_01.glb` (it has joints/weights) and the skeleton nodes of `PolyPlayer.glb`. Then build `SkinnedMesh { joints, inverse_bindposes }` yourself, using the bone order from the prefab's `m_Bones` (or match `m_BoneNameHashes`, CRC32 of the bone path **(inferred)**) and the matrices from `m_BindPose`. Convert the matrices to Bevy space with the rule in [coordinates.md](coordinates.md). A tiny offline step can do the same thing instead: a Rust tool with `gltf-json` that writes a skinned GLB into `ignored/assets/player/`.
2. **Player animations.** Humanoid muscle curves cannot be played without Unity's HumanPose retargeting maths. Options, cheapest first:
   - a. Open `ignored/ripped/unity/.../ExportedProject` in a Unity 2022.3 editor, bake each clip onto the QUICK rig with FBX Exporter / `GameObjectRecorder`, then convert FBX → glTF (e.g. Blender). This needs software that is **not installed**; the user decides.
   - b. Write a muscle → bone-rotation baker from `QuickAvatar.asset` (`m_Human` axes, limits, pre/post rotations). This is a large, error-prone job.
   - c. Use a placeholder capsule or your own clips for the first playable (README §5 puts animation at step 6 anyway).
3. **Ground mesh:** none; it is a built-in cube. Spawn a 100 × 1 × 100 box with `textures/ground` tiled 10 × 10.
4. **9mm shot sound:** no mapping entry; the name-based pick is **(inferred)**.
5. Not copied (outside this step): BR weapon variants (the abilities' effects are in `abilities/`, the weapons' in
   `fx_weapons/`, above). (The other 26 player skins: Task 09, [skins.md](skins.md).)

## Handedness

AssetRipper GLBs are glTF (right-handed, +Y up), but AssetRipper mirrors **X**, not Z: `p_glb = (-x, y, z)` of the Unity vertex (measured on four building meshes, see [coordinates.md](coordinates.md) "Meshes exported by AssetRipper"). Our data pack mirrors Z (`coords::pos`). So do not edit the vertex data or swap winding; spawn each GLB scene under `Quat::from_rotation_y(PI)` and put the converted Unity transform (`coords::pos`/`coords::rot`) on top. Unity-YAML data (bind poses, `m_LocalPosition`/`m_LocalRotation` in prefabs/scenes, animation root motion) is still in Unity's left-handed space; convert it with `rusty1v1_data::coords`. Task 06a measured that the same X-mirror holds for the skinned body and the skeleton nodes ([coordinates.md](coordinates.md) "Skinned data").
