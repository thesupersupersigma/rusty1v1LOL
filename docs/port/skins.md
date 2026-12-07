# Player skins

What the original has (27 skins in 11 packs), how they were taken from the build, how they share
the character's skeleton, and how the game wears them. Short paths: `EXP/` =
`ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/`, `DEC/` =
`ignored/decompiled/1v1/`. Anything not read from code or data is marked **(inferred)**. The
character itself (skeleton, clips, animator) is in [character.md](character.md); no art is in git
([assets.md](assets.md)).

## 1. What a skin is in the original

* **The list.** `EXP/Assets/Resources/LocalProductsData.asset`, `_skinPackProducts`: 27 entries
  `{Id, Head, Body, SkinPackLabel, ThumbnailAdress}` (`DEC/PlayerSkinManager.cs:262-264` reads
  `Head` and `Body` of the entry). The names and the rarity of a skin are **not** in the build:
  they come from Firebase (`SkinRemoteProductData.Name`, `.Rarity`, `DEC/SkinProductData.cs:10-14`).
  The names here are made from the asset names and the rarity is `Mythic` for the skins whose body
  mesh says so **(inferred)**.
* **The packs.** A skin pack is a prefab with a `SkinPack` component, an avatar, an animator
  controller and one `PlayerSkinPart` per mesh the pack offers (`Part` = Body, Head, LAccessory or
  RAccessory; `Renderers` = what it draws). 11 prefabs sit in
  `EXP/Assets/Prefabs/SkinPacks/` and ship in the Addressables bundle
  `1v1_LOL_Data/StreamingAssets/aa/StandaloneWindows64/skinpacks__7c35c62e….bundle`; the `QUICK` pack
  is also built into `PolyPlayer.prefab` (`_defaultSkinPack`), so only the other ten are downloaded
  (`DEC/PlayerSkinManager.cs:177-199`; `GameProperties._defaultLabel` is `Quick`).
* **Wearing one.** `SetCurrentSkinPack` takes the pack's head part and body part named by the entry
  and switches them on (`PlayerSkinManager.cs:262-268`, `ChangeBodySkin`, `ChangeHeadSkin`). The
  Animator gets the pack's controller (or the body part's own, `HasCustomAnimator`,
  `:276-286`); the bone positions are the pack's own.
* **Accessories.** The head part is an optional separate mesh (a hat, a mask). The `DEFAULT` pack
  holds 36 of them (`SM_Item_Mask_*`, `SM_Chr_Attach_Hat_*`, helmets), `APOCALYPSE` three (a hat and two
  hairs). **No skin of the 27 names one** (`Head` is empty in every entry), so in this build nobody
  can wear an accessory; they are not extracted. The face of most skins is a static mesh on the `Head`
  bone listed among the body part's renderers: it is part of the skin here.
* **Which skin a new player wears.** `EXP/Assets/Resources/GameProperties.asset:37-40`:
  `_startingDefaultSkins` and `_lockerDefaultSkins` hold one id, `lol.1v1.playerskins.pack.quick.default`
  (**Quick**). `RandomStartingDefaultSkin` picks one of that list, `StartingDefaultSkin` is the first
  (`DEC/Lol/OneVsOne/Settings/GameProperties.cs:203-205`); an empty skin id becomes the starting default
  (`PlayerSkinManager.cs:168-171`), and so does the legacy id `"Default"` in the avatar pictures
  (`DEC/AvatarDisplay.cs:43-46`). Every account is created owning `DefaultSkin` (`DEC/PlayerSkins.cs:53-58`),
  and the locker's default skins count as owned (`DEC/SkinProductData.cs:18-23`).
* **The plain default.** The skin with id `Default` (pack `DEFAULT`, label `Props`, body mesh
  `DefaultSkin`, thumbnail `flat-select-BasicBlue`) is the plain low-poly mannequin: one light-blue
  material, no face, no accessory, 4,832 vertices, 2,090 triangles, 46 joints. It looks like the original's
  old default **(inferred)**: new accounts are created owning and wearing a body called `DefaultSkin`
  (`DEC/PlayerSkins.cs:53-58`), but the build gives new players Quick instead (above). Here it is skin
  `Default` and can be picked like any other.
