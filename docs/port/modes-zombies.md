# Zombies + Farm family (Task 12, wave 2)

Six modes: `Zombies` (offline, 1 player), `Zombies_Co-op` and `Zombies_Custom` (2-4 players) on the **Zombies**
map, waves of zombie bots to survive; `Farm`, `Farm_2v2` and `Farm_Custom` on the **Farm** map, last player (or
team) standing with the zone. `DEC` = `ignored/decompiled/1v1/`, `EXP` = the Unity export
(`ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/`), `RE` = `ignored/re/`.
Guesses are marked **(inferred)**.

Files: `crates/sim/src/zombies.rs` (waves, win condition, the zombies' brain), `data/original/zombies.ron` (from
`tools/datagen/src/zombies.rs`, type `crates/data/src/zombies.rs`), `crates/client/src/zombies_view.rs` (wave HUD,
the Zombies board), `ui.ron` screens `zombies_wave`, `zombies_countdown`, `zombies_results`, the event
`SimEvent::ZombieWave`, tests `crates/sim/tests/zombies.rs` and `farm.rs`. Farm needs no code of its own: the core's
match flow and zone run it; `farm.rs` checks them against the original.

## 1. The modes (`RE/modes/modes_decoded.csv`)

| Mode | Map | Players | Teams | Spawns | Win | Immunity | Notes |
|---|---|---|---|---|---|---|---|
| `Zombies` | Zombies | 1-1, offline | no | Single | Zombies | **5 s** | siphon 10, `IsBoxMode`, no fall damage, no time-out (`CanTimeOut` 0) |
| `Zombies_Co-op` | Zombies | 2-4 | 1 team | Teams | Zombies | 2 s | as above; the team board at the end (one team) |
| `Zombies_Custom` | Zombies | 2-4 | 1 team | Teams | Zombies | 2 s | custom game; the Zombies board |
| `Farm` | Farm | 2-2 | no | Single | last player standing | 2 s | zone **30 / 30 s** (mode override), 90 s, fall damage |
| `Farm_2v2` | Farm | 4-4 | 2 of 2 | Teams | last team standing | 2 s | zone **5 / 5 s** (mode override) |
| `Farm_Custom` | Farm | 2-8 | 8 of 1 | FFA | last team standing | 2 s | zone: the scene's 0 / 75 s; no fall damage; custom game |

All six: 100 health + 100 armor (bots: `StartingBotHealth` / `StartingBotArmor` 100 / 100), no respawn
(`RespawnOnDeath` 0), start `StartInstantly` after the scene's `_gameStartDelay` (1 s in both scenes).

## 2. Zombies: the waves (`DEC/ZombiesModeManager.cs`, `EXP/Scenes/Maps/Zombies.unity`)

* **Numbers** (`ZombiesModeManager` of the scene, `RE/modes/scene_components/Maps__Zombies.jsonl`; written to
  `zombies.ron` by datagen): 10 waves (`TimeBetweenSpawnings` s, `Length` s): (3, 15), (2.7, 20), (2, 10), (2, 20),
  (1.7, 20), (1.5, 30), (1.3, 30), (1, 35), (0.85, 30), (0.9, 45); `_wavesBreakTime` 10 s; `_webSpawnTimeFactor` 1
  (the mobile factor 1.5 is for phones offline only, `:106`); 12 `_spawningCenters` of `Radius` 5 (their transforms
  under `Map/ZombiesSpawnPoints`, Bevy x -16.3..19.6, z -13.2..21.5, y 0.6); `_zombieTypes`: `BasicZombie` 0.5,
  `FastZombie` 0.5.
* **Flow** (`zombies::after_step`): `GameStarted` → `NextWave` (`:148-169`): `CallNextWaveRemote(wave + 1, now +
  10 s)` (event `ZombieWave`), the break, then `StartWave` → the `SpawnZombies` coroutine (`:176-187`): `for
  (leftTime = Length; leftTime > 0; leftTime -= between) { SpawnZombie(); wait between; }` counted in f32 like the
  original, so 5, 8, 5, 10, 12, 20, 24, 35, 36, 50 zombies (205 in all; tested). After the last wait
  `_isWaveRunning` goes off and `CheckIsWaveEnded` (`:222-228`, also on every bot death) calls the next wave once no
  zombie lives.
