# `rusty1v1-sim`: the authoritative rules (Task 03)

Engine-free Rust crate (`crates/sim`) holding every rule Practice needs: movement and collision,
health/armor/respawn, the classic-kit weapons, dummies, building and edits. The Bevy client
(Task 04+) and the dedicated server (Task 09) both run it; offline modes run it in-process.
Numbers come from the data pack (`data/original/*.ron`, [datapack.md](datapack.md)); rules cite
`docs/map/*`. Guesses are marked **(inferred)**.

## Rules of the crate

- No Bevy, no I/O, no threads, no wall clock, no global state. Dependencies: `rusty1v1-data`,
  `glam`, `serde` (derive only, for inputs/events).
- Randomness only from `rng::Rng` (SplitMix64) owned by the `World`, seeded by `World::new`.
- f32 throughout (the original is f32 too). No `target-cpu=native`, no SIMD-specific code.
- Same data + mode + seed + inputs ⇒ same events and the same `World::state_hash()`
  (FNV-1a over all mutable state). Tested by `tests/determinism.rs` (2 players, 3000 random ticks).

## Model

| Piece | What |
|---|---|
| `World::new(&DataPack, mode, seed)` | Copies what it needs into `Config` (player params, the `ModeInfo`, map layout, building file, the starting weapons), places the map's dummies. Players join with `add_player` (single spawn points in join order). |
| `World::step(&[PlayerInput]) -> Vec<SimEvent>` | One fixed step of `Config::dt` = **0.05 s** (Unity `Fixed Timestep`, `player.md` §2, §14). |
| Queries for clients (Task 04) | `World::placement` (where a piece would go and why not), `World::edit_target`, `World::in_edit_range`, `World::aim_point`, `building::tiles`. Read-only; the rules run the same code. |
| `script::{Scenario, Script}` | The scenario format and its driver, shared by `simcli` and the client's `--script`. |
| `EntityId` (`u32`) | Avatar index: dummies first, then players. `PieceId` (`u32`) increases, never reused. No ECS. |
| `PlayerInput` | Per player, per tick: move x/y, look yaw/pitch (radians; Bevy convention, 0 faces -Z), jump, crouch (toggle), fire (held), aim (held), reload, hotbar slot, build-piece hotkey, place (held), rotate (ramps), edit (final tile mask). No sprint/walk key: sprint is always on (`player.md` §0.5). Missing input = stand still, same look. |
| `SimEvent` | Spawned, Respawned, Jumped, Landed{drop}, CrouchChanged, ImmunityEnded, WeaponSwitched, ShotFired, Hit{target, distance, shots, headshots, damage}, Damaged{health/armor lost, cause}, Killed{killer, headshot}, ReloadStarted, Reloaded, BuildModeChanged, PieceBuilt, BuildRejected{reason}, PieceDamaged, PieceEdited, EditRejected, PieceRemoved{Destroyed/Collapsed}. Emitted in a fixed order. |
| Order inside a step | Collapse timers; then each avatar in id order: respawn countdown if dead; immunity countdown; (players) look → build/combat state → slot → movement (+ fall damage) → edit → place or weapons. |
| Timers | Respawn, immunity, reload, jump hold and collapse run on whole ticks (`ticks(s) = round(s / dt)`); the fire-rate cooldown is f32 seconds with the remainder carried, so the average rate equals the RPM. |

## What each module ports

