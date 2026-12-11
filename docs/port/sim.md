# `rusty1v1-sim`: the authoritative rules (Task 03, feel pass Task 05, match flow Task 08 and 10, modes Task 11 and 12)

Engine-free Rust crate (`crates/sim`) holding every rule Practice needs: movement and collision,
the camera and aiming, health/armor/respawn, the classic-kit weapons (and the loadout kit),
dummies, building, edits and doors, map boundaries. The Bevy client
(Task 04+) and the dedicated server (Task 09) both run it; offline modes run it in-process.
Numbers come from the data pack (`data/original/*.ron`, [datapack.md](datapack.md)); rules cite
`docs/map/*`. Guesses are marked **(inferred)**.

## Rules of the crate

- No Bevy, no I/O, no threads, no wall clock, no global state. Dependencies: `rusty1v1-data`, `libm`,
  `glam`, `serde` (derive only, for inputs/events).
- Randomness only from `rng::Rng` (SplitMix64) owned by the `World`, seeded by `World::new`.
- f32 throughout (the original is f32 too). No `target-cpu=native`, no SIMD-specific code.
- Same data + mode + seed + inputs ⇒ same events and the same `World::state_hash()`
  (FNV-1a over all mutable state). Tested by `tests/determinism.rs` (2 players, 3000 random ticks).
- The same on every platform: trigonometry comes from the `libm` crate (`math.rs`, and glam's
  `libm` feature), because glibc and the browser's wasm differ in the last bit for about 2.5 % of
  angles (measured 2026-12-07) and a web client must predict exactly what a native server computes.
  Since v0.7.0; it changed the `camera_aim` and `dummies` hashes (same events to the centimetre).

## Model

| Piece | What |
|---|---|
| `World::new(&DataPack, mode, seed)` | Copies what it needs into `Config` (player and camera params, the `ModeInfo`, map layout, building file, the starting weapons), places the map's dummies in offline modes only (they are AimTrainer targets borrowed for Practice, `brainstorm.md` §1.9; since Task 06). Players join with `add_player` (single spawn points in join order) and leave with `remove_player` (dead for good, id not reused). |
| `World::state()` / `set_state()` | `WorldState`: every piece of mutable state (what `state_hash` covers), serde-serializable; what a server sends and a client restores (piece colliders are rebuilt). Restoring changes nothing: `tests/determinism.rs`. |
| `World::step(&[PlayerInput]) -> Vec<SimEvent>` | One fixed step of `Config::dt` = **0.05 s** (Unity `Fixed Timestep`, `player.md` §2, §14). |
| Queries for clients (Task 04) | `World::placement` (where a piece would go and why not), `World::edit_target`, `World::in_edit_range`, `World::camera` / `camera_at` (also for poses between ticks), `shot_ray`, `view_ray`, `aim_point`, `look_to`, `piece_shape`, `building::tiles`. Read-only; the rules run the same code. |
| `script::{Scenario, Script}` | The scenario format and its driver, shared by `simcli` and the client's `--script`. `loadouts: true` starts with the loadout kit (pickaxe, 9mm Pistol, SCAR). |
| `EntityId` (`u32`) | Avatar index: dummies first, then players. `PieceId` (`u32`) increases, never reused. No ECS. |
| `PlayerInput` | Per player, per tick: move x/y, look yaw/pitch (radians; Bevy convention, 0 faces -Z), jump, crouch (toggle), fire (held), aim (held), reload, hotbar slot, build-piece hotkey, place (held), rotate (ramps), interact (doors), edit (final tile mask). No sprint/walk key: sprint is always on (`player.md` §0.5). Missing input = stand still, same look. |
| `SimEvent` | Spawned, Respawned, LeftBoundaries{to}, Jumped, Landed{drop}, CrouchChanged, ImmunityEnded, WeaponSwitched, ShotFired{origin, dir}, Hit{target, distance, shots, headshots, damage}, Damaged{health/armor lost, cause}, Killed{killer, headshot}, ReloadStarted, Reloaded, BuildModeChanged, PieceBuilt, BuildRejected{reason}, PieceDamaged, PieceEdited, EditRejected, DoorToggled{angle}, PieceRemoved{Destroyed/Collapsed}; the match flow's WaitingForPlayers, RoundCountdown, RoundStarted, RoundEnded, ResultScreen (Task 08; RematchAsked until v0.9.0). Emitted in a fixed order. |
| `game::Match` | The match flow of online last-player-standing modes ("Match flow" below); `World::game`, `None` in other modes. |
| Order inside a step | Collapse timers; then each avatar in id order: respawn countdown if dead; immunity countdown; (players) look → camera zoom, recoil and shake → build/combat state → slot → movement (+ doors walked into, fall damage) → interact → edit → place or weapons (reload progress, aim, trigger). Then the map boundaries for every living avatar. |
| Timers | Respawn, immunity, reload, jump hold and collapse run on whole ticks (`ticks(s) = round(s / dt)`); the fire-rate cooldown is f32 seconds with the remainder carried, so the average rate equals the RPM. |