* **How the choice reaches the others.** `PlayerSkinManager.UpdateEquippedSkin` takes the account's
  equipped skin (`FirebaseManager.GetEquippedSkin`, `DEC/FirebaseManager.cs:491-494`) and calls
  `ChangeSkinRemote(skinId)`: `photonView.RPC("ChangeSkinsRPC", RpcTarget.AllBuffered, skinId)`
  (`PlayerSkinManager.cs:356-364`). The whole network state of a skin is that one string, buffered so
  that players who join later get it too; every client runs `ChangeSkin(skinId)` on receipt (`:366-374`).
  A champion can only wear its own skins, else its default (`IsInvalidChampionSkin`, `:164-167`,
  `:243-251`); champions are not ported.

## 2. The inventory

`tools/scripts/extract_skins.py` writes `ignored/re/skins/inventory.json` (every skin, pack, part,
material and the rig check). Columns: V and T are vertices and triangles of the body and face together,
J the skin's joints (bones its mesh is bound to), Rig the result of §3, Off the standing-height
offset of §3.

| Skin id | Name **(inferred)** | Pack | Rarity **(inferred)** | V | T | J | Rig | Off (m) |
|---|---|---|---|---:|---:|---:|---|---:|
| `Default` | Default | DEFAULT | | 4,832 | 2,090 | 46 | proportions | -0.063 |
| `lol.1v1.playerskins.pack.13` | Zombie (female) | APOCALYPSE | | 4,856 | 2,226 | 47 | proportions | -0.064 |
| `lol.1v1.playerskins.pack.16` | Zombie (male) | APOCALYPSE | | 4,862 | 2,220 | 47 | proportions | -0.063 |
| `lol.1v1.playerskins.pack.65` | Leader (Midas) | ANCIENT_EMPIRE | Mythic | 7,389 | 3,378 | 46 | proportions | -0.067 |
| `lol.1v1.playerskins.pack.66` | Cyborg Ninja (Voltage) | SCI-FI_CITY | Mythic | 4,181 | 2,014 | 44 | proportions | -0.063 |
| `lol.1v1.playerskins.pack.67` | Rock Golem (Blaze) | DUNGEONS | Mythic | 4,587 | 2,192 | 45 | proportions | -0.058 |
| `lol.1v1.playerskins.pack.68` | Samurai Warrior (Ryujin) | SAMURAI | Mythic | 7,173 | 3,250 | 45 | proportions | -0.067 |
| `lol.1v1.playerskins.pack.69` | Ninja (Shadow) | SAMURAI | Mythic | 4,211 | 2,108 | 45 | proportions | -0.067 |
| `lol.1v1.playerskins.pack.293` | Snowman (Frost) | DUNGEONS | Mythic | 4,971 | 2,242 | 44 | proportions | -0.058 |
| `lol.1v1.playerskins.pack.quick.default` | Quick (**the default**) | QUICK | | 4,059 | 3,330 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.cyber` | Cyber Quick | QUICK | | 4,282 | 3,490 | 63 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.golden` | Golden Quick | QUICK | | 4,697 | 3,714 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.pink` | Pink Quick | QUICK | | 4,063 | 3,330 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.red` | Red Quick | QUICK | | 4,059 | 3,330 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.gamelegends_1` | Unspeakable Quick | QUICK | | 2,932 | 2,813 | 64 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.gamelegends_2` | Rug Quick | QUICK | | 3,965 | 3,445 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.gamelegends_3` | Lazar Quick | QUICK | | 3,754 | 3,350 | 64 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.gamelegends_4` | Clix Quick | QUICK | | 3,936 | 3,286 | 65 | exact | 0 |
| `lol.1v1.playerskins.pack.quick.gamelegends_5` | Slogo Quick | QUICK | | 3,744 | 3,254 | 64 | exact | 0 |
| `lol.1v1.playerskins.pack.violet.default` | Violet | VIOLET | | 3,768 | 3,205 | 65 | proportions | 0.106 |
| `lol.1v1.playerskins.pack.violet.rainbow` | Rainbow Violet | VIOLET | | 3,762 | 3,205 | 65 | proportions | 0.106 |
| `lol.1v1.playerskins.pack.violet.dark` | Dark Violet | VIOLET | | 3,782 | 3,205 | 65 | proportions | 0.106 |
| `lol.1v1.playerskins.pack.sentinel.default` | Sentinel | SENTINEL | | 6,164 | 5,012 | 51 | proportions | -0.001 |
| `lol.1v1.playerskins.pack.fang.default` | Fang | FANG | | 4,083 | 3,804 | 64 | exact | -0.002 |
| `lol.1v1.playerskins.pack.fang.dark` | Dark Fang | FANG | | 3,991 | 3,700 | 62 | exact | -0.002 |
| `lol.1v1.playerskins.pack.poseidon.default` | Poseidon (human) | POSEIDON | | 6,184 | 5,112 | 51 | proportions | -0.002 |
| `lol.1v1.playerskins.pack.poseidon.aqua` | Poseidon (aqua) | POSEIDON | | 6,184 | 5,112 | 51 | proportions | -0.002 |

