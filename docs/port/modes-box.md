# Box family: BoxFight and Clash Box (Task 11)

The 7 BoxFight modes and the 4 Clash Box modes on the three box maps. Paths: `DEC/` =
`ignored/decompiled/1v1/`, `EXP/` = the AssetRipper export's `Assets/`, `RE/` = `ignored/re/modes/`. Mode
values from `RE/modes_decoded.csv` (the `ModesProperties` asset). Guesses are marked **(inferred)**.

Code: `crates/sim/src/clash.rs` (Clash rounds and the `AllowSniper` rule), `crates/sim/tests/boxfight.rs`,
`crates/client/src/clash_view.rs`, the `clash` screen of `data/original/ui.ron` (datagen `SCREENS`). The rest is
the shared core (`docs/port/modes-plan.md` §2): maps, teams, spawns, `IsBoxMode` clamp, zone, match flow.

## 1. The modes

| Mode | Scene | Players | Teams | Spawns | Win | Length | Box clamp | Sniper | Siphon | Fall dmg |
|---|---|---|---|---|---|---|---|---|---|---|
| `BoxFight_1v1` | BoxFight | 2 | no | Single | last player standing | 90 s | yes | no | 0 | yes |
| `BoxFight_1v1_Competitive` | BoxFight | 2 | no | Single | last player standing | 90 s | yes | no | 0 | yes |
| `MiniBoxFight_Custom` | BoxFight | 2-8 | 8 × 1 | FFA | last team standing | 90 s | **no** | no | 0 | yes |
| `BoxFight_Custom` | BoxFight_Teams | 2-8 | 8 × 1 | FFA | last team standing | 90 s | **no** | no | 0 | no |
| `BoxFight_Teams_2v2` | BoxFight_Teams | 4 | 2 × 2 | Teams | last team standing | 90 s | yes | no | 0 | yes |
| `BoxFight_Big` | BoxFight_Big | 4-8 | no | FFA | last player standing | 180 s | yes (±100 m) | no | 50 | yes |
| `BoxFight_Big_Custom` | BoxFight_Big | 2-8 | 8 × 1 | FFA | last team standing | 180 s | yes (±100 m) | no | 50 | yes |
| `1v1_Clash_Box` | BoxFight | 2 | no | Single | first to 2 rounds | 90 s a round | yes | yes | 0 | yes |
| `2v2_Clash_Box` | BoxFight_Teams | 4 | 2 × 2 | Teams | first team to 2 rounds | 90 s a round | yes | yes | 0 | yes |
| `3v3_Clash_Box` | BoxFight_Big | 6 | 2 × 3 | Teams | first team to 2 rounds | 90 s a round | yes (±100 m) | yes | 0 | yes |
| `4v4_Clash_Box` | BoxFight_Big | 8 | 2 × 4 | Teams | first team to 2 rounds | 90 s a round | yes (±100 m) | yes | 0 | yes |

All: online, start health/armor 100/100, unlimited ammo and materials (150 shown), the classic kit (pickaxe,
shotgun, AR, sniper; loadouts off), no respawn except Clash's rounds. BoxFight: `StartInstantly` with the
scene's 1 s start delay, immunity 2 s, a time-out is a tie among the living, result screen after the 1.5 s
transition + 1 s. Clash: `Clash` start (7 s `CustomGameStartDelay`), immunity 1 s, `RespawnType` Custom,
`ShouldRaiseScoreOnDeath` 0, `DoesGameEndOnTimeOut` 0, `DelayBeforeResultScreenDisplay` 5 s with no
win/defeat transition (`ResultScreenManager.cs:491`). Status per mode: §6.

## 2. The box maps (`EXP/Scenes/Maps/BoxFight*.unity`, `data/original/maps/BoxFight*.ron`)