* **A zombie** (`SpawnZombie`, `GetRandomZombie`, `GetRandomSpawnPosition`, `:189-236`): a type by
  `AppearanceFactor`, a random centre, a random offset in its ±5 m square (x and z), facing
  `Quaternion.identity`; `PlayersManager.SpawnBot` → `World::add_bot(BotKind::Zombie { fast }, prefab name)`, then
  placed there. Bots have no spawn immunity (`PlayerHealth.cs:149`, `!IsBot`).
* **Win / loss** (`DEC/ZombiesWinCondition.cs`): `OnNextWaveCalled(n)` → `CheckForGameOver`: past the last wave (n =
  10) with a player alive, the players win, winners = every player of the room (`GetWinners`: `PlayerInfos.Keys`);
  a player's death with no living player left ends it with no winners (`GetWinners` empty → `isTie` with no
  players, which every client reads as a loss, `MatchResultInfo.GetMatchResult`; here: no winners, no tie). The
  core's `Match::check` has no Zombies handler, so `zombies.rs` ends the match itself (`Match::end`, the same
  `RoundEnded` and result transition as the core's).
* **Revive popup** (`ZombiesWinCondition.OnPlayerDied` → `ShowRvPopup` → `RvRevivePopupDisplay`): a rewarded video ad,
  only with ads ready, Firebase data and network (`CanShowRv`). No ads here: never offered, the death ends the run
  like the original without an ad. `GetRespawnPointForPlayer` (the centre farthest from the zombies' centroid) is
  therefore unused.
* **HUD**: `_waveCounter` (`MainCanvas/CurrentWave`, "1".."10", set by `StartWave`) and `_waveBreakCountDown`
  (`MainCanvas/WaveCountDown`, "ZOMBIES ARRIVE IN" and `Mathf.Ceil` of the seconds left, `CountDown.cs`).
* `ZombiesLeaderboardManager` (the Zombies board) shows the result and the mode's name; its time / personal best rows
  are off in the scene (parkour's). `Zombies_Co-op` gets the team board (`ResultScreenManager.GetResultScreenType`
  checks teams before zombies).

## 3. Zombies: the brain (`DEC/BotController.cs`, `EXP/Resources/{BasicZombie,FastZombie}.prefab`)

Prefab values (both): `initalSleepTime` 1, `_rotationSpeed` 10, `_searchDistance` 300, `_maxNavigationDistance` 1.5,
`_shouldWander` 0, `_isSprinting` 0, `_canShoot` 1, `_shootingDistance` 2.25, `_shootingOffset` 0.25, weapon
`lol.1v1.weapons.melee.zombiepickaxe`; `BasicZombie` `alwaysWalk` 1 (skin `pack.16`), `FastZombie` 0 (skin `pack.13`).
`zombies::brain` acts only through its `PlayerInput`, per step (`FixedUpdate`, 20 Hz):

1. sleeps 1 s after it appears; then only while a player lives and it does (`:212-234`);
2. target (`CalculateTargetPlayer`, `:392-457`): keeps its player while alive, reachable in height and closer than
   300 m, else the closest living player (flat distance) whose height is within the held weapon's range of the melee
   origin (`IsHeightReachable`); the distance it goes on with is the last player's it looked at, as the original's
   `UpdateClosestPlayer` returns (only matters the first step on a new target). No player: the first building at a
   reachable height (`UpdateClosestBuilding` returns the first of the list, not the closest);
3. turns: `Quaternion.Lerp(rotation, look at the target flat, 10 * dt)` → yaw moves half way each step;
4. walks while farther than 1.5 m: the stick points at the target in its own space; its length gives a
   `BasicZombie` the walk speed (2 m/s) and a `FastZombie` the run speed (4.5 m/s), both times the held pickaxe's
   speed bonus (players here always sprint, so the stick is scaled by walk or run over sprint speed: tested);
5. swings (`fire`) when its target is within 2.25 m or its melee origin is within 1.45 m of a building
   (`OverlapSphereNonAlloc(MeleeHitOrigin, 1.45f)`); aims at the target plus a random ±0.25 m offset (`GetAimPoint`,
   its own seeded generator).

## 4. Farm (`EXP/Scenes/Maps/Farm.unity`, `data/original/maps/Farm.ron`)

The core runs all of it; `crates/sim/tests/farm.rs` checks: the zone (`ZoneCircle` R 55, primary point (38, 0, 38)
Unity, one shrink, 10 %/s, `_isZoneVisibleOnStart` 1) with the mode overrides 30 / 30 (Farm), 5 / 5 (Farm_2v2) and
the scene's 0 / 75 (Farm_Custom); both `Single` spawns land on the ground inside the bounds (0..100, -100..0);
trees are solid (182 capsule colliders on `Ground` and `InvisibleWall`: a body slides around the plum trunk, never
into it); last player / last team standing; the zone hurts players who stay out and the match ends within 95 s.

## 5. What is 1:1, inferred, missing

| Mode | 1:1 | (inferred) | Missing |
|---|---|---|---|
| `Zombies` | waves, spawn counts and timing, spawn centres and types, sleep, targeting, turning, speeds, swing range, win after wave 10, defeat, HUD counter and countdown, the Zombies board, siphon 10, immunity 5 s | the aim height on the target's body (chest), the building order (creation order for the grid's), the outcome of a defeat (no winners, no tie) | the zombie pickaxe (20 damage, range 2.25: core), the zombie skins (core), the bots' melee overlap box (core), the revive ad, zombie sounds and death FX (no best-wave record: the original has none, below) |
| `Zombies_Co-op` | as Zombies, 2-4 players, the team board | zombies hurt zombies in their swing (no team, see §6) | as Zombies |
| `Zombies_Custom` | as Co-op with the Zombies board | as Co-op | as Zombies |
| `Farm` | map, spawns, zone 30 / 30, trees, last player standing, 90 s | | |
| `Farm_2v2` | teams, zone 5 / 5 | | |
| `Farm_Custom` | 8 teams of 1, scene zone | | |

