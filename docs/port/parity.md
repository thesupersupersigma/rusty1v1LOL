# Parity: every system of the original, and where the port stands (Task 18)

This is the **v1.0.0 checklist** (brainstorm §1.11: v1.0.0 = the full game ported 1:1). One row per system of the
original 1v1.LOL build (Unity 2022.3.53f1, Mono, the Steam/WebGL PC build in `ignored/`), with its status in the port
and a citation or reason. Details live in the linked docs; this file only says where each thing stands.

Status:
- **1:1**: the original's rules, numbers and look, cited (small documented deviations that do not change play, e.g.
  the authoritative server, are allowed and named).
- **(inferred)**: ported and playable, but a rule or number that decides what the player sees is a guess, because the
  original kept it in remote config or it is not on disk; the guess is named and tunable.
- **missing**: in the original and wanted for v1.0.0, not ported yet.
- **not planned**: deliberately out, with the reason (no scene in the build, dead code, real money, ads, third-party
  services, or a decision in brainstorm.md).

`DEC/` = `ignored/decompiled/1v1/`, `EXP/` = the AssetRipper export, `RE/` = `ignored/re/`.

## 1. Modes (85 `ModeInfo` entries, `ModesProperties.asset`; per mode: [modes-plan.md](modes-plan.md) §5)

| System | Original | Status | Where / why |
|---|---|---|---|
| Arena family (13: `1v1`, `1v1_Competitive`, `1v1_Custom`, `2v2`–`4v4`, `Arena`, `Deathmatch_Custom`, `FFA_Normal`, `FreeForAll`, `Party`, `Teams_2v2`) | `GameManager` state machine, win handlers (`modes.md` §3-§4) | 1:1 | [modes-arena.md](modes-arena.md) |
| Box family (11: 7 Box Fight, 4 Clash Box with rounds and VS screen) | `BoxFight*` scenes, `ClashManager` | 1:1 | [modes-box.md](modes-box.md) |
| Zone family (8: `BattleRoyale*` on NormalMapZone, Zone Wars on Cubes, CityMap Zone Wars) | `ZoneCircle` phases | 1:1 | [modes-zone.md](modes-zone.md), [modes-clashmaps.md](modes-clashmaps.md) |
| Clash on its own maps (6) | Zombies / Clash_City / Clash_Western pools, destructible scene builds kept across rounds | 1:1 | [modes-clashmaps.md](modes-clashmaps.md) |
| Battle Royale (18: Grand, Mini, Showdown, solos to squads, zero builds, practice/FTUE) | platform, dive/glide, 4-phase zone, loot, crates, potions, power cubes, downed/revive | 1:1, except the bot difficulty by rating | [modes-br.md](modes-br.md); online rooms fill with Easy bots **(inferred)**: the original's online bot count and difficulty were remote config (brainstorm §4) |
| BR bots | `BotController` FSM, waypoint graph, Dijkstra, aim rolls | 1:1 (state machine, aim rolls); **(inferred)** stepping round a body in the way (Task 18, `sim.md`) | [modes-bots.md](modes-bots.md); `BotsPracticeMatchFTUE`/`MiniBattleRoyaleBots*` bots idle as in the original (BR_Practice_City has no bot graph) |
| LOL Ball, DogTags (4) | server ball, goals, tags | 1:1 | [modes-ball.md](modes-ball.md) |
| Farm (3) | Farm zone, trees | 1:1 | [modes-zombies.md](modes-zombies.md) |
| Zombies (3) | 10 waves, zombie brains | 1:1 except the revive ad | revive ad: **not planned** (ads); no best-wave record exists in the original (`ZombiesLeaderboardManager` only shows the result; Task 20 B6, `modes-zombies.md` §5) |
| Offline training (AimTrainer, WeaponTest, Practice, ShortTutorial, LongTutorial) | `TutorialManager`, `BotController` static bots | 1:1 | [modes-training.md](modes-training.md); Practice's dummies are AimTrainer targets borrowed for practice (brainstorm §1.9) |
| `FFA_Winter`, `Gulag` ×3, `PipeRun` ×3, `Snow_Zone`, `Test`, `Vikings_Custom`, `Vikings_Teams_3v3` (11) | scenes not in the build | not planned | `inventory.md` (the scenes do not exist in this install) |
| `Pumpkin_Ball` (1) | its managers disable themselves | not planned | dead code (`modes.md` §7.4) |
| Mode rotation (Comp / Casual tabs) | remote config `GameModesV5` | (inferred) | `ui.md` §3 ChooseMode: the cards the original's `ModesMenuSettings` lists; the rotation is not on disk |
| Matchmaking | Photon / Unity Matchmaker by trophies, widening window, `LowPopulation` | 1:1 rules | `backend.md` §9.5; the hidden Elo/OpenSkill rebuilt but unused, as the original (`rating-research.md`) |
| Custom games / party modes, team picking, host button | `PartyIngameSettings`, `CustomGameSettings` | 1:1 | `modes-arena.md`, `netcode.md` §11 |
| Friendly battles (`PartyFriendlyBattleUI`, `CustomChampionLevel`) | party leader picks a level | 1:1 (Task 20 B6): the lobby's toggle and level fields in a party playing a custom game, the leader's alone, clamped by the backend (0..10, 1..50), every champion of the party's room at the chosen level (server side); custom games count for nothing; weapon and armour levels kept without effect (loadouts off) | `backend.md` §9.3, `ui.md` §20 |

