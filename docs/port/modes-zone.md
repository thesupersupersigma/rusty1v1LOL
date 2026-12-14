# Zone family (Task 11): BattleRoyale, Zone Wars

Six modes whose match is decided by the storm (`ZoneCircle`) and last-player/team-standing:
`BattleRoyale`, `BattleRoyale_Custom`, `BattleRoyale_Teams_2v2`, `Teams_2v2_Competitive` on **NormalMapZone**,
`BattleRoyale_ZoneWars`, `Zone_Custom` on **Cubes** (`docs/port/modes-plan.md` §1). Everything they need is the
shared core (`crates/sim/src/{game,zone,world}.rs`, `docs/port/modes-plan.md` §2): this family adds no rule
of its own, checks the core against the original, draws the zone and tests every mode.
`DEC` = `ignored/decompiled/1v1/`, `EXP` = the Unity export, `RE` = `ignored/re/`. Guesses are marked
**(inferred)**.

## 1. The modes (every field from `RE/modes/modes_decoded.csv`)

| Mode | Scene | Players | Teams | Spawns | Zone (wait / shrink) | Respawn | Notes |
|---|---|---|---|---|---|---|---|
| `BattleRoyale` | NormalMapZone | 1-1 | no | FFA | scene: 0 / 120 s | no | see §1.1 |
| `BattleRoyale_Custom` | NormalMapZone | 2-8 | 8 teams of 1 | FFA | scene: 0 / 120 s | no | custom game |
| `BattleRoyale_Teams_2v2` | NormalMapZone | 4-8 | 4 teams of 2 | Teams | scene: 0 / 120 s | no | |
| `Teams_2v2_Competitive` | NormalMapZone | 4-4 | 2 teams of 2 | Teams | **mode: 155 / 155 s** | **Elimination, 20 s** | ranked (TwoVsTwo), siphon 0, respawn armor 0 |
| `BattleRoyale_ZoneWars` | Cubes | 4-8 | no | FFA | scene: 0 / 110 s, moving | no | the party-of-5+ mode (`ChangeModeButton.GetModeForPartySize`) |
| `Zone_Custom` | Cubes | 2-8 | 8 teams of 1 | FFA | scene: 0 / 110 s, moving | no | custom game, custom colours |

Common to all six: `WinConditionType` LastPlayersStanding (`LastManStandingWinCondition`, or
`LastTeamStandingWinCondition` with `IsTeams`), `GameLength` 300 s with time-out, start `StartInstantly` after the
scene's `_gameStartDelay` (1 s in both scenes), 100 health + 100 armor, unlimited ammo and materials (150),
fall damage on, siphon 50 (Competitive 0), immunity 2 s, `IsZoneMode` 1, `HasFinalShowdown` 0,
`ShouldShowZoneWarnings` 0, `IsMinimapVisible` 0.

### 1.1 `BattleRoyale` alone

`MinPlayers` = `MaxPlayers` = 1 (`ModesProperties.asset:1972`): the lobby opens the room with one player and the
match starts at once. `StartGame` asks the win handler only if fewer than `MinPlayers` controllers exist
(`GameManager.cs:1000-1003`: 1 < 1 is false), and `LastManStandingWinCondition` otherwise only runs on a death,
a leave or the time-out (`WinConditionHandler.cs:10-58`, `LastManStandingWinCondition.cs:10-22`). So the lone
player roams NormalMapZone until:

* the storm kills them (~40-115 s after the start, by how far from (50, 50) they stand): `CheckForGameOver` finds nobody in play, `GetWinners` and
  `GetTiedPlayers` both read `PlayerControllers`, which no longer holds the dead player
  (`PlayersManager.PlayerDiedRemote` removes it first, `PlayersManager.cs:471-479`): **a tie** with an empty list
  in the original; the port's tie names the room's players (`game.rs`, core);
* or the time runs out at 300 s, which only a player standing on the zone's final point (within ~0.3 m of
  (50, 50)) lives to see: the wall stops at `_minimumRadius` 0.0001, a body there still touches it, and once
  `_zoneFullyShrunk` the trigger ignores everything (`ZoneCircle.cs:362-372`, `:407`). `GetWinners` then names
  the lone controller: **a win**.