The skins' meshes carry a face or other part as a second renderer (`extras` in `skins.ron`): Quick,
Fang, Violet, Sentinel and Poseidon skins have one, the 9 older skins and `Default` do not. Their
vertex counts above include it. `ParticleSystemRenderer` and `LineRenderer` parts of the Mythic skins
(the sparks, fire, smoke and dragon effects) are skipped, see §6.

The 11 packs:

| Pack | Prefab (`SkinPacks/`) | Avatar | Controller | Bones | Of them in the baked rig |
|---|---|---|---|---:|---|
| QUICK | `QUICK` | `QuickAvatar_0` | `QuickAnimator_0` | 98 | 98 (the baked rig) |
| FANG | `FANG` | `FangAvatar` | `FangAnimator` | 104 | 98; six effect nodes |
| POSEIDON | `POSEIDON` | `PoseidonAvatar` | `PoseidonAnimator` | 99 | 98 |
| SENTINEL | `SENTINEL` | `SentinelAvatar` | `SentinelAnimator` | 101 | 98 |
| VIOLET | `VIOLET` | `VioletAvatar` | `VioletAnimator` | 98 | 98 |
| DEFAULT | `DEFAULT` | `PrototypeCharactersAvatar` | `PlayerAnimator_0` | 56 | 56 (no fingers, eyebrows, jaw, head top) |
| ANCIENT_EMPIRE | `ANCIENT_EMPIRE` | `CharactersAvatar_4` | `MidasAnimator` | 58 | 57 (no fingers, eyebrows, head top) |
| APOCALYPSE | `APOCALYPSE` | `CharactersAvatar_6` | `PlayerAnimator_0` | 58 | 57 |
| DUNGEONS | `DUNGEONS` | `CharactersAvatar_3` | `FrostAnimator` | 72 | 57; effect nodes |
| SAMURAI | `SAMURAI` | `CharactersAvatar_5` | `ShadowAnimator` | 77 | 56; own finger and effect nodes |
| SCI-FI_CITY | `SCI-FI_CITY` | `Characters_scifi_cityAvatar` | `VoltageAnimator` | 61 | 57 |

## 3. Rig check: do the skins share the baked skeleton?

`tools/scripts/extract_skins.py` compares every pack's bone names, parents and rest transforms with
the rig the default skin was baked on (`character.glb`, [character.md](character.md) §5), and every
skin's bind pose with the baked body's.

* **Names and hierarchy: yes, for all 27.** Every joint of every skin exists in the baked skeleton
  under the same parent (checked for the glTF files by `assetcheck`, §5). Nothing is missing in the
  other direction that matters: the five bigger packs (Quick, Fang, Poseidon, Sentinel, Violet) have all
  98 humanoid bones. The six older packs (`DEFAULT`, `ANCIENT_EMPIRE`, `APOCALYPSE`, `DUNGEONS`,
  `SAMURAI`, `SCI-FI_CITY`) have **no finger, eyebrow, jaw or head-top bones** (41-42 fewer): their
  hands are one piece. The clips' finger channels find no joint on them and do nothing.