## 2. Maps and world

| System | Original | Status | Where / why |
|---|---|---|---|
| The 24 playable scenes' collision (boxes, mesh and convex colliders, layers per the matrix) | scene YAML | 1:1 | `datagen` → `data/original/maps/*.ron`, `sim.md` "Map" |
| Map art (meshes, materials, static batching) | URP scenes | 1:1 meshes and textures; the scenes' own light since Task 20 | `client.md` "Map art", "Rendering (Task 20)"; not drawn: props' point lights, the reflection probe on URP Lit (`client.md` differences 7) |
| Destructible scene builds, explosive props, moving platforms, bounce pads, doors | scene objects | 1:1 | `modes-plan.md` §5, Task 13 |
| Map bounds (`PlayerBoundaries`) | box per map | 1:1, without parkour checkpoints | `sim.md` differences 8 |
| Players block each other | `DynamicsManager.asset` layer matrix | 1:1 (Task 18) | `sim.md` "Players block each other" |
| Shadows, skybox, post-processing | URP | 1:1 (Task 20): the High pipeline asset's shadow maps (50 m, 2 cascades, soft/hard and strength per light; Low, Medium: none), each scene's sky baked from its material, its sun and ambient probe in gamma space; no post-processing, as the original has none; **(inferred)** the shadow biases in metres; web: one cascade; the default quality per platform 1:1 (Task 23): High natively (Steam), Low in the browser (no shadows until the player picks High) | `client.md` "Rendering (Task 20)"; switches `shadows`, `skybox`, `post`; the look on a real GPU → Task 22 |

## 3. Player and movement

| System | Original | Status | Where / why |
|---|---|---|---|
| Movement (run 6 / walk 4.5 / crouch, jump 5.5, air control, slopes, fall damage) | Invector controller (`player.md` §3) | 1:1 at a fixed 20 Hz step | `sim.md` differences 2-3 |
| Health, armour, regen, immunity, respawn | `PlayerHealth` | 1:1 | `sim.md` |
| Downed / revive / bleed-out (BR teams) | `PlayerDownedState` | 1:1 | `modes-br.md` |
| Knockback, dive, glide, fast dive | `vThirdPersonMotor` | 1:1 | `sim.md`, `modes-br.md` |
| Camera (shoulder, collision, aim zoom, sniper scope) | `vThirdPersonCamera` | 1:1; the scopes are the HUD's own `SniperScope` / `RedDotScope` images (since Task 10; checked in Task 20) | `ui.md` §8.4, §21.1 |
| Hitboxes | bone colliders per skin (`InitializePlayerHitBoxSize`) | 1:1 colliders (shapes, sizes, layers, the `Head` tag, nearest hit decides; Task 20) on the animated bones, every tick, aim IK included (Task 23); every body has the default character's bones, three skin packs' small differences not ported; (inferred): the base layer's playback rate | `sim.md` "Task 20", "Where the colliders stand" |
| Character model and animator (47 parameters, 6 layers, masks) | `PolyPlayer`, its controller | 1:1 | `character.md` §9 |
| Aim IK (`PlayerIK`), weapon grips | `PlayerIK` | 1:1; head-forward limit (inferred) | `character.md` §9 |
| Foot IK | Invector | not in the build (Task 20): no `OnAnimatorIK`, only the hands' `vIKSolver`s (`DEC/PlayerIK.cs:260-264`); the states' `m_IKOnFeet` only pins retargeted feet to the clip, which the bake already does | `character.md` §9 "Gaps" |
| God mode while waiting to dive (`SetGodMode`) | `PlayerController.cs:396-402` | 1:1 (Task 20: a flight, no invulnerability; no mode of the build sets `DoPlayersStartInDiveState`) | `modes-br.md` §2, `sim.md` differences 3 |
| Emotes, stickers | `EmoteManager` | 1:1 | `skins.md` §8 |
| Kill cam, spectating | `SpectateManager` | 1:1 spectating; the kill cam not in the PC build's flow **(inferred)** | `client.md` differences 2 |

## 4. Weapons and combat

