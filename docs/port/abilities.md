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

**Combust's blast (checked, B2).** `ExplosionProcessor.ApplyDamage` does pass `ExplosionData.DamageToPlayers` straight as
the multiplier of `CalculateAbilityDamage` (`DEC/Justplay/Explosions/ExplosionProcessor.cs:99-105`), but the
`ExplosionData` it gets is not the asset's: `CombustBehaviour.SpawnExplosion` copies the level's struct and does
`explosionData.DamageToPlayers *= 0.01f` before `ExplosionSpawner.SpawnLocally` (`AB/CombustBehaviour.cs:163-165`).
What ships is a multiplier of 0.4: `ceil(200 * 0.4)` = 80 per player in the blast, as `docs/map/combat.md` §3.6 says.
`offence.rs` scales it the same way before `abilities::explode`.

## 4. Families (Part B)

| File | Abilities |
|---|---|
| `abilities/mobility.rs` | Dash (Quick) + On The Run, Leap (Violet) + Death From Above, Bat Swarm (Fang) + The Thirst, Shadow Clone (Shadow) + Ambush, Sprint and Slice (unused) |
| `abilities/offence.rs` | Combust (Pyro) + Inescapable Heat, Electro Orb (Electro) + Conductivity, Dragon's Grasp (Jade Dragon) + Spiritual Presence, Aqua Cannon (Poseidon) + Ocean's Fury, Electrostorm and Smoke Cloud (unused) |
| `abilities/defence.rs` | Barrier Shockwave (Sentinel) + Protective Armor, Royal Decree (Caesar) + City Of Gold, Snowball (Frosty) + Frosty Recovery |

Each family's section below says, per ability, what is 1:1, what is **(inferred)** and what is missing.

Tests: `cargo test -p rusty1v1-sim --test abilities` (the core: slots, stocks, reuse delay, duration, respawn and dive
resets, ability damage and multipliers, speed statuses, the channel, determinism and restore).

## Offence (B2)

Code `crates/sim/src/abilities/offence.rs`, client `crates/client/src/ability_fx_offence.rs`, tests
`cargo test -p rusty1v1-sim --test abilities_offence`, scenarios `tools/simcli/scenarios/ability_{combust,electro_orb,
dragons_grasp,aqua_cannon}.ron`. `AB` = `DEC/Justplay/Gameplay/Abilities`. Champion ids: Pyro = `magma`, Electro =
`tron`, Jade Dragon = `jade`, Poseidon = `poseidon`. Numbers at level 10, power score 0.

**Shared.** Statuses now land on anyone (`PlayerStatusEffects` is on every `PlayerController`): a player without a
champion (bots, dummies, simcli players) gets a kit with no champion that only holds statuses (`abilities::status_kit`,
`NO_CHAMPION`). Burns, slows and immobilisation work on them; worlds without champions never make one.

