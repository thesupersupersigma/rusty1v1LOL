# `rusty1v1-sim`: the authoritative rules (Task 03, feel pass Task 05)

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
| `SimEvent` | Spawned, Respawned, LeftBoundaries{to}, Jumped, Landed{drop}, CrouchChanged, ImmunityEnded, WeaponSwitched, ShotFired{origin, dir}, Hit{target, distance, shots, headshots, damage}, Damaged{health/armor lost, cause}, Killed{killer, headshot}, ReloadStarted, Reloaded, BuildModeChanged, PieceBuilt, BuildRejected{reason}, PieceDamaged, PieceEdited, EditRejected, DoorToggled{angle}, PieceRemoved{Destroyed/Collapsed}. Emitted in a fixed order. |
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
| `building.rs` | Facing quantisation (`GetAngles`, applied to the Unity yaw so 45° ties match), snap formulas (`Round` = half to even), virtual planes (wall / floor bottom-top, lowered a storey when above the player's middle / 35° ramp), slot identity incl. the roof/ramp pair rule, every shape's prefab colliders (boxes and the original low-poly meshes), door panels and hinges, edit boxes, support adjacency | `building.md` §3.1, §4, §5.1, §6; the four `Resources/*.prefab` |
| `rng.rs` | Seeded SplitMix64 | replaces `Random.InitState` (`combat.md` §7) |

Building values used: grid 5 × 3.5 m, `sizeXY` 4.25, ranges wall 5.525 / floor+roof 7.44 / ramp 8.925 m
(ramp `<=`, others `<`; walls not behind the player), no-build radius `sizeXY/3`, ground support
within `sizeXY/2`, piece HP `round(150 × HPMultiplier)`, cost 10 (free with unlimited materials),
melee material refund `ceil(budget × hpLost / maxHp)`, collapse after 0.3 s, edit range factor ×
4.25 from the player's centre, edit masks from `edit_patterns` (invalid mask = refused).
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
   No knockback, dive/glide, bounce pads or god mode yet (no Practice source of them).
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
8. **Match flow.** No `GameManager` state machine: the match is "started" at tick 0 (the original
   Practice waits 3 s), no win condition (Practice has none). Out of bounds: no parkour
   checkpoints; every mode uses the Practice map's bounds and spawn points.
9. **Timers on ticks.** Reload 2.24 s = 45 ticks (2.25 s); everything else in the classic kit lands
   on whole ticks. The fire cooldown allows 1e-4 s of f32 slack (60/46.153847 RPM is 1.3000001 s).
10. **Auto-reload** when the magazine empties **(inferred)**; projectile and burst weapons are not
    implemented (the classic kit has none).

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
SCAR climbing), `map_edge` (off the map and back to spawn).