| System | Original | Status | Where / why |
|---|---|---|---|
| Hitscan weapons (falloff, headshots, pellets, bloom, recoil; since Task 23 the railgun's charge and piercing, the flamethrower's sphere, the Tesla Cannon's box) | `HitscanWeaponModel`, 97 weapon assets | 1:1; spread ratio fixed at `_defaultSpreadRatio` | `sim.md` differences 5, "Weapons that charge or hit several targets" |
| Projectile and explosive weapons (RPG, grenade launcher, …) | `ProjectileData`, `ExplosionData` | 1:1 | `sim.md`, Task 13 |
| Pickaxe and melee | box cast | 1:1 (Task 20: five line casts, then the box cast, on the swing's `MeleeSwingHit` event 3 ticks in; bots' overlap box); which collider a bot's box picks first (inferred) | `sim.md` "Task 20", differences 4 |
| Ammo, reload, equip delay, slots (4/6) | `WeaponsController` | 1:1 (auto-reload on empty and on equip, the dry-fire click event: Task 20) | `sim.md` "Task 20", differences 9-10 |
| Consumables (potions, power cubes, channels) | `ConsumableWeaponModel` | 1:1 | `modes-br.md` |
| Loadouts (`EquipmentV2`, Armory) | remote `AreLoadoutsEnabled` | not planned | off: the classic kit (brainstorm §1.16) |
| Aim assist (`AutoAim` layer, `_autoAimSphere`) | `AimAssistEnemyFollower`, gamepad only on PC | 1:1 follower assist with the code's defaults (remote override not on disk); the "magnetic" variant 1:1 behind `UseLegacyAimAssist`, off as in the code (Task 20 B4) | `client.md` "Input devices (Task 18)", "(Task 20)" |
| Crosshair per weapon, hit marker, damage numbers | `CrosshairDefinition` | 1:1; spread per `CrosshairController` and the gradual-reload ring since Task 20 (60 steps a second **(inferred)**) | `ui.md` §8.4, §21.1 |
| Cheat thresholds (`GameProtectionManager`) | remote config | not planned | the server is authoritative (`sim.md` differences 1) |

## 5. Building and editing

| System | Original | Status | Where / why |
|---|---|---|---|
| Wall / floor / ramp / roof placement on the 5 × 3.5 m grid, materials, health, collapse | `PlayerBuildingManager`, `BuildingCalculation` | 1:1 snap formulas; support check (inferred equivalence) | `sim.md` differences 7, `building.md` |
| Edit shapes (all walls, floors, roofs; the 28 ramp shapes), reset, confirm on release | `EditingManager`, `DirectionalEditableBuilding` | 1:1 | `bugs.md` B-02, B-11 |
| Doors (swing, auto-open) | `DoorOption` | 1:1; no door sounds | `client.md` differences 4 |
| Placement preview, piece health fade, dissolve, placement slide; edit tiles' arrows | `Building`, `BuildingEffects`, `FloatingHealthBar`, `ToggleableBuildingPart`, the piece prefabs, `PlayerBuildingManager` | 1:1 since Task 20 (B3): opacity by health (`Lerp(0.5, 1, h / max)`), the own-hit break fade (0.25 s), the pickaxe shake clip, the creation effect, the health bar (2 s), the preview as the tinted see-through piece sliding to its slot (0.04 s, `animationCurve`), the edit tiles' colours, roof lift and ramp arrows; the dissolve is dead code in the original (`UpdateDissolvingBricksPhase` has no caller): not drawn. (inferred): the health bar's and the toon transparency's shader bodies (not in the export), the arrow plane's uv layout; `--without building-fx` | `client.md` "Building visuals (Task 20)" |
| Traps, `CreationManager`, save/load of builds | code without callers | not planned | dead code (`docs/map/README.md` §6) |

## 6. Champions and abilities

| System | Original | Status | Where / why |
|---|---|---|---|
| The 26 abilities' rules and numbers | `Abilities.asset`, `DEC/Justplay/Gameplay/Abilities/` | 1:1 | `abilities.md` |
| Champions, passives, levels 0-10 and the Upgrade at the real cost table | `Champions.asset`, `UserChampions.UpgradeChampion` | 1:1; shards and coins from loot boxes (amounts inferred, `rewards.ron`) | `abilities.md`, `backend.md` §10, §13 |
| Champions wear only their own skins | `PlayerSkinManager.IsInvalidChampionSkin` | 1:1 | brainstorm §1.30 |
| Ultimates | all `UltimateAbility` null | not planned | unshipped in the build (`docs/map/README.md` §6) |
| Poseidon's abilities | not in `Abilities.asset` | not planned | not in the build |
| Ability sounds | `*UX.asset` | 1:1 | `abilities.md` §6 |
| Ability effects (particles, Combust, Dragon's Grasp chain) | particle prefabs, `DragonsGraspChainSnapVFX` | 1:1 Unity particle modules (curves, gradients, emission, trails, sub-emitters, the build's blend states; Task 18 B3); since Task 20 (B3) collision (planes 1:1; world against the sim's map colliders and pieces), lights (Bevy point lights, `maxLights`), force over lifetime and rotation by speed 1:1; noise as curl noise with the module's numbers, (inferred): Unity's noise function is not published; size/colour by speed, custom data, external forces unused by any effect; `--without ability-fx` | `abilities.md` §6 |
| Smoke Cloud's look | its prefab is in no bundle of the build | (inferred) a grey sphere of the cloud's radius, hidden from inside your side's cloud as the original's rule | `abilities.md` Smoke Cloud |
| Shadow Clone decoy's knockback | `IKnockbackable` | 1:1 (Task 20: blasts that do not dissipate it throw it, on its own mass); which client's view the sim plays (inferred) | `abilities.md` Shadow Clone |
| Combust's white tint, vibration, HUD effect | `Combust UX.asset` | 1:1 since Task 20 (B3): the tick bombs' white tint, the burn's tint, Dash's tint (`PlayerEffects.PlayTintEffect` timings), the `Burning` HUD effect's vignette and clips; (inferred): the burn tick read from ability damage, the tint's shader mix; the HUD's flame particles in the HUD itself since Task 23 (`ui.md` §21.3); vibration not planned (no device); `--without ability-fx` | `abilities.md` Combust |
| Ability HUD slot, radial cooldown rings | `AbilitySlotUI` | 1:1 | `bugs.md` B-16 |

## 7. Characters, skins and cosmetics

| System | Original | Status | Where / why |
|---|---|---|---|
| The 27 skins of 11 packs on the shared rig, toon material | skin prefabs | 1:1; names and rarity (inferred: Firebase) | `skins.md` |
| Violet's three own clips | Violet avatar | missing (optional) | needs Unity (`skins.md` §7) |
| Mythic skins' particle and line effects, hit rim outlines, dissolve | `SkinPack`, `PlayerEffects`, `DissolveEffect`, `JadeDragonSkinVFX`, skin prefabs | 1:1 since Task 20 (B3): the 10 skin parts' particle systems on their bones (held upright by `StaticTransform`), the Jade dragon on its path with its line, the spawn/death dissolve (0.75 s, `PlayerDissolve_0.mat`) and its particles; `PlayerEffects` animates no rim on hits (the enemy rim is Task 17's). (inferred): the dissolve and tint shader wiring (shader graphs not in the export). Ryujin's dragon leaving with Dragon's Grasp and coming back, and Spiritual Presence's own, 1:1 since Task 23; missing: the menu-only effects; `--without skin-fx` | `skins.md` §6.1 |
| Hats and masks (36 + 3) | no screen equips them | not planned | `ui.md` (brainstorm §1.24) |
| Pickaxes, emotes, stickers, the emote wheel | locker data | 1:1; default wheel (inferred) | `skins.md` §8 |
| `ChooseDefaultSkin` (4 mobile skins) | mobile first launch | not planned | mobile-only; skins 61-64 not in the build |

## 8. UI screens ([ui.md](ui.md) §3)

| System | Original | Status | Where / why |
|---|---|---|---|
| Boot / loading screens | `InitialScene`, `LoaderCanvas` | 1:1 | `ui.md` §3 |
| Lobby (profile panel, mode button, Play, party members on the platform) | `PlayScreen` | 1:1 | `ui.md` §12-§13 |
| Mode select | `ChangeModesScreen` | 1:1 layout; rotation (inferred) | §1 |
| Settings (General, Keyboard) | `SettingsPanel` | 1:1 | `ui.md` §6 |
| Settings: Controller tab, rebinding | `ControllerSettings`, Rewired control mapper | 1:1 defaults and the 28 rebindable bindings (Task 18 B4); the `GlyphsSettings` glyph images with a gamepad connected (Task 20 B4; template-to-button pairing **(inferred)**) | `client.md` "Input devices (Task 18)", `ui.md` |
| Locker, champions screens, abilities details | `LockerScreen`, `Champion*Screen` | 1:1 | `ui.md`, `abilities.md` |
| Profile, name entry, recovery code | `ProfileScreen`, `EnterNameScreen` | 1:1 (recovery code is ours) | `backend.md` §3-§4 |
| Trophy road, quests, friends, party up | `AccountRoadScreen`, `ChallengesScreen`, `FriendsScreen`, `PartyUpScreen` | 1:1; rank-road rewards not planned (gacha/locks) | `backend.md` §9 |
| LOL Pass, leaderboards, events | `BattlePassScreen`, `LeaderboardsScreen`, `SpecialEventScreen` | 1:1 free track; premium not planned (bought) | `backend.md` §11-§12 |
| Daily spin roulette | `Canvas_Roullete` (`RouletteScreen`, `GachaSkinsRoulette`), `GachaSkinsResults` | 1:1 layout and animations (Task 18 B1); slice names, colours, order (`ToCircularPattern`), the spin sounds and the `GachaSkinsResults` screen with `MaskedOpening` 1:1 (Task 20 B6); coin and token art by amount, shards' and spins' names, colours and backgrounds (inferred: remote products); its particles 1:1 since Task 23, without the jackpot's (the port's wheel has none) | `ui.md` §18, §20, §21.3 |
| Daily spin preview popup | `DailySpinDisplayPopup` | not planned | never shown in this build: `DailySpinsUIController` loads it disabled and nothing enables it (`ui.md` §18) |
| Loot boxes (slots, unlock, open animation) | `MenuLootBoxes`, `InventoryLootboxPopup`, `OpenLootBoxScreen`, `lootBox/*` | 1:1 rules and animations (Task 18 B1); 3 slots and the box's name (inferred); gems, the LOL+ queue and ad time cuts not planned (paid/ads) | `backend.md` §10.1, `ui.md` §18 |
| Battle pass XP on the result screens | `BPResultScreenManager`, `UnrankedProgressResultScreen` | 1:1 (Task 18 B1); the "x2 XP" ad button not planned | `ui.md` §18 |
| Result screens (1v1, solo, team, BR, Zombies, Clash VS) | `ResultsScreens` | 1:1; the win/defeat transition and the "eliminated" popup animated (Task 20 B4) | `ui.md` §3 overlays, §21.4 |
| HUD (hotbars, ammo, materials, bars, kill feed, counters, minimap) | `Hud`, `WebProV1` | 1:1; kill-feed animations, HUD effects and the damage vignette since Task 20, the effects' UI particles (speed lines, sparks, shields, flames) since Task 23 | `ui.md` §8.4, §21 |
| Pause, waiting, eliminated | overlays | 1:1 | `ui.md` §3 |
| Shop, purchases, gacha, subscriptions | store screens | not planned | real money (brainstorm §1.26) |
| Album / sets, age gate, news carousel (PSF), report player | backend screens | not planned | third-party gateway or backend with no use here (`ui.md` §3) |
| Masks that hide their graphic | `Mask.m_ShowMaskGraphic` 0 | 1:1 in the converter for every screen (Task 18 B3) | `ui.md` §19 |
| Item preview popups and animations | popups | 1:1 (Task 20 B6): no preview popup opens with the port's rewards, as in the original; the large popups' `PopUpLarge` clip on the box popup; claimed pass coins and tokens fly to the meter (`CurrencyBPRewardClaimDisplay`); the shop's previews not planned (buying only) | `ui.md` §20 |

## 9. Backend features ([backend.md](backend.md))

| System | Original | Status | Where / why |
|---|---|---|---|
| Accounts | Steam ticket | not planned (replaced): device guests + recovery code; sign in with Google, Discord, GitHub (Task 25) | brainstorm §1.26, §1.28 (deliberate); `backend.md` §3b |
| Profile, stats, display names (21 characters) | `ServerUser` | 1:1 stats; 21-character names (Super's choice) | `backend.md` §4-§5 |
| Trophies, rank road, matchmaking by trophies | `RankRoadManager`, `RatingSettings` | (inferred) trophy steps and thresholds; the formula 1:1 | `backend.md` §9.1, Task 18 B2 |
| Quests (daily, seasonal), daily bonus, streak | `challenges/*` | (inferred) lists, targets, rewards; the flow 1:1 | `backend.md` §9.2, Task 18 B2 |
| Friends, parties, invites | `friends/*`, Photon Chat | 1:1; polled every 2 s | `backend.md` §8-§9.3 |
| Wallet: LOL coins, tokens, champion shards, spins | `Inventory` | 1:1 currencies, earned only | `backend.md` §10 |
| End-of-match rewards | `lootBox/earnEndOfMatchRewards` | (inferred) amounts (`rewards.ron`: remote `LootBoxesDataV2` had no defaults); now in loot boxes (§8) | `backend.md` §10, §13 |
| LOL Pass (free track), daily spins, weekly event, leaderboards | `battlePass/*`, `dailySpins/*`, `progressionEvents/*`, `leaderboards/*` | (inferred) tiers' XP, rewards, slices, schedule (tunable in `rewards.ron`; remote config without defaults, Task 18 B2); 31 tiers and 50 rows per board 1:1 | `backend.md` §11-§13 |
| News banners | remote | not planned (replaced): `news.json` on the host | `backend.md` §12 |
| Premium pass, tier-up, store, RV ads, XP bank, subscriptions | paid / ads | not planned | brainstorm §1.26 |
| Albums, age gate, analytics, Playtika gateway | backend | not planned | no use without JustPlay's services |
| Moderation | JustPlay's | not planned (replaced): an admin command on the host | brainstorm §1.30 |
| Zombies best wave | none | 1:1: the original keeps and shows no best wave (Task 20 B6) | `modes-zombies.md` §5 |

## 10. Audio and VFX

| System | Original | Status | Where / why |
|---|---|---|---|
| Weapon, building and hit sounds | MasterAudio sound groups, each weapon's `WeaponSoundSettings` | 1:1 groups, clips, volumes, 2D/3D and rolloff per weapon and event (Task 18 B6); MasterAudio's voices (weights, retrigger, polyphony and replay limits, bus voice limits), random pitch and volume, the empty-clip click, the flamethrower's loop, the trail shot, the railgun's fire sound, the Seeker lock-on (Task 20 B5; B-19: the weapons' own sounds now play); the railgun's charge (Task 23, WeaponTest) | `client.md` "Audio (Task 18)" |
| Footsteps, landing, UI clicks, match and BR sounds | `FootStepManager`, `ButtonBehaviourOnAction`, HUD groups | 1:1 groups and events (Task 18 B6); footstep contact 1:1: the foot spheres (`m_Center`, radius) entering the `_stepLayers` colliders (Task 20 B5) | `client.md` "Audio (Task 18)" |
| Music (menu, match, BR waiting phase, victory) | MasterAudio playlists, `MainMenuBackgroundMusicController`, `BRWaitingPhaseBackgroundMusicController` | 1:1 playlists, crossfade, fades and which screens play what (Task 18 B6); the music slider works | `client.md` "Audio (Task 18)" |
| Door sounds | `DoorOption` | 1:1 (Task 18 B6) | `client.md` "Audio (Task 18)" |
| Ability sounds | `*UX.asset` | 1:1 | §6 |
| Weapon effects (muzzle flash, tracers, impacts), hit effects | particle prefabs | 1:1 (Task 20 B5): all 97 weapons from their prefabs: the skin's shot particles, bullets and their trails, trail lines, impacts per hit type, the player's hit and shield effects, explosions, the projectiles' particles, trails and models, the damage numbers (B-20); (inferred) a player hit's normal, one bullet per target hit (the sim reports no pellets), the damage number's TMP size and outline, shaders 202/203; the Tesla Cannon's forked lightning and the railgun's charge and beam 1:1 since Task 23 (WeaponTest); no model of either weapon in the hand or on the floor (a sniper, a box) | `client.md` "Weapon effects (Task 20)" |
| Ability particle effects | particle prefabs | 1:1 (Task 18 B3, see §6) | `abilities.md` §6 |
| Zone / storm visuals, BR platform | materials | 1:1 (Task 20): `Zone_Shader` and `DissolvePlatform` from the build's compiled code; without the reflection probe's 2 % and the dissolve's particles | `modes-zone.md` §5, `modes-br.md` §7; switch `storm` |
| Win / defeat transition animation, slow motion | animation curves | 1:1 (Task 20 B4); the slow motion is drawn only (the game clock; the sim and server keep real time) | `ui.md` §21.4 |

## 11. Input devices

| System | Original | Status | Where / why |
|---|---|---|---|
| Mouse and keyboard, the 49 Rewired actions, key rebinding | Rewired | 1:1 actions and defaults; rebinding as the Settings' Keyboard tab | `client.md` "Input map", `ui.md` §6 |
| Gamepad | Rewired controller maps (combat and building categories) | 1:1 maps, look formula, acceleration, B tap/hold, emote stick (Task 18 B4); the stick dead zone from Rewired's hardware definitions (radial; matching by name and the rescale **(inferred)**) and menu navigation (Task 20 B4; a first selection and a visible outline added, the original has neither) | `client.md` "Input devices (Task 18)" |
| Touch / mobile controls | `IsMobile` branches | not planned | the Steam PC build compiles `IsMobile` false (`PlatformManager.cs:63-125`): every touch branch is dead code in it (Task 18 B4) |

## 12. Platforms and infrastructure

| System | Original | Status | Where / why |
|---|---|---|---|
| Linux x86_64 | – (the original was Windows/WebGL/mobile) | 1:1 (ours, beyond the original): built and smoke-tested on tsss-server (Xvfb, lavapipe) | `client.md` |
| Web (WebGL2, wasm) | WebGL build | 1:1: built, smoke-tested in headless Chromium, deployed | `deploy.md` |
| Windows x86_64 | Steam build | missing (real hardware): cross-compiled with mingw, imports only system DLLs; not run (no Wine here, no installs allowed) | `client.md` "Platforms (Task 18)", `playtest-checklist.md` |
| macOS (Intel, Apple Silicon), ARM Linux, Windows ARM | – | missing (real hardware): `cargo check` stops at `blake3`/`ring` (need the Apple SDK / clang); CI builds them (Task 04.1) | `client.md` "Platforms (Task 18)" |
| Chromebook, real GPUs | – | missing (real hardware): not tested | playtest checklist |
| Authoritative server, protocol, rooms, lobby, WebSocket and QUIC | Photon PUN 2 (client-authoritative) | not planned (replaced): ours, authoritative (deliberate) | `netcode.md`, brainstorm §1.6 |
| Self-hosting | – | not planned (replaced): ours (beyond the original) | `selfhost.md` |
| Steam, Twitch, Photon, Firebase, Addressables CDN | third-party services | not planned | brainstorm §1.13 |
| Performance (server rooms per core, client frame time, web payload) | – | 1:1 (ours): measured and improved in Task 18 B5: a BR room with 15 bots 8.3 → 2.3 ms a tick (~20 rooms per core), opening a room 270 → 13 ms, first web load 68.7 → 52.9 MB; the same looks and hashes | `netcode.md` §9c, `client.md` |

## 13. Totals

Counted over the rows above by the first label of the status column (a row whose core is 1:1 and whose missing part
has its own row counts as 1:1). "not planned (replaced)" rows are the original's systems we replaced on purpose (accounts,
Photon, news). "missing (real hardware)" rows wait for the real-GPU pass on a Mac (called "Task 22" in the plans below, written before
Task 22 became the data generator). "not in the build" (Task 20): a system the
original's scripts name but the build never runs (foot IK).

| Status | Start of Task 18 (v0.17.0 + Part A) | End of Task 18 (v0.18.0) | End of Task 20 (v0.20.0) | v0.22.0 (Tasks 22, 23) |
|---|---|---|---|---|
| 1:1 | 60 | 74 | 87 | 87 |
| (inferred) | 11 | 9 | 6 | 6 |
| missing | 26 | 15 | 4 | 4 |
| not planned / not in the build | 20 | 21 | 21 + 1 | 21 + 1 |
| **total** | 117 | 119 | 119 | 119 |

Task 23 closed five gaps that sat **inside** rows already counted as 1:1 (§17), so the counts stay. Task 22 (the data
and the art from any copy of the game, `datapack.md`) changes how the data is made, not a system of the original: no row.

(Two rows were split during the task: the daily spin's roulette and its never-shown preview popup, the ability effects
and Smoke Cloud's look.)

## 14. What changed in Task 18

- **Part A:** players block each other (§2, §3; `sim.md`), this table.
- **B1** (missing features): loot boxes with the original's slots, unlock and opening animation; the daily spin's
  roulette; the LOL Pass XP on the result screens and the unranked progress screen (§8, §9).
- **B2** (inferred → real values): the build has no defaults for the reward tables (remote config), so they stay
  inferred and moved to `data/inferred/rewards.ron`; the battle pass's 31 tiers, the leaderboards' 50 rows, the LOL Ball's
  size and the barrier's 100 m aim point are the original's (§9, `backend.md` §13).
- **B3** (effects): Unity's particle modules evaluated as Unity does (curves, gradients, bursts, trails, sub-emitters,
  the build's blend states), Combust's real colours, Dragon's Grasp's chain; masks that hide their graphic on every
  screen (§6, §8, §10).
- **B4** (input and platforms): gamepads with the original's maps, look, aim assist and Controller tab; touch is dead
  code in this build (not planned); Windows cross-built (not run: no Wine), the other native targets need their SDKs
  (CI builds them), a low-end web run (§11, §12).
- **B5** (performance): BR rooms about 3.6x cheaper, room opening 20x faster, the first web load 23 % smaller (§12).
- **B6** (audio): the original's sound groups per weapon and event, footsteps, UI sounds, music playlists, the spin's
  sound (§10).

## 15. Task 20 plan (v0.20.0: finish the port)

Every **missing** and **(inferred)** row above, with the Task 20 area that owns it or the reason it stays. Areas: **B1**
gameplay (sim), **B2** rendering, **B3** building, skin and ability visuals, **B4** HUD and input, **B5** audio
leftovers and weapon effects, **B6** friendly battles and menu screens. "Task 22" = the visual pass on real hardware.

Three (inferred) rows turned out to be answerable from the build (checked 2026-12-13):
- **Hitboxes:** the skin packs carry the real colliders (`PolyPlayer.prefab`, `Prefabs/SkinPacks/*.prefab`:
  `HeadCollider` capsule on layer 21, `Spine_01`/`Spine_02`, shoulders, hands, upper and lower legs as trigger capsules on
  layer 24, `Collider` on layer 25; `SkinPack.PlayerColliders`, `PlayerController._colliderResizeModifiers`).
- **Pickaxe / melee cast:** `MeleeWeaponModel.CastHit` is `PhysicsUtils.PyramidRaycasts` (an overlap box and five line
  casts) then `Physics.BoxCast` over `Stats.Range`, with `_hitBoxCastExtends` from each melee prefab; bots use
  `_botsMeleeOverlapBoxExtents` (0.6, 0.3, 1.4).
- **Gamepad dead zone:** Rewired's hardware definitions are in the export (`MonoBehaviour/MicrosoftXbox360.asset`,
  `SonyDualShock4.asset`, …: `axisDeadZone` per axis).

| Row (section) | Now | Owner / why it stays |
|---|---|---|
| God mode while waiting to dive (§3) | missing | **B1** |
| Shadow Clone decoy's knockback (§6) | missing | **B1** |
| Hitboxes (§3) | (inferred) | **B1**: the real colliders, see above |
| Pickaxe and melee (§4) | (inferred) | **B1**: the real cast, see above |
| Auto-reload on empty (§4) | (inferred) | **B1** re-checks `WeaponsController` |
| Shadows, skybox, post-processing; map lighting (§2) | missing | **B2**: from the URP assets, switchable; what needs a GPU to judge → Task 22 |
| Foot IK (§3) | missing | **B2** |
| Zone / storm and BR platform shading (§10) | simplified | **B2** |
| Placement preview, piece health fade, dissolve, placement slide; edit tiles' arrows (§5) | missing | **B3** |
| Mythic skins' effects, hit rim outlines, dissolve (§7) | missing | **B3** |
| Combust's white tint and HUD effect (§6) | missing | **B3** (vibration stays not planned: no device) |
| Ability effects: collision, lights, force over lifetime, curl noise (§6) | missing | **B3** |
| Crosshair spread, gradual-reload ring (§4); the sniper scope's art (§3) | 1:1 (B4, Task 20) | done |
| Kill-feed animations, HUD effects (vignette, speed lines) (§8) | 1:1 (B4, Task 20); the effects' UI particles missing | stays: needs a particle renderer inside the UI canvas |
| Win / defeat transition animation, slow motion (§8, §10) | 1:1 (B4, Task 20) | done |
| Gamepad: menu navigation, stick dead zone (§11); button glyphs on the Controller tab (§8); magnetic aim assist (§4) | 1:1 / (inferred) (B4, Task 20) | a real pad: Task 22 |
| Weapon sounds: empty-clip click, railgun charge, Seeker lock-on, flamethrower loop, voice limits, random pitch (§10) | 1:1 (Task 20) but the railgun's charge | **B5** done; the charge needs the sim's railgun channel (`WeaponsController.TryFireWeapon` → `StartChannelling(Railgun)`), unreachable (no mode gives the railgun) |
| Weapon effects (muzzle flash, tracers, impacts), hit effects (§10) | 1:1 (Task 20) | **B5** done: the weapons' particle prefabs through Task 18's particle port; the look → Task 22 |
| Footstep contact (§10) | 1:1 (Task 20) | **B5** done: the step layers' colliders (`FootStepManager._stepLayers`) |
| Friendly battles (§1) | missing | **B6** |
| Zombies best-wave record (§1, §9) | missing | **B6** |
| Daily spin: slice art and names, spin sounds, `GachaSkinsResults` (§8) | (inferred) / missing | **B6** |
| Item preview popups and animations (§8) | missing | **B6** |
| BR online bot count and difficulty by rating (§1) | (inferred) | stays: remote config, not on disk (brainstorm §4) |
| BR bots stepping round a body (§1) | (inferred) | stays: the original's bots are pushed apart by PhysX rigid bodies; ours is a kinematic stand-in |
| Mode rotation (§1, §8) | (inferred) | stays: remote config `GameModesV5`, not on disk |
| Kill cam (§3) | (inferred) | stays: not in the PC build's flow |
| Aim IK head-forward limit (§3) | (inferred) | stays: a Unity `Animator` look-at weight the bake cannot export |
| Support check (§5) | (inferred equivalence) | stays: probe spheres replaced by an equivalent bounds test (`sim.md` differences 7) |
| Smoke Cloud's look (§6) | (inferred) | stays: its prefab is in no bundle of the build |
| Skin names and rarity; the default emote wheel (§7) | (inferred) | stays: Firebase / backend data |
| Violet's three own clips (§7) | missing (optional) | stays: needs a Unity bake on Super's PC |
| Loot boxes: 3 slots, the box's name (§8) | (inferred) | stays: remote config |
| Trophies, quests, rewards, pass tiers, spin slices' amounts, schedules (§9) | (inferred) | stays: remote config without defaults (Task 18 B2 looked) |
| Windows, macOS, ARM, Chromebook, real GPUs (§12) | missing (real hardware) | Task 22 |

## 16. What changed in Task 20 (v0.20.0)

Six areas, each ported from the build with citations in the linked docs; every new visual can be switched off with
`--without` / `&without=` (`client.md` "Visual switches") for the real-GPU comparison.

- **B1 gameplay** (`sim.md` "Task 20"): shots hit the original's real colliders (head capsule, body, arms, legs, feet;
  the `Head` tag decides a headshot), the crouch no longer sinks the body; the pickaxe's pyramid of line casts and box
  cast on the swing's animation event (3 ticks after the click), the bots' own melee box; reload on empty as
  `WeaponModel`; the `DryFire` event; god mode while waiting to dive (a flight; no mode of the build turns it on);
  the Shadow Clone decoy thrown by blasts on its own mass. Deliberate scenario changes: `dummies`, `recoil` (and the
  emote test); four new scenarios (`hitboxes`, `pickaxe_swing`, `decoy_knockback`, `dry_fire`). Protocol 10.
- **B2 rendering** (`client.md` "Rendering (Task 20)"): each map's own sun, ambient probe and sky, gamma-space toon
  sums, High quality's shadow maps; the original has no post-processing and no foot IK (not in the build); the zone
  wall's and the BR platform dissolve's shaders.
- **B3 visuals** (`client.md` "Building visuals (Task 20)", `skins.md` §6, `abilities.md` §6): the pieces' opacity by
  health, break fade, shake, creation effect, health bar, the preview's tint and slide, the edit tiles and ramp
  arrows; the Mythic skins' effects, tints and the spawn/death dissolve; Combust's and Dash's tints and the Burning
  HUD effect; Unity's particle Collision, Lights, Force over Lifetime, Rotation by Speed and Noise modules.
- **B4 HUD and input** (`ui.md` §21, `client.md` "Input devices"): crosshair spread and the gradual-reload ring, the
  kill feed's animations, the ten HUD effects and the damage vignette, the Victory/Defeat transition and its slow
  motion (drawn only), menus with a pad, the Rewired dead zones, button glyphs, the magnetic aim assist (off as the
  original).
- **B5 audio and weapon effects** (`client.md` "Weapon effects (Task 20)", "Audio"): every weapon's own effects from
  its prefab (muzzle, bullets and trails, impacts by hit type, explosions, projectiles, damage numbers), MasterAudio's
  voice rules and random pitch, the empty-clip click, the flamethrower's loop, the Seeker's lock-on, footsteps on the
  step layers; bugs B-19 to B-21 (`bugs.md`).
- **B6 screens** (`ui.md` §20, `backend.md` §9.3): friendly battles at the party leader's champion level (custom
  games, counted for nothing as the original); the daily spin's slice names, art and colours and the results screen;
  claimed coins flying to the meter; the large popups' animation. The Zombies best wave: the build keeps none
  (`ZombiesLeaderboardManager` only shows the run's result), so there is nothing to port.

**Still missing or (inferred) after Task 20, and why** (without what Task 23 closed, §17):

| Row | Status | Why |
|---|---|---|
| Windows, macOS/ARM, Chromebook and real GPUs (§12) | missing (real hardware) | the Mac pass, Task 22 |
| Violet's three own clips (§7) | missing (optional) | needs a Unity bake on Super's PC |
| Mode rotation (§1) | (inferred) | remote config `GameModesV5`, not on disk |
| Smoke Cloud's look (§6) | (inferred) | its prefab is in no bundle of the build |
| Trophies, quests, end-of-match rewards, pass/spins/events/leaderboards amounts (§9) | (inferred) | remote config without defaults (Task 18 B2) |
| Curl noise, point-light scale, shader wiring of tints and dissolves (inside §6, §7) | (inferred) | Unity's noise and the Shader Graphs' code are not in the export |

## 17. What changed in Task 23

Leftovers that needed no real GPU; all cited in the linked docs.

| Gap | Now | Where |
|---|---|---|
| Where the bone colliders stand (§3) | 1:1: on the animated bones every tick, server side; the animator and the aim IK moved from the client into the sim, `hit_poses.ron` is new game data. Divers, gliders and revivers are now **drawn** in their poses too (the client never set those parameters) | `sim.md` "Where the colliders stand" |
| The HUD effects' and the roulette's UI particles (§8) | 1:1: `UIParticle`s drawn at their place in the UI | `ui.md` §21.3 |
| Default graphics quality (§2) | 1:1: High natively, Low on the web | `client.md` "Rendering (Task 20)" |
| Ryujin's dragon toggles (§7) | 1:1 | `skins.md` §6.1 |
| The railgun's charge (§10), and its channel and piercing, the flamethrower's and the Tesla Cannon's wide casts (§4) | 1:1; both weapons on WeaponTest's floor in place of the loadout (inferred place) | `sim.md` "Weapons that charge or hit several targets" |
| The Tesla Cannon's forked lightning (§10) | 1:1, its shader decoded from the build | `client.md` "Weapon effects (Task 20)" |

Bugs found on the way: B-22 to B-25 (`bugs.md`). Still open inside rows: the port draws five weapon models for all 97
weapons; the `UIParticle`s of the result, Clash, quest, pass, rank road and loot box screens; the skins' own bone
lengths in the hit colliders; the menu-only skin effects.
