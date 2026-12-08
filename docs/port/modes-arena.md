# Arena modes (Task 11, Arena family)

The twelve Standard modes on NormalMap and Custom1v1Map: `1v1` (done in v0.8.0), `1v1_Competitive`, `1v1_Custom`,
`2v2`, `3v3`, `4v4`, `Teams_2v2`, `FFA_Normal`, `FreeForAll`, `Deathmatch_Custom`, `Arena`, `Party`. They run on the
shared match flow (`crates/sim/src/game.rs`, `world.rs`; `docs/port/modes-plan.md` §2); this family adds
Custom1v1Map's pads (`crates/sim/src/arena.rs`), the result boards and the score counters (`crates/client/src/
matchui.rs`, `arena_board.rs`, `arena_hud.rs`), and the tests (`crates/sim/tests/arena.rs`,
`tools/simcli/scenarios/arena_bouncepad.ron`).

Sources: `ignored/decompiled/1v1/` (`DEC/`), the scenes in `EXP/Scenes/Maps/`, `ignored/re/modes/modes_decoded.csv`.
**(inferred)** marks guesses.

## 1. The modes

From `modes_decoded.csv` (all `GameModeType` Standard, `StartInstantly`, start health/armor 100/100, 150
materials, unlimited ammo, immunity 2 s, `RespawnDelay` 0 so 2 s (`MinRespawnTime`), `RespawnType` Unlimited):

| Mode | Win | Teams | Players | Spawns | Length | Respawn | Siphon | Fall dmg | Custom | Map |
|---|---|---|---|---|---|---|---|---|---|---|
| `1v1` | last player | – | 2 | Single | 100 s | no | 30 | no | yes | NormalMap |
| `1v1_Competitive` | last player | – | 2 | Single | 180 s | no | 0 | yes | no (ranked) | NormalMap |
| `2v2` / `3v3` / `4v4` | last team | 2 | 4 / 6 / 8 | Teams | 90 s | no | 0 | yes | no | NormalMap |
| `Teams_2v2` | last team | 2 | 4 | Teams | 600 s | no | 0 | no | no | NormalMap |
| `FFA_Normal` | score | – | 2-8 | FFA | 120 s | yes | 0 | yes | no | NormalMap |
| `FreeForAll` | score, 50 wins | – | 3-4 | FFA | 600 s | yes | 10 | no | no (`IsBoxMode`) | NormalMap |
| `Deathmatch_Custom` | team score | 8 of 1 | 2-8 | FFA | 14400 s | yes | 50 | yes | yes | NormalMap |
| `1v1_Custom` | team score | 8 of 1 | 2-8 | FFA | 14400 s | yes | 200 | no | yes | Custom1v1Map |
| `Arena` | score | – | 2 | Single | 100 s | yes | 50 | yes | no | Custom1v1Map |
| `Party` | none (Undefined) | – | 2-15 | FFA | 14400 s | yes | 0 | no | no (`IsSpecialPartyMode`) | NormalMap |

How to play one: `rusty1v1-server --mode <mode> --bots <n>` and `rusty1v1 --connect ws://<host>:<port> --mode <mode>
--name <name>`, or the lobby's mode choice (`docs/port/ui.md`). The room starts when full, or at `MinPlayers` after
`MaxWaitTimeUntilAutostart` (20 s) (lobby, core).

## 2. Match rules, checked against the original

All in the shared core; this family checked them and plays every mode in `crates/sim/tests/arena.rs`.

* **Last player standing** (`1v1`, `1v1_Competitive`): `LastManStandingWinCondition` (`DEC/LastManStandingWinCondition.cs`):
  on a death or a leave, fewer than 2 players `IsInPlay` ends it; winners the living controllers; time-out
  (`DoesGameEndOnTimeOut`) a tie among the living. 1:1.
* **Last team standing** (`2v2`, `3v3`, `4v4`, `Teams_2v2`): `LastTeamStandingWinCondition` + `TeamGameWinCondition`:
  one team left in play ends it; the winners are *all* members of that team (`PlayerInfos`, the dead included).
  Teams: `TeamUtils.UpdateTeams` (`DEC/Justplay/Utils/TeamUtils.cs`) with every rank 0 (no backend) → join order:
  an odd player out to a random open team, then the first and the last in turn; full at `MaxPlayers / NumberOfTeams`.
  Spawns: `PlayersManager.GetPlayerSpawnPoint` (`DEC/PlayersManager.cs:395-443`): team group `team %
  min(groups, NumberOfTeams)`, child = place in the team by actor number. No friendly fire (classic kit,
  `can_hit_allies` off). Team score +1 per kill (shown nowhere in these modes). 1:1.
* **Score with respawn** (`FFA_Normal`, `FreeForAll`, `Arena`; teams of one: `1v1_Custom`, `Deathmatch_Custom`):
  `ScoreBasedWinCondition` / `TeamScoreBasedWinCondition`: kill +1 to the killer (and its team), suicide 0
  (`GameScoreManager`, scene values `_pointsGainedOnKill` 1, `_pointsLostOnSuicide` 0), clamped at 0, frozen once
  the match is decided. `HasTargetScore` (`FreeForAll`: 50) ends it on the score change; the time-out ends it with
  the unique top score, else a tie of the top scorers; opponents gone (others left) → the controllers win. The dead
  stay in play (Unlimited). Respawn after `max(RespawnDelay, MinRespawnTime)` = 2 s at a random point of the mode's
  spawn set (`GetPlayerSpawnPoint`, `isRespawn`, the player is dead), full health, `RespawnStartingArmor` 100,
  fresh weapons, 2 s immunity. 1:1, except one tick (below).
* **Party**: `WinConditionType` Undefined → `WinConditionManager` makes no handler, so `CheckForGameOver` never
  ends it: not on deaths, leaves or the 4 h time-out. No result screen. 1:1.
* `1v1_Custom` / `Deathmatch_Custom` are custom games with `CanSelectTeamInLobby` (`IsTeams && IsCustomGame &&
  CanSelectTeamsInMode`): in the original the players pick their team in the private room's lobby. Task 12: the
  lobby shows that dropdown (`InPartyPanel/TeamSelectPanel` without the rest of the party panel; "<colour> Team" in
  `PlayerColors.GetPlayerColorByIndex` colour), a click picks the next team, the pick goes with the queue
  (`Hello::team`) and `Match::assign_teams` keeps it (`TeamUtils.UpdateTeams`); a player without a pick (or with a
  team the mode lacks) gets `PartyInfo.GetOpenTeam`, the first team with the fewest players. **Inferred**: no
  private rooms, so whoever queues for the mode plays together, and nothing checks `PartyInfo.AreTeamsValid`
  (at least two teams). Test `custom_team_modes_keep_the_lobby_picks`; screenshot
  `ignored/screenshots/task12/step0/lobby_team_pick.png`.

## 3. Custom1v1Map's pads (`crates/sim/src/arena.rs`)

The scene (`EXP/Scenes/Maps/Custom1v1Map.unity`) has two pads next to the sci-fi ramp:

* `Bouncepad` at (45, 0, 55) (port (45, 0.2, -55)): BoxCollider 2.25 × 0.5 × 2.25, `BouncePad` (&45156) with
  `_bounceForce` 2000, `_additionalYForce` 0, `_usingNormalDirection` 0, `_bounceDirection` (0, 1, 0). On a player's
  `OnCollisionEnter`: `AddForce(dir.normalized * 2000 + up * 0, Impulse)` on the 40 kg body = **+50 m/s up**
  (`DEC/BouncePad.cs:35-64`), ~63 m high with the port's gravity. A landing back on the pad measures the fall
  from where the player left the ground (`HandleFalling`), so no fall damage. 1:1 numbers.
* `DeleteBuildingsButton` at (45, 0, 50): same box, `TriggerEventOnCollision` (&41430, `DEC/TriggerEventOnCollision.cs`)
  → `BuildingNetworkController.KillAllBuildings(false)` (`DEC/BuildingNetworkController.cs:198-217`): every
  build that is not a scene building dies (there are none on this map).
* **(inferred)** contact: the sim keeps no contact state, so the bounce fires when a living player's capsule
  touches the pad (2 cm slop) while not moving up (stands for `OnCollisionEnter` and the pad's 0.1 s cooldown),
  and the button clears the builds whenever a player touches it and there are builds (standing on it clears a new
  build at once; the original only on the next contact).
* The two other trigger boxes are `Sci_fi_ramp/.../NoBuildCollider` (layer Ground, tag Untagged, no script). They
  block nothing here: `BuildingUtils.IsBuildingPositionOverlapsNonBuildableArea` looks for layer `NonBuildable`,
  `BuildingManager.IsOk` for tag `Ground`. Whether `GetCollidingNeighbors` (`physicalLayerMask`, set at run time)
  counts them as support for a build is open (building core).
* The bounce pad's and the button's `Animator` "Bounce" trigger and sound: not drawn (client, missing).

## 4. Client

* **Result screens** (`matchui.rs`, `arena_board.rs`): `ResultScreenManager.GetResultScreenType`:
  `UseSoloMatchResultScreen` → Solo; `MaxPlayers == 2` → the 1v1 board; teams of at most 4, not custom → the team
  board; else the default board.
  * 1v1 board (`1v1`, `Arena`) and default board (`FFA_Normal`, `FreeForAll`, `Deathmatch_Custom`, `1v1_Custom`,
    16 rows): `FFALeaderboardManager`: score modes sorted by `GetPlayersSortedByTeamsAndScore(winners)`, the others
    winners first; `PlayerLeaderboardItem`: name, `(score/deaths)`, winner / tie badge, name colour
    `PlayerColors.GetColor(UI)`: the local player Blue, the others by room order (Red with two players), team
    modes and custom-colour modes by team. 1:1 (death-time order: winners then join order, **inferred**).
  * Team board (`2v2`, `3v3`, `4v4`, `Teams_2v2`): `TeamsLeaderboardManager`: teams in order of their first player,
    `TeamLeaderboardItem`: header in the team's UI colour (my team Blue, the other Red,
    `GetTeamColorIndex`), "Blue Team" / "Red Team", winner / tie by the result of its first player, then its players.
  * `1v1_Competitive` uses `SoloEndGameResults` (`SoloMatchResultScreen.DisplayResults`, Task 12; the Battle Royale
    modes use it too, `BotsPracticeEndGameResults` for the bots practice modes): the mode's card name, the result
    ("Victory!" / "Defeat" / "Time's Up!") with at most two players, else the placement ("You are #n", "Your team
    is #n", "No Placement" for a team leaver; `MatchResultInfo.GetPlayerPlacement`: score order, or death times
    the client keeps from the `Killed` events, the living first), eliminations with `ShouldGainTrophiesForKills`
    (mine and my team's), Play Again and Exit, and the player's own skin drawn by the locker's stage into
    `PlayerTexture`. **Missing**: the victory/defeat emotes (not baked: the model idles), the win rays and
    particles, and the backend panels (rank road, loot box, battle pass, XP events, challenges, play again as a
    team), left out of `ui.ron`. Screenshot `ignored/screenshots/task12/step0/solo_1v1_competitive.{a,b}.png`.
  * A `ui.ron` without the team and default boards falls back to the 1v1 board (§6).
* **Score counters** (`arena_hud.rs`), from NormalMap's `MainCanvas`:
  * `TeamScoreCounter` (`Counters/SafeArea/TeamsCanvas`): one box per team in the room, mine first, tinted
    `GetTeamColor(team)`, the team score; shown from `GameStarted` when `ShouldDisplayTeamScoreboard` (teams and
    score based, or teams with non-elimination respawn and not Clash): `1v1_Custom`, `Deathmatch_Custom` here
    (and every other mode that meets the rule). The score is a legacy `Text` that `ui.ron` does not convert; the
    port gives it white italic text in the UI's fallback font **(inferred font)**.
  * `ScoreboardUIManager` (`PlayerScoreboard`): the player list, top right, with `CanSeePlayerList` and without
    stats (`ShouldUpdateProgressAndStats` false): `1v1`, `1v1_Custom`, `Deathmatch_Custom`, `Party`. Sorted by
    team and score, names in `GetPlayerColor` (player colours), score shown with `ShowPlayerScore` (teams or
    score based), "(Guest)" as the rank (no accounts), a player out of the game hidden (`IsPlayerInGame`).
    `IsPlayerCustomColor` modes (`1v1_Custom`, `Deathmatch_Custom`, `Party`) use each player's colour from the
    pause menu's colour settings in the original: **missing**, the team's colour (Red for `Party`) stands in.
* "You were eliminated by": the killer's name in `PlayerColors.GetPlayerColor(killer)` (was a fixed red), and it
  goes away when I respawn during the match (`ResultScreenManager.OnPlayerSpawned` → `HideAllResultsScreens`).
* Win counting: `matchui::counts` (`ShouldUpdateProgressAndStats`): not custom, not Undefined. Counted:
  `1v1_Competitive`, `2v2`, `3v3`, `4v4`, `Teams_2v2`, `FFA_Normal`, `FreeForAll`, `Arena`; not counted: `1v1`,
  `1v1_Custom`, `Deathmatch_Custom` (custom), `Party` (Undefined).
* Party's host button (Task 12): the pause menu's "Destroy All Buildings" (`PartyIngameSettings`, a legacy `Text`
  given the UI's fallback font, inferred) shows only for `ActorNumber` 1 (our first player, inferred) in an
  `IsSpecialPartyMode` mode; a press is `PlayerInput::clear_builds`, and the sim kills every build for everyone (the
  host is the master client: `Building.DieOnlyMe` → `KillBuilding`, `Building.cs:317-325`). Test
  `the_party_host_destroys_all_buildings`.
* Not done here: the match timer (`TimerCounter`), team colours on the 3D players (`PlayerColors.GetPlayerColor` on
  the character; character drawing is not this family's), the report button.

## 5. Tests

`cargo test -p rusty1v1-sim --test arena`: each mode played with N players through `World` (kills by shooting),
the outcome checked and every scenario run twice for the same `state_hash`: `1v1_Competitive` (2), `2v2`/`3v3`/`4v4`/
`Teams_2v2` (full rooms: team spawns, no friendly fire, team wipe → the whole team wins), `FFA_Normal`/`FreeForAll`/
`Deathmatch_Custom` (3), `1v1_Custom`/`Arena` (2) (kill +1, respawn after 2 s with full health and immunity,
time-out → unique top score), ties on time-out, `FreeForAll`'s target score, leavers, `Party` (never ends), the
bounce pad (+50 m/s, apex > 50 m) and the delete button. `simcli scenario tools/simcli/scenarios/arena_bouncepad.ron`:
one player on Custom1v1Map dropped on the pad (hash `37c6ec3a74a5dfb3`). Client: `arena_board` (board per mode,
colours, row order), `arena_hud` (which modes show the counters), `matchui` (rows, team groups).

## 6. Needs from the core (not made here)

1. **Respawn one tick early** (`crates/sim/src/world.rs`, `World::step`): the avatar loop runs `tick_respawn` for a
   dead avatar after the lower ids have acted, so a player killed by a lower id loses a tick of its timer in the
   step it died: respawn after 39 steps (1.95 s) instead of 40 (`max(RespawnDelay, 2 s)`). Fix: skip `tick_respawn`
   for avatars that died in this step (or tick the dead before anyone acts). Pinned by the ignored test
   `respawn_takes_exactly_two_seconds_whoever_kills`. Changes the hash of matches with respawns only.
2. **`ui.ron`** (`tools/datagen/src/ui.rs`, `SCREENS`): the `results` screen leaves out `DefaultLeaderboardResults`
   #1589 and `TeamLeaderboardResults` #9589; keep them (exclusions `&[11451, 5134, 6690, 7488, 7672, 8970]`), and add
   `("team_scores", "NormalMap", 1621, &[])` and `("scoreboard", "NormalMap", 6355, &[])`, then regenerate. Without
   it the client shows the 1v1 board for every mode and no counters.
3. Custom-room team selection for `1v1_Custom` / `Deathmatch_Custom` (`CanSelectTeamInLobby`; lobby, wave 2).
4. `rusty1v1_protocol::bot` shooters aim at the nearest human whatever its team, so in team modes they waste
   their shots on teammates (no friendly fire) and `--bots` team matches mostly time out.