Each scene: one ground box (layer Ground), four `BoxOutside` boxes on layer **NonBuildable** (29) and four
copies on layer **Plane** (15), a `GroundFloor (6)` roof box on NonBuildable, and the visual walls
`GroundFloor (2)`..`(5)` (mesh renderers, **no collider**). The `Map` component's bounds:
BoxFight and BoxFight_Teams x 32.4..57.6, y -1..5.4, Unity z 37.4..57.6; BoxFight_Big ±100, y -2..10.

* **What stops a player: only the ground.** The local player's colliders are re-layered to `OurPlayer`
  (`PlayerController.Start`, `docs/map/player.md` §layers); `Plane` collides only with `Player` (remote
  copies) and `Barrier`, `NonBuildable` not with `OurPlayer` (layer matrix in the map RON). So the walls hold
  nobody; in `IsBoxMode` modes `PlayerBoundaries` clamps the position to the bounds every frame
  (`DEC/PlayerBoundaries.cs:31-39`, ported in `player::move_avatar`), and above or below the bounds' Y a player
  goes back to where it appeared (`:40-55`, `World::boundaries`). Test `every_box_mode_is_on_its_box_map`
  (one static solid per map).
* **Quirks of the original, kept:** BoxFight's Z bounds are its X bounds (37.4..57.6) while its box is
  Unity z 37..53 (BoxFight_Teams' box does fill them): towards Unity +z the clamp lets a player through the visual wall
  and off the ground (it ends at z 56.7), then below -1 back to the spawn. BoxFight_Big's bounds (±100) hold
  nothing: a player walks through its walls and off the 46 m ground. `BoxFight_Custom` and
  `MiniBoxFight_Custom` have `IsBoxMode` 0: no clamp at all on their box maps. Jumping above 5.4 m (10 m on
  Big) sends a player back to its spawn. Tests `the_box_clamp_holds_players_in_box_modes_only`.
* **Spawns** (`Map.InitSpawnPoints` by `SpawnPointsType`; `PlayersManager.GetPlayerSpawnPoint`): BoxFight 2
  single / 8 FFA / 2 team groups of 3; BoxFight_Teams 2 / 10 / 2 groups of 3; BoxFight_Big 2 / 10 / 4 groups of
  4. BoxFight_Teams' `point3` of each team group is far outside the map ((207.5, 2.5, ±…), original data): with
  2 players a team only children 0 and 1 are used, so it is never reached. Spawns are 3.5-5 m above the
  ground; players drop in during the countdown.
* **Building against the walls:** the `NonBuildable` boxes refuse a piece whose slot is within
  `non_buildable_overlap_radius` (1.42 m) of them (`BuildingManager.IsOk`): a wall on the box's edge
  (x 57.5) is refused, one a cell in (52.5) is not; the roof box refuses pieces up there. Test
  `walls_against_the_box_walls`. Not ported: the original's build raycast also hits the `Plane` boxes
  (mask `Plane|Ramp|Floor|Wall|Roof|InvisibleWall`, `docs/map/building.md` §170); the port aims at the
  virtual planes only, which snap to the same grid slots (inferred: the same pieces).
* **No sniper** in the 7 BoxFight modes (`AllowSniper` 0): its slot cannot be chosen by key or wheel
  (`WeaponsController.cs:1558, 1715`) and the HUD hides it (`HudManager.cs:243`). The sniper stays in its slot;
  `World::step` ignores its key and the client's mouse wheel skips it (Task 12; until v0.11.0 `clash.rs` took it
  out of the hands, which left an empty frame on the HUD). Test `box_fights_have_no_sniper`.

## 3. The zone in BoxFight modes

