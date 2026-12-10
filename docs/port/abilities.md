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
