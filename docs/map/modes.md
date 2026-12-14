# Area map: game modes, match lifecycle, zone, loot, bots

Author: `thesupersupersigma` (reverse-engineering pass, read-only on `ignored/`). Every claim cites a path; guesses are marked **(inferred)**.
Short paths: `DEC/` = `ignored/decompiled/1v1/` · `EXP/` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/` · `RE/` = `ignored/re/modes/` (bulk data, gitignored).
Companion bulk files: `RE/modes_decoded.csv` (85 modes, all fields, enum names, family, source line), `RE/zone_phases.csv`, `RE/bots.md`, `RE/modeinfo_field_usage.csv`, `RE/map_spawn_points.csv`, `RE/loot_*.csv`, `RE/offline_scene_objects.csv`, `RE/scene_components/*.jsonl`, `RE/hierarchy/*.txt`. Scripts: `tools/scripts/modes_*.py`.

## 0. Summary

- **A game mode is data, not code or scene.** `EXP/Resources/ModesProperties.asset` holds 85 `ModeInfo` entries (107 serialized fields each). `GameModeManager.ModeInfo` is read by every manager in every map scene (all 29 map scenes carry the same 17-component `GameManager` object). A mode picks a scene from a weighted `_scenePool`.
- **The match lifecycle is a 6-state machine** (`MatchState`: Matchmaking, WaitingForPlayers, Starting, InProgress, Ending, Ended) driven by the Photon **master client** (`DEC/Assets/Scripts/GameManager.cs`). Everything authoritative (start time, zone points, loot roll, bots, win decision, crates) is done by the master and broadcast through room properties and RPCs. A Rust dedicated server replaces exactly that role.
- **The simplest playable thing in the whole game is mode `Practice`** (offline, 1 player, scene `Maps/NormalMap`): a 100x100 m flat floor, 16 spawn points, no props, no enemies, no pickups, no zone, no win condition. See section 8.
- **Storm** = one `ZoneCircle` object per scene; BR maps shrink in 4 phases (2/4/6/8 % max-health per second); all other zone maps shrink once and tick 10 %/s. Section 5 and `RE/zone_phases.csv` (219 rows).
- **Bots**: BR bots are a 4-state machine on a hand-made waypoint graph (no NavMesh); zombies/dummies are a trivial chase script. Difficulty tables are real numbers in section 9 / `RE/bots.md`.
- 6 mode families reference scenes that do **not exist** in this install (Gulag, PipeRun/Deathrun, Vikings, Snow zone, FFA_Winter, Test); 1 family (Pumpkin Ball) is data-valid but its manager scripts disable themselves for its `GameModeType` (probably dead code, section 7.4).

## 1. Mode data model

```
ModesProperties.asset (85 x ModeInfo)  --Init-->  Dictionary<name, ModeInfo>      (DEC/ModesProperties.cs)
GameModeManager.CurrentMode = "Showdown"  -> _mainModeInfo ; SubMode index -> _subModeInfo      (DEC/GameModeManager.cs)
GameModeManager.ModeInfo = _subModeInfo ?? _mainModeInfo        <- read by GameManager, Map, ZoneCircle, WinConditionManager, PlayersManager, ...
Firebase remote config  FirebaseGameModesData.modes_info[name] (ModeInfoOverrides)  --ApplyModesOverrides--> patches 16 fields (below)
```
- `SubModes` exist only on 4 entries and just switch the active `ModeInfo` to a sibling entry: Showdown -> [Showdown, Showdown_Duos], ShowdownZeroBuilds -> [.., ShowdownZeroBuilds_Duos], GrandBattleRoyale -> [.., _Duos], MiniBattleRoyale -> [.., _Duos].
- Remote overrides (`DEC/ModeInfoOverrides.cs`, applied in `ModesProperties.ApplyModesOverrides`): Siphon, IsFallDamageEnabled, GameLength, BuildsDisabled, AllowSniper, CanTimeOut, DoWeaponsDropOnDeath, DoWeaponsDropFromBoxes, DoPowerCoresDrop, ZoneTimeToShrink, ZoneStartCloseTime, Min/MaxPlayers, SpecialWeaponDrops, scene pool, MatchmakingType; plus matchmaking/bot-by-rating tables (`ModeInfoOverrideByRating`: MinRating -> BotDifficulty/MinBots/ranges). **Our server must serve the static defaults of the asset instead** (the remote values are not recoverable from files).
- `ScenePool` = dictionary scene-name -> weight, serialized as keys + int32-LE values (`PickRandomSceneFromPool`: weighted pick). All pools in the asset have equal weights except `BotsPracticeMatch` (BR_Western 1 / BR_City 9, `ModesProperties.asset:2516-2520`; corrected in Task 02) (Showdown: BR_Western/BR_City/BR_Dragons_Island = 33 each; Clash: 3 scenes; 1 element elsewhere). `GetRandomMap()` returns the cached pick; the master picks it once per room.

### 1.1 Enums (from `DEC/*.cs`)
`GameModeType`: Standard 0, BattleRoyale 1, Clash 2, LOLBall 3, DogTags 4 · `WinConditionType`: LastPlayersStanding 0, ScoreBased 1, Race 2, Zombies 3, Undefined 99 · `SpawnPointsType`: Single 0, FFA 1, Teams 2 · `GameStartTransitionType`: StartInstantly 0, Countdown 1, Clash 2 · `MatchmakingType`: Photon 0 (22 modes), PhotonRanked 1 (52), UnityMatchmaker 2 (11) · `RespawnGameType`: Unlimited 0, Elimination 1, Custom 2 · `RankedGameType`: OneVsOne, TwoVsTwo, BoxOneVsOne · `GameModeAnalyticsType`: Default, BattleRoyal · `Teams.Team`: A..I = 0..8, None = 9 (`DEC/Teams.cs`).

### 1.2 What every ModeInfo field does (grouped; tooltip text from `DEC/ModeInfo.cs`, consumers from `RE/modeinfo_field_usage.csv`)
| Group | Fields (meaning; main reader) |
|---|---|
| Identity | `ModeName`, `GameModeType` (UI + special managers: Clash/LOLBall/DogTags managers enable themselves only when it matches), `WinConditionType` (-> win handler class), `_scenePool`, `IsOffline` (single-player local room), `IsCustomGame` (private/party room: no xp/rank, no report button), `IsSpecialPartyMode` (Party), `SubModes`, `ScoreIcon` |
| Room | `MinPlayers`/`MaxPlayers`, `MaxPlayersForParty`, `MaxPlayersPerTeam`, `MatchmakingType`, `IsCompetitive`, `MaxWaitTimeUntilAutostart` (15-20 s), `MaxWaitTimeBeforeHardIncrease`, `HardIncreaseFactor`, `InitialRange`, `RangeIncreaseTime`, `RangeIncreaseFactorDefault`, `LowPopulationDefault` (matchmaking rating window: network/backend area) |
| Start | `SpawnPointsType` (which child group of `Map` supplies spawn points), `UsesDynamicSpawnPoints` (all 85 = 0), `DynamicSpawnPointCount` (4 on BR modes, unused because the flag is 0), `DoPlayersStartInDiveState` (all 0 in this asset), `CanPlayersMoveWhileWaiting`, `GameStartTransitionType`, `CustomGameStartDelay` (Clash 7 s; else -1 = scene value) |
| Stats | `StartingHealth`, `StartingArmor`, `StartingBotHealth`, `StartingBotArmor`, `Siphon` (hp healed to the killer on a kill: 1v1 30, 1v1_Custom 200, FreeForAll and the 3 Zombies modes 10, 14 modes 50, 65 modes 0), `IsFallDamageEnabled`, `ImmunityTime` (2 s in 51 modes; 1 s Clash; 3 s LOLBall/DogTags; 5 s in 20 modes: Showdown/Grand/Mini BR, Zombies...), `ShowImmunityBubble`, `HasDownedState` (Duos/Trios/Squads: downed + revive) |
| Weapons | `MaxWeaponSlots` (4, or 6 on BR/WeaponTest), `_usesLoadout` (take weapons from the player's equipped loadout; also requires the remote flag `AreLoadoutsEnabled`), `StartingWeapons` (BR: `defaultpickaxe_br`; Showdown: `defaultpickaxe_loadout`; tutorials: `defaultpickaxe`), `IsWeaponAmmoUnlimited`, `StartingWeaponAmmoPercentage` (30, BR 20), `IsWeaponHotbarAdjustable`, `DoWeaponsDropOnDeath`, `DoWeaponsDropFromBoxes` (all 0), `DoPowerCoresDrop` (Showdown family only), `DoAmmoAndMaterialsDropOnDeath`, `MaxPowerCoreDropsOnDeath` (5), `AllowSniper` (0 only in BoxFight), `CanDropWeapons`, `DelayUntilAutoshootIsAvailable` (BR 0.25 s), `DelayUntilAmmoIsConsumed` (BR 5 s), `AbilityCooldownMultiplier` (WeaponTest 0.1), `UltimateChargeRate` (7 in BR/WeaponTest) |
| Building | `IsBuildingAmmoUnlimited`, `StartingBuildingMaterialAmount` (150; BR/LOLBall 0..100), `DefaultBuildingMaterialsPerBuilding` (50; BR 20), `BuildsDisabled` (ZeroBuilds, Gulag, PipeRun: 9 modes) |
| HUD / UI | `IsMinimapVisible`, `UsesSoundDirectionalIndicators`, `CanSeePlayerList`, `ShouldShowZoneWarnings`, `HasFinalShowdown`, `ShowDeathCam`, `UseSoloMatchResultScreen`, `ShowDefeatAnimationUponLoss`, `DelayBeforeResultScreenDisplay` (1 s; BR/Clash 5 s), `ShowTeammateHud`, `ShowRoundAnimation` (no reader found) |
| Teams | `IsTeams`, `NumberOfTeams`, `IsNumberOfTeamsConstant`, `ResetPlayersPerTeam`, `CanSelectTeamsInMode`, `ShouldShowTeammatesOnEndScreen`, `ExitSpectateIfTeamDead` |
| Time / score | `CanTimeOut`, `GameLength` (s), `DoesGameEndOnTimeOut`, `DoesTimeEndWithCountdown`, `IsScoreBased`, `ShouldRaiseScoreOnDeath`, `HasTargetScore`, `ScoreToWin`, `HasSpectate`, `SpectateAfterPressingContinue` |
| Special | `IsBoxMode` (clamp players to `Map` bounds, `PlayerBoundaries`; 21 modes), `IsZoneMode`, `ZoneTimeToShrink`, `ZoneStartCloseTime` (-1 = scene value), `IsParkourMode` (PipeRun), `IsZombiesMode`, `ArePlayerColorsStatic`, `IsPlayerCustomColor`, `IsBRBotsMode` (17 modes) |
| Respawn | `RespawnOnDeath`, `RespawnDelay`, `RespawnType`, `RespawnStartingArmor`; `PlayersManager._minimumRespawnTime = 2 s` is a floor |
| Meta | `ShouldUpdateRank`, `RankType`, `ShouldGainTrophiesForKills`, `GameModeAnalyticsType`, `ChallengeID` |

Derived properties worth knowing: `DoesGameEndOnLocalPlayerDeath = !RespawnOnDeath && WinCondition == LastPlayersStanding`; `ShouldUpdateProgressAndStats = !IsOffline && win not in {Zombies, Undefined, Race} && !IsCustomGame`; `ShouldStartWithInvincibility = !DoPlayersStartInDiveState` (so **every** mode starts with spawn immunity; `PlayerHealth.cs:149`).

## 2. Mode families (85 entries, `RE/modes_decoded.csv`)
| Family | Modes (count) | Type / win condition | Players | Scene(s) (pool) | Key rules |
|---|---|---|---|---|---|
| Standard arena | 1v1, 1v1_Competitive, 1v1_Custom, Arena, 2v2, 3v3, 4v4, Teams_2v2, FFA_Normal, FFA_Winter, FreeForAll, Deathmatch_Custom, Party (13) | Standard / LastPlayersStanding (1v1, 2v2.., Teams) or ScoreBased (custom, FFA, Arena); Party Undefined | 2-8 (Party 2-15) | NormalMap, Custom1v1Map, FFA_Winter (missing) | no zone, builds on, unlimited ammo, GameLength 90-600 s (Custom 14400), no respawn in ranked, respawn on in FFA/Custom (delay 0 -> 2 s floor) |
| Clash | 1v1_Clash, 2v2/3v3/4v4_Clash, 1v1_Clash_Custom, Clash_Custom (6) | Clash / ScoreBased, first to **2 rounds** | 2-8 | Clash_City, Clash_Western, Zombies (as arena) | round-based, `GameStartTransitionType=Clash`, CustomGameStartDelay 7 s, GameLength 90 s = round length (zone starts closing at 90 s, shrinks in 20 s), RespawnType Custom (the round manager respawns) |
| Clash Box | 1v1..4v4_Clash_Box (4) | Clash / ScoreBased | 2-8 | BoxFight, BoxFight_Teams, BoxFight_Big | same as Clash on box arenas |
| BoxFight | BoxFight_1v1(+_Competitive), BoxFight_Big(+_Custom), BoxFight_Custom, BoxFight_Teams_2v2, MiniBoxFight_Custom (7) | Standard / LastPlayersStanding | 2-8 | BoxFight*, Box maps | no sniper, 90-180 s, `IsBoxMode` clamp |
| Farm | Farm, Farm_2v2, Farm_Custom (3) | Standard / LastPlayersStanding, zone | 2-8 | Farm | zone close start/shrink: 30/30 s, 5/5 s (2v2), scene default (Custom) |
| Zone BR on NormalMapZone | BattleRoyale, BattleRoyale_Custom, BattleRoyale_Teams_2v2, Teams_2v2_Competitive (4) | BattleRoyale/Standard / LastPlayersStanding | 1-8 | NormalMapZone (100x100) | single zone shrink 120 s, Teams_2v2_Competitive: respawn 20 s Elimination, zone 155/155 |
| ZoneWars | BattleRoyale_ZoneWars, City_ZoneWars_Custom, Teams_City_ZoneWars, Zone_Custom (4) (+ Snow_Zone, scene missing) | LastPlayersStanding | 2-8 | Cubes, CityMap (SnowZone missing) | one 110 s shrink at 10 %/s |
| Showdown (BR, loadout) | Showdown, Showdown_Duos/Trios/Squads/Custom, ShowdownZeroBuilds(+_Duos) (7) | Standard / LastPlayersStanding | 1-16 | BR_Western, BR_City, BR_Dragons_Island | loadout weapons + crates give power cores, countdown start, 6 slots, armor 0 |
| Grand BR | GrandBattleRoyale, ..ZeroBuilds, _Custom, _Duos (4) | BattleRoyale / LastPlayersStanding | 1-16 (Custom/Duos 2-16) | same 3 maps | **loot-only** BR (no loadout), 20 % starting ammo, pickaxe only at start |
| Mini BR | MiniBattleRoyale, _Custom, _Duos (3) | BattleRoyale | 4-10 (Custom 2-8, Duos 6-10) | Mini_BR_City | MiniBR starts instantly, others Countdown |
| BR bots / practice / FTUE | BattleRoyaleFirstMatch, BotsPracticeMatch(+FTUE), MiniBattleRoyaleBots(+Teams), Showdown_FTUE, Showdown_Offline (7) | BR bots (`IsBRBotsMode`) | 1-16 | BR_City, BR_Western, BR_Dragons_Island, BR_Practice_City | offline ones spawn 15 bots |
| LOL Ball | LOLBall, LOLBall_Custom (2) | LOLBall / ScoreBased, first to **3** | 6 (Custom 2-8) | LOLBall_Arena | respawn 7 s, 240 s |
| DogTags | TeamDogTags(+_Custom) (2) | DogTags / ScoreBased, first to **20** | 4-8 | LOLBall_Western, LOLBall_City | respawn 5 s, tags dropped on death |
| Pumpkin Ball | Pumpkin_Ball (1) | Standard / ScoreBased, 100 | 4-6 | PumpkinBallFarm | see 7.4 |
| Zombies | Zombies (offline), Zombies_Co-op, Zombies_Custom (3) | Standard / Zombies | 1-4 | Zombies | 10 waves, offline = single player |
| Offline practice tools | Practice, AimTrainer, WeaponTest (3) | Standard / Undefined | 1 | NormalMap, AimTrainer, WeaponTestOffline | section 8 |
| Tutorials | ShortTutorial, LongTutorial (2) | Standard / Undefined | 1 | ShortTutorial, LongTutorial | section 8 |
| PipeRun | PipeRun, PipeRun_Custom, PipeRun_Race (3) | Standard / Race, `IsParkourMode` | 1-8 | `Deathrun` (**no scene**) | cannot start |
| Gulag | Gulag, _2v2, _Custom (3) | LastPlayersStanding, builds off | 2-8 | `Gulag` (**no scene**) | cannot start |
| Vikings | Vikings_Custom, Vikings_Teams_3v3 (2) | ScoreBased | 2-8 | `Vikings` (**no scene**) | cannot start |
| Test | Test (1) | Undefined | 1 | `Test` (no scene) | dev leftover |

Scenes in the pools that have no `.unity` in the build: Deathrun, FFA_Winter, Gulag, SnowZone, Test, Vikings (cross-checked against the 34 scenes; `RE/modes_decoded.csv` column `ScenesExistInInstall`). Gulag/PipeRun/Vikings have **no dedicated code** other than `IsParkourMode`/`RaceWinCondition`/`CheckpointManager`/`PlayerBoundaries` for PipeRun (checkpoint respawn instead of death at y < min); Gulag is only a mode entry with `BuildsDisabled`.

## 3. Match lifecycle

### 3.1 Client flow (details: `docs/map/inventory.md` section 2)
`MainMenu` -> `GameModesHandler.OnPlayPressed` -> a `GameModeConnector` (OneVsOne, BattleRoyale, FirstBattleRoyale, FreeForAll, Teams, RaceMode, ZoneWars, `OfflineGameModeConnector`) creates/joins a Photon room carrying the mode name -> master picks a scene -> `MoveScene` -> `PhotonNetwork.LoadLevel(<scene>)` -> in the map scene `GameManager.Awake/Start` run the state machine below. Offline modes: `OfflineGameModeConnector` sets `PhotonNetwork.OfflineMode = true` and `CreateRoom(null, BasicRoomOptions(1, modeName))`, so the same code runs with the local client as master.

### 3.2 State diagram
```mermaid
stateDiagram-v2
    [*] --> Matchmaking : room has "ShouldPerformMatchmakingInGame"
    [*] --> WaitingForPlayers : normal rooms, offline rooms
    Matchmaking --> WaitingForPlayers : InGameGameStarter fires matchmakingFinished (room full, or >=MinPlayers and autostart timer expired)
    WaitingForPlayers --> Starting : master: all players+bots spawned (CheckPlayersReady) per GameStartTransitionType, or TimeWhenGameShouldStart - now <= gameStartDelay
    Starting --> InProgress : master StartGame at TimeWhenGameShouldStart (room props gameStarted/gameStartTime) ; clients on gameStarted
    InProgress --> Ending : win handler fires (EndGame) / time out / local leave
    Ending --> Ended : result screen displayed (OnResultScreenDisplayed)
    Ended --> [*] : LeaveRoom -> MainMenu
```
Notes (all `DEC/Assets/Scripts/GameManager.cs`):
- `Awake` (l.194): state = `Matchmaking` if the room property `ShouldPerformMatchmakingInGame` exists, else `WaitingForPlayers`; `_gameStartDelay` = scene value (1 s; 3 s in the 9 scenes NormalMap + the 8 BR scenes) unless `ModeInfo.CustomGameStartDelay >= 0`.
- `Start` (l.261): offline modes spawn `_numberOfBots` bots (0 in every map scene; BR bots are spawned by `BotsManager`); `WinConditionManager.InitMatchWinCondition`; `TimeWhenGameShouldStart = now + MaxWaitTimeForPlayers` (remote config, code default 10 s; the config object's own defaults are 30 s max / 15 s min, `DEC/FirebaseGameModesData.cs`).
- `CheckPlayersReady`: ready when spawned player count >= room player count and (offline or bots spawned). Then (master only): `StartInstantly` -> state Starting and `StartGame` after `_gameStartDelay`; `Countdown` -> `TimeWhenGameShouldStart = max(sceneLoadedTime + MinWaitTimeForPlayers, now + gameStartDelay)` broadcast as room prop `timeForGameToStart` (BR: HUD counts 5..0 in `GameStartingHUD`); `Clash` -> `now + gameStartDelay` (7 s for Clash).
- `Update` (l.345): master flips WaitingForPlayers -> Starting (room prop `gameStarting`) when `TimeWhenGameShouldStart - now <= gameStartDelay`, and calls `StartGame` when `now >= TimeWhenGameShouldStart`; in InProgress, `remaining = GameLength - (now - gameStartTime)`; when <= 0 and master: `HasTimedOut = true; TimeRanOut()`.
- `StartGame` (l.962): master writes room props `gameStarted`, `gameStartTime`, `gameStartTimestamp` plus **`zonePoints`/`zoneStartCloseTime`/`zoneTimeToShrink`** (if `IsZoneMode`) and **`weaponPickups`** (WeaponPickupRandomizer) in one `SetCustomProperties`; every client then runs `GameStarted` (zone starts, waiting platform dissolves, Clash round starts, Zombies wave 1...). If fewer than `MinPlayers` controllers exist it immediately asks the win handler to evaluate.
- Late join: a client whose join timestamp is later than `gameStartTimestamp + LateJoinKickDelay` leaves the match ("Player joined game too late").
- `CanPlayersAct` = not paused and (InProgress or Ending), or in the waiting states only if `CanPlayersMoveWhileWaiting` (true for Clash and the BR modes except `MiniBattleRoyale`/`_Duos`).
- End: `EndGame(leftMidGame, isTie, winners)` sets Ending; the master publishes room props `gameOver`, `hasTimedOut`, `isTie`, `gameWinners` (int[] of actor numbers); other clients call `EndGame` on that. Stats/XP/rank/loot are updated against the Firebase-backed server (not our area). `Ended` is set when the result screen is displayed; the pause flag then freezes the game.
- `Time.timeScale`: only 0 (pause), 1, and a slow-motion curve on round/game end (`ResultScreenManager.SlowMotionCoroutine`).

### 3.3 Battle-royale specific start (Showdown / Grand / Mini / bots practice)
1. Spawn on `Map` -> `WaitingPlatformSpawnPoints` (16 points at y = 200-208 m, e.g. BR_City x 62-83, z 43-68) on `BR_Waiting_Platform` (a floating pad; BR_City's pad has a `SoccerBall` child to play with, BR_Mega and Mini_BR_City have a `KickableBall` object).
2. Players may walk/emote while waiting (`CanPlayersMoveWhileWaiting`); bots walk to random players and emote (`RE/bots.md`).
3. Master enters `Starting`: HUD countdown; at `GameStarted` `WaitingPlatform` dissolves (1 s; colliders off after 0.5 s, object off after 1 s).
4. A giant trigger (`DiveStateTrigger`: BoxCollider 1000 x 50 x 1000 at y = 170 in BR_City, listens for the `LegsCollider` tag) calls `SetDiveState(true)` once per player when `GameManager.HasGameStarted`. Dive vertical speed 5..27 m/s by camera angle 15-70 deg, glide when `y <= Map._glideStartingHeight` (30 in the City/Mega/Dragons/Mini maps, 50 in Western), glide max fall 5 m/s, horizontal x1.2 diving / x1.5 gliding (player prefab `vThirdPersonController` fields; movement agent owns the exact motor). `DoPlayersStartInDiveState` is 0 in all 85 modes, so players are invulnerable (`ShouldStartWithInvincibility`) until `ImmunityTime` (5 s in BR) after spawn.
5. `PlayerController` forces god mode before `GameStarted` if `DoPlayersStartInDiveState` (unused here).

### 3.4 Rounds, respawn, end
- **Clash** (`DEC/Justplay/Gameplay/Modes/ClashModeManager.cs`): one `Round` counter. On death the manager checks `ShouldRoundEnd` (<= 1 alive, or only one team alive); `EndRound` gives +1 round score (`AddToTeamScore`/`AddToPlayerScore`) to the survivor, freezes zone, waits `_delayUntilRespawn = 3 s` after the last death, kills all buildings, respawns everyone (spawn = `SpawnPoints[(playerId + Round) % n]` or team spawn with offset Round-1), `Round++`, resets the zone, then `StartRound` after `GameStartDelay`: zone close time := GameLength (90 s), players unfrozen with immunity, HUD timer reset. `HasTargetScore` + `ScoreToWin = 2` ends the match.
- **Respawn modes** (`PlayersManager.PlayerDiedRemote`): `RespawnOnDeath` modes respawn the local player after `max(RespawnDelay, 2 s)` unless `RespawnType == Custom` (Clash handles it). Spawn point for a respawn: in zone modes with respawn (not Custom) a random point inside the current zone circle at `Map.SpawnHeight` (5 m); otherwise team spawn / rotating index / random.
- `Elimination` respawn (Teams_2v2_Competitive, `RespawnDelay` 20): a dead player is marked out of play (`IsInPlay = false`, so win handlers stop counting them) but `PlayerDiedRemote` still starts a local respawn after 20 s because the type is not `Custom`; what a re-spawned eliminated player may do is not determinable from the code read (open question 7).
- Spawn point choice (`PlayersManager.GetPlayerSpawnPoint`): `Teams` type with <= 4 teams: team parent `[team + offset] % min(count, NumberOfTeams)`, child by the player's index inside the team; else index = position of the local actor in the sorted actor list (+ offset) modulo spawn count; random only for non-score respawns.
- `Map.InitSpawnPoints` picks the child group by `SpawnPointsType` (counts per scene in `RE/map_spawn_points.csv`; e.g. NormalMap: 2 single, 10 FFA, 4 teams x 8 = 32; the hierarchy count of 9 includes the team parent, corrected in Task 02). It throws if dynamic spawn points are requested but absent and indexes `list[min(a, Count)]` (off-by-one bug in the original; dynamic points are unused).

## 4. Win conditions and score
`WinConditionManager.InitMatchWinCondition` (`DEC/WinConditionManager.cs`) creates one handler by `(WinConditionType, IsTeams)`:

| Handler | Created for | Ends the match when | Winner(s) |
|---|---|---|---|
| `LastManStandingWinCondition` | LastPlayersStanding, not teams | on every death/leave: fewer than 2 players `IsInPlay` | the remaining controller(s); on time-out/force: tie among alive |
| `LastTeamStandingWinCondition` | LastPlayersStanding, teams | only one team has players in play | all members of that team (`PlayerInfos` with that team) |
| `ScoreBasedWinCondition` | ScoreBased, solo | `HasTargetScore` and max score >= `ScoreToWin` (on `PlayerScoreChanged`), or opponents gone, or time out | unique top score, else tie of the top scorers |
| `TeamScoreBasedWinCondition` | ScoreBased, teams | same on `TeamScores` | members of the unique top team |
| `RaceWinCondition` | Race | local player dead (parkour end) | earliest `DeathTime` |
| `ZombiesWinCondition` | Zombies | `NextWaveCalled(n)` with n >= `LastWaveNumber` (= wave count, 10) or no controllers left; RV revive popup first (max `ZombiesMaxRvRevives`) | all players |
| (none) | Undefined (Practice, AimTrainer, WeaponTest, tutorials, Party, Test) | never | n/a: `CheckForGameOver` is a no-op |

Base class `WinConditionHandler.CheckForGameOver(force)` only acts while `MatchState == InProgress`: `force || !DoOpposingPlayersExist() || HasWinConditionBeenMet()`; empty winners -> `isTie = true` with `GetTiedPlayers()`. It also listens to `GameManager.TimeRanOut` (only if `DoesGameEndOnTimeOut`: false only for Clash; BR modes have `CanTimeOut = 0` so there is no timer at all) and `PlayerLeftRoom`. The result is handed to `GameManager.EndGame`.

`GameScoreManager` (`DEC/GameScoreManager.cs`): per-player and per-team score dictionaries created at `PlayerListCreated`; `SetPlayerScore` clamps to >= 0 and no-ops after the game ended. Kill score (`UpdateScoreOnPlayerDeath`): +`_pointsGainedOnKill` (**1**) to the killer; suicide -`_pointsLostOnSuicide` (scene value **0** in all 29 map scenes; code default 1); team modes also add to the team score except LOLBall/DogTags (those score through objectives: goals/tags, `AddToTeamScore(team, n, scorerId)` also tracks `ObjectiveScore`). Clash: kills do not score (`ShouldRaiseScoreOnDeath = 0`); suicides/env deaths give the point to the surviving player. Pumpkin/LOLBall use `ScoreToWin` = 100 / 3.

## 5. Storm / zone (`DEC/ZoneCircle.cs`, one `ZoneWall` object per scene)
Mechanism: a cylinder whose `localScale.x = z = radius` is both visual wall and a **trigger CapsuleCollider (radius 0.995, height 3.9, trigger, layer `Zone` 23)**; scale is 75 x 100 x 75 in NormalMapZone (so the *world* radius ~ 0.995 x scale, the wall is 390 m tall). A player is "safe" while inside the trigger (`OnTriggerEnter` = safe, `Exit` = unsafe); only layers `OurPlayer` and `BotPlayer` (bots only on the master) are tracked.
- **Damage tick** (coroutine `ShrinkCoroutine`, every frame): for each tracked unsafe player accumulate time; at `_tickRate` (1 s in every scene) send RPC `TakeHit("Zone", ceil(MaxHealth * tickDamage/100), DamagerType.Storm, null)` to `RpcTarget.All` on that player. Client-authoritative in the original (each client damages its own player).
- **Lifecycle**: `WaitingToShrink` (T0, then `_timeBetweenShrinks` Tb) -> `Shrinking` (`_timeToShrink` Ts; `Lerp` of centre and scale, or `MoveTowards(_shrinkSpeed)` if `_isSpeedBased`) -> `FinishedShrinking` (`_tickDamage += _tickDamageIncrementPerWave`, new target). Target radius `next = max(radius - R0 * (1 - shrinkPercentage), minimumRadius)` -> BR p = 0.7 gives 100 % -> 70 -> 40 -> 10 -> ~0 (4 phases); p = 0 gives one full shrink to ~0.
- **Start**: `ZoneCircle.Start` subscribes `GameManager.GameStarted -> StartZoneLifecycle` *unconditionally* (also in maps whose mode has `IsZoneMode = 0`, e.g. BoxFight: **inferred** that its zone then runs with scene values). T0/Ts come from `ModeInfo.ZoneStartCloseTime/ZoneTimeToShrink` if >= 0 else the scene's `_timeUntilClosingStarts/_timeToShrink`; Clash calls `SetStartCloseTime(GameLength)` every round.
- **Zone centres**: master builds `zonePoints` in `AddZoneSettingsToRoomProperties`: `_randomizeSecondaryPoints = 0` -> only `_primaryTargetPoint`; BR scenes randomize: `n = ceil((GameLength - T0) / (Ts + Tb))` points, first = primary + random disc point of radius `Map.MaxGroundSize.x/2 - R0*p`, next = previous + random disc point of radius `(R_k - R_k+1)`. Broadcast as `Vector3[]` room property `zonePoints`. Pure RNG, no map data needed.
- **Final showdown** (`HasFinalShowdown`, 21 BR modes): when exactly 2 players (or 2 teams) remain, the zone switches to speed mode and shrinks to scale 0 at `_shrinkSpeed` (BR 2 u/s, Mini 5, BR_Practice 1.65), plays a sound and a toast.
- **Fade**: `_isZoneVisibleOnStart = 0` in BR/Box/Clash scenes (zone alpha fades in 5 s starting 2 s before the first shrink); 1 in Farm/ZoneWars.

Real numbers per scene (`EXP/Scenes/Maps/**.unity` via `RE/scene_components/*.jsonl`; all scenes: tickRate 1 s, minimumRadius 0.0001):
| Scene | R0 | p | T0 (first wait) | Ts | Tb | tick %/s (base +inc/wave) | centre (primary) | speed (showdown) |
|---|---:|---:|---:|---:|---:|---|---|---:|
| BR_City, BR_City_Christmas | 150 | 0.7 | 60 | 30 | 30 | 2 (+2) | 75,0,75 | 2 |
| BR_Dragons_Island | 150 | 0.7 | 60 | 30 | 30 | 2 (+2) | 50,0,27.5 | 2 |
| BR_Mega | 300 | 0.7 | 60 | 30 | 30 | 2 (+2) | 140,0,140 | 2 |
| BR_Western, BR_Western New | 180 | 0.7 | 60 | 40 | 30 | 2 (+2) | 75,0,75 | 2 |
| BR_Practice_City | 150 | 0.7 | 40 | 25 | 25 | 2 (+2) | 75,0,75 | 1.65 |
| Mini_BR_City | 150 | 0.7 | 60 | 30 | 30 | 2 (+2) | 75,0,75 | 5 |
| NormalMapZone | 75 | 0 | 0 | 120 | 30 | 10 | 50,0,50 | - |
| Clash_City / Clash_Western | 40 / 45 | 0 | 0 (-> GameLength 90) | 120 (-> mode 20) | 30 | 10 | 27.6,0,27 / 27.3,0,30.3 | - |
| BoxFight / _Big / _Teams | 40 | 0 | 0 | 120 | 30 | 10 | 45,0,45 / 47.5,0,42.5 / 45,0,47.5 | - |
| Farm | 55 | 0 | 0 | 75 | 30 | 10 | 38,0,38 | - |
| ZoneWars Cubes / CityMap | 50 / 70 | 0 | 0 | 110 | 30 | 10 | 150,0,50 / 115,0,60 | - |
| Zombies | 40 | 0 | Infinity (never) | 120 | 30 | 10 | 2.3,0,-1.7 | - |

BR phase table (Showdown/Grand/Mini on BR_City; start counted from `GameStarted`, damage per tick for 100 max health): phase 1 wait 60 s, shrink 150 -> 105 over 30 s (60-90 s), 2 % ; phase 2 wait 30 s, 105 -> 60 (120-150 s), 4 % ; phase 3 wait 30 s, 60 -> 15 (180-210 s), 6 % ; phase 4 wait 30 s, 15 -> ~0 (240-270 s), 8 %. BR_Western: shrink 40 s each (60-100, 130-170, 200-240, 270-310). Mode overrides in this asset: Farm 30/30 and Farm_2v2 5/5 (close start / shrink), Teams_2v2_Competitive 155/155, Clash 20 s shrink. All rows incl. per-mode joins: `RE/zone_phases.csv`.

## 6. Loot, crates, pickups
- **Weapon pickups placed in the scene** (`WeaponPickup` objects, e.g. 73 in BR_City / BR_Mega / Christmas, 47 in BR_Western(+New), 51 in Mini_BR_City / BR_Practice_City, 21 in BR_Dragons_Island; `RE/loot_summary.csv`). At `StartGame` the master rolls `WeaponPickupRandomizer.GenerateRandomWeaponPickups`: for each pickup pick a pool by `DropRate` cumulative over a 0-100 roll, then a uniform item, and broadcasts the result as `string[] weaponPickups` in the room properties. Drop table (same in all BR scenes, `RE/loot_weapon_pools.csv`): tier 1 **44 %** (12 weapons `_br_1` + 2 `healingitemmed` + 2 `armoritemmed`), tier 2 **30 %** (same shape), tier 3 **19 %**, tier 4 **5 %**, tier 5 **2 %** (12 weapons each: 9mmpistol, revolver, microsmg, tacticalsmg, burstar, ak, shotgun, doublebarrelshotgun, sniper, autosniper, autopistol, shorty). If `ModeInfo.UsesLoadout` the pickups are destroyed instead (Showdown has none on the ground).
- **Supply crates** (`SupplyCrate`; counts BR_City 49, Christmas 48, Dragons 35, Mega 127, Western 43, Western New 43, Mini/Practice 38, tutorials 1; `RE/loot_supply_crates.csv`): opened by a player standing in range for `_timeToOpen` = 0.75 s (channel `OpenBox`), RPC `OpenCrateRemote(isBot)`; drops spawn 0.833 s later, **master only**. Config in BR scenes: 1 weapon (pool above, same 44/30/19/5/2 tiers; only if the mode is not loadout), 1 restorative (`healingitemmed` / `armoritemmed`), weapon-ammo pickup (100 % chance, 1), building-material pickup (chance 0 % in City/Christmas/Dragons/Mini/Practice and for 84 of 127 Mega crates; 100 % in Western, Western New and the other 43 Mega crates; amount 50), 1 power cube (100 %; only if `DoPowerCoresDrop`, i.e. Showdown family). In loadout modes weapon count is forced to 0 unless `DoWeaponsDropFromBoxes` (never true here). Drop impulse: `y = 3`, `z = 1.667` spread on a circle. Special items: `ModeInfo.SpecialWeaponDrops` (remote) roll a Legendary item.
- **Pickupables** (`PickupableManager` -> `PhotonNetwork.InstantiateRoomObject(prefab, pos, ..., data=[dropperId, force, ...])`; types `WeaponDrop, WeaponAmmo, BuildingAmmo, WeaponLevelBooster (power cube), DogTag, FrostyRecovery, Restorative`). Prefab values (`EXP/GameObject/*Pickupable.prefab`): all pick-up-on-touch except weapons (manual, radius 3 m), `_pickupDelay` 0.5 s, detection sphere radius 2 m (weapons 3), ammo restores **15 %** of every weapon (class default 25), building materials **100** (class default 250; crate drops 50), power cube **+1 weapon level** and +5 ultimate charge (class default +3 levels), health pack **75 %** hp, armor pack **75 %** armor. Death drops (`WeaponsController.OnDeath`, when `DoWeaponsDropOnDeath`/`DoAmmoAndMaterialsDropOnDeath`): all droppable weapons in a ring, plus one ammo pickup and one building-material pickup holding the dead player's ammo, plus up to `MaxPowerCoreDropsOnDeath` (5) power cubes (as many as they collected). Consumption is replicated with RPC `PickUpRemote(requesterId, mode)`.
- Pickup replication is `PhotonNetwork.InstantiateRoomObject` (master-owned) with `LazyNetworkPhysicsBody` for the tossing physics (Rigidbody impulse).

## 7. Mode specifics

### 7.1 LOL Ball (`DEC/Justplay/Gameplay/LOLBall/*`, scenes `LOLBall_Arena` for the real mode)
- `LOLBallFieldBall` (Photon-owned Rigidbody + `PhotonRigidbodyView`): starts static at map centre (Arena (75, 7.3, 60)). A local player entering the trigger (after 0.7 s since they dropped it) sends RPC `PickUpBallRPC` (`AllViaServer`): the ball is hidden at (0,-400,0), frozen, held; `LOLBallManager.OnBallPickedUp` gives the player a `LOLBallHandBall` weapon (disables abilities/building). Throw: `_throwForce` 40 impulse (`EXP/GameObject/LOLBallHandBall.prefab`) + up offset 0.4 + spin 500 (field ball `_spinForce`), ownership transfers to the thrower; extra gravity (0,-10,0) after 1 s airborne; map-bounds reset after 1.5 s grace; death or disable drops the ball.
- Goals: two `LOLBallGoal` triggers (Arena at (75,21,105) team 0 and (75,21,15) team 1; City (76.9,2.6,114.8)/(76.9,2.6,12.9)). The ball owner must carry the ball into the goal or a 3-frame linecast hits it; `_delayUntilGoal` 0.325 s, then `LOLBallManager.GoalMade(team)` RPC `GoalMadeRPC` (`AllViaServer`) -> accepted only if `BallOwnerID == sender`; +1 team score; all held balls removed; round reset after `_timeUntilResetRound` = 4 s (`ResetRound` re-centres the ball). First to 3 or 240 s; respawn 7 s; spawn immunity 3 s.
- Trust model: scoring and ball physics are owner-authoritative on the clients. **A server-authoritative redesign is required** (section 15).
- `LOLBall_City` / `LOLBall_Western` contain the same managers; `TeamDogTags` uses them as arenas but `LOLBallManager.Start` disables itself unless `GameModeType == LOLBall`.

### 7.2 DogTags (`DogTagsModeManager`, `DogTagPickup`)
On every death `PickupableManager.CreateDogTagDrop(position, up*3, victim)`. A pickup scores for the picker when `(solo and picker != dropper) or (team and picker.team != tag.team)` (+1 team or player score, objective score tracked); picking an allied tag only denies it. First to 20 (240 s). Respawn 5 s. Arena = LOLBall_City / LOLBall_Western.

### 7.3 Zombies (`DEC/ZombiesModeManager.cs`; scene `Maps/Zombies`, 12 spawn centres (radius 5 m) around a ~49 m arena (bounds x -22..27, z -27..22) at y 0.6, 2 player spawns (-15,2,0)/(20,2,0))
- Mode `Zombies` is offline (1 player), `Zombies_Co-op`/`_Custom` are 2-4 players. Master drives waves: `GameStarted` -> `NextWave()` -> RPC `CallNextWaveRemote(waveNumber, startTime)` to all; 10 s break (`_wavesBreakTime`), then a coroutine on the master spawns `ceil(Length / TimeBetweenSpawnings)` zombies one per `TimeBetweenSpawnings * factor` (factor 1 on PC, 1.5 on mobile+offline), each at a random spawn centre +- 5 m, prefab picked by `AppearanceFactor` (BasicZombie 0.5, FastZombie 0.5). The next wave starts when the wave is fully spawned **and** no bots are alive.
- Wave table (`EXP/Scenes/Maps/Zombies.unity`, `RE/scene_components/Maps__Zombies.jsonl`): wave -> (spawn interval s, duration s, approx zombies): 1 (3, 15, 5) · 2 (2.7, 20, 8) · 3 (2, 10, 5) · 4 (2, 20, 10) · 5 (1.7, 20, 12) · 6 (1.5, 30, 20) · 7 (1.3, 30, 24) · 8 (1, 35, 35) · 9 (0.85, 30, 36) · 10 (0.9, 45, ~50). Total ~205 zombies. Win when wave 10 is cleared; on death (non-bot) an rewarded-ad revive popup is offered (max count from remote ads config; the offline port can skip this).
- Zombie stats and AI: section 9; player gets siphon 10 and immunity 5 s; mode `IsBoxMode`; `ZombiesLeaderboardManager` (the result screen) only shows the result and the mode's name (no best wave is kept anywhere: corrected in Task 20).
- Respawn of a revived player: `GetRespawnPointForPlayer` = the spawn centre farthest from the bots' centroid.

### 7.4 Pumpkin Ball (`PumpkinBallGameManager`, `BallManager`, scene `PumpkinBallFarm`; same scripts sit in `LOLBall_Western` as `SoccerBall`)
A ball ("pumpkin") that sits on the head of the carrier (carrier gets x1.5 speed, builds disabled), ball scales to 1, others can capture again after 3 s; while held the master adds `UpdateScore(1)` to the holder's team every 1 s; first to 100 (240 s), 5 s respawn. Ball gravity 9.8 m/s^2 by script, boundary exit returns it via RPC `PlayerLeftBoundaries`. **Both managers disable themselves when `GameModeType != LOLBall` and the single Pumpkin_Ball entry has `GameModeType = Standard`, so the mode is probably dead in this build (inferred; leftover event mode).**

### 7.5 Zone Wars / Box Fight / Farm / Clash maps
- ZoneWars = last-man-standing in a single 110 s shrink (10 %/s). `Cubes` is a floating-cube map (8 spawn points around x = -17, y 19-22, bounds x/z -100..550); `CityMap` is a city (spawn 2/10/4 groups); `Snow_Zone` references a missing scene.
- BoxFight maps are tiny boxes (`BoxMap` bounds x 32.4-57.6, y -1..5.4, z 37.4-57.6; `BoxFight_Big` -100..100, y -2..10) with `IsBoxMode` clamping; no sniper.
- Farm: 100x100 farm with a zone (visible from start); Pumpkin farm is a variant.
- Clash arenas reuse the `Zombies` scene (arena + zone 40) and Clash_City/Clash_Western (zone 40/45).

## 8. Offline scenes (feeds the "first playable" recommendation)
### 8.1 Practice (`ModesProperties` entry `Practice`, scene pool `NormalMap`; `Maps/Offline/Practice.unity` is a near-identical **unused** copy)
Mode: Standard/Undefined, `IsOffline`, 1-1 player, `Single` spawn type, StartInstantly, `GameLength` 14400 with `CanTimeOut = 0`, `RespawnOnDeath = 1` (delay 0 -> floor 2 s, `Unlimited`), health/armor 100/100, fall damage off, immunity 2 s, unlimited weapon ammo and building materials, builds enabled, sniper allowed, 4 weapon slots, `_usesLoadout = 1`, win condition Undefined (**the match never ends**; leave via pause menu).
Scene contents (`RE/hierarchy/Maps_NormalMap.txt`, 12,240 GameObjects of which ~11,900 are HUD/menu UI):
| Object | What |
|---|---|
| `Map` (`Map` component) | bounds x 0-100, y -1..500, z 0-100; `GroundFloor` = unit cube scaled (100,1,100) at (50,-0.5,50), layer `Ground`(16), BoxCollider (1,0,1) centre y 0.59 -> walkable plane at y ~ 0.09; Directional Light + 1 point light; spawn groups: `SingleSpawnPoints` 2 (40,5,50), (60,5,50); `FFASpawnPoints` 10; `TeamsSpawnPoints` 4 teams x 8 (32 points; corrected in Task 02) |
| `GameManager` object | the common 17 components (`GameManager` with `_gameStartDelay` 3, `_numberOfBots` 0; `PlayersManager`; `BuildingNetworkController`; `GameProtectionManager` speed check 10 / 10 kicks; `PickupableManager`, `PickupableDataTracker`; `WinConditionManager`; `GameScoreManager` (+1 kill, 0 suicide); `ProjectileManager`; `ExplosionSpawner`; `AbilityObjectPoolTracker`; `ClashModeManager`/`DogTagsModeManager`/`LOLBallManager` (inactive for this mode type); `PhotonMasterClientPrioritiser`; `GameAdsShower`) + `InGameGameStarter`, `AudioManager`, `MasterAudio`, ~240 `DynamicSoundGroup`s |
| `ObjectPools` | `AP_Manager`, `PUNPrefabPoolManager`, ~47 `AP_Pool`s (bullets, FX, pickupables, ramps, floors...) |
| `vThirdPersonCamera` | camera rig + `CameraManager` |
| `MainCanvas`, `PauseCanvas` | HUD, scoreboard, timers, result screens, spectate (UI only) |
| not present | no enemies/dummies, no pickups, no supply crates, no props, no zone, no bot graph, no waiting platform |
Flow: `OfflineGameModeConnector` -> room of 1 -> `PlayersManager.Start` spawns the local player at the next frame -> `CheckPlayersReady` -> `Starting` -> `StartGame` after 3 s. Weapons: with `UsesLoadout` true the player gets `defaultpickaxe_loadout` + the equipped loadout, or if none `WeaponStatsDatabase._defaultLoadout` = [`9mmpistol`, `scar`] (`EXP/Resources/WeaponStatsDatabase.asset`); with the remote flag off it falls back to `ModeInfo.StartingWeapons` (empty) then the database `_startingWeapons` (pickaxe, shotgun.default, ar.default, sniper.default) **(inferred)**.

### 8.2 AimTrainer (scene `Maps/Offline/AimTrainer`, 16,003 GameObjects)
Same managers and HUD as Practice. World = `GroundFloor` + `Props` with 4 "Moving Bots" clusters around (50,0,50) (centres (35,0,50), (60,0,50), (50,0,35), (50,0,60)): **20 `PolyPlayer` dummy targets** (`BotController`, `_isStaticBot` 1 = never attack, walk their `NodePath`, respawn after 5 s; 15 plain, 3 animated "moving" (y 0, 3.5, 7), 2 die in one hit), 1 spawn point (50,5,50), `CenterPoint` (50,35,50). Mode: `RespawnOnDeath = 1`, no win, no timeout. List with positions: `RE/offline_scene_objects.csv`.

### 8.3 WeaponTest (`Maps/Offline/WeaponTestOffline`, 16,509 GameObjects)
AimTrainer's 18 dummies (15 + 3) + **61 hand-placed `WeaponPickup`s** (every weapon family x 5 tiers: 9mm Pistol, Auto Pistol, Automatic Shotgun, Automatic Sniper, Burst AR, Desert Eagle, Micro SMG, Pump Shotgun, SCAR, Sniper Rifle, Tactical SMG, The Shorty + 1 Flamethrower), a `MovingPlatform` (speed 3, at (20,0.5,75)), explosive barrels, a cactus prop. Mode: `MaxWeaponSlots` 6, hotbar adjustable, can drop weapons, `AbilityCooldownMultiplier` 0.1, `UltimateChargeRate` 7, `RespawnOnDeath` 0.

### 8.4 Tutorials
`ShortTutorial` (13,277 objects) and `LongTutorial` (16,472): `TutorialManager` (4 / 10 `TutorialInstruction`s, `_instructionDelay` 0.2 s, preloads Addressable labels `SciFiCity` / `SciFiCity`+`Apocalypse`), 3 tutorial bots (2 passive, 1 shooting `LargeTutorialBot`), 1 supply crate, 4 spawn points. Sequence: black-screen fade, wait for each instruction's `IsCompleted`, finish -> `PhotonNetwork.LeaveRoom`.

### 8.5 First-playable recommendation (modes view)
Port **Practice on a hand-built flat arena** first: one 100x100 floor at y ~ 0, spawn points above, offline "room of 1", `Undefined` win condition, respawn after 2 s, unlimited ammo/materials, mode data from `modes_decoded.csv`. It exercises GameManager state machine, spawn/respawn, health, weapons, building and HUD without any map art, zone, loot or AI. Add the 20 dummies of AimTrainer next (they need only `BotController` + a straight-line chase/patrol), then Zombies (waves; needs `BotController` chase), then the Clash arenas (zone + rounds), then BR (needs the node graph per map, crates, loot, dive).

## 9. Bots (summary; full detail and tables in `RE/bots.md`)
- BR bots: 15 offline (`GetNumberOfBotsInMatch`), master-only 4-state machine (WaitingPlatform -> Landing -> Wandering <-> Attacking{Running, Strafe}), custom waypoint graph + Dijkstra (no NavMesh), input injected like a player, never builds (breaks walls with the pickaxe, jumps when stuck), free ammo.
- Difficulty (`EXP/MonoBehaviour/{Easy,Medium,Hard}BotDifficulty.asset`): hit chance ranged/melee 0.08/0.4, 0.12/0.6, 0.16/0.8; detection/loss 35/40, 40/45, 45/50 m; shoot-start 25/30/35 m; min shooting distance 10/11/12 m; view 90 m, 210 x 140 deg; rush speed 0.75/0.8/1.0; shoot-back chance 0.5. Offline difficulty = scene `_defaultBotsDifficulty` (Easy; Hard in BR_City_Christmas and BR_Dragons_Island).
- Zombies / dummies: `BotController`: closest alive reachable player, rotate (10), walk straight when farther than 1.5 m, swing at 2.25 m; BasicZombie walks 2 m/s, FastZombie 4.5 m/s, both 100 hp (+ mode bot armor).

## 10. Per-frame / per-tick flow (who runs what)
| Owner | Cadence | Work |
|---|---|---|
| `GameManager.Update` | each frame | state transitions, timers (master) |
| `ZoneCircle.ShrinkCoroutine` | each frame | damage accumulation + lifecycle, `transform.position/localScale` lerp |
| `WinConditionHandler` | event driven | `PlayerDied`, `PlayerLeftRoom`, `PlayerScoreChanged`, `TimeRanOut` |
| `BotMovement.FixedUpdate` | 20 Hz (fixedDeltaTime 0.05) | steer input and rotation |
| Bot states | 0.05-2 s coroutines | see `RE/bots.md` |
| `BotController.FixedUpdate` | 20 Hz | zombie/dummy chase + shoot |
| `ZombiesModeManager` | coroutine per wave | spawn interval timer |
| `LOLBallManager.Update`, `LOLBallFieldBall.FixedUpdate/Update` | per frame / 20 Hz | reset timer, goal linecast every 3rd physics step, bounds check, extra gravity |
| `Pickupable` | coroutine 0.5 s | pick-up delay, pickup animation 0.1 s |
| `InGameGameStarter.Update` | per frame (master) | finish matchmaking when room full or autostart time passed |
| `PlayerBoundaries.Update` | per frame, owners | clamp (box modes), reset when below `MinGroundSize.y` / above max y |
Fixed physics step: **0.05 s** (`EXP/../ProjectSettings/TimeManager.asset`: Fixed Timestep 0.05, Maximum Allowed Timestep 0.333).

## 11. Network usage of this area (the network map owns the full catalogue)
Room properties: `gameStarting`, `gameStarted`, `gameStartTime`, `gameStartTimestamp`, `timeForGameToStart` (double), `gameOver`, `hasTimedOut`, `isTie`, `gameWinners` (int[]), `zonePoints` (Vector3[]), `zoneStartCloseTime`, `zoneTimeToShrink`, `weaponPickups` (string[]), `matchmakingFinished`, `TotalPlayers`, `powerScore`, `BotsDifficulty` (string), `ShouldPerformMatchmakingInGame`, `SPI`, `C1`/`C2` (rating window). 
RPCs: `PlayersManager.PlayerDiedRemote(deadId, killerId?, damageSourceId, isHeadShot)` (`AllViaServer`); `PlayerController.TakeHit(source "Zone", amount, DamagerType.Storm, null)` (All; zone damage); `SupplyCrate.OpenCrateRemote(isBot)`; `Pickupable.PickUpRemote(requesterId, mode)`; `ZombiesModeManager.CallNextWaveRemote(wave, startTime)`; `LOLBallManager.GoalMadeRPC(team)` and `LOLBallFieldBall.PickUpBallRPC` (`AllViaServer`); Pumpkin `BallManager.OnPlayerCapturedBall/RespawnBall/StopFlashingBall`, `PumpkinBallGameManager.UpdateScore/PlayerLeftBoundaries/OnDroppingBall`; bots `BotsManager.OnMatchmakingFinishedSync`, `BotStateMachine.SetStateRPC(state)`, `BotAttacking.SetAttackingStateRPC`, `BattleRoyaleBotController.SetTargetPlayerRemote(id)`, `BotWandering.TrySetNextNodePathRemote(Vector3[], int)`. `InstantiateRoomObject` is used for bots, zombies and every pickupable/dropped item (instantiation data `[dropperId, force, ...]`). Ball positions are streamed with `OnPhotonSerializeView` (master -> others, one Vector3) or `PhotonRigidbodyView`.

## 12. Engine-dependent vs pure game logic
Pure logic (port unchanged): the whole `ModeInfo` data model; the match state machine and timers; win-condition handlers and score rules; Clash round logic; zone algorithm (`ZoneCircle` lifecycle, centre generation, damage tick) apart from the trigger test; loot tables, crate roll, weapon-pickup roll, pickup effects; zombie wave scheduler and spawn-point sampling; bot decision logic (state machine, target selection, aim roll, strafe nodes, Dijkstra, loadout and champion tiers); DogTags/LOLBall/Pumpkin scoring rules; spawn point selection; matchmaking range maths (`ModeInfo.GetRoomInitialRange...`).
Needs a replacement (Bevy/physics/animation): `OnTrigger*` player-inside-zone tests (use a distance test against the cylinder radius), `Physics.OverlapSphere/Linecast/Raycast` (bot line of sight, pickaxe obstacle check, ball goal linecast, ball spawn clearing), `Rigidbody` ball and pickup physics (`PhotonRigidbodyView`, `LazyNetworkPhysicsBody`), `CharacterController`/`vThirdPersonController` input driving for bots, Animator-dependent timings (crate open animation 0.83 s, platform dissolve 1 s, emotes), `Time.timeScale` slow-motion, Addressables, UI.

## 13. Open questions
1. `BR_Practice_City` has a `BotsManager` whose `_nodesGraph` is null and a `Graph` with 0 nodes (`RE/bots.md` s6): does `BotsPracticeMatchFTUE` crash, or does a runtime component fill it? Not determinable from files.
2. Remote-config values that shape matches are not in the files: `MaxWaitTimeForPlayers`/`MinWaitTimeForPlayers`/`LateJoinKickDelay`, `AreLoadoutsEnabled`, `ModeInfoOverrideByPlayerRating` (bot difficulty by rating), `SpecialWeaponDrops`, `ZombiesMaxRvRevives`. The code defaults are quoted where they exist.
3. BoxFight zone behaviour (inferred that it runs); worth confirming against a recording. Zone spawn height for zone respawns uses `Map.SpawnHeight` = 5.
4. `ModesMenuSettings.asset` / `DailyModesRotationManager` decide which modes appear and in what order (UI/backend area): not mapped here.
5. Exact motor numbers for dive/glide belong to the movement map; only the entry/exit conditions are given here.
6. How weapons are chosen in Practice when the loadout flag is off (`PUNPlayerLoadoutSlot.ToLoadoutSlotArray(null)`): the helper is in an assembly not covered here **(inferred fallback)**.
7. Eliminated-but-respawning players in `Teams_2v2_Competitive` (see 3.4).

## 14. Rust/Bevy port notes
- **Engine-free `sim` crate** should own: `ModeInfo` (load from `modes_decoded.csv`/YAML at build time), `MatchState` machine, win handlers, score manager, zone lifecycle (radius/centre as f32 + damage ticks), loot tables + RNG (use a seeded RNG per match; clients receive results, not seeds), crate/pickup effects, wave scheduler, bot brain (inputs = world queries: positions, line-of-sight bool, graph), Clash round controller, spawn selection.
- Server role = Photon master client: starts matches (`gameStarted` equivalent), rolls `zonePoints` and weapon pickups, runs bots and zombies, adjudicates crates/pickups/goals/tags, decides winners. Compute zone damage on the server (the original trusts clients).
- Replace trigger volumes with analytic tests: zone = distance in XZ <= radius * 0.995 (cylinder is 390 m tall), `DiveStateTrigger` = y < 195, goals = box tests on ball center, crate/pickup ranges = sphere tests (crate open range from the prefab, pickups 2/3 m).
- Ball modes: make the ball a server entity with simple integrate + collision against ground/goal volumes; throwing uses the 40 impulse; do not port Photon ownership transfer.
- Zones, loot and bots need **map data**: spawn points (`RE/map_spawn_points.csv`), crate/pickup transforms (`RE/scene_components/*.jsonl` carry world positions), bot graphs (Node positions + connections) and map bounds (`Map`); extract them to a Rust-friendly format when ports of BR maps begin.
- Bevy side: waiting platform dissolve/dive trigger, storm wall visual (shader alpha fade), crate/pickup animation, HUD countdown, slow-mo on round end.
- Time base: physics 20 Hz (0.05 s); the original sends zone damage per second and bot ticks at 0.05-2 s, which a 20-30 Hz server tick covers.

## 15. Facts other areas must agree with
| Fact | Value | Source |
|---|---|---|
| Fixed physics step | 0.05 s (20 Hz) | `EXP/../ProjectSettings/TimeManager.asset` |
| Default start health/armor | 100 / 100 (BR modes armor 0; Showdown/Grand/Mini bots armor 20/0; LOLBall armor 0) | `modes_decoded.csv` StartingHealth/StartingArmor/StartingBotArmor |
| Spawn immunity | 2 s default; 1 Clash; 3 LOLBall/DogTags; 5 BR/Zombies; every mode | ModeInfo.ImmunityTime |
| Respawn floor | 2 s; Clash 3 s; LOLBall 7 s; DogTags/Pumpkin 5 s; Teams_2v2_Competitive 20 s | `PlayersManager._minimumRespawnTime`, ClashModeManager, modes |
| Kill score | +1 (suicide 0 in scenes) | GameScoreManager (scene values) |
| Clash target | 2 round wins, 90 s round, zone 20 s shrink after 90 s | modes + ClashModeManager |
| LOLBall target / round reset | 3 goals, 4 s reset, throw force 40, goal delay 0.325 s | modes, scenes, prefab |
| DogTags target | 20 | modes |
| Storm damage | BR 2/4/6/8 % of max health per 1 s tick; non-BR 10 % per 1 s | ZoneCircle + scenes |
| BR zone timeline (BR_City) | 60 / 30-s shrinks, 30-s waits, radius 150 -> 105 -> 60 -> 15 -> 0 | scenes |
| BR crate drop tiers | 44 / 30 / 19 / 5 / 2 % (`_br_1`..`_br_5`) | scenes |
| Crate open time | 0.75 s; drops at +0.833 s | SupplyCrate scene values |
| Pickup values | ammo +15 %, building mats 100 (crate 50), power cube +1 weapon level & +5 ult, health/armor pack 75 %, pickup delay 0.5 s | `EXP/GameObject/*Pickupable.prefab` |
| Death drops | `MaxPowerCoreDropsOnDeath` 5, weapon drop ring, impulse 4 horizontal + 3 up | ModeInfo, WeaponsController |
| Bot counts | 15 offline BR bots; Zombies ~205 over 10 waves | `PhotonUtils`, scene |
| Bot difficulty tables | section 9 / `RE/bots.md` | assets |
| Hard-coded floor of Practice | 100x100 m, y ~ 0.09 collision plane, spawns at y = 5 | NormalMap scene |
| Zone radius vs world | world radius = scale x 0.995; wall height 390 m | ZoneWall collider |
| Zombie speed | Basic 2 m/s (alwaysWalk), Fast 4.5 m/s; 100 hp; melee reach 2.25 m | prefabs |
| Match start delays | `GameManager._gameStartDelay` 1 s (3 s BR + NormalMap), Clash custom delay 7 s, BR countdown HUD 5 s | scenes, ModeInfo |