* **Bind poses.** Rotations are identical (at most 0.04° apart). Positions are identical for **Quick
  and Fang (`exact`)**, and differ by up to 12 cm for the others (`proportions`): their bones have
  other lengths (Violet's legs are 10 cm longer). The clips only turn bones (and move the hips), so
  they fit all of them; what differs is how tall a skin stands.
* **Result.** The 104 baked clips (and their mirrored copies) drive **all 27 skins**; no skin needs the
  Unity editor to be shown. Two things are not exact, both small:
  * **`proportions`.** The hips move with the clips in the default's metres. A skin with longer or
    shorter legs would float or sink, so each is lifted by `ground_offset` (the height of its hips
    with the soles on the ground, minus Quick's, measured from the bind pose); the player's capsule,
    hitboxes and camera are the sim's and do not change.
  * **Violet's three clips.** `VioletAnimator` overrides three clips (`IdleUnarmed_0` → `Idle 1`,
    `SprintUnarmed_0` → `Running`, `Crouch_Idle_0` → `Crouch Idle`) and its avatar is its own, so
    Violet's idle, sprint and crouch idle are the default's here. Making them exact needs the Unity
    bake (§7). No other pack overrides a clip (`BlazeAnimator`, `RyujinAnimator` and the others override
    none).

## 4. Extracting and building the skins

Nothing here needs Unity. Everything reads `ignored/` and writes `ignored/` (the art is never in git):

```sh
cd /home/thesupersupersigma/rusty1v1LOL && python3 -m venv target/venv && target/venv/bin/pip install UnityPy==1.25.4
cd /home/thesupersupersigma/rusty1v1LOL && target/venv/bin/python -I tools/scripts/extract_skins.py
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p charbake --release -- skin --all
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p assetcheck
```

1. **`extract_skins.py`** (UnityPy for the vertex data, which the build holds as raw bytes in the bundle;
   the AssetRipper YAML for the hierarchy, parts and materials; the two agree bit for bit on the
   default body). It writes `ignored/re/skins/inventory.json` and, per skin, a bake directory
   `ignored/re/skins/<id>/` in the format of [character.md](character.md) §5 with no clips, plus the
   numbers of every material (`shader`, `props`), the emission texture and where the two weapon sockets
   are. It needs the Unity bake of the default character in `ignored/unity-bake-output/` for the
   comparison.
2. **`charbake skin <id> --out <file>`** (`--all` does every skin into `ignored/assets/player/skins/`)
   binds a skin to the shared skeleton and writes `ignored/assets/player/skins/<id>.glb` (27 files,
   23.3 MB; 0.3-1.1 MB each): the skin's own bones named as the shared ones, its meshes, materials with
   the extras of §5, a two-frame `rest` clip that keys every joint (so that Bevy's glTF loader makes
   the skeleton an animation root with the shared joint ids), the sockets renamed `defaultHandler` and
   `LHandHolder`, and the skin's node renamed `QUICK`. Before writing it checks that vertex weights sum
   to 1, that every joint name resolves in the shared skeleton below the same parent, that the sockets
   exist and that the root's name and scale are as the clips expect (`skin::check`).
3. **`assetcheck`** prints the lineup of §5 and fails if a skin does not bind.
4. `tools/skin-lineup.sh` takes a picture of every skin from the front (`xvfb-run`, lavapipe) and
   makes contact sheets of nine.

`ignored/assets/manifest.ron` lists each skin as an optional `SkinnedMesh` entry
`player/skin/<id>` with `path: "player/skins/<id>.glb"`; `ignored/assets/select_assets.py` (a local
script, not in git) writes them. `tools/dist-common.sh` copies them with the rest of the payload and
prints a note instead of failing when one is missing.

## 5. In the game

* **Data.** `data/original/skins.ron` (`crates/data/src/skins.rs`, `tools/datagen/src/skins.rs`): the
  default id, and per skin the id, name, pack, label, body mesh name, thumbnail name, rarity, rig kind,
  `ground_offset` and extra mesh names. Numbers and names only, no art. It is part of the data pack
  and its golden test.
* **Protocol, version 3.** `ClientMsg::Hello { version, name, skin }` carries the skin id (the string
  the original sends in `ChangeSkinsRPC`), `RosterEntry::skin` carries the id the room accepted. The
  server turns an id it does not know into the default (`SkinsFile::resolve`: exact ids only; the client
  has already turned what the player typed into an id with `SkinsFile::find`), so a client cannot make
  others load a file name of its choice. The roster rides along with the snapshots whenever it changes
  (a join, a leave, a kill) and in the first full one, so everyone sees everyone's skin. The skin is not
  sim state and is in no hash ([netcode.md](netcode.md) §4 and §7), and it is chosen once per session, at
  join. Practice (offline) has one player; the dummies wear the default.
* **Choosing a skin.** Native: `--skin <id>`; web: `&skin=<id>` in the page's URL. The value is an
  id of `skins.ron`, an id without its `lol.1v1.playerskins.pack.` start (`quick.cyber`, `68`; `Default` is
  an id as it is) or a name (`"Cyber Quick"`, any case); nothing given is the
  default, Quick ([client.md](client.md)). A value that matches no skin stops the start with a message
  that lists the ids, instead of quietly wearing another skin. Examples:

  ```sh
  cd /home/thesupersupersigma/rusty1v1LOL && cargo run --release -p rusty1v1-client -- --skin quick.cyber
  cd /home/thesupersupersigma/rusty1v1LOL && cargo run --release -p rusty1v1-client -- --connect ws://100.101.174.125:9800 --name Super --skin 68
  ```

  Web: `http://<host>:<port>/?connect=ws://100.101.174.125:9800&name=Super&skin=quick.cyber`.
* **Fallback chain** (`crates/client/src/skins.rs`, `pick`): the wanted skin if its file is there →
  the default skin's file → the default body inside `character.glb` → a capsule. While a skin that has
  a file is still loading the avatar is not drawn (it does not flash through another look first); an id
  without a file (a CI package, a broken GLB) goes straight down the chain. Your own skin and the
  default load with the other assets while the loading screen is up; another player's skin starts
  loading when the roster names it.
* **The lineup.** `assetcheck` lists each skin with its joints, vertices, triangles, materials, images,
  size and whether it binds to `player/character`, and counts a skin that does not as an error:

  ```text
  skins: 27 of 27 built
    Default                                     46 joints  4832 vertices  2090 triangles 1 materials 1 images   476 KB  binds
    lol.1v1.playerskins.pack.quick.default      65 joints  4059 vertices  3330 triangles 2 materials 2 images   943 KB  binds
    …
  ```

* **Looks.** Materials are the original's toon shader, reproduced ([character.md](character.md) §9
  "Toon shading"); every skin is held and aimed the same way (weapon grips and aim IK, §9).