`ZoneCircle.Start` subscribes `StartZoneLifecycle` to `GameStarted` unconditionally (`DEC/ZoneCircle.cs:171-182`);
only `GameManager.StartGame` skips `AddZoneSettingsToRoomProperties` when `IsZoneMode` is 0
(`GameManager.cs:983`), so the BoxFight modes run the scene's zone: R 40 around the box, no wait (T0 0), one
120 s shrink to nothing, 10 % of max health per second, piercing armor. The core does exactly this. In a 90 s
BoxFight the wall reaches the box's far corners after ~67-77 s: a player who stays in a corner (min X, max Z,
14.7 m from the centre) dies to the storm just before the time-out (test
`the_box_zone_closes_on_the_corners_before_the_time_out`). The wall is invisible until it fades in 2 s before
its first shrink (`_isZoneVisibleOnStart` 0, i.e. at once here) (zone family's drawing).

## 4. Clash rounds (`DEC/Justplay/Gameplay/Modes/ClashModeManager.cs`, `crates/sim/src/clash.rs`)

State `World::clash` (`Clash { round, stage, results }`, in snapshots and the hash):

1. **First round.** The match's countdown (7 s) runs as in every mode; players are **frozen** meanwhile
   (`OnPlayerSpawned` → `SetFrozen(IsWaitingToStart)`, :63-66; frozen = no movement, no body turn, no shots
   `WeaponsController.cs:1050`, no builds `BuildingManager.cs:298`; the camera turns), although
   `CanPlayersMoveWhileWaiting` is 1. `GameStarted` → `StartRound` (:177-189): the zone's close time :=
   `GameLength` (90 s; the shrink is the mode's 20 s), everyone unfrozen with immunity (`ImmunityTime` 1 s),
   timer := 90 s.
2. **Round end** when at most one player (teams: one team) is alive (`ShouldRoundEnd`, :68-90), checked
   every step (it only changes on deaths and leaves). `EndRound` (:109-158): +1 to the first living
   controller's team (`AddToTeamScore`) or player (`AddToPlayerScore`); "first" = lowest id **(inferred**:
   `PlayerControllers` enumeration order); nobody alive → nobody scores. The shared `ScoreBased` handler then
   decides (`HasTargetScore`, `ScoreToWin` 2). Otherwise the zone stops (`StopZoneShrinking`: no shrink, no
   damage) and the survivors keep playing for `_delayUntilRespawn` = 3 s (scene value).
3. **Reset** (:146-165): all player builds removed (`KillAllBuildings`), every player respawned
   (`isRespawn`: 100 health, `RespawnStartingArmor` 100, fresh weapons and materials) frozen, with the
   immunity bubble only (`PlayerHealth.cs:150-156`); spawn = solo `SpawnPoints[(PlayerId + Round) % n]`
   (`PlayerId` = Photon actor number = our id + 1, **inferred**), teams `GetPlayerSpawnPoint(true, Round - 1)`
   (group `(team + Round - 1) % 2`, child by place in the team): the teams keep their sides into round 2 and swap
   for round 3. `Round++`, timer := 90 s, the zone back to its scene state (`InitZone`).
4. **Next round** after `GameStartDelay` (7 s): `StartRound` as in 1.
5. **Match end**: `EndGame` without the win/defeat transition; the result screen after 5 s.

Kills never score in the Clash Box modes: `GameScoreManager.ShouldUpdateScore` returns false for
`ShouldRaiseScoreOnDeath` 0 before its Clash branch (`GameScoreManager.cs:158`), and the four have it at 0. Two
Clash modes on the Clash maps have it at 1 (`1v1_Clash_Custom`, `Clash_Custom`): there kills score too and
storm and fall deaths give the point to the first player left (`clash::score_deaths`, Task 12,
`docs/port/modes-clashmaps.md` §2.2). Time-outs do nothing (`DoesGameEndOnTimeOut` 0); the zone ends long rounds
(closing 90-110 s).

Tests: `clash_rounds_reset_and_the_second_round_point_wins` (frozen countdown, round point, zone stop, 3 s,
builds gone, respawns and spawn formula, 7 s, second point ends it, 5 s to the result),
`clash_zone_closes_after_the_game_length_and_a_double_death_scores_nobody` (both die to the storm on the same
tick after 90 + ~15 s: no score, round 2), `clash_teams_swap_spawn_groups_each_reset_after_the_first`.

**Client** (`clash_view.rs`, screen `PauseCanvas/ClashScreen` #8274 without its VS `Container`): the
scoreboard (`ClashModeScoreboard`: "Round n", "Final Round" when `round > ScoreToWin*2-2`, "Match Over"; a
win/lose dot per round from `results`) shown during the first countdown from 1 + 2.5 s in
(`CloseIntroScreen`, `_delayBeforeShowingScoreboardAtStart`), during each reset's wait, and for 3.5 s after
the match ends; the countdown 3, 2, 1 then "GO!" for 1 s (**1:1**, Task 18: `ClashGo.anim` `m_StopTime` 1.0167 at 60 fps, each `ClashCount.anim` tick 1 s; the clips themselves are not converted).
The board shows for 1.84 s after each trigger, the length of its animator (`1v1ClashScoreboard.controller`:
`ScoreboardEnter2` 0.483 s, `ScoreboardIdle` 0.333 s at speed 0.3, `ScoreboardExit2` 0.25 s fading out), so the
countdown digit (white, over the title's place) shows alone, as in the original (Task 12; until v0.11.0 the
board stayed for the whole wait and the white digit was lost on the white title). The new sprites (`score-panel`,
`score-elipse`, `title-shape_0`) need `tools/scripts/ui_assets.py` re-run to land in `ignored/assets/ui/`.
The VS screen (`Container`, Task 12; `ClashUIController.EnterMatch` / `CloseIntroScreen` / `EndMatch`): me and my
teammates on the left, the others on the right (room order), each side's first player drawn by a stage like the
locker's into its `PlayerTexture`, the names on the side's panels (no rank icons without accounts), "Winner!" on
the winning side. It shows from the match's load (only with others in the room) until 1 s into the first
countdown plus the `Exit` clip (0.333 s, `1v1Clash.controller`), and for the 3.5 s of the end clips when the
match ends. Screenshots `ignored/screenshots/task12/step0/clash_box.vs_outro_{a,b}.png` (two clients, the
match played through to its result screen, `clash_box.result_{a,b}.png`). Not drawn: the other team members'
models (one model per side), the animations (the panels slide in), emotes, particles, sounds, the slow motion,
the HUD timer's hide/show between rounds (`hud.rs`, not this family's). The result screen is `matchui.rs`'s (the
original uses `SoloMatchResultScreen` for Clash: Arena family).

