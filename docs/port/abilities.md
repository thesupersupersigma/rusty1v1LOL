# Champions and abilities (Task 16)

The original's champions: 11 `ChampionData` assets (`EXP/Resources/Champions.asset`), each with one active ability, a
passive from champion level 3 and an empty ultimate slot; 26 `Ability` assets (24 in the `Abilities.asset` registry,
Poseidon's two outside it). Map: `docs/map/combat.md` §3.6 (every number), code
`DEC/Justplay/Gameplay/Abilities/` (`DEC` = `ignored/decompiled/1v1`). Data here: `data/original/abilities.ron`
(datagen from `ignored/re/combat/abilities.csv`, `ability_levels.csv`, `champions.csv`), every value keyed by its C#
field name per champion level 0..10 (`AbilityDef::value(level, key)`).

## 1. Where abilities apply

**Every human player has a champion in every mode** (`PlayerChampion.Awake`, `DEC/PlayerChampion.cs:18-30`): the
`ChampionID` player property, or `GameProperties.DefaultChampion` = `lol.1v1.champions.quick` when empty. Nothing in
`ModeInfo` turns abilities off; only LOL Ball switches them off while a player holds the ball
(`LOLBallManager.cs:146-149`: `CanUseAbilities = false`, passives off). Bots never get one (`!_player.IsBot`). Modes
only scale the cooldowns (`ModeInfo.AbilityCooldownMultiplier`: 0.1 in WeaponTest, 1 elsewhere) and the unused
ultimate charge (`UltimateChargeRate`).

Here: the room gives every joining player the champion of their `Hello` (protocol 9; unknown or empty = Quick) with
`World::set_champion`, offline (the in-process room) and online alike. `simcli` scenarios and sim tests that add a
player without a champion run exactly as before (no ability state, same hashes).

## 2. Champion level: 10 for everyone (decision)

The original's level came from shards and coins (`UserChampions.UpgradeChampion`, `ChampionUpgradeCosts`): shards
from gacha boxes and the battle pass, whose contents are remote config, and coins that were also sold. None of that is
on disk as earned progression, so (brainstorm 1.26: all cosmetics and champions unlocked, nothing locked) **every
champion is unlocked at level 10** (`abilities::DEFAULT_LEVEL`), the level `PartyInfo.CustomChampionLevel` gives
every player of a friendly battle (`DEC/PartyInfo.cs:136`). A client never sends a level; the server sets it. One
constant to change if an earned level system comes (Task 17).

Consequence: every passive is on (level >= 3), and cooldowns, ranges and the like are their level-10 values.

## 3. The core (`crates/sim/src/abilities/mod.rs`)

| Original | Here |
|---|---|
| `PlayerChampion.SetupChampion` → `PlayerAbilities.SetupAbilities`: active into the first empty of 2 slots (level >= 0), passive (level >= 3), ultimate (none assigned) | `World::set_champion(id, champion, level)` → `Kit` |
| `PlayerAbilitySlot`: `CurrentStock`/`MaxStock` (`IStockAbility`: Dash `MaxStock`, Leap `MaxStocks`, Royal Decree `MaxStock` 2), `CurrentCooldown`, `CurrentReuseDelay`, `IsActivated` | `Slot { stock, max_stock, cooldown, reuse, activated, ends }` (seconds, counted with `cfg.dt` like `Time.deltaTime`) |
| `HandleInputs`: `Ability1` (52, Q) → slot 0, `Ability2` (54, T) → slot 1, when `IsMine && CanAct && CanUseAbilities` | `PlayerInput::ability: Option<u8>`; the step drops the presses of players who cannot act (match not running, frozen, downed) |
| `CanPerformActiveAbility`: `CanAct && !IsFrozen` and `CanBePerformed` (a stock, no reuse delay, not activated, ultimate charged) and the ability's own `CanBePerformed` | `abilities::can_perform` → the family's `can_perform` |
| `PerformActiveAbilityRPC`: `ActiveAbilityUsed`, `ability.Perform`, `ActivateAbility` (reuse delay when `MaxStock > 1`), then unless `IPersistentAbility`: `ApplyCooldown` + `DeactivateAbility`, after `GetDuration` for an `IDurationAbility` | `perform` → the family's `perform`; `Slot::ends` = the tick the duration ends; `finish` |
| `ApplyCooldown`: a full slot starts `GetCooldown(level) * AbilityCooldownMultiplier`; a stock goes. `Update`: full → cooldown 0, else `ReduceCooldown(dt)` (at <= 0 a stock back, cooldown full again); reuse delay counts down | `apply_cooldown`, `update_slots`, `reduce_cooldown` |
| `CancelActiveAbilityRPC`: the slot's token cancels the pending cooldown and deactivation; `ICancelableAbility.Cancel` | `cancel` → the family's `cancel` |
| `OnDiveStateChanged(true)`: every slot `ResetCooldown` | `after_step` on a `DiveChanged` to a dive |
| A respawn instantiates a new `PlayerController`: fresh slots | `on_spawn` (from `reset_avatar`) |
| `ChannelAbility(duration, playAnimation)`: `IsChannellingAbility` (no shooting, aiming, reloading: `WeaponsController.cs:392, 1050`; no building: `PlayerBuildingManager.cs:264`), weapons hidden, IK off, `PowerUp` bool | `abilities::channel`; the step masks those inputs; `Kit::power_up` for the animator |
| `PlayerStatusEffects` (`AddStatusEffect` with `AddAsNewEffect` / `RefreshDuration` / `CancelApplication` / `Stackable`; durations tick; all removed on death) | `Status`, `add_status(.., Reapply)`, `remove_status`, `tick_statuses`, `on_death` |
| `ApplySpeedMultiplier(pct)`: `generalSpeedMultiplier *= 1 + pct/100`, scaling the speeds like the weapon's `channelSpeedMultiplier` (`vThirdPersonController.cs:243-276`) | `StatusKind::Speed` → `player::Mods::speed`, multiplied into `Avatar::speed_mult` |
| `PlayerHealth.DefenceMultiplier`, `PlayerController.OffenceMultiplier`, multiplied in by statuses and passives | `StatusKind::Defence` / `Offence` → `damage_mult`; used in weapon hits (`CalculateDamageResult`), weapon and prop blasts, and ability hits |
| `IDamageModifier.GetBonusFromDamageModifiers` (Ambush), added to the rounded weapon damage (`CalculateHitResult`) | `damage_bonus` → the families |
| `PlayerHealth.SetPlayerImmunity` | `StatusKind::Immune` (`World::damage` ignores the hit) |
| `CombatHelper.CalculateAbilityDamage`: `ceil((PowerScore * 0.4 + 200) * multiplier)` | `ability_damage` (power score: the champion's, 0 for all 11) |
| `ProcessHitDamage(attacker, ability, hitInfo, multiplier)`: `+ ability damage`, `x DefenceMultiplier`, `x OffenceMultiplier` (not on oneself), `TakeHit(..., (int)damage)`; `ShouldProcessHit` with `CanHitAllies`/`CanDamageSelf` (false for every ability) | `hit_player` (`DamageCause::Ability`, `AbilityEvent::Hit`) |
| `ExplosionProcessor.ApplyDamage` with an ability id: players `ProcessHitDamage(ability, DamageToPlayers)`, builds `DamageToBuildings` flat; the shared knockback | `projectile::Blast::Ability`, `abilities::explode`, `explosion_data` |

Movement changes go through `player::Mods` (speed, gravity, rooted, a forced velocity), built each step by
`abilities::mods` from the statuses and the families. With no champion every hook returns at once and every
multiplier is exactly 1, so nothing else changes.

**Networking.** The server is the authority: a press is an input; the slots, statuses and the families' state are in
`WorldState::abilities` (hashed, sent whole in the snapshot's `Ext` when it changed), so clients predict them like
the rest. The original's `PhotonNetwork.Time`-synced durations (`GetNetworkSyncedAbilityDuration`) become ticks.

**Events.** `SimEvent::Ability { player, what }`: `Used`, `Failed`, `Cooldown`, `Ended`, `Cancelled`, `Hit`, `Status`,
`Passive`, and each family's own (`mobility::Event`...), for the client's effects, sounds and animations.

**Combust's blast (flag).** `ExplosionProcessor.ApplyDamage` passes `ExplosionData.DamageToPlayers` (40) straight as
the multiplier of `CalculateAbilityDamage`: `ceil(200 * 40)` = 8000 damage, a kill (`DEC/Justplay/Explosions/
ExplosionProcessor.cs:99-105`); `CombustAbility.GetDamageMultiplier` scales the same field by 0.01 but only feeds the
ultimate charge. The port follows the code.

## 4. Families (Part B)

| File | Abilities |
|---|---|
| `abilities/mobility.rs` | Dash (Quick) + On The Run, Leap (Violet) + Death From Above, Bat Swarm (Fang) + The Thirst, Shadow Clone (Shadow) + Ambush, Sprint and Slice (unused) |
| `abilities/offence.rs` | Combust (Pyro) + Inescapable Heat, Electro Orb (Electro) + Conductivity, Dragon's Grasp (Jade Dragon) + Spiritual Presence, Aqua Cannon (Poseidon) + Ocean's Fury, Electrostorm and Smoke Cloud (unused) |
| `abilities/defence.rs` | Barrier Shockwave (Sentinel) + Protective Armor, Royal Decree (Caesar) + City Of Gold, Snowball (Frosty) + Frosty Recovery |

Each family's section below says, per ability, what is 1:1, what is **(inferred)** and what is missing.

Tests: `cargo test -p rusty1v1-sim --test abilities` (the core: slots, stocks, reuse delay, duration, respawn and dive
resets, ability damage and multipliers, speed statuses, the channel, determinism and restore).

## Mobility (B1)

Code: `crates/sim/src/abilities/mobility.rs` (state: `mobility::State`, per player a `Player` and the Shadow Clone
decoys; hashed and snapshotted), client `crates/client/src/ability_fx_mobility.rs`. Tests:
`cargo test -p rusty1v1-sim --test abilities_mobility` (15, numbers worked out in each). Scenarios:
`tools/simcli/scenarios/ability_{dash,leap,bat_swarm,shadow_clone}.ron` (Sprint and Slice belong to no champion: the
tests give them to a kit). `DEC/` = `ignored/decompiled/1v1/`, `A/` = `DEC/Justplay/Gameplay/Abilities/`. Numbers are
level 10 (§2).

A press whose direction comes from this tick's input (Dash, Leap, Slice) is performed by the core before the inputs
reach the family, so it waits (`Player::pending`) until `mobility::before` reads the input in the same step.

### Quick: Dash + On The Run

| Rule | Status |
|---|---|
| 3 stocks (`MaxStock`), reuse delay 0.25 s (`ReuseDelayTime`), cooldown 5 s | 1:1 (core, `A/DashAbility.cs:49-57`) |
| Direction: the move input turned by the body (`TransformDirection(input.x, 0, input.y)`), the forward when shorter than √0.05; bots use their velocity | 1:1 (`A/DashBehaviour.cs:135-162`); the bot branch kept though bots have no champion |
| Velocity `direction * Speed` (65) every fixed step, gravity and the controller off, no jump or crouch | 1:1 (`DashBehaviour.cs:68-75, 125-133`): `Mods::velocity`; jump/crouch presses dropped |
| Lasts `Distance / Speed` = 0.138 s, counted per frame: 3 ticks, 9.75 m | 1:1 (`UpdateDuration`, `:116-123`) |
| Ends with the velocity set to `_previousVelocity` (the input direction, ~1 m/s) | 1:1 (`DisableDash`, `:61-66`) |
| A second dash while one runs ends the first | 1:1 (`PerformDash`, `:44-49`; unreachable with the 0.25 s reuse delay) |
| Players' colliders ignore each other during the dash; `DashPhysicMaterial`; `PostDashDelay` (only the animator's damp time and the collision ignore) | moot: the sim has no player-player collision and no friction materials |
| Sound `Dash`, `DashEffect`, tint (0.79, 0.90, 1) | sound 1:1 (`DashSFX.ogg`); effect and tint: stand-in streak |
| Animator: `SetBool(DashAnimation, ..)` | `DashAnimation` is empty in `Dash UX.asset`: no parameter set |
| On The Run: `TimeSinceInCombat = min(TimeSinceAttacked, TimeSinceDamaged)` ≥ `TimeUntilTrigger` (6 s) → `ApplySpeedMultiplier(45)`, below → removed; only with `CanAct`, the match not over and the passive on | 1:1 (`A/OnTheRunBehaviour.cs:34-48, 67-92`): `StatusKind::Speed` 45 |
| `TimeSinceAttacked` = 0 on firing a weapon that is neither consumable nor restorative, counts only while `CanAct`; `TimeSinceDamaged` = 0 on a hit with a damager, counts always; both 0 at spawn | 1:1 (`WeaponsController.cs:377, 1150-1153`, `PlayerHealth.cs:166, 476-479`): the family's own clocks (not the core's `Kit::last_attacked/last_damaged`, which count damage dealt and start "never") |
| `OnTheRunSFX` (owner), speed lines, camera zoom, `RunSpeedMultiplier` animator float | sound 1:1; HUD/camera/animator: `Event::Boost` for the HUD and animator owners |

### Violet: Leap + Death From Above

| Rule | Status |
|---|---|
| 2 stocks (`MaxStocks`), reuse delay 0.5 s (`_reuseDelayTime`), cooldown 7 s | 1:1 (core) |
| `PerformLeap`: `LeapDistance` (4) along the move input turned by the body (forward under √0.05), `LeapHeight` (22.5) up; `CustomJump` sets the velocity, `jumpCounter = 0` | 1:1 (`A/LeapAbility.cs:39-56`, `DEC/Invector/CharacterController/vThirdPersonController.cs:155-169`) |
| Air control 0 for `_airControlOverrideDuration` (0.8 s) or until grounded | 1:1 (`OverrideAirControl`, `:171-186`): `Mods::air_control` |
| `ResetLastYPosition`: the fall does no fall damage | 1:1 (`PlayerController.cs:957-960, 859-866`) |
| An aim stops (`SetWeaponZoom(isManual: true)`) | 1:1; held aim re-aims after Rewired's short press like any stopped aim |
| `ForceReloadAllWeapons(100)`: each ammo weapon's reload cancelled, `min(size - mag, floor(size * pct))` from the reserve | 1:1 (`WeaponsController.cs:2320-2334`, `WeaponModel.cs:324-334, 397-412`) |
| `LeapSFX`, `SpawnVFX` | sound 1:1; effect: stand-in ring |
| Death From Above: the grounded state changing ends the slow fall; landing makes it available (`_isSlowDownAvailable`) | 1:1 (`A/DeathFromAboveBehaviour.cs:75-83`) |
| Starting to aim in the air (passive on) starts it, stopping ends it | 1:1 (`:60-73`); seen after the step's move, as the aim changes after the move |
| On: `extraGravity *= 0.015`, `useGravity = false`, air control 0 for `SlowDownDuration` (3 s), `KnockbackMultiplier *= 0.1`, `jumpCounter = 0`, velocity × 0.15, used up | 1:1 (`:90-116`): `Mods::{gravity, use_gravity, air_control}`, `knockback_multiplier` in `projectile::knockback` |
| Off after `SlowDownDuration` (`_slowDownTimer`) or on death; `ResetAirControl` (also ends a leap's override) | 1:1 (`:38-48, 117-127`) |
| `DeathFromAboveSFX` (owner), HUD effect 4 | sound 1:1; HUD effect: `Event::SlowFall` for the HUD owner |

### Fang: Bat Swarm + The Thirst

| Rule | Status |
|---|---|
| Duration 4 s (`IDurationAbility`), cooldown 12 s afterwards | 1:1 (core) |
| `SetState(true)`: god mode (flies, gravity off), immune, faded, not targettable, colliders off | 1:1 (`A/BatSwarmBehaviour.cs:93-106`): `Mods::{velocity, collide}`, `StatusKind::Immune`; shots, projectiles and blasts pass through (`mobility::intangible`) |
| Fly speed lerps from `target + InitialSpeedBurstPercent% * sprint` (15.9) to `(1 + FlySpeedBonusPercent%) * strafeSprintSpeed` (9.9) over `InitialSpeedBurstDuration` (1 s) | 1:1 (`LerpFlySpeed`, `:121-139`) |
| `ControlFlyBehaviour`: `flySpeed * (camera forward * input.y + camera right * input.x)`; held Crouch down, held Jump up | 1:1 for the camera part (`vThirdPersonMotor.cs:568-583`); **(inferred)** Jump/Crouch: `PlayerInput` has presses, not held buttons, so a press climbs/dives for its tick |
| `IsGrounded = false`, an aim stops, `ChannelAbility(duration, playAnimation: true)` | 1:1 (`:53-75`) |
| `Ability1` pressed during the flight cancels it (`ActiveAbilityFailed` fires too) | 1:1 (`:45-51`); **(inferred)** not on the starting press (the original's `async` start makes the same frame miss it) |
| A cancel ends the flight, the channel and starts the cooldown at once | 1:1: `WaitForSeconds` suppresses the cancellation (`AsyncHelper.cs:56-59`), so `ApplyCooldown`/`DeactivateAbility` run on; `mobility::cancel` does it only while the slot is still activated (a core that does it first is not doubled) |
| A dive or the match's start ends the flight (the slot stays activated until its duration) | 1:1 (`OnDiveStateChanged`, `OnGameStarted`, `:108-119`) |
| The end: `AppearVFX` + sound again, `ResetLastYPosition`, fly speed back, `SetState(false)` | 1:1 (`:76-85`) |
| `BatSwarmActivationSFX`, `AppearVFX`, `BatSwarmVFX`, camera settings, HUD effect 3 | sound 1:1; effects: stand-ins (a puff, circling dots; the body hidden instead of faded); camera/HUD: not done here (owned elsewhere) |
| The Thirst: every hit the player deals (weapon, ability, blast; not on oneself) heals `Max(RoundToInt(Damage * DamageSiphonPercent * 0.01), 1)` health (15 %), banker's rounding, up to the max, never armor | 1:1 (`A/TheThirstBehaviour.cs:26-35`, `PlayerHealth.cs:528-541, 688-710`); `Damage` is the hit before clamping (the core now passes it, see below); (inferred) not on a dead body |

### Shadow: Shadow Clone + Ambush

| Rule | Status |
|---|---|
| A decoy (`ShadowCloneController`) where the player stands, with the player's velocity, for `DecoyDuration` (3 s) | 1:1 (`A/ShadowCloneBehaviour.cs:129-134`, `ShadowCloneController.cs:119-152`, `vThirdPersonDummy.cs`); it moves as a body without input (the player's motor) |
| Any hit by an enemy dissipates it: hitscan, melee, projectiles (`Target::Decoy`), blasts | 1:1 (`HitShadowCloneRPC`, `:154-175`); the owner's and teammates' shots pass (`PlayerNoCollision`); its knockback (`IKnockbackable`) is **missing** |
| Teleport along the horizontal velocity (forward under √0.05) over `TeleportDistance` (7), a sphere of 0.5 cast from the centre against `TeleportColliderMask` (Default, 7, Wall, Ramp, Roof, Ground, InvisibleWall: map solids and pieces but floors; no props, no players), stopping 0.5 short | 1:1 (`:73-102`); the cast is sampled every half radius and bisected, a solid it starts in ignored as in Unity |
| Invisible (`StatusKind::Invisible`) and not targettable for `InvisibilityDuration` (1.5 s), `SpeedMultiplier` (30 %) faster, weapons away for 1.5 + `ReappearDuration` 0.5 s | 1:1 (`PerformInvisibility`, `:45-71`) |
| Everyone's renderers dissolve (the owner's too); owner and teammates see `InvisibilityEffect`; `ShadowCloneDisappear` (owner), `ShadowCloneReappear`, `ReappearEffect`, a 0.5 s dissolve back | sounds 1:1; hidden body 1:1; effects: stand-ins (rings, puffs), the reappear is instant |
| The decoy drawn as the owner (skin, rim outline, indicator, a weapon clone) | the owner's character in its skin, idling **(inferred)**; outline, indicator, weapon clone missing |
| Ambush: a weapon hit whose direction (hit point − `DamagerPos`) is within `BackAttackAngle` (60°) of the victim's forward adds `BonusDamageMultiplier` (0.3) of the damage, `ceil` below 1 else rounded; only the shooter's own passive | 1:1 (`A/AmbushDamageModifier.cs:20-35`) through the core's `damage_bonus`; **(inferred)** `DamagerPos` = the shooter's camera pivot (the shot ray's origin) |
| `SuccessfulHitVFX` at the hit, `AmbushSFX` (shooter), ` <sprite=0>` on the damage number | sound 1:1 (the client recomputes the rule on the hit); effect: stand-in; damage-number sprite: missing (HUD) |

### Unused: Sprint and Slice

| Rule | Status |
|---|---|
| Sprint: `ApplySpeedMultiplier(SpeedBonusPercentage)` (160) for `SpeedDuration` (4 s, `IDurationAbility`), removed if alive | 1:1 (`A/SprintAbility.cs:14-47`) |
| Sprint's sounds, effects, animator float, camera | no UX asset on disk: silent, `Event::Sprint` (stand-in ring) |
| Slice: `ToggleSliceState(true)` channels the **last** slice's `_sliceDuration` + `PostDashActionDelay` (it runs before the new duration is set: 0.35 s the first time) | 1:1 (`A/SliceBehaviour.cs:67-84, 103-116`) |
| Direction: the camera's forward (with pitch); velocity `direction * Speed` (70) for `Distance / Speed` (3 ticks, 10.5 m), then stopped | 1:1 (`:38-45, 86-92`) |
| Each fixed step a sphere of `SliceHitboxSize` (1) from `_previousPosition` (one step ahead, never moved) for the distance to the body: living players of other teams, once each, take `ProcessHitDamage(PercentageDamage)` | 1:1 (`:38-57, 141-154`): reaches 2.5-8 m ahead, so a player right in front is not cut (as the original) |
| `PercentageDamage` 20 → `CalculateAbilityDamage` = ceil(200 × 20) = **4000** (a kill) | 1:1 as written (same flag as Combust's blast) |
| Trail, hit effect, sound, `SliceAnimation` bool, camera | no UX asset on disk: stand-ins, silent |

### Bots

Bots have no champion (§1). The original's Battle Royale bots skip players that are not `IsTargettable`
(`DEC/Justplay/Bots/BotUtils.cs:50`, `BotAttacking.cs:149`); Bat Swarm and Shadow Clone's invisibility clear it
(`SetTargettableState`). Ported in `brbots::viable_target` and the attack state's check (`mobility::targettable`).
Zombies and tutorial bots never look at it in the original either.

### Shared changes (B1)

- `player::Mods`: `air_control`, `use_gravity`, `collide` (defaults change nothing).
- `event::Target::Decoy(u32)`; `World::cast` / `apply_hit`, `projectile::sweep` / `explode` / `knockback` ask
  `mobility` (decoys, intangible flyers, Death From Above's knockback).
- `World::damage` passes the hit's damage (`DamageData.Damage`) to `abilities::on_damaged`, not the health and armor
  lost (they differ on the killing hit).
- The core's Bat Swarm test no longer presses the slot again mid-flight (that cancels it now).

### Animator triggers the mobility abilities fire (for the Abilities layer's owner)

| C# | When | Sim signal |
|---|---|---|
| `SetBool(DashAnimation, true/false)` | dash start / end | `Event::Dash`; the parameter name is empty in the asset |
| `SetFloat(RunSpeedMultiplier, 1 + 45 %)` / `1` | On The Run on / off | `Event::Boost` |
| `SetBool(PowerUp, true/false)` via `ChannelAbility(.., playAnimation: true)` | Bat Swarm start / end | `Kit::power_up` |
| `CrossFadeInFixedTime("Jump"/"JumpMove")` (`CustomJump.SetJumpAnimation`) | leap | `Event::Leap` |
| `SetFloat(SprintSpeedAnimationID, ..)` / `1` | Sprint start / end | `Event::Sprint` (UX asset missing) |
| `SetBool(SliceAnimation, true/false)` | slice start / end | `Event::Slice` (UX asset missing) |
| none | Shadow Clone (`playAnimation: false`), Death From Above, The Thirst, Ambush | |