**No best-wave record (Task 20).** Earlier notes (`docs/map/modes.md` §7.3, the parity table) said
`ZombiesLeaderboardManager` stores the best wave. It does not: the class only sets the result and the mode's name
(`DEC/ZombiesLeaderboardManager.cs:14-20`); no code in the build reads or writes a wave record (`ZombiesModeManager`
keeps `_currentWave` for the counter and the win, `ZombiesWinCondition` for the win; no stat, PlayerPrefs key or
`ServerUser` field names a wave). The result screen's `PersonalBest` and `CurrentTime` rows (`Zombies.unity`,
`ZombiesLeaderboardResults` #11738) are inactive leftovers of the parkour board's layout ("Personal Best" of a
*time*): the script has no reference to them. The only personal best in the build is the parkour stopwatch's
(`StopwatchCounter`: `<ModeName>_PB`, written only when `ModeInfo.IsParkourMode`; the Zombies modes are not). So
there is nothing to port, store or show; Zombies also never counts into the stats (`ShouldUpdateProgressAndStats`
leaves `WinConditionType.Zombies` out).

## 6. Needed in the core (not changed here)

A patch for 1, 2 and 4 was tried in this worktree (the sim's tests and `zombies`/`farm` pass with it) and not
committed; it is in the family's report.

1. **The zombie pickaxe** (`world.rs`): zombies swing the players' pickaxe (10 damage, range 3) where the prefab gives
   `lol.1v1.weapons.melee.zombiepickaxe` (`damage_to_players` 20, range 2.25). Needed: in `World::new`, append that
   weapon (`zombies::zombie_type(..).weapons`) to `kit` after the loot weapons for `is_zombies_mode` modes; in
   `reset_avatar`, a bot of `BotKind::Zombie` gets only it (`WeaponState::new(index, def, ...)`, slot 0).
2. **Zombie skins** (`protocol/room.rs` `sync_bots`): the roster gives every bot `skins.default`; a zombie's is
   `zombies::zombie_type(fast).skins[0]` (`BotController.UpdateSkin`: `pack.16` basic, `pack.13` fast).
3. **Bots' melee** (`world.rs` `swing`): the original's bots do not cast the players' swing but take the first
   collider in an `OverlapBox` at the weapon's fire origin, half extents (0.6, 0.3, 1.4), turned towards the aim
   point (`MeleeWeaponModel.HandleBotMeleeAttack`, `EXP/GameObject/Pickaxe.prefab` `_botsMeleeOverlapBoxExtents`).
   Here zombies aim their look at the target and swing like a player (tested: they hit).
4. **Bot immunity** (`world.rs` `reset_avatar`): every `Human` avatar gets `ImmunityTime`, bots too; the original's
   bots get none (`PlayerHealth.cs:149`). `zombies.rs` clears it for its zombies; the BR bots still have it.
5. **Allies among bots** (`world.rs` `apply_hit`): bots have no team, so in `Zombies_Co-op` / `_Custom` (team modes) a
   zombie's swing can hurt another zombie; in the original bots share `Team.None` there and `IsOnMyTeam` spares
   them **(inferred: the bots' team is not set anywhere we found)**.
6. **Roster** (`room.rs`): zombies get no roster row (`sync_bots`), as they have no `InGamePlayerInfo` (below).
7. Optional: `Match::check` returns `None` for `WinConditionType::Zombies`; a `pub(crate)` `World::apply_match` (or a
   Zombies arm) would let `zombies.rs` end the match through it instead of repeating its `Ended` arm.

## 6a. Zombies' names (Task 13)

The original never names a zombie: `PlayersManager.SpawnBot` makes it without an `InGamePlayerInfo`
(`PlayersManager.cs:347-360`; only `BotsManager.RegisterSingleBot` calls `AddBotToPlayerInfoList`), and everything
that shows names reads `PlayerInfos` (`sim::bot::has_player_info`):
* **Kill feed** (online modes only, `HudManager.OnPlayerDied` skips offline ones, `HudManager.cs:708-716`): a zombie's
  own death shows nothing (`KillFeedItem.DisplayKill` / `KillFeed.OnKilledByNonPlayer` read
  `deadPlayer.PlayerInfo.Nickname` and throw, `KillFeedItem.cs:171`, `KillFeed.cs:52-63`); a player killed by a
  zombie has no killer (`PlayerInfos.TryGetValue` fails, `HudManager.cs:711-714`), so the line is the victim's name
  alone with the default icon (`DisplaySuicide`: the zombie pickaxe is not "Zone" or "FallDamage"). `hud.rs`.
* **"Eliminated by"**: only for a killer in `PlayerInfos` (`ResultScreenManager.cs:412`): none for a zombie
  (`matchui.rs`; the Task 12 screenshot "Eliminated by FastZombie" was wrong).
* **Player list** (`ScoreboardUIManager` from `GetPlayersSortedByTeamsAndScore` = `PlayerInfos`): no zombies
  (`arena_hud.rs`), so it no longer covers the wave counter with zombie rows.
Test: `sim/tests/zombies.rs` `zombies_have_no_player_info`. Screenshots (`ignored/screenshots/task13/bots/`, Zombies_Co-op
online, `--bots 1`): `zombies_t14.png` (the player list: `bot1` and `Cara` only, no zombie rows; the wave counter
free), `zombies_t18.png` (the feed line "bot1" alone with the default icon: bot1 fell to a zombie; no "Eliminated
by"), `zombies_t22.png` (the team board: the two players, no zombies).

## 7. Playing them

```sh
cargo build --release -p rusty1v1 -p rusty1v1-server
# Zombies, offline (or from the menus: Change Mode, Practice tab, Zombies)
target/release/rusty1v1 --mode Zombies
# Co-op / Custom / Farm: a server whose scripted players fill the room, and a client
target/release/rusty1v1-server --bind 127.0.0.1:9815 --mode Zombies_Co-op --bots 1
target/release/rusty1v1 --connect ws://127.0.0.1:9815 --mode Zombies_Co-op --name A
target/release/rusty1v1-server --bind 127.0.0.1:9815 --mode Farm --bots 1
target/release/rusty1v1 --connect ws://127.0.0.1:9815 --mode Farm --name A
```

`ui.ron`'s Zombies screens come from the Zombies scene's UI tree: run `python3 -I tools/scripts/ui_tree.py
<EXP>/Scenes/Maps/Zombies.unity --out ignored/re/ui` once before `cargo run -p datagen`.

Screenshots (Task 12 run, `ignored/screenshots/task12/zombies/`, checked): `offline_t150.png` (the break:
"ZOMBIES ARRIVE IN 4"), `attack_t360.png` (wave 1: a zombie swinging at the idle player, armor down to 40, counter
"1"), `wave_top_t330.png` (the arena from above with wave 1's zombies coming), `offline_t450.png` (the defeat
transition, "Eliminated by FastZombie"), `offline_t650.png` (the Zombies board: "Defeat", "Zombies", Continue, Play
Again), `farm_t500.png` (Farm online against a scripted player, in the barn), `coop_t420.png` (Zombies_Co-op online: both players fell to wave 1, the team board "Defeat", as `GetResultScreenType` picks for a one-team mode). The zombies still wear the default
skin and the HUD's player list (top right) lists them and covers the wave counter (core, §6). An idle player dies to
wave 1 in about 10 s.

Tests: `cargo test -p rusty1v1-sim --test zombies --test farm` (rules and one seeded match per mode, played twice).
