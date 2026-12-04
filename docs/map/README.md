# rusty1v1LOL: map of the original game and port plan

Read-only analysis of the Steam build of 1v1.LOL (Unity 2022.3.53f1, **Mono**, URP). Nothing here ports code; it is the map the port tasks build on.
Authors/credit: `thesupersupersigma`. Claims cite paths; guesses are marked **(inferred)**. Bulk data is in `ignored/re/` (gitignored); regenerate it with `tools/scripts/`.

## 1. Plain-English summary

1v1.LOL is a third-person shooter where you run around, shoot, and **build walls, floors, ramps and roofs** in a fraction of a second, Fortnite-style. It is built in Unity. The same "match" scene template is used for everything: a 1v1 duel, team fights, a 16-player battle royale with a shrinking storm, soccer ("LOL Ball"), zombies, a practice range. What changes between them is a big table of settings (85 "modes": how many players, how long, how much health, whether you can build, how the storm shrinks, ...). The player is a physics capsule steered by a trimmed-down Invector character controller; weapons, armor, abilities, building pieces and modes are all data files (weapon stats, piece health, storm timing) that we could read directly. Multiplayer uses Photon, a ready-made relay service, and **the players' own computers decide almost everything** (each shooter works out damage, each victim decides it died); there is no authoritative game server. Accounts, shop, inventory and progression live on JustPlay's own cloud-function backend (not Playtika's, as first assumed) with Steam as the login, and the game needs three network things to even reach the main menu (remote config, a login reply, and Photon) even to play offline. The good news for a revival: the offline Practice mode needs **none** of that data online, all weapon/building/mode numbers are on disk, and the code is readable.

## 2. Index of the maps

| File | One line |
|---|---|
| [`inventory.md`](inventory.md) | Assemblies, startup flow `InitialScene` → `MainMenu` → match, the 34 scenes, Addressables (all content local; the startup path is not offline-tolerant), GUID resolution method. |
| [`player.md`](player.md) | Rigidbody capsule controller (6/4.5/1.3 m/s, jump 5.5 m/s), shoulder camera, 49 Rewired actions, health/armor/down/revive/respawn, client-owned movement at 24 Hz, 47 animator parameters. |
| [`combat.md`](combat.md) | 97 weapon assets (hitscan + projectile), damage pipeline, 26 abilities, 10 armors, headshots/falloff/explosions; shooter's client computes damage and sends `TakeHit`. |
| [`building.md`](building.md) | 4 piece types on a 5 m × 3.5 m grid, 150 HP each, 10 materials per piece, edit shapes, placement validation and the RPC set; client-decided, master-cleaned-up. |
| [`modes.md`](modes.md) | All 85 `ModeInfo` entries grouped into families, match state machine, win conditions, zone/storm phases, loot, LOL Ball, Zombies, bots, the offline scenes (Practice/AimTrainer/WeaponTest). |
| [`network.md`](network.md) | Photon PUN 2 end to end: 79 RPCs, 10 serialize views, events, room/player properties, master-client authority, and "what a replacement server must implement". |
| [`backend.md`](backend.md) | JustPlay's `v4720_*` cloud-function REST API (91 paths), Steam-ticket auth, 26 remote-config types, `ServerUser` model, economy; minimum responses to launch offline and online. |

Data that later tasks consume: `ignored/re/{player,combat,building,modes,network,backend}/*.csv`, `ignored/re/script_guids.csv`, `ignored/re/modes.csv`.

## 3. Rust/Bevy port notes and crate boundaries

Suggested workspace (matches the prompt's names):

| Crate | Role | Contents |
|---|---|---|
| `rusty1v1-sim` | Engine-free game logic shared by client and server (deterministic, fixed step 20-60 Hz) | Data model (`ModeInfo`, weapon/armor/ability stats, build pieces, player params); player movement step; health/armor/down/revive/fall damage; weapon fire resolution (hitscan, projectiles, falloff, headshot, explosions); building lattice, snap/validate/damage/edit; match state machine, win conditions, scoring, zone ticks, loot tables, bot decision logic. |
| `rusty1v1-assets` | Loaders | CSV/RON data pack generated from `ignored/re/*` (not Unity YAML at runtime); glTF/audio/texture import from `ignored/ripped/primary`; map collision/spawn extraction. |
| `rusty1v1-protocol` | Message types (shared) | Typed replacements for Photon RPCs/events/properties (from `network/rpcs.csv`, `raise_events.csv`, `room_properties.csv`). |
| `rusty1v1-client` | Bevy app | Rendering, animation, input, camera, HUD, audio, prediction/interpolation; an in-process loopback server for offline modes. |
| `rusty1v1-server` | Dedicated server | Rooms/matchmaking, authoritative sim, bots/zombies, zone/loot, relay of chat/presence. |
| `rusty1v1-backend` | Axum HTTP service | `ServerUser`, remote config, economy, rating; later. |

Per area (full detail is in each doc's "Rust/Bevy port notes"):

| Area | Pure logic (ports straight across) | Needs a Bevy-side/physics/animation replacement |
|---|---|---|
| player | Movement tiers and lags, jump/air control, fall-damage curve, health/armor/regen/down/revive, look-delta maths, input action table | Kinematic capsule controller (Avian/Rapier) and ground sphere-casts; skeletal animation state machine (47 params, 6 layers); camera collision; remote interpolation (`MotionGenerator`, ~92 ms); Hermite `AnimationCurve` evaluation |
| combat | Damage formula, falloff, armor absorption order, headshot, pellets, projectile integration, ability math, kill credit (5 s) | Ray/shape casts against a collision world, hit colliders per bone, VFX/audio, weapon animation events, aim assist/crosshair spread |
| building | Integer lattice + snap formulas, validation rules, material accounting, damage/collapse, edit patterns | Overlap queries against `NonBuildable` volumes and map ground (can be analytic on the grid), preview ghost/dissolve effects |
| modes | `ModeInfo` data, state machine, win handlers, zone radius/damage, loot RNG/tiers, wave scheduler, bot FSM + waypoint graph + Dijkstra | Trigger volumes become analytic tests (zone cylinder, dive y < 195, goals), map data extraction (spawns, crates, bot nodes), platform/zone visuals |
| network | Message set, room lifecycle, matchmaking rules, kill credit, ids | Transport (reliable + unreliable channels, server tick), ordering for `AllViaServer`, late-join replay, interpolation |
| backend | `ServerUser` defaults, 26 config types, v4720 routing, season selection, reward rules | HTTP client (reqwest), Steam (`steamworks` crate), local storage instead of PlayerPrefs, loading state machine |

**Decision recommended for the server:** the original is client-authoritative. Build the sim authoritative from the start (the sim crate is shared anyway) and make offline modes the same code behind an in-process loopback. A Photon-compatible relay is only worth doing if the original Unity client must connect to our server, which is not the goal. Reproduce observable behaviour (numbers, hit rules), not the trust model.

## 4. "First playable" target

**Recommendation: the `Practice` mode (scene `Maps/NormalMap`), offline, one player**, plus a few static dummies borrowed from `AimTrainer`. Why: it exercises movement, camera, input, weapons, health, building and edit, the GameManager state machine and HUD with **no map art, no loot, no zone, no AI**, and it needs no backend (the Rust client simply never calls it; `backend.md` A.0).

What the original Practice contains (`modes.md` §8.1): a 100 × 100 m flat ground box on layer `Ground` (walkable plane at y ≈ 0.09), 2 single-spawn points at (40,5,50)/(60,5,50) and 10 FFA / 32 team points (4 teams × 8; Task 02 recount, see `modes.md` §8.1), the common 17-component `GameManager`, no enemies, no pickups, no props, win condition `Undefined` (the match never ends). Mode values: 1 player, health/armor 100/100, fall damage off, immunity 2 s, unlimited weapon ammo and building materials, builds on, 4 weapon slots, respawn after 2 s, `UsesLoadout` (default loadout `9mmpistol` + `scar` + pickaxe, or the default kit pickaxe/shotgun/AR/sniper when loadouts are off, **(inferred)** which applies).
Note: `Maps/Offline/Practice.unity` is a near-identical unused copy; the shipped mode loads `NormalMap`.

Classes and data the first playable needs (decompiled paths under `ignored/decompiled/1v1/`):

| Need | Classes (files) | Data |
|---|---|---|
| Game loop | `Assets/Scripts/GameManager.cs`, `PlayersManager.cs`, `OfflineGameModeConnector.cs`, `ModeInfo.cs`, `Map.cs`, `GameScoreManager.cs` | `modes_decoded.csv` (entry `Practice`), `map_spawn_points.csv` |
| Player | `PlayerController.cs`, `PlayerHealth.cs`, `Invector/CharacterController/vThirdPerson{Motor,Controller,Input,Animator}.cs`, `vThirdPersonCamera.cs`, `CameraManager.cs` | `player_params.csv`, `curves.json`, `rewired_actions.csv`, `animator_params.csv`, `PolyPlayer.prefab` |
| Weapons | `WeaponsController.cs`, `HitscanWeaponModel.cs`, `Justplay/Equipment/WeaponBaseData.cs`, `CombatHelper.cs` | `weapons.csv`, `weapon_levels.csv`, `armor.csv` (pickaxe, 9mm, SCAR, default shotgun/AR/sniper) |
| Building | `PlayerBuildingManager.cs`, `BuildingManager.cs`, `Building.cs`, `BuildingCalculation.cs`, `BuildingData.cs` (the RPC layer `BuildingNetworkController.cs` is not needed offline) | `pieces.csv`, `piece_options.csv`, `edit_patterns.csv`, `intersection_points.csv`, `nonbuildable_*.csv` |
| HUD (later) | `HudManager.cs`, `MainCanvasManager` | n/a |

Assets needed from `ignored/ripped/primary` (not mapped in this task): the `PolyPlayer` skinned model + animations, wall/floor/ramp/roof meshes, weapon models, a ground texture, hit/shot audio.

## 5. Recommended port order

1. **Data pack + workspace**: generate the Rust-friendly tables (modes, weapons, armor, abilities, pieces, player params) from the CSVs; set up the cargo workspace and golden-value tests against the CSVs.
2. **`rusty1v1-sim` player**: movement step, health/armor, fall damage, respawn; fixed-step tests.
3. **Bevy client shell**: Practice arena, kinematic controller, third-person camera, input actions, placeholder capsule player.
4. **Weapons**: hitscan + falloff + headshot + ammo/reload + pickaxe; dummy targets.
5. **Building**: lattice, snap, validation, damage, edit mode.
6. **Animation, models, HUD, audio**: real `PolyPlayer` with the animator layers, weapon models, crosshair/hotbar.
7. **Local server loopback + protocol crate**: move the sim behind a server tick so online is a transport swap.
8. **Dedicated server + rooms/matchmaking** for 1v1 (`NormalMap`, mode `1v1`; spawn, sync 24 Hz, damage, building sync, death, win/results per `network.md`'s "What a replacement authoritative server must implement").
9. **Backend** (profile/config stub first, then Axum); **more modes**: Clash/BoxFight, zones and loot, bots, then LOL Ball and Zombies.
- **Task 02 status: done.** Data pack in `data/original/` (typed + validated by `crates/data`, generated by `tools/datagen`), asset selection in `ignored/assets/` (checked by `tools/assetcheck`), port notes in `docs/port/` (datapack, coordinates, assets).

**Next 3 tasks**
- **Task 02: data pack and workspace**, generate `rusty1v1-assets`/`rusty1v1-sim` data structs and loaders from the CSVs, add golden tests (each CSV row ↔ struct), and extract the Practice map data and mesh/animation assets from `ignored/ripped/primary`.
- **Task 03: `rusty1v1-sim` core**, movement, health, hitscan combat and the building lattice as pure Rust with tests derived from the documented values.
- **Task 04: Bevy first-playable client**, the Practice arena with controller, camera, input, weapon fire against dummies, build/edit; capsule art first.

## 6. Open questions (collected)

Player: touch movement path (`Axis0..` with action -1) unresolved; slider defaults for sensitivity/ZoomedInMultiplier; script execution order of `vThirdPersonInput` vs camera `LateUpdate`; whether the dead player object is destroyed; Siphon/Heal sync to others looks local-only.
Combat: ultimates look unshipped (all champions' `UltimateAbility` null); Poseidon abilities missing from `Abilities.asset`; whether loadouts are on (`AreLoadoutsEnabled` remote flag) decides 9mm+SCAR vs the default kit; cheat thresholds are remote config; Recovery Armor +25% heal bonus looks inert **(inferred)**.
Building: `timeBetweenBuilds` 0.01 s is the ACTk `fakeValue` (the code default is 0.1 s, **inferred** which one applies at runtime); duplicate-placement quirk derived from code order only; scene-piece id order not extracted; whether traps/`CreationManager`/save-load are dead code.
Modes: `BR_Practice_City` bot graph is empty in the export (lost reference or runtime fill?); remote values missing (wait times, `LateJoinKickDelay`, bot difficulty by rating, `SpecialWeaponDrops`); zone running in BoxFight scenes **(inferred)**; `Teams_2v2_Competitive` elimination behaviour; `Pumpkin_Ball`/`TeamDogTags` managers disabled (probably dead); six modes point at scenes that do not exist in this install (`Deathrun`, `FFA_Winter`, `Gulag`, `SnowZone`, `Test`, `Vikings`).
Network: the Unity-Matchmaker server half and the Photon custom-auth webhook are not in the client; Photon protocol version (GpBinary 1.6 vs 1.8) not determined; `IsBot` instantiation data type mismatch (bool vs int); master-migration behaviour of bots/zombies; **decision for the lead**: relay-compatible vs authoritative server (this README recommends authoritative).
Backend: real remote-config values (prices, seasons, rotations) exist only on the live server (reconstruct or define fresh); lifetime of the cached Steam ticket; undocumented `matchmaker/authenticate` and `player/authenticateSteamSession` (no client caller); behaviour with no HTTP timeouts when the server is down; keep the `v4720_*` form-encoded contract or design a cleaner API?
Cross-cutting: Addressables remote catalog content (extra skins/locales) cannot be inspected without calling the CDN (not allowed); whole `MainMenu` dependency on `ServerUser` sections was not walked (134,724 objects).

## 7. Step 2 cross-check results (done by the lead)

**Overlaps reconciled.** Compared every "facts other areas must agree with" table against `ignored/re/modes.csv` aggregates and each other: fixed timestep 0.05 s, Photon send/serialization rate 24 Hz (now cited as `PlayerController.cs:363-364` in all docs), base HP/armor 100/100, starting armor 100 in 62 modes / 0 in 23, immunity 1/2/3/5 s in 10/51/4/20 modes, siphon 10/30/50/200 in 4/1/14/1 modes (20 total), fall damage enabled in 65 modes, 11 offline modes, matchmaking 22 Photon / 52 PhotonRanked / 11 UnityMatchmaker, dive start 0 in all 85, weapon slots 4 (63) / 6 (22), builds disabled in 9, building ammo unlimited in 62, start materials 150/0/100 in 62/21/2: **all agree**. Damage vs building (pickaxe 75, sniper 1000, piece HP 150, cost 10) agrees between combat and building; grid 5.0 × 3.5 / sizeXY 4.25 re-read from `PlayerBuildingManager.cs`. Corrections made: `player.md` stated armor bonuses as "+50..84 / up to +702" mixing health and shield; now HealthBonus 62-73 (L1) / 518-610 (L50), ShieldBonus 50-84 / 418-702, so max HP 100 + 610 = 710 (not 685); `player.md` SendRate line numbers; `inventory.md` startup section corrected after `backend.md` showed remote config/auth are REST calls to the project's cloud functions, not the Firebase SDK, and the Steam build uses a Steam ticket rather than anonymous sign-in. One caveat: weapon ids differ by design (`scar`/`pump_shotgun` = the account's equipped items; `Default Assault Rifle`/`Default Shotgun` = the mode's default kit), selected by the `UsesLoadout` + remote `AreLoadoutsEnabled` flags.

**Spot checks (`tools/scripts/crosscheck_spotcheck.py`, seeded, re-runnable).** Random CSV values re-read from the original YAML or decompiled source: `weapons.csv` 10/10 (incl. ACTk-obscured fields via `fakeValue`), `armor_levels.csv` 5/5, `abilities.csv` 10/10 (values live in `<Name>k__BackingField` keys), `modes_decoded.csv` 10/10 against `ModesProperties.asset`, `player_params.csv` 10/10 (one is a code constant, checked by grep: `KNOCKBACK_LOSS_OF_CONTROL_MULT = 0.0005f`), `rpcs.csv` 10/10 (`[PunRPC]` present at the cited method), `endpoints.csv` 10/10 string-present (two entries are not literals in code: the CDN URL comes from `aa/settings.json`, the image URL from remote config). Hand checks: `pieces.csv` has only 4 rows (all four re-checked: sizes 5 × 3.5, HP 150 from `Default_0.asset`), `zone_phases.csv` `BattleRoyale/NormalMapZone` phase 1 (radius 75, shrink 120 s, 10%/tick) matches the scene's `ZoneCircle`. Not sampled: `serialize_views.csv` (10 rows; the file count of classes implementing `OnPhotonSerializeView` in `DEC/1v1` is 7) and the per-prefab dumps.
Coverage check: `rpcs.csv` has 79 rows and the decompiled game has 79 `[PunRPC]` attribute occurrences.

**Burst/jobs.** `lib_burst_generated.dll` is present (88,576 bytes, `1v1_LOL_Data/Plugins/x86_64/`) but **no game code calls into Burst**: `BurstCompile`, `IJob*`, `Unity.Jobs`, `NativeArray` and `Unity.Mathematics` do not appear in any decompiled game assembly, and in the managed DLLs `BurstCompile` occurs only in `Unity.Burst.dll`, `Unity.RenderPipelines.Universal.Runtime.dll` (URP render jobs: decals, light/z-binning, tiling) and Unity's own `UnityEngine.CoreModule`/`UnityEngine.dll`. The compiled code is renderer-internal, so **no Ghidra work is needed for gameplay**.
