# LOL Ball and DogTags (Task 12, family `ball`)

Four modes on the three LOL Ball scenes: `LOLBall`, `LOLBall_Custom` (LOLBall_Arena); `TeamDogTags`,
`TeamDogTags_Custom` (LOLBall_Western or LOLBall_City, weight 1 each). They run on the shared match flow
(`crates/sim/src/game.rs`, `world.rs`, `items.rs`; `docs/port/modes-plan.md` §4a); this family adds the field
ball, the goals, the dog tags' scoring and the scenes' bounce pads (`crates/sim/src/ball.rs`), what the client
shows of them (`crates/client/src/ball_view.rs`) and the tests (`crates/sim/tests/ball.rs`, `dogtags.rs`).

Sources: `ignored/decompiled/1v1/` (`DEC/`: `Justplay/Gameplay/LOLBall/*.cs`, `Justplay/Gameplay/Modes/
DogTagsModeManager.cs`, `DogTagPickup.cs`, `DogTagsUIManager.cs`, `GameScoreManager.cs`, `BouncePad.cs`,
`PlayerController.cs`), the scenes `EXP/Scenes/Maps/LOL_Ball/*.unity`, the prefabs `EXP/GameObject/
LOLBallHandBall.prefab` and `DogTagPickupable.prefab`, `ignored/re/modes/modes_decoded.csv` and
`scene_components/LOL_Ball__*.jsonl`. **(inferred)** marks guesses.

## 1. The modes

From `modes_decoded.csv` (all `IsTeams` with 2 teams, `ScoreBased` with a target, `SpawnPointsType` Teams,
`StartInstantly`, immunity 3 s, `IsBoxMode`, 240 s, `DoesGameEndOnTimeOut`, kill +1 to the killer only):

| Mode | `GameModeType` | Target | Players | Respawn | Armor | Materials | Map |
|---|---|---|---|---|---|---|---|
| `LOLBall` | LOLBall | 3 goals | 6 | 7 s | 0 | 100 (limited) | LOLBall_Arena |
| `LOLBall_Custom` | LOLBall | 3 goals | 2-8 (custom, teams picked in the lobby) | 7 s | 0 | 100 | LOLBall_Arena |
| `TeamDogTags` | DogTags | 20 tags | 4-8 | 5 s | 100 | 150 (unlimited) | Western / City |
| `TeamDogTags_Custom` | DogTags | 20 tags | 2-8 (custom) | 5 s | 100 | 150 | Western / City |