| Module | Ports | From |
|---|---|---|
| `player.rs` | Speed tiers 6 / 4.5 / 2.0 m/s (sprint forced on, crouch = running tier, walk only below a 0.5 tier factor), weapon `BonusMoveSpeedMultiplier` (pickaxe x1.25 = 7.5 m/s), ground lerp `20*dt`, jump 5.5 m/s held 0.2 s (4 ticks), gravity -9.81 + extra -10 (x2 in the near-ground band), air control `Lerp(v, dir*4, airTime*0.15)` with input clamp 1.5, grounded hysteresis 0.08 / 0.2 / 0.5 m, slope limit 45°, crouch/legs collider, fall start Y, `ApplyHit` (armor first, pierce, clamp), heal overshoot to armor, eye height 1.5 (crouched 1.0), hitboxes | `player.md` §3.1–3.4, §4, §6.1; `vThirdPersonMotor.ControlSpeed/AirControl/ControlJumpBehaviour`, `vThirdPersonAnimator.cs:130-160` |
| `collide.rs` | Oriented boxes, sphere-vs-box push-out, ray vs box/sphere/capsule | (engine replacement) |
| `combat.rs` | Level-1 stats, `60/RPM` fire interval, falloff `max(0, 1 - |clamp(d,0,Min) - Max| / (Range - Max))`, `CalculateHitResult` (headshot multiplier per pellet, `< 1 → ceil`, else round half to even), pickaxe `(maxHP + maxArmor) * 10 %`, building damage flat per pellet, spread offset `uniform(±n)` per axis with `n = spread * (1 + ratio * IncreasePerShot)`, start ammo `ceil(MaxAmmoCapacity * pct)` | `combat.md` §3.1–3.4, §8; `CombatHelper.cs:249-306`, `HitscanWeaponModel.GetShotHitInfos`, `RangedWeaponModel.GetShotOffset` |
| `world.rs` | Starting weapons (classic kit, `brainstorm.md` §1.16), hotbar + equip delay, magazine/reload (gradual shotgun shells, firing cancels them), tap-to-fire vs hold, pellet combining (first pellet's distance), nearest-hit ray, death, respawn `max(RespawnDelay, 2 s)` at a random single spawn, `RespawnStartingArmor`, spawn immunity, siphon, fall damage `(int)(curve(x/9.9) * 100)` piercing armor, dummies (`StartingBot*`, 5 s respawn, one-hit flag); building placement/validation/damage/edit/collapse | `player.md` §3.4, §6; `combat.md` §3.2; `modes.md` §8.1–8.2; `building.md` §3–6 |
| `building.rs` | Facing quantisation (`GetAngles`, applied to the Unity yaw so 45° ties match), snap formulas (`Round` = half to even), virtual planes (wall / floor bottom-top / 35° ramp), slot identity incl. the roof/ramp pair rule, piece colliders (full and edited), support adjacency | `building.md` §3.1, §4, §5.1, §6 |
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
4. **Shots** start at the camera pivot (feet + 1.5 m, crouched 1.0) along the look direction, not from
   the 2.57 m-behind camera then the muzzle. Melee is a ray of the weapon's `range` from the same
   point, resolved at the trigger tick, instead of a `BoxCast` of `_hitBoxCastExtends` on an
   animation event.
5. **Spread ratio.** The shooter's client used the crosshair's UI size (frame-rate and layout
   dependent); the sim uses `_defaultSpreadRatio` 0.5, which is what every other client computed for
   the same shot. Bloom is therefore constant (`1 + 0.5 * IncreasePerShot`).
6. **Hitboxes.** Body = the root capsule (layer Player is in the shot mask); head = a sphere
   **(inferred)** (`player.aim`, datapack.md). The real bone colliders follow the animation.
7. **Building aim.** The virtual planes and snap formulas are the original's; the raycast against
   existing pieces and the 3-step fallback cascade are replaced by one fallback slot (the cell in
   front). Support/adjacency uses piece bounds that share an edge or face (≥ 1.25 m of contact)
   instead of probe spheres at intersection points **(inferred equivalence)**. Edited walls and floors
   collide as their remaining tiles; edited ramps and roofs keep the full collider, and the roof
   collides as a flat slab **(inferred)**.
8. **Match flow.** No `GameManager` state machine: the match is "started" at tick 0 (the original
   Practice waits 3 s), no win condition (Practice has none), no map bounds / out-of-bounds respawn.
9. **Timers on ticks.** Reload 2.24 s = 45 ticks (2.25 s); everything else in the classic kit lands
   on whole ticks. The fire cooldown allows 1e-4 s of f32 slack (60/46.153847 RPM is 1.3000001 s).
10. **Auto-reload** when the magazine empties **(inferred)**; projectile and burst weapons are not
    implemented (the classic kit has none).

## (inferred) list

Head hitbox (radius 0.16 × 0.95, centre at the capsule top); dummy immunity none; dummies do not
move or fall (static targets, feet at y 0 under the 0.09 plane); random single spawn on respawn;
auto-reload; the roof collider; edited ramp/roof colliders; adjacency rule; `timeBetweenBuilds`
0.01 s; the ramp rises along the facing direction; left/right of edit tiles (datapack.md).

## Open questions

1. Map bounds (`Map.MinGroundSize`, `PlayerBoundaries`) are not in the data pack; a body that walks
   off the Practice ground falls forever (sub-steps capped at 64 per tick).
2. Real crosshair bloom needs `CrosshairController`'s scene sizes (`_defaultSpread`, `_minSpread` 10,
   `_maxSpread` 50) and a frame-rate model; worth it only if aim feel differs in play.
3. Bone hit colliders for the animated `PolyPlayer` (Task 07 animation data) would replace the head sphere.
4. The original's ramp rush relies on raycasts hitting the ramp being stood on; with the plane-only
   aim, a new ramp lands one storey up only once the feet are in the upper part of the current ramp
   (see `tests/building.rs::ramp_rush_climbs`). Check against real play.
5. Whether piece placement should push the player out like `BuildingPart`'s 0.05 s trigger phase.

## Running it

```sh
cargo test -p rusty1v1-sim                      # unit + scenario + determinism tests
cargo run -p simcli -- scenario tools/simcli/scenarios/practice_basics.ron   # per-tick log + summary
cargo run -p simcli -- scenario tools/simcli/scenarios/dummies.ron --quiet   # summary only
cargo run -p simcli -- scenario <file> [--ticks N] [--seed S] [--json]
```

Scenarios (`tools/simcli/scenarios/`): `practice_basics` (walk, jump, crouch, pickaxe speed),
`box_1x1` (4 walls, occupied slot, door edit, walk out), `dummies` (each weapon at the dummies),
`pickaxe_wall` (2 swings), `ramp_fall` (`Arena`: 4-storey ramp rush, 13.9 m fall, 18 damage).