## What each module ports

| Module | Ports | From |
|---|---|---|
| `camera.rs` | The third-person rig `pivot + normalize(-fwd + rightOffset * right) * distance` (2.52 m behind, 0.50 m right of the pivot), view axis = look; collision pull-in (4 rays to the near-plane corners, nearest hit − 0.1 m; builds, map, other players); aim down sights (hold, at least the 0.25 s short press, not while reloading or building; zoom lerp to the weapon's distance/right offset/FOV in `zoom_duration`, back in 0.5 s); recoil (view offset, moves the aim) and camera shake (moves the camera) | `player.md` §4; `vThirdPersonCamera.cs:249-258, 339-446`, `CameraManager.cs:200-215, 311-`, `WeaponsController.cs:1640-1780`, `WeaponModel.cs:350-370` |
| `player.rs` | Speed tiers 6 / 4.5 / 2.0 m/s (sprint forced on, crouch = running tier, walk only below a 0.5 tier factor), weapon `BonusMoveSpeedMultiplier` (pickaxe x1.25 = 7.5 m/s), ground lerp `20*dt`, jump 5.5 m/s held 0.2 s (4 ticks), gravity -9.81 + extra -10 (x2 in the near-ground band), air control `Lerp(v, dir*4, airTime*0.15)` with input clamp 1.5, grounded hysteresis 0.08 / 0.2 / 0.5 m, slope limit 45°, crouch/legs collider, fall start Y, `ApplyHit` (armor first, pierce, clamp), heal overshoot to armor, eye height 1.5 (crouched 1.0), hitboxes, the box modes' clamp into the map | `player.md` §3.1–3.4, §4, §6.1; `vThirdPersonMotor.ControlSpeed/AirControl/ControlJumpBehaviour`, `vThirdPersonAnimator.cs:130-160` |
| `collide.rs` | Oriented boxes and triangle meshes (`Solid`): sphere push-out (meshes: one-sided, from the nearest triangle), ray vs box/mesh/sphere/capsule, box-overlap test | (engine replacement) |
| `combat.rs` | Level-1 stats, `60/RPM` fire interval, falloff `max(0, 1 - |clamp(d,0,Min) - Max| / (Range - Max))`, `CalculateHitResult` (headshot multiplier per pellet, `< 1 → ceil`, else round half to even), pickaxe `(maxHP + maxArmor) * 10 %`, building damage flat per pellet, spread offset `uniform(±n)` per axis with `n = (aiming ? AimingSpread : DefaultSpread) * (1 + ratio * IncreasePerShot)`, the hybrid pistol's aimed stats, start ammo `ceil(MaxAmmoCapacity * pct)` | `combat.md` §3.1–3.4, §8; `CombatHelper.cs:249-306`, `HitscanWeaponModel.GetShotHitInfos`, `RangedWeaponModel.GetShotOffset`, `HybridHitscanWeaponModel.cs` |
| `world.rs` | Starting weapons (classic kit, `brainstorm.md` §1.16), hotbar + equip delay, magazine/reload (gradual shotgun shells, firing cancels them), tap-to-fire vs hold, shots from the camera (origin 1.65 m along its axis, 1.15 m aiming; the muzzle instead when something is within 3 m of it on the way), pickaxe swing from `MeleeHitOrigin` (5 rays, then the box cast), pellet combining (first pellet's distance), nearest-hit ray, death, respawn `max(RespawnDelay, 2 s)` at a random single spawn, `RespawnStartingArmor`, spawn immunity, siphon, fall damage `(int)(curve(x/9.9) * 100)` piercing armor, dummies (`StartingBot*`, 5 s respawn, one-hit flag); building placement/validation/damage/edit/collapse, doors, moving a player out of a new shape; map boundaries | `player.md` §3.4, §6; `combat.md` §3.2; `modes.md` §8.1–8.2; `building.md` §3–6; `RangedWeaponModel.cs:20-60`, `MeleeWeaponModel.cs:138-146`, `DoorOption.cs:67-135`, `Door.cs:8`, `EditingManager.cs:290-`, `BuildingPart.cs:154-`, `PlayerBoundaries.cs`, `Map.cs:95-96` |
| `building.rs` | Facing quantisation (`GetAngles`, applied to the Unity yaw so 45° ties match), snap formulas (`Round` = half to even), virtual planes (wall / floor bottom-top, lowered a storey when above the player's middle / 35° ramp), slot identity incl. the roof/ramp pair rule, every shape's prefab colliders (boxes and the original low-poly meshes), door panels and hinges, edit boxes, support adjacency; edit tiles (the ramp's flat `EditLayout` grid) and `RampEdit`, the ramp's drag-a-path tile picking for clients and tests (`GetStateByToggled` masks, reset to the full ramp along the current rotation) | `building.md` §3.1, §4, §5, §6; the four `Resources/*.prefab`; `DirectionalEditableBuilding.cs`, `RampBuilding.cs:18-132` |
| `rng.rs` | Seeded SplitMix64 | replaces `Random.InitState` (`combat.md` §7) |

Building values used: grid 5 × 3.5 m, `sizeXY` 4.25, ranges wall 5.525 / floor+roof 7.44 / ramp 8.925 m
(ramp `<=`, others `<`; walls not behind the player), no-build radius `sizeXY/3`, ground support
within `sizeXY/2`, piece HP `round(150 × HPMultiplier)`, cost 10 (free with unlimited materials),
melee material refund `ceil(budget × hpLost / maxHp)`, collapse after 0.3 s, edit range factor ×
4.25 from the player's centre, edit masks from `edit_patterns` (invalid mask = refused); a confirm
changes the piece under the crosshair, or else your own in-range piece whose edit tile is under it
(`World::edit_confirm_target`: the original confirms the piece being edited, `Building.cs:790`).
`timeBetweenBuilds` uses the stored choice `Serialized` = 0.01 s **(inferred, Task 02)**; at a
0.05 s step that means at most one piece per tick.

## Deliberate differences from the original

1. **Authority.** The original is client-authoritative (shooter computes damage, victim decides death,
   placing client validates builds; `player.md` §0.3, `building.md` §5.1). Here the sim decides
   everything: hits, damage, death, placement, edits, collapse.
2. **Fixed step.** The original moves per frame (`Update`/`OnAnimatorMove`) with 20 Hz physics; the sim
   integrates at 0.05 s. The ground lerp factor `20*dt` is exactly 1 at this step, so ground speed
   is reached in one tick. Jump apex is 1.73 m (the doc's ~1.9 m is a continuous estimate).
3. **Character controller.** PhysX Rigidbody + capsule becomes a kinematic controller: the capsule is
   three spheres, motion is swept in sub-steps of ≤ r/2 with push-out and slide, ground is a
   downward probe. Within the grounded hysteresis the feet snap down instead of extra gravity pulling
   them; a body pushed up a ramp stays grounded. No friction-material swapping, no step-up
   (the prefab has `CheckForStepOffset = 0`); the round capsule bottom climbs small lips.
   Crouching swaps to the legs capsule as in the prefab, so the transform sits 0.157 m lower.
   No god mode. Knockback (Task 13, explosions: `projectile::knockback`, `Avatar::knockback`) keeps the
   original's velocity factors and loss of control; dive/glide and bounce pads came with Task 12.
4. **Camera and shots.** The original moves its camera once per rendered frame; the sim runs the
   frame-rate dependent zoom and recoil lerps in 60 Hz sub-steps **(inferred)**, with a 16:9 near
   plane for the collision rays **(inferred)**. The muzzle is a fixed point of the body
   **(inferred)** (`player.aim.muzzle`) instead of the animated gun. The pickaxe's box cast is 3 × 3
   rays **(inferred)**, and the swing resolves on the trigger tick, not on the animation event. The
   invisible building "Plane" layer does not stop the camera.
5. **Spread ratio.** The shooter's client used the crosshair's UI size (frame-rate and layout
   dependent); the sim uses `_defaultSpreadRatio` 0.5, which is what every other client computed for
   the same shot. Bloom is therefore constant (`1 + 0.5 * IncreasePerShot`).
6. **Hitboxes.** Body = the root capsule (layer Player is in the shot mask); head = a sphere
   **(inferred)** (`player.aim`, datapack.md). The real bone colliders follow the animation.
7. **Building.** The virtual planes and snap formulas are the original's, now fed with the camera
   ray; the raycast against existing pieces and the 3-step fallback cascade are replaced by one
   fallback slot (the cell in front). Support/adjacency uses piece bounds that share an edge or face
   (≥ 1.25 m of contact) instead of probe spheres at intersection points **(inferred equivalence)**.
   Pieces are solid at once: the original keeps a new piece a trigger until the legs touch it or
   nothing has for 0.05 s. The zero-thickness `InsideCollider` detectors are left out. Auto-open
   doors is always on (the original's default setting); doors make no sound.
8. **Match flow.** Every online mode runs `GameManager`'s state machine on its own map (since Task 11,
   "Every mode's match" below). Offline modes have none: they are "started" at tick 0 (the original
   Practice waits 3 s) and never end (Practice has no win condition). Out of bounds: no parkour
   checkpoints.
9. **Timers on ticks.** Reload 2.24 s = 45 ticks (2.25 s); everything else in the classic kit lands
   on whole ticks. The fire cooldown allows 1e-4 s of f32 slack (60/46.153847 RPM is 1.3000001 s).
10. **Auto-reload** when the magazine empties **(inferred)**; projectile and burst weapons are not
    implemented (the classic kit has none).

## Match flow (Task 08)

### How the original runs a `1v1`

All from `ignored/decompiled/1v1/` (`GM` = `Assets/Scripts/GameManager.cs`) and `modes.ron` (`1v1`:
`GameStartTransitionType` StartInstantly, `WinConditionType` LastPlayersStanding, no teams, 2-2
players, `RespawnOnDeath` false, `CanTimeOut` true, `GameLength` 100, `DoesGameEndOnTimeOut` true,
`HasTargetScore` false, `CanPlayersMoveWhileWaiting` false, `CustomGameStartDelay` -1,
`DelayBeforeResultScreenDisplay` 1, `Siphon` 30, `ImmunityTime` 2).

1. **Waiting:** the room is made by matchmaking (`docs/map/modes.md` §3.1); in the map scene the
   state is `WaitingForPlayers` until every player of the room has spawned (`GM:809-826`
   `CheckPlayersReady`); the wait screen shows meanwhile. Nobody can act: `CanPlayersAct` is only
   true in `InProgress` and `Ending`, or while waiting if `CanPlayersMoveWhileWaiting` (`GM:114-131`).
2. **Start:** `StartInstantly` → `Starting`, and `StartGame` after `_gameStartDelay` (`GM:828-833`):
   3 s in `NormalMap` (scene value, `GM:56`, `GM:253`). There is **no countdown on screen** for this
   type: `GameStartingHUD` turns itself off unless the type is `Countdown` (`Justplay/UI/InGameHUD/
   GameStartingHUD.cs:28-36`).
3. **Play:** `StartGame` sets `InProgress` (`GM:962-1003`); the timer runs `GameLength` (100 s,
   `GM:367-375`). Spawn immunity (2 s) counts from the spawn, so it is over by the start.
4. **What ends it:** `LastManStandingWinCondition` (`LastManStandingWinCondition.cs`) checks after
   every death and every player leaving (`WinConditionHandler.cs:28-30, 45-65`): fewer than two
   players in play (`SoloGameWinCondition.cs:13-20`) → the survivor wins. A kill ends the match
   because nobody respawns. The time limit forces the check (`DoesGameEndOnTimeOut`): with both alive
   there is no winner, which is a **tie** of everyone (`GetTiedPlayers`).
5. **Score and rounds:** none. The original `1v1` is one round; `HasTargetScore` is false and
   `ScoreToWin` unused. Kills still add 1 to the killer's score (`GameScoreManager`, scoreboard only).
   Rounds exist only in Clash (`ClashModeManager`, `modes.md` §3.4).
6. **End:** `EndGame` → `Ending` (`GM:427-477`); players can still act; the win/defeat transition
   (`ResultScreenManager._transitionDurationInSeconds` 1.5 s in `NormalMap`) and
   `DelayBeforeResultScreenDisplay` (1 s) later the result screen shows (`ResultScreenManager.cs:476-
   512`) and the state becomes `Ended` (`GM:725-730`): nothing can act.
7. **Between matches:** nothing is reset in place: "Play again" leaves the room and queues for a new
   match (`MatchResultScreen.cs:30-37`, `Connector.IsPlayingAgain`), which loads a fresh scene: new
   builds, full health/armor, starting materials and ammo, spawn points by join order
   (`PlayersManager.GetPlayerSpawnPoint`, `modes.md` §3.4).
8. **Leaving:** a player leaving mid-match hands it to the other (`WinConditionHandler.cs:39-42`).

### What the sim does (`crates/sim/src/game.rs`)

`World::game` (`Option<Match>`, in `WorldState` and the state hash only when present) runs points 1-8
for online, solo, `LastPlayersStanding` modes (`Match::applies`); everything else is unchanged, so
Practice's hashes are the same as v0.7.0.

| Phase | Enters when | Players | Leaves when |
|---|---|---|---|
| `Waiting` | the world is made, or a player leaves before the start | look only | `MinPlayers` (2) present → reset, `Starting` |
| `Starting { ticks }` | reset done (builds removed, players at their single spawn points in join order with the starting health, armor, weapons, ammo and materials) | look only | 60 ticks (3 s): `InProgress` |
| `InProgress { ticks }` | `RoundStarted` | act | a death or a leave with ≤ 1 player alive, or 2000 ticks (100 s): `Ending` |
| `Ending { ticks }` | `RoundEnded { winners, tie, timed_out }` | act | 50 ticks (1.5 + 1 s): `Ended` |
| `Ended` | `ResultScreen` | look only | never: a room plays one match (since v0.10.0); "Play again" queues for a new room (`docs/port/netcode.md` §11) |

Events: `WaitingForPlayers`, `RoundCountdown { round, ticks }`, `RoundStarted`, `RoundEnded`,
`ResultScreen`. "Round" is 1 for the match of the room.

**Since v0.10.0 this is the original's flow**: one match per room, the result screen, "Play again" through
matchmaking (`docs/port/ui.md` §2, §4). v0.8.0–v0.9.0 had our additions instead: a rematch in place when
both pressed Enter, a match number and `wins` per player across matches in the room (`brainstorm.md`
§1.23); they are gone. The start countdown is no longer shown (the original shows none for
`StartInstantly`); the 3 s in which nobody can act stay.

Tests: `crates/sim/src/game.rs` (unit), `crates/sim/tests/game.rs` (countdown with frozen input, a kill
and the result screen with nothing restarting, leaver, time-out tie, a decided match staying decided),
`crates/protocol/tests/loopback.rs` (one match through the in-process server, a leaver),
`crates/protocol/src/lobby.rs` (matchmaking, Play again).

## Every mode's match (Task 11)

Since v0.11.0 `game::Match` runs **every online mode** (`Match::applies`: not offline), on the mode's own map
(`World::new` picks a scene of its `_scenePool`, weighted, from a generator of its own seeded by the room
seed; `DataPack::map`). Offline Practice has no match and no zone, so its hashes are those of v0.10.0
(checked: the 10 Practice scenarios; `map_edge` and `ramp_fall` moved from `Arena`, now on Custom1v1Map, to
Practice with fall damage on, the same outcome to the centimetre).

| Piece | Ports | From |
|---|---|---|
| Map | colliders the player collides with: non-trigger boxes and mesh colliders on layers `OurPlayer` collides with (the layer matrix in the map RON); props drawn by the client | scene YAML via `datagen` (`maps/*.ron`) |
| Start | the room's players (`expected`) → reset (builds gone, `InitZone`, teams, scores 0) → `Starting` for `CustomGameStartDelay` or the scene's `_gameStartDelay` → `InProgress`; `CanPlayersMoveWhileWaiting` lets players act while waiting | `GameManager.cs:253, 809-833, 962-1003` |
| Teams | `TeamUtils.UpdateTeams` without parties or ranks: an odd player out to a random open team, then first and last of the rest in turn; full at `MaxPlayers / NumberOfTeams` | `Justplay/Utils/TeamUtils.cs` |
| Spawns | `GetPlayerSpawnPoint`: in the zone (zone modes respawning in a match), the team's group (≤ 4 teams, `Teams` points), the player's place in the room (first spawn; score modes while alive), else random; groups by `SpawnPointsType` | `PlayersManager.cs:395-443`, `Map.InitSpawnPoints` |
| Score | kill +1 to the killer and its team (not LOL Ball/DogTags), suicide 0, clamped at 0, only with `ShouldRaiseScoreOnDeath` and before the end (Clash's own path is in `clash.rs`) | `GameScoreManager.cs:123-163` |
| Win | `CheckForGameOver(force) = force or no opponents or met`: last player standing (winners = the living), last team standing (the first living player's team, all its members), score-based solo / team (a unique top score, else a tie of the top), Undefined never; time-out forces it when `DoesGameEndOnTimeOut` | `WinConditionHandler.cs`, `LastManStanding/LastTeamStanding/ScoreBased/TeamScoreBasedWinCondition.cs` |
| In play | `IsInPlay` off at death without a respawn or with `Elimination`, on again at the respawn; a leaver is out | `PlayersManager.UpdatePlayerInfoOnDeath`, `RegisterActivePlayer` |
| Respawn | `max(RespawnDelay, 2 s)` unless `RespawnType` Custom (Clash) or the match is decided | `PlayersManager.PlayerDiedRemote`, `InstantiateNetworkedPlayer` |
| Teammates | a shot on a teammate does nothing unless the weapon `CanHitAllies` | `CombatHelper.ShouldProcessHit`, `PlayerControllerExtensions.IsOnMyTeam` |
| Zone | `zone.rs`: every scene with a `ZoneWall` runs it from `GameStarted` (whatever `IsZoneMode`), mode overrides of start/shrink time, destination points, `WaitingToShrink → Shrinking (lerp, or MoveTowards when speed based) → FinishedShrinking`, damage `ceil(MaxHealth × tick %)` every `_tickRate` s to players outside (tracked only after the trigger saw them enter or leave), pierces armor, no killer; the final showdown; random respawn points in the circle | `ZoneCircle.cs` |

Families add their own rules in `arena.rs`, `clash.rs` (state in `World::clash`) and `zonewars.rs`, called at
the end of every step ([modes-plan.md](modes-plan.md) §2). Tests: `game.rs` and `zone.rs` units,
`tests/determinism.rs` (`1v1_Competitive`, `BoxFight_1v1`), the families' `tests/{arena,boxfight,zonewars}.rs`.

## Wave 2's core (Task 12)

Shared by the six wave-2 families (`docs/port/modes-plan.md` §4a); each family documents its own rules in its
`modes-*.md`.

* **Items** (`items.rs`, `World::items`, only in matches that have them): pickups (weapon drops with their ammo
  and level, ammo +15 %, materials, power cubes, dog tags) thrown with an impulse, falling under gravity and resting
  on the first solid below (**inferred**: no Rigidbody), taken after `_pickupDelay` by touch within their radius or,
  weapons, with the interact key (3 m); the hotbar (`MaxWeaponSlots`, consumable stacks, swap, the drop key
  `PlayerInput::drop_weapon` with `CanDropWeapons`; **deliberate difference**: no empty slots in between); supply
  crates (open after `_timeToOpen` in their 2 m range, drops on a ring `_timeUntilCrateDropsSpawn` later,
  `GenerateCrateDrops`); the scene's weapon roll at the match start (`WeaponPickupRandomizer`); death drops
  (`DoWeaponsDropOnDeath`, `DoAmmoAndMaterialsDropOnDeath`). Rolls use the world's seeded generator.
* **Bots** (`bot.rs`, `World::bots`): players whose commands come from a `Brain` the room runs (the original's master
  client): a brain returns one `PlayerInput` per step and never edits the world; it hears each step's events. Kinds:
  BR bots (`brbots.rs`, `Justplay.Bots`), zombies (`zombies.rs`, `BotController`), tutorial bots (`training.rs`).
  Bots take `StartingBotHealth/Armor`, no spawn immunity (`PlayerHealth.cs:149`). Perception (`line_of_sight`,
  `in_view`, `enemies`), navigation (`Nav`: Dijkstra over the map's waypoint graph), `steer`, the difficulty tables
  (`bots.ron`), `fill_count` (15 offline in `IsBRBotsMode` modes, `MaxPlayers` minus the players online).
* **Kit**: `Config::kit` = the starting weapons (`Config::starting`), then every weapon the map's loot, the BR bots,
  the zombies and the tutorials can give, so `WeaponState::def` means the same on the server and every client.
* **Maps**: capsule and sphere colliders are solids (`Solid::Capsule`); `World::solid_ray`.
* **Match**: offline modes with a win condition run the match flow (`Match::applies`); a room short of `MaxPlayers`
  sizes its teams by its players (`Teams.ResetTeamsRequirements`; until v0.11.0 the first team filled up); lobby
  team picks in `CanSelectTeamInLobby` modes (`Match::chosen`); Party's host button (`PlayerInput::clear_builds`).
* **Hooks**: `br.rs`, `ball.rs`, `zombies.rs`, `training.rs` (state in `World`, `on_start`, `after_step`), as Task
  11's `arena.rs`, `clash.rs`, `zonewars.rs`. Every new piece of state is hashed and sent only when present: the 14
  `simcli` scenarios hash as in v0.11.0.
* Box fights keep the sniper in its slot and refuse its key (`WeaponsController.cs:1558`; Task 11 removed it).

## Players block each other (Task 18)

The original's physics matrix (`ProjectSettings/DynamicsManager.asset` `m_LayerCollisionMatrix`, layer names in
`TagManager.asset`) makes the local player (`OurPlayer`, layer 19, `PlayerController.cs:431`) and bots (`BotPlayer`,
31, `:426`) collide with `Player` (8) and `BotPlayer`: every body stops every other, teammates and training targets
too. The sim does the same in `World::player_bodies`: each living player's capsule (`player::body_spheres`, standing or
crouched) joins the solids of the movement sweep of every other player, like Royal Decree's soldiers
(`abilities::body_solids`). Exceptions, each from the original:

| Case | Rule | Source |
|---|---|---|
| Race modes | the others are on `PlayerNoCollision`: nobody blocks | `PlayerController.cs:412-415` |
| A dash or slice | the dasher ignores every other player both ways, until its `PostDashDelay` / `PostDashActionDelay` after it ends (`mobility::Player::through_until`) | `DashBehaviour.cs:91-103`, `SliceBehaviour.cs:116-137` |
| Bat Swarm's flight | the body's colliders are off (`Mods::collide`) | `BatSwarmBehaviour` |
| Dead players | no body | – |

Standing on another player's head is not ground (the ground check ignores bodies, as the original's `groundLayer`
has no player layer), so a body on top slides off. A pushed body does not move: each body is moved only by its own
controller in the original, and ours by its own input.
- **Prediction** stays exact for the own player away from others (`crates/client/src/sim/smooth.rs`: 0 corrections
  offline and over a loopback); against another player the client predicts against where that player was in the newest
  snapshot, so a contact with a moving player can be corrected one round trip later, like any other prediction of
  someone else's action (`netcode.md` §5).
- **Bots** (BR) have no avoidance in the original (no `NavMeshAgent`; `HandleBotMobility` jumps when stuck). Ours meet a
  body exactly head-on where Unity's capsules would slide, so **(inferred)** a BR bot turns its walk 45° away from a
  living body within 1.2 m ahead (`brbots::round_bodies`; test `a_bot_gets_past_a_player_standing_in_its_way`).
- **Hashes:** no `simcli` scenario changed (none walks into another body); the WeaponTest projectile scenario
  (`crates/sim/tests/projectile.rs` `SCENARIO_HASH`, `0x5853_4e76_1315_9cab` → `0x9d90_78e4_02b4_023a`) did: its walk
  to the platform meets a training target. The client's smoothness test now walks clear of the Practice dummies.

## (inferred) list

Head hitbox (radius 0.16 × 0.95, centre at the capsule top); dummy immunity none; dummies do not
move or fall (static targets, feet at y 0 under the 0.09 plane); random single spawn on respawn;
auto-reload; adjacency rule; `timeBetweenBuilds` 0.01 s; the ramp rises along the facing direction;
left/right of edit tiles (datapack.md); the 60 Hz camera sub-steps, 16:9 near plane, muzzle point
and melee box rays (difference 4).

## Open questions

1. Real crosshair bloom needs `CrosshairController`'s scene sizes (`_defaultSpread`, `_minSpread` 10,
   `_maxSpread` 50) and a frame-rate model; worth it only if aim feel differs in play.
2. Bone hit colliders for the animated `PolyPlayer` (Task 07 animation data) would replace the head
   sphere and give the real muzzle.
3. The original's ramp rush relies on raycasts hitting the ramp being stood on; with the plane-only
   aim, a new ramp lands one storey up only once the feet are in the upper part of the current ramp
   (see `tests/building.rs::ramp_rush_climbs`). Check against real play.
4. The original's trigger phase for new pieces (difference 7) would matter for building into your
   own head.

## Running it

```sh
cargo test -p rusty1v1-sim                      # unit + scenario + determinism tests
cargo run -p simcli -- scenario tools/simcli/scenarios/practice_basics.ron   # per-tick log + summary
cargo run -p simcli -- scenario tools/simcli/scenarios/dummies.ron --quiet   # summary only
cargo run -p simcli -- scenario <file> [--ticks N] [--seed S] [--json]
```

Scenarios (`tools/simcli/scenarios/`): `practice_basics` (walk, jump, crouch, pickaxe speed),
`box_1x1` (4 walls, occupied slot, door edit, walk out through the door), `dummies` (each weapon at
the dummies), `pickaxe_wall` (2 swings), `ramp_fall` (`Arena`: 4-storey ramp rush, 13.9 m fall, 18 damage),
`camera_aim` (hits under the crosshair at 50, 5 and 1 m), `camera_box` (the camera pulled into a
1x1), `doors` (E opens and closes, walking in opens), `shapes` (over a pyramid roof, a shot through
a window edit), `sniper_scope` (zoom, aimed shot, re-aim after the reload), `recoil` (the loadout
SCAR climbing), `map_edge` (off the map and back to spawn), `ability_barrier_shockwave` (Sentinel's barrier
and shockwave), `ability_royal_decree` (Caesar's two soldiers building and emoting), `ability_snowball` (Frosty
rolling, growing and bursting; Task 16, [abilities.md](abilities.md) "Defence (B3)"). Task 16 (a `champion:`): `ability_dash` (three dashes,
the fourth press fails), `ability_leap` (leap and Death From Above's slow fall), `ability_bat_swarm` (flight and its
cancel), `ability_shadow_clone` (teleport, invisibility, the decoy) ([abilities.md](abilities.md) "Mobility (B1)"). Offence: `ability_combust` (the heat wave burns the dummies, then the blast), `ability_electro_orb` (the
plasma zone on a dummy), `ability_dragons_grasp` (catch, hold, pull), `ability_aqua_cannon` (the beam kills a dummy)
([abilities.md](abilities.md) "Offence (B2)").