## 5. How to play

Server: `cargo run --release -p rusty1v1-server -- --bind 127.0.0.1:9812 --mode 1v1_Clash_Box --bots 1`
(any mode of §1; `--bots` fills the room with scripted players). Client: `target/release/rusty1v1 --assets
<assets> --connect ws://127.0.0.1:9812 --mode 1v1_Clash_Box --name A`. The lobby lists the modes under their
categories (`ui.md` §3); BoxFight_* and Clash Box rooms start when full (`MinPlayers` after 20 s autostart for
the 4-8 player modes).

## 6. Status

| Mode | 1:1 | Inferred | Missing |
|---|---|---|---|
| BoxFight_1v1, _Competitive, BoxFight_Teams_2v2 | rules, map, clamp, zone, no sniper, spawns, time-out | — | rank/trophies (backend) |
| MiniBoxFight_Custom, BoxFight_Custom, BoxFight_Big_Custom | same; 8 solo teams; no clamp where `IsBoxMode` 0 | — | custom-room options (party) |
| BoxFight_Big | same; siphon 50 | — | — |
| 1v1..4v4_Clash_Box | rounds, freeze, scoring, reset, spawn offsets, zone 90+20 s, 5 s result | first living controller = lowest id; actor number = id + 1; scoreboard/GO timings | VS screen, animations, sounds; frozen players are held by `clash.rs` after the step (core input filter wanted, report) |