It is reachable only by asking for the mode (the menus' categories come from remote config, `choose_mode.rs`).

## 2. The zone, checked against `ZoneCircle.cs`

`crates/sim/src/zone.rs` (core) against `DEC/ZoneCircle.cs` and the scenes (`RE/modes/zone_phases.csv`,
`RE/modes/scene_components/*.jsonl`):

| What | Original | Port |
|---|---|---|
| Start | `GameManager.GameStarted` → `StartZoneLifecycle` (`:181`, `:277-288`) | `Change::Started` → `Zone::start` |
| Mode overrides | `AddZoneSettingsToRoomProperties`: `ZoneStartCloseTime`/`ZoneTimeToShrink` if ≥ 0 (`:225-240`) | same: only Competitive has them (155/155) |
| One shrink | `CalculateNewStateValues`: `max(radius - R0 × (1 - 0), min)` = `_minimumRadius` 0.0001 (`:462-475`) | same |
| Shrink | `Vector3.Lerp` of position and scale over `_timeToShrink`, t clamped (`:550-559`); a step later than `GameStarted` | same (tested: ±0.1 m) |
| Target | `_randomizeSecondaryPoints` 0 → `_primaryTargetPoint` (`:309-314`): NormalMapZone (50, 0, 50) = its centre; Cubes (150, 0, 50), 136.4 m east of the wall's start (13.6, 2.1, 49.5) | same |
| Damage | every `_tickRate` 1 s outside: `ceil(MaxHealth × 10/100)` = 10, `DamagerType.Storm` pierces armor (`:477-494`, `PlayerHealth.cs:806`), not while immune (`PlayerHealth.cs:465`) | same (tested) |
| Trigger | capsule radius 0.995 × scale, enter = safe / exit = unsafe; a body spawned outside is never seen; nothing after full shrink (`:394-427`) | analytic, same rules |
| End | the wall freezes at 0.0001 (`:362-373`) | same (see §1.1) |
| Zone respawn | `GetPlayerSpawnPoint`: zone modes with respawn, in progress → `GetRandomSpawnPoint(Map.SpawnHeight 5)` (`PlayersManager.cs:404-407`) | same, but see §6 (edge offset) |

Timelines (from `GameStarted`; all six tested in `crates/sim/tests/zonewars.rs`):

* **NormalMapZone, 3 modes**: R 75 → 0 over 0-120 s around (50, 50); 56.25 at 30 s, 37.5 at 60 s. An idle player at a
  spawn 30 m out is caught at ~80 s and dies 10 ticks later.
* **Teams_2v2_Competitive**: 75 until 155 s, then → 0 over 155-310 s; the match times out at 300 s with the wall at
  ~4.8. A team 30 m out is caught at ~250 s.
* **Cubes, 2 modes**: R 50 → 0 over 0-110 s while the centre slides from x 13.6 to 150 (1.24 m/s); the
  trailing edge (1.69 m/s) passes the spawn structure (x -17) after ~11 s: Zone Wars is a run with the storm.

## 3. Respawn (`Teams_2v2_Competitive`)

`RespawnOnDeath` 1, `RespawnType` Elimination, `RespawnDelay` 20, `RespawnStartingArmor` 0. The dead player is out
of play at once (`UpdatePlayerInfoOnDeath`, `PlayersManager.cs:519-522`), so a team whose two players are down at
the same time loses; otherwise the player comes back after `max(20, 2)` s (`StartLocalPlayerRespawn`,
`PlayersManager.cs:494-500`) at a random point of the current circle at 5 m (`ZoneCircle.GetRandomSpawnPoint`),
with 100 health and 0 armor, in play again (`RegisterActivePlayer`). All core; tested. In the original the
respawn is a full player (open question 7 of `docs/map/modes.md` is answered by `RegisterActivePlayer`:
`IsInPlay = true`).

## 4. The Cubes map (`EXP/Scenes/Maps/ZoneWars/Cubes.unity`, `data/original/maps/Cubes.ron`)

Checked against the scene; the extraction is right:

* **Bounds** `Map._mapMin/Max` x -100..550, y -1..600, z -100..550 (Bevy z -550..100). The floor `GroundFloor`
  (layer Ground, tag Ground, a 200 × 100 cube at (50, -0.5, 50), collider 1 × 0 × 1 at y 0.59) covers x -50..150,
  z 0..100 (Bevy -100..0): the zone ends over its east end.
* **Spawns**: `_singleSpawnPoints`, `_ffaSpawnPoints` and `_teamSpawnPoints` all point at the same parent (#12456),
  so the three sets are the same 8 points on the spawn structure `big_slot_01` (x -17, y 15.5-21.9). Both Cubes
  modes use FFA; `Teams` would read these 8 as groups (none of the six modes does).
* **58 cubes**, each a `Prop` (layer 26) solid box with three children: `Ground` (layer and tag Ground, a 7.6 cm
  trigger slab on the top face), `Walls` (layer InvisibleWall, tag Wall, a trigger 4 % wider than the cube, from
  the floor to 0.3 m under its top) and `NonBuildable` (layer NonBuildable, a trigger inside the cube). The
  trigger count: 58 Ground (57 cubes + the spawn structure's roof `big_slot_01/coliders/Ground`) + 58 Walls + 56
  NonBuildable = 172, plus `Cube_4x2x1 (1)/NonBuildable` on layer Default (not a no-build volume:
  `BuildingUtils.IsBuildingPositionOverlapsNonBuildableArea` masks layer NonBuildable, and the extraction keeps
  it out of `non_buildable`). `Cube_4x2x2`'s three children and `Cube_9x6x4/NonBuildableArea` are solids. The
  triggers are the **building helpers**: `BuildingManager.IsOk` accepts a piece whose `OverlapSphere(sizeXY/2)` finds a `Ground`-tagged
  collider or which touches a collider on Ground/InvisibleWall/building layers (`BuildingManager.cs:279-294`,
  `PlayerBuildingManager.cs:163`); `Building.IsTouchingAnything` (support) uses Ground | InvisibleWall
  (`Building.cs:445-449`); the build ray hits InvisibleWall (`PlayerBuildingManager.cs:159`). The port's support
  test (`World::on_ground`: any static solid within `sizeXY/2`) sees the cube itself instead of its `Ground` and
  `Walls` triggers: the same faces to within 4 % **(inferred equivalent)**. The 13 `big_slot_01` colliders are
  layer Ground, untagged, solid: support by touch in both.
* **Render**: 70 active renderers; `props` has all 69 that are not the zone wall (58 cubes, `GroundFloor`, the
  3 `big_slot_01` meshes with the light strip `big_slot_lights_001`, 7 `NonBuildable` cubes inside `Cube_1x1x2`
  props); the zone wall is drawn by `zone_view.rs`. Each draws with its own material (Task 12: the light strip
  is unlit, `Universal Render Pipeline_Particles_Unlit`).
* No Zone-Wars rule beyond the core exists: `ZoneWars` is an empty `GameModeConnector` (`DEC/ZoneWars.cs`), and no
  other code tests for these modes. `crates/sim/src/zonewars.rs` stays an empty hook.

## 5. Drawing (`crates/client/src/zone_view.rs`)

* **Wall**: the `ZoneWall`'s mesh child (`Cylinder1_Cylinder_001_Fixed_2`: radius 1, 2 m tall, upside down at
  local y 1.974) under a transform of scale (r, 100, r): an open tube from 2.4 m below the zone's centre to 197 m
  above it, radius = the zone's scale (the trigger is 0.995 of it). Built in code with the mesh's mapping (64 sides,
  u once round, v 1.0009 at the ground to 0.0009 at the top: the mesh hangs upside down). Material
  `Zone_Material.mat`: `zone_texture.png` (a blue grid; copied by `tools/scripts/zone_assets.py`).
* **The wall's shader** (Task 20, `crates/client/src/storm.rs` + `storm.wesl`, switch `storm`): `Shader
  Graphs/Zone_Shader`, read from the build's compiled DX11 forward pass (the export has only its property list).
  With the material's `Vector2_Tiling` (3, 1), `Vector2_Offset` (0, 0), `scroll_speed` -0.05, zone_fade
  (`Vector1_35e2…`) 1.1 and the script's `zone_total_alpha` (the fade below):
  * texture at `(u × 3 × |scale.x| + offset.x, -0.05 × t + |scale.y| × (v + 24.5))`: it keeps its size as the
    wall shrinks (the renderer's scale is the zone's times the mesh child's 0.0254) and scrolls up;
  * colour: the texture at saturation 3, plus (0.32, 0.83, 1.96) in a band over the lowest 2.3 % of the wall
    (`1 - saturate((1 - v) × 43.49)`);
  * opacity: `saturate((low × cells + gradient × 1.1) × zone_total_alpha)`, `gradient` = 0.434 at the ground fading
    to 0 at 37 % up (`saturate((0.997 - v) × 2.677)`), `low` the lowest 1.8 % (`× 56.64`), `cells` Shader Graph's
    Voronoi (angle offset -2.23, density 11.4) of the UV drifting by (0.02, -0.08)/s, to the power 2.35, contrast
    2.21 about 0.2176;
  * lit as URP Lit with that colour as both base and emission, metallic 0, smoothness 0: `base + ambient × 0.96 base
    + N·L × light × (0.96 base + specular)`, both faces, blended (`SrcAlpha OneMinusSrcAlpha`), no depth write;
    without the reflection probe's 2 %.
  There is **no** intersection glow or fresnel in the compiled code (it samples only the texture and the
  reflection cube; no depth texture). `--without storm`: the old unlit, half see-through wall.
* **Fade** (`_isZoneVisibleOnStart`, `_zoneFadeInDuration` 5, `_fadeInOffsetTime` 2): NormalMapZone's wall is
  invisible until 2 s before the first shrink (at `GameStarted`: T0 = 0; 153 s in Competitive) and fades in over
  5 s; Cubes' is visible from the start (`ZoneCircle.cs:219-222`, `:496-541`).
* **StormOverlay** (`Cubes.unity` #2, a full-screen `Image` (0, 0.031, 0.6, 0.298)): shown while the own player is
  outside once the first shrink began, for everyone once fully shrunk, never while dead (`ToggleStormEffect`,
  `ZoneCircle.cs:404-460`, `:589-607`); under the HUD **(inferred)**.
* **Not drawn**: the zone warnings and showdown toasts (`GameplayNotificationsHUD`, only with
  `ShouldShowZoneWarnings`: the 21 Battle Royale modes), the minimap (`IsMinimapVisible`: same 21), the final
  showdown sound. The storm death line of the kill feed is
  `hud.rs` (Arena family): see §6.

## 6. What is 1:1, inferred, missing

| Mode | 1:1 | Inferred | Missing |
|---|---|---|---|
| `BattleRoyale` | zone, storm, solo end (tie on death, win on time-out) | wall shader look | the tie's (empty) player list differs (core) |
| `BattleRoyale_Custom` | zone, last player standing (8 teams of 1) | wall shader look | custom-game options |
| `BattleRoyale_Teams_2v2` | zone, team spawns, last team standing | wall shader look | |
| `Teams_2v2_Competitive` | 155/155 zone, Elimination respawn at 20 s inside the zone, armor 0, time-out tie | wall shader look | rank update (no backend); respawn edge inset (below) |
| `BattleRoyale_ZoneWars` | moving zone, Cubes collision and spawns | building support via the cube instead of its triggers; wall look | the spawn structure's light strip |
| `Zone_Custom` | as ZoneWars, 8 teams of 1 | as ZoneWars | `IsPlayerCustomColor` (custom colours) |

Found in the core (not changed here, reported to the master):

1. `World::zone_spawn` clamps the respawn point to `map.bounds`; the original clamps to
   `Map.OffsettedMin/MaxGroundSize`, the bounds inset by `Map._spawnEdgeOffset` = 5 in x and z (`Map.cs:97-98`,
   `ZoneCircle.cs:302`). Competitive respawns may land up to 5 m nearer the edge.
2. `Zone::random_spawn` on a zero-scale wall returns the centre; the original picks `Map.GetRandomPoint`
   (`ZoneCircle.cs:293-296`, `Map.cs:154-157`). Not reachable in these modes (the time-out comes first).
3. A respawn comes a step early (19.95 s) when the dead player's id is above the killer's: its timer starts
   counting in the step it died (`World::step`'s avatar loop).
4. Kill feed: a storm death shows the default (suicide) icon; the original shows `_zoneSprite`
   (`KillFeed.cs:51-53`, `KillFeedItem.DisplayKilledByZone`, sprite `zone-effect-death`, already in
   `ignored/assets/ui/sprites/`). `hud.rs` `feed_line` needs `None if cause == DamageCause::Storm =>
   line(victim, "zone-effect-death", 0.0, false, None)`.
5. simcli prints a storm death as "KILLED by the fall".
6. Result screen (`matchui.rs`, Arena family), seen in a 4-player Zone Wars match: only two rows of the four
   players, and a storm tie (`timed_out` false) titled "Time's Up!".
7. For later families (not these modes): the final showdown moves `localScale` as a Vector3 (x, y, z together,
   `ZoneCircle.cs:563`) where the port moves the radius; `random_points` uses half the bounds' width where the
   original uses `_mapMaxX / 2` (`ZoneCircle.cs:318`).

## 7. Playing them

```sh
# a server with 3 scripted players in the Zone Wars queue, and a client
cargo run --release -p rusty1v1-server -- --bind 127.0.0.1:9813 --mode BattleRoyale_ZoneWars --bots 3
target/release/rusty1v1 --assets ~/rusty1v1LOL/ignored/assets --connect ws://127.0.0.1:9813 \
  --mode BattleRoyale_ZoneWars --name A
python -I tools/scripts/zone_assets.py   # once: the wall's texture
```

Any of the six names works with `--mode` (`BattleRoyale` needs no bots). The scripted bots do not follow the zone,
so a Zone Wars match with them ends within ~22 s. Screenshots of the Task 11 run:
`ignored/screenshots/task11/zone/` (wall inside/outside, storm overlay, a match on Cubes, the result screen). Offline: none (all six are online modes,
`IsOffline` 0). Tests: `cargo test -p rusty1v1-sim --test zonewars`; simcli: `tools/simcli/scenarios/
zone_battleroyale.ron` (the lone player in the storm).