## 6. Differences from the original

| What the original does | Here |
|---|---|
| Skin names and rarity come from Firebase | taken from the asset names (**(inferred)**) |
| Accessories (36 + 3 head parts) | not extracted: no skin names one |
| Particle and line effects of the Mythic skins (sparks, fire, smoke, snow, the dragon), hit rim outlines (`SetRendererRimOutlines`), dissolve | not drawn; the rim colour of the toon material is |
| `Menu` animators (`BlazeMenu`, `FangMenu`, …) | the menu is not ported |
| Per-pack animator controllers | all 27 use the default's graph: only Violet's three clips differ (§3) |
| Violet's own avatar | the default's clips (§3) |
| Fingers on the six older packs | they have no finger bones; their hands do not curl |
| Skin changed during a match | one skin per player per session (picked at join); a changed `--skin` takes a restart |
| Skins loaded from Addressables on demand | GLBs next to the game (local builds only, never in releases) |

## 7. The Violet bake (optional, Unity)

Only the three clips of §3 need it, and **nothing reads its output yet** (the client plays the shared
clips on Violet; a later task would load Violet's own set). The bake kit holds the Violet prefab,
avatar, meshes, materials, textures and the three override clips, and the editor script has a second
menu item. To run it, once, on the machine that did the character bake:

1. Make the kit and fetch it as in [character.md](character.md) §7 (the kit zip is now 8.1 MB).
2. In Unity, menu **Rusty1v1 → Bake Violet skins**, or without the window:
   `-batchmode -projectPath <kit> -executeMethod Rusty1v1Bake.RunViolet -quit -logFile unity_batch.log`.
3. It writes `BakeOutputViolet/` (the same format as `BakeOutput/`, all 107 clips sampled on
   `VioletAvatar`); check that `bake_log.txt` ends with `BAKE OK` and put the folder on the share
   (`rusty1v1LOL-builds/BakeOutputViolet`).

The script type-checks like the character one ([character.md](character.md) §8: C# 9, .NET Standard 2.1,
the game's UnityEngine assemblies, stubs for UnityEditor) but has **never run in an editor**; it reads
the Violet prefab's hierarchy as the export has it (`VIOLET/SM_Chr_Violet_01`,
`VIOLET/Root/Hips/…/Head/SM_Chr_VioletFace_01`).