Kills give the killer +1 player score but no team score (`GameScoreManager.UpdateScoreOnPlayerDeath`,
`GameScoreManager.cs:149`; the core's `Match::on_death`). The team score comes only from goals and tags through
`AddToTeamScore(team, 1, scorer)` (`GameScoreManager.cs:95-106`), which also keeps the scorer's `ObjectiveScore`
(+1, or -1 for an own goal; `State::objective`, the result board's objective column) and is a no-op once the match
is decided. `TeamScoreChanged` → `CheckForGameOver`: the first team at the target wins (`TeamScoreBasedWinCondition`).

## 2. LOL Ball (`sim::ball`, LOL Ball part)

The original's ball is a Photon-owned `Rigidbody` simulated and scored by the client that owns it (`modes.md` §7.1).
Here it is a server entity in `World::ball` (`ball::State::ball`), hashed and sent in the snapshot; every rule runs
in `after_step` on the server and in the clients' prediction alike.

**The field ball** (`LOLBallFieldBall`, scene `LOLBall_Arena.unity` &38364 and its `Rigidbody` &17681, colliders
&18916/&18915, `PhysicMaterial/LOLBall.physicMaterial`, `ProjectSettings/DynamicsManager.asset`):

| Value | Original | Port |
|---|---|---|
| Start | Transform &13268 (75, 7.31, 60), static (`isKinematic`) until taken | `START` (75, 7.31, -60) (z mirrored) |
| Collider | sphere 0.25; trigger `PlayerDetection` 0.5 | `RADIUS`, `DETECTION_RADIUS` |
| Mass, drag | 1, 1.5 | gravity 9.81 then `v *= 1 - dt * drag` (PhysX damping) |
| Bounce | bounciness 0.8 (combine max), bounce threshold 2 m/s | the same, on the map's solids and the builds |
| Bonus gravity | (0, -10, 0) when `_timeSinceGrounded >= 1` and falling (`HandleBonusGravity`) | the same |
| Grounded | ground ray from the centre ≤ `_groundDistance` 0.3 (`HandleShadow`) | the same; no ground under it counts as grounded, as in the original (`hitInfo.distance` stays 0) |
| Map bounds | out of `Map.MapBounds` after `_boundsCheckGracePeriod` 1.5 s → back to the start, still loose (`ResetBallPosition`) | the same |
| Pick-up | `OnTriggerEnter` of a living player, `CanScore`, not its last holder within `_delayBeforeCanPickUp` 0.7 s | the same, on a new contact only (`touching`); the first request wins: the lowest id |

**Holding** (`LOLBallManager.AddBallToPlayer` :453-477): the ball hides (the original moves it to (0, -400, 0)), the
holder becomes its owner (`_ballOwnerID`), gets the hand ball (`lol.1v1.weapons.lolball`) as the held weapon, cannot
build or use abilities. **Deliberate difference**: the core's kit has no `lolball` and the sim cannot switch the
held weapon from a family module, so the holder keeps the hotbar, building mode is left at once and the guns'
triggers stay blocked (cooldowns held) until the ball goes; the trigger throws the ball once the hand ball's
`equip_delay` 0.3 s is over (`WeaponModel` fires on a press). The client shows the holder's guns, not a ball in hand.

**The throw** (`LOLBallHandBall.ExecuteAttack` :186-200, prefab `_throwForce` 40, `_upOffset` 0.5, `_forwardOffset`
0.25): from the fire origin (the sim's muzzle point) + 0.5 up + 0.25 along the aim, an impulse of 40 towards the
aim point (the crosshair ray's hit, range 800), so 40 m/s on the 1 kg ball. The spin (`_spinForce` 500, capped at
7 rad/s by `m_DefaultMaxAngularSpeed`) only turns the mesh and is not ported **(inferred: no friction or spin
on bounces)**. The 0.2 s throw channel (`ChannelAbility(_throwDelay)`) is not ported.

**Drops**: death (`OnPlayerDied` :277-283) or leaving (`OnPlayerDisabled` :285-288) drops it at the body's centre
(`PlayerController.CenterPosition` = feet + `MainCollider.height * 0.5`, `PlayerController.cs:227, 362`) with no
force.

**Goals** (`LOLBallGoal`, scene &19xxx: `_goalTeam` 0 at Unity (75, 21, 105), 1 at (75, 21, 15); `_delayUntilGoal`
0.325): the triggers are the extracted boxes `LOLBallGoal[ (1)]/BallColliders/*` (the ball) and `/PlayerColliders/*`
(players): four planks forming the hoop's disc (radius 3 m, centre y 26.83). `ShouldTriggerGoal`
(`LOLBallGoal.cs:95-102`): the ball, or the player who owns the ball, enters, while `CanScore`. Then `TryToScore`
waits 0.325 s (7 steps), called off if anyone picks the ball up meanwhile (`OnBallPickedUp` :134-146); `GoalMade`
once per round (`_goalWasMade`) gives +1 to the *other* team than `_goalTeam` (own goals count, with -1 objective),
accepted only if the sender still owns the ball (`GoalMadeRPC`, `LOLBallManager.cs:414-438`). Held balls drop, the
ball hides (`HideBall`), and `_timeUntilResetRound` 4 s later (counted while `InProgress`) `ResetRound` puts it back
static at the start with scoring on (:479-484). The match start (`GameStarted`) runs `ResetRound` too.

Note, 1:1: the owner stays the last holder after a throw and after a round reset, so the last holder walking or
flying into the rival hoop's `PlayerColliders` scores without the ball (`ShouldTriggerGoal` checks the ownership,
not the holding). The hoop is 6.3 m over the floor in front of it and the goal areas are `NoBuildsZone`s, so it
takes a bounce pad. The original's linecast every 3rd physics step (`_raycastFrameCheckInterval`) is covered by
testing the ball's sphere against the planks on every sub-step (0.2 m), which catches at least what it catches.

**Ball owner before the first pick-up**: in the original the scene ball belongs to the master client, so the
master's own player could score by entering a hoop before anyone took the ball. The server has no master player:
nobody owns it until the first pick-up **(deliberate difference)**.

**Bounce pads** (`BouncePad.cs:35-64`): LOLBall_Arena has six (&39188-&39193): `Bouncepad_hex (4)` and `(8)` in the
centre pit throw 800 up (20 m/s on the 40 kg body; the only way out of the 7 m deep pit besides building), the four
corner pads 3000 along the field and 800 up. They are box colliders of the extracted map, found by path. As
`sim::arena`'s pads, a pad fires when a body touches it while not moving up **(inferred: the sim keeps no contact
state)**. `sim::arena` only knows Custom1v1Map's `/Bouncepad`, so these live here.

## 3. DogTags (`sim::ball`, DogTags part)

* `DogTagsModeManager.OnPlayerDied` (:238-244): every death (`SimEvent::Killed`) drops a tag at the body's centre,
  tossed up at 3 m/s (`DOG_TAG_UP_FORCE`), through the core's `items::spawn(PickupKind::DogTag { dropper, team })`
  (pick-up delay 0.5 s, by touch).
* `DogTagPickup.OnPickUpEffect` (:279-294): in team modes, a tag of another team scores +1 for the taker's team
  (`AddToTeamScore`, objective +1); an allied tag (the own one too) is only taken away (denial). Without teams a tag
  not one's own would score for the player (no such mode here). `SimEvent::TagCollected { player, scored }` tells
  the client which.
* LOLBall_City's twelve parasols are bounce pads with `_usingNormalDirection` (600 / 1000 / 1150, &42340-&42376):
  the impulse goes along the contact normal, away from the canopy **(inferred sign: Unity's contact normal is
  negated there)**. LOLBall_Western has none.
* `LOLBallManager` and the field ball are off in DogTags (`LOLBallManager.Start` disables itself unless
  `GameModeType == LOLBall`): `State::ball` is `None`.

## 4. Client (`crates/client/src/ball_view.rs`)

* The loose ball: a sphere (radius 0.30: the `Mesh` child's 1.5 scale x `Neon_Ball`'s bounds extent 0.2004, **1:1**
  since Task 18, was 0.375 inferred; orange,
  **inferred**: the ball's mesh, trail and shadow are not converted); hidden while held or after a goal.
* `_indicator`: a yellow cone over the ball, or over the holder's head while held (`LateUpdate`) **(inferred
  shape and colour)**. It follows the sim's position of the holder (remote players are drawn a little behind).
* Messages, through the HUD's toast (one line at a time; the rich-text colours are dropped): `LOLBallUIManager`
  (NormalMap.unity &83439): "Grab the ball and take it to the rival's goal post!" (start, 15 s), "Ball has been
  reset." (3 s), "You have the ball! / <name> has the ball! ..." (until it changes hands), "Oh no! Our team dropped the
  ball!" / "Nice! The rival team dropped the ball!" (death drops, 3 s), "<name> scored a goal!" / "an own goal!"
  (3 s), "60 / 30 / 15 Seconds Remaining" (3 s); `DogTagsUIManager`: "Eliminate enemies and pick up their Tags" at
  the start, "Ally Tag saved!" / "Enemy Tag collected! +1" for the own pick-ups (2.5 s).
* The team boxes (`team_scores`, the Arena family's `arena_hud.rs`) already count the team scores in both modes
  (`ShouldDisplayTeamScoreboard`: teams and score-based); this family shows their header `FirstTeamToScoreBackground`
  with "Score 3 points to win" / "Collect 20 Tags to win" (`UpdateScoreText`).
* Tags are drawn by the core's `items_view.rs` (plain white cards); the original's allied/enemy tag models are not.
* Result screens: these modes have `UseSoloMatchResultScreen`; the board is the core's / Arena family's.

## 5. How to play

The menus do not offer these modes yet (`menu::PLAYABLE` is Part D's); connect straight to a server:

```sh
target/release/rusty1v1-server --bind 127.0.0.1:9814 --mode LOLBall --bots 5        # 3 v 3
target/release/rusty1v1-server --bind 127.0.0.1:9814 --mode TeamDogTags --bots 7    # 4 v 4
target/release/rusty1v1 --connect ws://127.0.0.1:9814 --mode LOLBall --name You
```

or `LOLBall_Custom` / `TeamDogTags_Custom` with `--bots 1`. A room starts when full, or at `MinPlayers` after 20 s
(15 s for LOL Ball) without you: start the client first if it loads slowly. Walk into the ball to take it, click to
throw it at the rival hoop (the one away from your spawn); the pads in the centre pit lift you out. In DogTags,
kill and walk over the tags.

The server's scripted players (`--bots`, `rusty1v1_protocol::bot`) know nothing of the ball or the tags. For tests
and screenshots `sim::ball` has two scripted helpers: `striker` (takes the loose ball, a fixed route out of
LOLBall_Arena's pit, throws from 10 m in front of the rival hoop: a shortcut, not a path finder) and `tag_hunter`
(walks onto the nearest enemy tag within 20 m). Hooking them into `Bot::input` is a request to the core (§8); the
screenshots below were taken with that hook applied locally and not committed.

## 6. Tests

`crates/sim/tests/ball.rs` (15): the modes' values, scoring from the start, pick-up and the holder's lock, the throw's
impulse, the 0.7 s pick-up wait, death drops, a throw through the hoop (+1 to the other team, hidden ball, reset
after exactly 4 s), own goals, the 0.325 s wait and its cancellation, carrying in, out of bounds, bouncing to rest,
the pads, the scripted striker on both ends, and the deterministic scenario: three goals win `LOLBall` (6 players)
and `LOLBall_Custom` (2), each run twice for the same `state_hash`. `crates/sim/tests/dogtags.rs` (7): the modes'
values and scene pool, a tag on death (no team score for the kill), enemy tags score and allied ones are only saved,
the parasols, the tag hunter, and the scenarios: 20 tags win `TeamDogTags` (8 players), 4 tags in
`TeamDogTags_Custom` (a 1 v 1 to 20 takes too long here), each twice. The 14 simcli scenario hashes are unchanged.

## 7. Screenshots (`ignored/screenshots/task12/ball/`, Xvfb + lavapipe, online against the server)

* `lc2_0140.png`: LOLBall_Custom, "bot1 has the ball! Protect our goal post", the indicator over the holder, the
  header "Score 3 points to win", team boxes 0 / 0, the rival hoop in front.
* `lc2_0300.png` / `lc_0100.png`: "bot1 scored a goal!", team boxes 0 / 1.
* `lc_1000.png`: the loose ball (orange) and its indicator after a missed throw.
* `lc2_4950.png`: the result screen "LOL Ball / Defeat" (`UseSoloMatchResultScreen`).
* `dt_0060.png`, `dt_0180.png`, `dt_0660.png`, `dt_0780.png`: TeamDogTags on LOLBall_Western, "Collect 20 Tags to
  win", team boxes 0 / 2 → 4 → 13 → 16 as the bots collect tags, the kill feed, "You died. Respawning...".
* `dt_1020.png` and later: the result screen "Team Dog Tags / Your team is #2".

Seen: the remote holder's indicator and name label are drawn at the sim's latest position while its character
is drawn a little behind (`lc2_0140`); the map art of LOLBall_Arena partly renders black (map art, not this
family's).

## 8. Status, differences, needs from the core

| Mode | Status |
|---|---|
| `LOLBall` | playable online (`--connect`); ball, goals, rounds, pads, win/time-out 1:1 except the items below |
| `LOLBall_Custom` | same |
| `TeamDogTags` | playable online; tags and scoring 1:1; City's parasols ported |
| `TeamDogTags_Custom` | same |

**(inferred)** / deliberate differences: the held ball is not a hotbar weapon (§2); no spin or friction on the ball;
the pads fire on a touch while not moving up; the parasols' sign; the ball's and indicator's look; the scene ball
has no owner before the first pick-up; ties between simultaneous pick-ups go to the lowest id; the toast shows one
message at a time without the rich-text colours.

**Pickup spawners (Task 13)**: LOLBall_Arena's 18 `PickupableSpawner`s (City and Western have none) are in
`maps/LOLBall_Arena.ron` `pickup_spawners` (datagen `map::pickup_spawners`: the scene YAML's spawners, script
fileID 1516420007, their `_pickupablePosition`, `_respawnTime` 30 and the prefab's `RestorativePickup`
percentages): 8 `HealthPickupable` (75 % health), 2 `ArmorPickupable` (75 % armor), 4
`BuildingMaterialPickupable`, 4 `WeaponLevelBoosterPickupable`. `ball::spawners` (`DEC/PickupableSpawner.cs`): every
pickup out at the match start (the original's `Start`, at scene load **(inferred: the port has no pickups before
the match)**), floating where it was put (`ToggleGravity(false)`), taken on touch within 2 m after 0.5 s (the
prefabs' `_pickupDetectionCollider` and `_pickupDelay`), again 30 s after it was taken. The packs are the core's new
`PickupKind::Restorative` (`RestorativePickup.OnPickUpEffect`: each part only below its max,
`RoundToInt(max × pct / 100)`, clamped; a full player leaves it). The power core is the core's `PowerCube` (+1
level; the ultimate charge is not ported). **1:1 quirk, from the code (not seen running)**: a spawned materials
pickup gives 0 materials: the spawner's instantiation data has two items and `BuildingMaterialPickup` reads its
amount only from a third (`BuildingMaterialPickup.cs:44-51`), `LoadDefaultData` (the prefab's 100) runs only without
instantiation data (`Pickupable.cs:104-118`); a pooled object that a death drop had filled before would give that
amount instead (not modelled). Client: `items_view.rs` draws the packs as green / blue boxes **(inferred look)**.
Test: `sim/tests/ball.rs` `the_arenas_spawners_put_out_packs_and_bring_them_back_after_30_s` (counts by kind, a
hurt player healed 10 → 85, a full one leaves its pack, back after exactly 600 ticks at the same spot, the same
seed gives the same state hash). Screenshot: `ignored/screenshots/task13/bots/lolball_pickups.png` (LOLBall_Custom
online, the camera held above the field: the scene's spawner pads, each with its pickup: green health packs, blue
armor packs, light-blue power cores).

**Missing**: The DogTags tag icons inside the team boxes (`TeamsList/Team/DogTags`, driven by
`DogTagsUIManager`'s animator), the goal/score animations, the allied/enemy tag models, the hold/throw animations
and sounds.

**Needs from the core** (not made here):
1. `world.rs`: the hand ball as the held weapon: put `lol.1v1.weapons.lolball` in `Config::kit` for `GameModeType::
   LOLBall`, and let `ball.rs` switch the holder to it and lock building/editing/slots (`CanChangeState = false`,
   `PlayerBuildingManager.enabled = false`, `EditCanvas` off); today `ball::hold` leaves build mode and blocks the
   guns' triggers after the fact, and an edit or a placement in the very step of entering build mode still goes
   through.
2. `items.rs`: the dog tag's detection sphere is 1 m (centre 0.5 up), not the 2 m of the other pickups
   (`DogTagPickupable.prefab` `_pickupDetectionCollider` &135472185465350827 `m_Radius` 1); a
   `PickupKind::Restorative { health, armor }` (75 %) for the Arena's spawners: done in Task 13.
3. `menu.rs` (`PLAYABLE`): add `LOLBall`, `LOLBall_Custom`, `TeamDogTags`, `TeamDogTags_Custom`.
4. `protocol/bot.rs` `Bot::input`: after `SETTLE`, `if let Some(i) = ball::striker(world, me).or_else(||
   ball::tag_hunter(world, me)) { return i; }` so `--bots` play these modes.
5. `game.rs` `assign_teams` (`TeamUtils`): with `MaxPlayers` 8 a room of 4-7 fills team A to 4 first, so a
   4-player `TeamDogTags` room is one team and ends at once; check against `TeamUtils.UpdateTeams`.
6. `arena.rs` only knows Custom1v1Map's `/Bouncepad`; LOL Ball's pads live in `ball.rs` (§2): fine as is, noted
   so nobody adds them twice.