| Rule | Original | Status |
|---|---|---|
| A projectile of this family: closed-form flight, despawn after `Lifetime`, a sphere swept each step | `DEC/Justplay/Projectiles/Projectile.cs:77-90, 172-224` | 1:1 (`projectile::sweep`; the chain's player cast is its own, players and heads only) |
| A shot leaves with the step's look: presses are read before the look applies, so the orb and the chain spawn after the step's moves | `ElectroOrbAbility.cs:48-50`, `DragonsGraspBehaviour.cs:97-98` | (inferred): the original reads the camera of that frame |
| `ImmobilizeStatus`: id `"ImmobilizeStatus"` whoever applies it, `RefreshDuration`; velocity zero, no gravity, movement locked | `DEC/Justplay/Gameplay/Data/Immobilize/ImmobilizeStatus.cs:277-337` | 1:1: a second one refreshes the first (`offence::immobilize`) |
| `CancelActiveAbilityRPC` cancels the slot's token, and `WaitForSeconds` suppresses the cancellation: the pending `ApplyCooldown` and `DeactivateAbility` run at once | `PlayerAbilitySlot.cs:173-176`, `PlayerAbilities.cs:163-183`, `DEC/Justplay/Utils/AsyncHelper.cs:56-59` | 1:1 in `offence::cancel` (calls `abilities::finish`); the core's `cancel` drops them, see the merge note |

### Combust (Pyro) + Inescapable Heat

| Rule | Original | Status |
|---|---|---|
| Channel `ChannelDuration` 1.25 s without `PowerUp`; slot activated `HeatWaveDuration` 3 s, then cooldown 11 s | `AB/CombustAbility.cs:9, 31-34`, `CombustBehaviour.cs:85` | 1:1 |
| Heat wave: trigger sphere of `HeatWaveRange` 7.5 m, centre 1 m above the user's feet, following him | `CombustBehaviour.cs:80-81, 138-147`, `CombustAura.prefab` (SphereCollider centre y 1) | 1:1 |
| Entering: not the user, not immune, not a teammate → remembered and burnt; leaving forgets | `CombustBehaviour.cs:121-136` | 1:1 (the capsule against the sphere) |
| Every `BurnReapplyInterval` 1 s since the press, the remembered are burnt again (at 1 s and 2 s; the blast at 3 s comes first) | `CombustBehaviour.cs:95-101` | 1:1 (UniTask's `Update` timing before `MonoBehaviour.Update`: inferred) |
| Burn: `DamagePerSecond` = `CalculateAbilityDamage(10 * 0.01)` = 20, `(int)(20 * 0.5 * defence * offence)` = 10 every 0.5 s for 3 s; a reapplication refreshes the duration only (`RefreshDuration`), the tick clock runs on | `CombustBehaviour.cs:71-79`, `Data/Burn/BurnStatus.cs:17, 44-60` | 1:1; the tick comes before the duration (`PlayerStatusEffects.cs:53-67`): 6 ticks per 3 s (3 - 60 x 0.05 leaves 2e-6) |
| After 3 s: a blast at the user's centre, `DamageToPlayers 40 * 0.01` = 0.4 → 80, builds 150, force 1000 / up 600, the user immune to it | `CombustBehaviour.cs:87-92, 157-166` | 1:1 (`abilities::explode`) |
| The user dies (`OnPlayerDisabled`): the wave goes without its blast | `CombustBehaviour.cs:168-172` | 1:1 |
| `TickBombIntervals` tints and sounds, vibration, `HUDEffect` | `CombustBehaviour.cs:102-106, 174-182` | client only; not drawn (UX asset not read) |
| Inescapable Heat: the **static** `BurnStatus.OnBurnApplied` (a new burn, not a refresh) gives every living holder `+35 %` speed for 3 s (`RefreshDuration`), whoever burnt whom; `SetCanBeTriggered` does nothing | `AB/InescapableHeatBehaviour.cs:17-27`, `InescapableHeatPassive.cs:20-22`, `BurnStatus.cs:41` | 1:1 (a burn on a Pyro speeds that Pyro up too) |

Test: a player 3 m away takes 6 burns + 80 by 3 s, 4 more burns after: 180.

### Electro Orb (Electro) + Conductivity

| Rule | Original | Status |
|---|---|---|
| Channel `ChannelTime` 0.5 s; the orb `AnimationDelay` 0.19 s (4 ticks) later from the shot ray's origin towards `AimPosition` (camera + 100 m) | `AB/ElectroOrbAbility.cs:36-52, 74-79`, `PlayerIK.cs:130` | 1:1 |
| Orb: speed 15, acceleration 2, life 10 s, `_projectileSize` 0.2 against map, builds, props and bodies (not heads); despawns on contact | `Electro Orb.asset`, `ElectroOrbProjectile.prefab` (`_collisionLayers`) | 1:1 |
| Whatever it touches: a zone at the point, radius `ZoneSize` 6.5 (`_colliderMarginSize` 0 in the prefab), `ZoneDuration` 4 s | `ElectroOrbProjectile.cs:29-41`, `ElectroOrbZone.cs:88-100, 127-130`, `ElectroField.prefab` | 1:1 |
| Per player in contact (the owner too): a tick when its cooldown is not > 0; ability damage `ZoneDamageMultiplier * ZoneTickInterval` = 0.025 → **5** (not 20: the multiplier is per second), then cooldown 0.25 | `DamagingAreaBehaviour.cs:42-123`, `ElectroOrbZone.cs:98` | 1:1. At 20 Hz the cooldown 0.25 - 5 x 0.05 leaves 7e-9 (> 0): a tick every **6** ticks (0.3 s), 14 hits in 4 s |
| A tick that hurt slows `-30 %` for 0.5 s (`MovementSpeedStatus`, id per source) | `ElectroOrbZone.cs:118-125` | 1:1 (statuses match by ability, not by source: two Electros' slows share one, inferred) |
| The owner dead: `SourcePlayer == null`, no more ticks | `DamagingAreaBehaviour.cs:113` | (inferred): the dead controller is destroyed |
| Conductivity: on a zone tick on its owner in his own zone, not immune, armour not full: `ceil(MaxArmor * (HealPercentagePerSecond / ZoneDuration) * 0.01)` = ceil(100 * 6 / 4 * 0.01) = **2** armour | `AB/ConductivityBehaviour.cs:49-66` | 1:1 (`Healed` event) |
| Zone particles' radius, HUD effects, sounds | `ElectroOrbZone.cs:102-175` | client: a translucent dome and its edge (stand-in) |

### Dragon's Grasp (Jade Dragon) + Spiritual Presence

| Rule | Original | Status |
|---|---|---|
| Channel `AnimationLockDelay` 0.5 s; the chain along the shot ray: speed 65, life 0.65 s, a 1.5 m sphere against player bodies and heads, then a 0.1 m sphere against terrain | `AB/DragonsGraspBehaviour.cs:89-104`, `DragonsGraspProjectile.prefab` (`_seperateTerrainCollision`) | 1:1 (players are checked first over the whole step, as the original) |
| A living enemy: `InterruptAbilities`, `ImmobilizeStatus` 0.5 s, damage `DamagePercent * 0.01` = 0.1 → 20 (`DamagingProjectile`) | `DragonsGraspBehaviour.cs:116-161, 163-179`, `AB/DragonsGraspAbility.cs:60-63`, `DEC/Justplay/Projectiles/DamagingProjectile.cs:10-38` | 1:1 |
| Immobilised: turned towards the grasper at `PlayerRotationSpeed` 720 deg/s, no input | `DragonsGraspBehaviour.cs:133-145` | 1:1 for the body (the sim's look is the body's: inferred) |
| Then pulled to `grasper + forward * 2 + right * 0.5` over `hit + ImmobilizeDuration + PullDuration - now` (0.4 s), `MoveTowards` per fixed step, then down onto the ground under the head | `DragonsGraspBehaviour.cs:49-71, 147-160` | 1:1; the `SweepTest` push-off (`PullCollisionHitOffset`) is left to the body's own collision (inferred); dummies are moved directly (inferred) |
| A teammate stops it without effect; a dead player or a build refunds (`RefundOnMiss` 5.5 s); nothing hit by the end of its life refunds | `DragonsGraspBehaviour.cs:106-113, 118-122, 163-179` | 1:1 (`abilities::reduce_cooldown`); a build also takes the 20 (`ProcessHitDamage` on `HitType.Building`) |
| Props, the Barrier Shockwave's barrier | `DragonsGraspProjectile.prefab` (`Barrier` layer) | props: refund, no damage (inferred); barriers: missing (defence family) |
| Chain and dragon-head VFX, `ChainsEffectDuration` HUD | `DragonsGraspBehaviour.cs:181-243` | client: a jade ball and a chain line (stand-in) |
| Spiritual Presence: any damage whose source is `TriggerAbility` (the grasp) gives `DefenceMultiplier x (1 - 60 * 0.01)` = 0.40000004 for 5 s (`RefreshDuration`) | `AB/SpiritualPresenceBehaviour.cs:30-36`, `Data/SpiritualPresence/SpiritualPresenceStatus.cs:13-35` | 1:1 |

### Aqua Cannon (Poseidon) + Ocean's Fury

| Rule | Original | Status |
|---|---|---|
| `ImmobilizeStatus` and a channel for `ChargeTime + Duration` = 5.5 s (rotation free); the slot's own duration is `Duration` 5 s, then cooldown 17 s | `AB/AquaCannonBehaviour.cs:131-160`, `AquaCannonAbility.cs:50-53` | 1:1 |
| After `ChargeTime` 0.5 s the beam; each update: aim at the crosshair's point beyond `MinDistanceToUseCrosshairsAimPoint` 5 m, else `MaxDistance` 60 m along the shot ray, from `centre + 0.5 up` (the lerp's `dt * 20` is 1 at 20 Hz) | `AquaCannonBehaviour.cs:161-175, 220-239` | 1:1 |
| What stops it: builds and map (a 0.15 m sphere cast); every enemy body within `PlayerHitRadius` 0.3 of it up to there (or 60.9 m) | `AquaCannonBehaviour.cs:290-327` | 1:1; the 0.15 m cast is a ray here (inferred) |
| `_timeFromLastDamage += dt`, at `FireRate` 0.1 → 0 and every contact takes `DpsPercentage * FireRate`: 200 * 0.080000006 = 16.000002 → **17** (`CeilToInt`); the build it stops on takes `BuildingsFlatDamage` 75 flat; the clock is kept between uses (starts at infinity: the first update hits) | `AquaCannonBehaviour.cs:38, 95-103, 241-288`, `AquaCannonLevelData.cs:36` | 1:1: hits at 0.5 s, 0.6 s ... 5.4 s, 50 hits = 850 |
| `Ability1` (52) pressed while it runs: `CancelActiveAbility` (slot cooldown at once) and `Cancel` | `AquaCannonBehaviour.cs:74-77` | 1:1 except the press that started it (inferred: else it could never fire) |
| `Cancel` (`IInterruptibleAbility`: a grasp), a dive, being downed, death: the beam, rooting and channel end at the next update; the slot keeps its timing | `AquaCannonAbility.cs:55-66`, `AquaCannonBehaviour.cs:199-218` | 1:1 (`offence::interrupt`); `GameStarted` is not wired (a cannon cannot run before the match) |
| A grasp on a firing Poseidon: the grasp's immobilisation refreshes the cannon's (same id) and the cannon then removes it, so the pull starts at once | (consequence of the above) | 1:1, tested |
| Outside the `Abilities.asset` registry (`docs/map/combat.md` §6 Q2): `Abilities.TryGetAbility` fails, so its hits give no ultimate charge (`AbilityUtils.cs:25`), are not `DamageDealtByAbility` (`InGamePlayerInfo.cs:148`), get the kill feed's default icon (`KillFeedItem.cs:188`), and `WeaponMismatchCheatDetector` (`:36-50`) compares them with the held weapon and counts a mismatch | as cited | none of it applies here: no ultimates, no cheat detectors; the port finds abilities by index, so Poseidon plays normally. The kill feed's icon is the champions UI's |
| Ocean's Fury: on damage taken, a heal, being downed or dying: active and (downed, dead or health / max > 0.5) → off; inactive and <= 0.5 → on: `DefenceMultiplier x (1 - 0.4)`, `OffenceMultiplier x 1.4` | `AB/OceansFuryBehaviour.cs:42-99` | 1:1 (event-driven like the original: a downed Poseidon's bleed toggles it) |
| Beam VFX, camera zoom and shake, crosshair, aim assist | `AquaCannonBehaviour.cs:136-196, 363-400` | client: a blue beam and a nozzle glow (stand-in); zoom, shake and aim assist missing |

### Electrostorm and Smoke Cloud (no champion)

| Rule | Original | Status |
|---|---|---|
| Electrostorm: channel 0.7 s with `PowerUp`; 0.2 s later, if alive, a storm following the user, `Radius` 7 + `_colliderMarginSize` 0.5 (class default: its prefab is not in the export), `Duration` 4 s (slot duration 4 s, cooldown 18 s) | `AB/ElectrostormAbility.cs:20-44`, `DEC/ElectrostormBehaviour.cs:55-90` | 1:1 |
| Its damage (`DamagePerSecond * TickInterval` = 5, i.e. 1000 a tick) never happens: `ElectrostormAbility` is not an `IDamagingAbility`, `Abilities.GetAbility(id) as IDamagingAbility` is null and `ProcessHitDamage` throws on it for the first player in the storm (the user himself) | `DamagingAreaBehaviour.cs:116`, `CombatHelper.cs:112-115` | 1:1: the storm hurts nobody |
| Smoke Cloud: a cloud at the user's feet, mesh scaled to `CloudRadius` 10, for `CloudDuration` 9 s (slot duration too, cooldown 11 s); its only rule is cosmetic (allies inside see out, `_obscuringElement`) | `AB/SmokeCloudAbility.cs:13-29`, `SmokeCloudBehaviour.cs:26-53` | 1:1 in the state; client: a grey sphere of that radius (stand-in), the inside/outside look missing |

Both are tested by giving a kit the ability directly (`abilities::kit_mut(...).slots[0].ability`).

### Client (`ability_fx_offence.rs`)

Redrawn from the state each frame, all stand-ins (the original's effects are particle systems): the heat wave as a
translucent orange sphere, burns as a flame ball over the head, the orb and the chain's head as glowing balls, the
chain and the pull as a line, zones and storms as translucent domes with their edge, the cannon as a glow while it
charges and a blue beam, Ocean's Fury as a blue ring, the cloud as a grey sphere; short flashes on the family's events.
No sounds: the clips (`CombustAppearSFX`, `CombustLoopSFX`, `CombustTickSFX`, `ElectroOrbFireSFX`,
`ElectroOrbjProjectileLoopSFX`, `DragonsGraspActivationSFX`, `DragonsGraspHitSFX`, `DragonsGraspPullSFX`,
`AquaCannonWindUpSFX`, `AquaCannonBlastSFX`, `ElectrostormLoopSFX`, `SmokeCloudSpawn`) are in
`ignored/ripped/primary/Assets/AudioClip/` but not yet in `ignored/assets/`.

Animator (owned by the champions UI): Combust `SetTrigger(AppearAnimationID)` = `Combust` on the press
(`CombustBehaviour.cs:84`); Electro Orb `SetTrigger(FireProjectileAnimation)` = `FireOrb` on the press
(`ElectroOrbAbility.cs:76`); Dragon's Grasp `SetTrigger(AnimationID)` = `DragonsGrasp` on the press
(`DragonsGraspBehaviour.cs:102`); Aqua Cannon `SetBool(FireAnimation)` = `AquaCannon` true on the press, false at the
end or cancel (`AquaCannonBehaviour.cs:136, 190`: `Event::CannonCharge` / `CannonEnd`); Electrostorm's channel sets
`PowerUp` (`Kit::power_up`). The other channels pass `playAnimation: false`.
