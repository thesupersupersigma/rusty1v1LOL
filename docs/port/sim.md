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
| `world.rs` | Starting weapons (classic kit, `brainstorm.md` §1.16), hotbar + equip delay, magazine/reload (gradual shotgun shells, firing cancels them), tap-to-fire vs hold, shots from the camera (origin 1.65 m along its axis, 1.15 m aiming; the muzzle instead when something is within 3 m of it on the way), pickaxe swing from `MeleeHitOrigin` (5 lines, then the box cast, on the swing's `MeleeSwingHit` event; bots overlap a box), pellet combining (first pellet's distance), nearest-hit ray, death, respawn `max(RespawnDelay, 2 s)` at a random single spawn, `RespawnStartingArmor`, spawn immunity, siphon, fall damage `(int)(curve(x/9.9) * 100)` piercing armor, dummies (`StartingBot*`, 5 s respawn, one-hit flag); building placement/validation/damage/edit/collapse, doors, moving a player out of a new shape; map boundaries | `player.md` §3.4, §6; `combat.md` §3.2; `modes.md` §8.1–8.2; `building.md` §3–6; `RangedWeaponModel.cs:20-60`, `MeleeWeaponModel.cs:138-146`, `DoorOption.cs:67-135`, `Door.cs:8`, `EditingManager.cs:290-`, `BuildingPart.cs:154-`, `PlayerBoundaries.cs`, `Map.cs:95-96` |
| `building.rs` | Facing quantisation (`GetAngles`, applied to the Unity yaw so 45° ties match), snap formulas (`Round` = half to even), virtual planes (wall / floor bottom-top, lowered a storey when above the player's middle / 35° ramp), slot identity incl. the roof/ramp pair rule, every shape's prefab colliders (boxes and the original low-poly meshes), door panels and hinges, edit boxes, support adjacency; edit tiles (the ramp's flat `EditLayout` grid) and `RampEdit`, the ramp's drag-a-path tile picking for clients and tests (`GetStateByToggled` masks, reset to the full ramp along the current rotation) | `building.md` §3.1, §4, §5, §6; the four `Resources/*.prefab`; `DirectionalEditableBuilding.cs`, `RampBuilding.cs:18-132` |
| `rng.rs` | Seeded SplitMix64 | replaces `Random.InitState` (`combat.md` §7) |
| `broadphase.rs` | The static solids behind a uniform X-Z grid (Task 26): queries near a box or along a ray hand out a superset in list order, so results are the flat list's bit for bit | (engine replacement) |
| `setup.rs`, `hooks.rs` | External game modes (Task 26, [external-modes.md](external-modes.md)): `WorldSetup` (a world without a 1v1.LOL map: `World::with_setup`), an optional step height, `PlayerHook` (offline only) | ours |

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
   Crouching swaps to the legs capsule as in the prefab; its bottom is level with the root capsule's (to 4 mm), so
   the transform stays where it was (since Task 20; before, the legs capsule's own offset and scale were left out
   and a crouched body sat 0.157 m too low). God mode (the flight while waiting to dive) since Task 20
   ([modes-br.md](modes-br.md) §2). Knockback (Task 13, explosions: `projectile::knockback`, `Avatar::knockback`) keeps the
   original's velocity factors and loss of control; dive/glide and bounce pads came with Task 12.
4. **Camera and shots.** The original moves its camera once per rendered frame; the sim runs the
   frame-rate dependent zoom and recoil lerps in 60 Hz sub-steps **(inferred)**, with a 16:9 near
   plane for the collision rays **(inferred)**. The muzzle is a fixed point of the body
   **(inferred)** (`player.aim.muzzle`) instead of the animated gun. The pickaxe's cast is the original's
   since Task 20 ("Task 20" below): five lines, then a real box cast, 3 ticks after the trigger (the swing's
   animation event). The invisible building "Plane" layer does not stop the camera.
5. **Spread ratio.** The shooter's client used the crosshair's UI size (frame-rate and layout
   dependent); the sim uses `_defaultSpreadRatio` 0.5, which is what every other client computed for
   the same shot. Bloom is therefore constant (`1 + 0.5 * IncreasePerShot`).
6. **Hitboxes.** Since Task 20 a shot hits the original's colliders: the root, legs and crawl capsules, the feet,
   the ten bone capsules and the head capsule, with their real sizes and layers ("Task 20" below). They stand on
   the animated bones since Task 23 ("Where the colliders stand").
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
10. **Auto-reload** when the magazine empties is the original's (checked in Task 20, "Task 20" below). The equip
    delay is this port's fire cooldown, so a dry-fire click during it is not swallowed **(inferred)**.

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

## Task 20: the gameplay rows

Five rows of `parity.md` ("missing" or "(inferred)" until v0.19). `DEC` = `ignored/decompiled/1v1/`, `EXP` = the Unity
export. Tests: `crates/sim/tests/task20.rs`; scenarios `hitboxes`, `pickaxe_swing`, `decoy_knockback`, `dry_fire` (Practice with the scenario option `finite_ammo`, new).
God mode is in [modes-br.md](modes-br.md) §2, the decoy's knockback in [abilities.md](abilities.md) "Shadow".

### Hitboxes: the colliders a shot can hit

What the original tests (all 1:1):

| Rule | Original |
|---|---|
| A hitscan shot is `Physics.RaycastNonAlloc(ray, Range, HitLayerMask)` with the default trigger interaction; the hits are sorted and the **nearest** one is the hit (`MaxTargetsHit` 1) | `DEC/HitscanWeaponModel.cs:68-121, 165-180`, `DEC/UnityUtils/PhysicsUtils.cs:24-28` |
| `HitLayerMask` = buildings + players + other; the players' part is layers 8 Player, 19 OurPlayer, 21 PlayerHead, 24 PlayerHitCollider, 31 BotPlayer | `DEC/WeaponsController.cs:312-316`; `EXP/Assets/Resources/PolyPlayer.prefab` `_playersLayerMask` 2166882560; `EXP/ProjectSettings/TagManager.asset` |
| Queries hit triggers, so the bone capsules (triggers) count | `EXP/ProjectSettings/DynamicsManager.asset` `m_QueriesHitTriggers: 1` |
| The shooter's own colliders are skipped | `HitscanWeaponModel.ShouldIgnoreHit` (`:109-116`) |
| A headshot is a hit on a collider **tagged `Head`** (and a weapon that can headshot); every other collider of the player is a body hit | `DEC/PlayerController.cs:660-675` |
| The hit-box size multiplier (`HitBoxSizeMultiplier`, head × 2 of it) is remote config, 1 without it: the prefab's sizes | `DEC/PlayerController.cs:39-45, 782-`, `DEC/PlayerGameplaySettings.cs:6` |
| Crouching and crawling switch the root capsule off, for the owner and for everyone else's copy | `DEC/Invector/CharacterController/vThirdPersonController.cs:105-131`, `DEC/PlayerController.cs:896-899` |

The colliders of `PolyPlayer.prefab` on those layers (16; sizes in metres with the bone's scale and the root's 0.95):

| Collider | Layer, tag | Shape | Meaning |
|---|---|---|---|
| `PolyPlayer` (the root) | 8, Player | capsule r 0.285, 1.43 tall, upright | body; off while crouched or crawling |
| `LegsCollider` | 8, LegsCollider | capsule r 0.293, 0.88 tall, upright, bottom level with the root's | body (a trigger while standing, still hit) |
| `CrawlCollider` | 8, LegsCollider | capsule r 0.293, 0.88 long, **lying front to back** at 0.39 m | body: it reaches 0.44 m in front of and behind the axis, 0.15 m past the root capsule |
| `Ball_L`, `Ball_R` (the feet) | 8, Untagged | spheres r 0.063 / 0.067 | body |
| `Spine_01` (chest), `Spine_02` (pelvis) | 24 | capsules r 0.162 / 0.168 | body |
| `Shoulder_L/R`, `Hand_L/R` (upper and lower arm) | 24 | capsules r 0.066 / 0.049 | body |
| `UpperLeg_L/R`, `LowerLeg_L/R` | 24 | capsules r 0.076 / 0.067 | body |
| `HeadCollider` | 21, **Head** | capsule r 0.123, 0.35 tall (16 × 45 units × the object's scale 0.0081 × 0.95) | **headshot** |

Not hit by shots: `Root/Collider` (a 8 cm sphere tagged `Head`, but on layer 25 PlayerNoCollision), `AutoAim` (22),
`AutoShootCanceller` (25, inactive), `ReviveCollider` (20). `tools/scripts/player_hit_colliders.py` reads all of this
and compares the eleven skin packs, the two zombies and `BattleRoyaleBot` with it: nine packs, the zombies and the bot
are identical; **APOCALYPSE**'s `Shoulder_L`, `Hand_L` and `Hand_R` capsules sit 3 to 5 cm further along the arm, and
**FANG** and **POSEIDON** carry a 5 cm sphere (`Bats Emmiter`, layer 24) on the left hand. The port uses one table,
the prefab's own (those three differences are **not ported**: the sim does not know a player's skin pack).

The port (`player.hit` in `player.ron`, `Avatar::hit_colliders`, `World::cast`): every collider above as a capsule,
the nearest along the ray decides, a headshot when it is the head. **Where they stand: on the animated bones** (Task 23;
Task 20 stood them in one reference pose per stance), next section.

Other casts keep their own layers: projectiles test the layer-8 colliders and, when they can headshot, the head
capsule, never the bone capsules (`_collisionLayers` of the projectile prefabs: Player and PlayerHead at most);
explosions and the abilities' casts keep the solid capsule (`Avatar::hitboxes`: the root's, the legs' while crouched)
with the head now the real capsule. Bots aim at `CenterPosition` heights (`brbots::CENTER`, `HIP`, `bot::CHEST`), which
lie inside these colliders in every stance they are used for: unchanged.

### Where the colliders stand: the animation, every tick (Task 23)

The original's bone colliders are children of the bones, so they go where its `Animator` and then `PlayerIK`
(`LateUpdate`, [character.md](character.md) "Aim IK") put them each frame. The sim now does the same at its 20 Hz:

| Step | Where | What |
|---|---|---|
| The Animator | `animator.rs` (was the client's; both use it) | `PlayerAnimator`'s six layers, driven by the sim's state and events of the tick: locomotion blends, crouch, crawl, jumps, reload, shots, pickaxe swings, emotes, ability poses; new in Task 23 (drawn too): `IsDiving`, `IsGliding`, `DivingStrength` (`vThirdPersonAnimator.cs:75-81`) and `IsReviving` (`PlayerRevive.cs:137-141`) |
| The bones | `rig.rs` `Def::pose` | `hit_poses.ron` ([datapack.md](datapack.md)): the 24 bones from the hips to the colliders and the weapon's socket in all 104 clips (and the 3 mirrored ones), from the bake (`bake_character.py`'s or Unity's, [character.md](character.md) §4), as key frames within 0.5 degrees and 1 mm of it; blended by weight within a layer, layers over each other by their masks, the additive Shot layer as the change from its first frame |
| The arms | `ik.rs` (was the client's; both use it) | `PlayerIK` while the aim pose is on: the right arm and hand turn the weapon to the aim point, the left hand holds it |
| The colliders | `rig.rs`, `World::hit_colliders` | the 13 bone colliders on those bones; the root, legs and crawl capsules by the stance, as the original switches them; all turned with the body's yaw |

`World::step` animates every living body at its end, so a shot of tick n meets the pose of tick n - 1, as a shot in
`Update` meets the last frame's. A (re)spawn starts a fresh Animator. A pose is only worked out when a cast comes within
`rig::REACH` (2 m; the furthest any clip reaches is 1.73 m, tested) of the body, or while the aim IK runs, which
remembers. Interpolation is by normalised sums (no trigonometry) and the rest by `libm`, so every platform gets the same
bits. Cost: about 10 µs per body and tick ([netcode.md](netcode.md) §9c's bench: a `1v1` room 0.05 → 0.08-0.1 ms a tick,
a `GrandBattleRoyale` room with 15 bots within the noise).

The poses are the world's own, **not in `WorldState`**: nothing but hits reads them, and hits come only from the server
(`netcode.md` §5), so they are neither sent nor hashed, and the protocol did not change. A client's predicted world
animates its own bodies, each tick once however often it is replayed.

**Checked:** the first frame of each of Task 20's five reference clips gives Task 20's colliders (placed by the Python
script, another program) to 2 mm (`rig.rs` tests); a runner's legs swing over 1.3 m while a standing body sways 4 cm, the
head sinks with the crouch over several ticks, a diver's head is below the transform, the hands rise by 0.43 m from
aiming 40 degrees down to 40 up (`crates/sim/tests/hitpose.rs`).

**Hashes:** none of the 30 `simcli` scenarios and no pinned test hash changed: they shoot at standing dummies, whose
idle moves the colliders by a few centimetres, less than their aim's margin. Bot matches do change (bots shoot
moving bodies).

**(inferred) and not followed:** the base layer plays at the sim's speed over the clip's ground speed, as the client
draws it ([character.md](character.md) "Feet and the sim's speed"; the original plays it at `RunSpeedMultiplier`), so
that what is hit is what is drawn; the IK's aim point leaves the camera's collision out (under a degree at the arm);
another player is drawn a little in the past and with its own animation clock, so the legs of a runner on your screen can
be at another point of the stride than the server's (the original had the same between two clients, but there the
shooter's own screen decided); every body has the default character's bones (the skins' proportions and Violet's own
clips are not followed); LOL Ball's throw (`ThrowBall`) is not animated.

**The legs capsule** (found on the way): `LegsCollider` and `CrawlCollider` are child objects at (0, -0.164, 0) with
scale 1.02875, which the Task 01 table left out. With them the legs capsule's bottom is level with the root
capsule's (to 4 mm), so **crouching no longer drops the body's transform by 0.157 m**: a crouched player's camera,
model and hitboxes are 0.157 m higher than in v0.19 (`player.body.legs_capsule`, `crawl_capsule`).

### The pickaxe and every melee weapon

| Rule | Original | Port |
|---|---|---|
| The hit happens on the swing's `MeleeSwingHit` animation event: 0.1299 s into `swing left`, 0.1348 s into `swing right` (the two swings alternate), both 3 ticks | `DEC/MeleeWeaponModel.cs:25-31, 60-76`; `EXP/Assets/AnimationClip/swing left.anim`, `swing right.anim` `m_Events` | 1:1 in ticks: `Avatar::swing`, `player.aim.melee_hit_time`; `ShotFired` (the swing) at the trigger, `Hit` 3 ticks later |
| The event goes to the weapon held then; a dead player or one not holding a weapon gets none | `DEC/WeaponsController.cs:2068-2074` | 1:1: no hit after a switch to a gun or to building, or when dead |
| It uses the aim point of that moment (`AimPointHit`), from `MeleeHitOrigin` (0.32 m behind the player, 1.14 m up) | `MeleeWeaponModel.cs:138-146` | 1:1 (`World::swing_hit`) |
| `PyramidRaycasts`: an `OverlapBox` of `_hitBoxCastExtends` (0.4, 0.3, 1.2 as half extents) around the origin; if anything is in it, five line casts from the origin to the box's front: its centre, then top-left, top-right, bottom-left, bottom-right as seen along the swing (`DebugExtension.Box`'s "front" is local -z and the box looks backwards); the first that hits is the hit | `DEC/UnityUtils/PhysicsUtils.cs:7-22`; `DebugExtension.Box` (decompiled from `DebugDrawingExtension.dll`) | 1:1; the overlap test only skips the lines when the box is empty, where no line could hit, so it is not computed |
| Else `Physics.BoxCast(origin, _hitBoxCastExtends, dir, LookRotation(dir), Stats.Range)`: the box sweeps `Range` (3 m), the first collider it comes to touch is the hit | `MeleeWeaponModel.cs:146` | the box itself (`World::box_cast`, `Solid::overlaps_obb`): tested every 0.25 m (it is 2.4 m long) and bisected. **(inferred)**: a collider the box overlaps where it starts is not reported (as Unity's sphere cast); the hit point is the target's point nearest the box's centre |
| Bots do not cast: `OverlapBox` of `_botsMeleeOverlapBoxExtents` (0.6, 0.3, 1.4) around the origin along the aim line; the first collider that is not their own is hit, at the aim point | `MeleeWeaponModel.cs:78-106` | 1:1 box (`World::bot_swing`): it reaches 1.72 m **behind** the bot too. **(inferred)**: which collider PhysX lists first (and its 6-collider buffer, which the bot's own colliders can fill) cannot be known: a player or bot in the box before a decoy or construct, before a build or the map, the nearest first |
| The same extents on every melee prefab (`Pickaxe`, `Pickaxe_0`, `Axe FireAxe`) | `EXP/Assets/GameObject/*.prefab` | one value in `player.aim` (`melee_box_half`, `melee_bot_box_half`); datagen fails if they differ |

### The empty magazine (difference 10)

Checked against the code: the sim already did the first two; the third and the click are new.

| Rule | Original | Port |
|---|---|---|
| The shot that empties the magazine starts the reload at once, if ammo is left | `DEC/WeaponModel.cs:287-291` (`Fire`), `:294-307` (`Reload`) | 1:1 |
| A trigger pull that cannot fire on an empty magazine reloads if ammo is left (held for hold-to-fire weapons, the press for the others) | `DEC/WeaponsController.cs:1047-1075` (`TryFireWeapon`) | 1:1 |
| Equipping a weapon with an empty magazine reloads it; putting it away cancels the reload | `DEC/WeaponModel.cs:251-271` | 1:1 (new) |
| A first click on an empty magazine with no ammo left plays the empty-clip effects | `WeaponsController.cs:1066-1071` | `SimEvent::DryFire { player, slot }` (new), once per press. **(inferred)**: the original swallows the click during the equip delay, which here is the fire cooldown and cannot be told from the fire interval: not swallowed |
| Any round left fires (`CurrentMagazine != 0`), the magazine clamps at 0 (`AmmoPerShot` 2 on one weapon) | `DEC/WeaponModel.cs:233-249, 355` | 1:1 (was `magazine >= AmmoPerShot`) |

### Weapons that charge or hit several targets (Task 23)

The railgun, the flamethrower and the Tesla Cannon (`MaxTargetsHit` 2, 8, 8; every other weapon 1). Until Task 23 the sim
shot all three as one thin ray at one target, at once. Tests: `crates/sim/tests/special_weapons.rs`.

| Rule | Original | Port |
|---|---|---|
| A weapon with `HasChannelTime` starts its channel instead of firing; when `ChannelTime` (railgun 1.5 s) is over it fires by itself; moving at `ChannelMoveSpeedMultiplier` (0.7) meanwhile | `DEC/WeaponsController.cs:1077-1085`, `DEC/PlayerChannellingController.cs:81-98, 146-158` | 1:1: `Avatar::channel` (as the potions), 30 ticks; `ChannelStarted`, `ChannelEnded { used }` |
| A weapon switch, the building state, an ability or dying stops it; a jump does not, but stops a potion | `PlayerChannellingController.cs:56-79, 132-139, 170-173` | 1:1 (`World::stop_channel`); new for the potions too: until Task 23 a jump or an ability left them channelling |
| Every collider on the way is met, the nearest first; a player counts once, at most `MaxTargetsHit` players; a wall or build counts against `MaxTerrainPierceCount` (railgun 1, the others 0): past it a ray stops, a sphere or box goes on to what has a clear line to the fire origin | `DEC/HitscanWeaponModel.cs:123-163` | 1:1 (`World::pierce`) |
| `RaycastType`: the railgun a ray; the flamethrower a sphere of `SphereCastSize` 0.8 m radius; the Tesla Cannon a box `BoxCastSize` 5 x 3 m | `HitscanWeaponModel.cs:165-183` | 1:1; the sphere and the box are stepped every 0.25 m and the touch bisected. A collider they start on is hit at distance 0 and the world's origin, as Unity documents for these casts |

Where they are: the original's WeaponTest plays with the player's loadout (`_usesLoadout` 1), so any weapon can be brought;
loadouts are off here (brainstorm 1.16), so WeaponTest's floor has the railgun and the Tesla Cannon in the flamethrower's row,
8 and 16 m along it **(inferred place;** `items::stock`**)**.

**Hashes:** `crates/sim/tests/projectile.rs`' two WeaponTest scenarios changed, because pickups are hashed and there are two
more: `SCENARIO_HASH` `0x9d90_78e4_02b4_023a` → `0x9686_8ee4_a056_5721`, `SCRIPT_HASH` `0xac5f_f53d_c587_9ac6` →
`0xf9df_90dd_9eba_ab91`. No `simcli` scenario has these weapons: all 30 hash as before.

### State and events added

`Avatar::swing` (ticks to the swing's hit) and `mobility::Decoy::knockback` are new fields of the world's state
(both hashed only while they run), and `SimEvent::DryFire` is a new last variant: **the snapshot's and the events'
wire format changed** (the protocol version must go up with them).

**Hashes** (deliberate): of the 26 `simcli` scenarios of v0.19, two changed. `dummies`: aimed at the old head sphere,
two rifle shots now land on the body (30 instead of 60, so dummy #3 survives) and the pickaxe's hits come 3 ticks
after each swing. `recoil`: one SCAR shot that went past the dummy into the ground now hits one of its limb or foot
colliders (10 armor more). The `emote` test's hash (`crates/sim/tests/emote.rs`) changed because its pickaxe swing is
still pending at the end. New scenarios: `hitboxes`, `pickaxe_swing`, `decoy_knockback`, `dry_fire` (Practice with the scenario option `finite_ammo`, new).

## External game modes (Task 26)

`World::with_setup` plays a `modes.ron` row's rules in supplied solids (switchable groups), spawns and kit; the static
solids are queried through `broadphase::Solids` (all 30 `simcli` scenario hashes and the pinned tests unchanged; with
18,000 solids 23x the flat list's ticks per second). `WorldSetup::step_height` adds a step-up to `move_avatar` only
when set (1v1.LOL has none). `PlayerHook`s (`hooks.rs`) are applied by `World::hook` at the start of a tick, only
through `Room::local`; `Avatar::hooks` is `#[serde(skip)]` (not in snapshots, the wire format unchanged) and, like
`World::solid_groups_off`, hashed only when not default. Swim's speed (4 m/s) and easing (2/s) are ours
(`hooks::Swim`, `WorldSetup::swim`). Details: [external-modes.md](external-modes.md).

## (inferred) list

The base layer's playback rate and the aim point behind the hit colliders' poses (Task 23); dummy immunity none; dummies do not
move or fall (static targets, feet at y 0 under the 0.09 plane); random single spawn on respawn;
adjacency rule; `timeBetweenBuilds` 0.01 s; the ramp rises along the facing direction;
left/right of edit tiles (datapack.md); the 60 Hz camera sub-steps, 16:9 near plane, muzzle point
(difference 4); the melee box cast's hit point and a bot's choice among the colliders in its box (Task 20).

## Open questions

1. Real crosshair bloom needs `CrosshairController`'s scene sizes (`_defaultSpread`, `_minSpread` 10,
   `_maxSpread` 50) and a frame-rate model; worth it only if aim feel differs in play.
2. The muzzle point is still a stand-in (difference 4); the sim has the weapon's socket since Task 23, so the real one
   is possible.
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
