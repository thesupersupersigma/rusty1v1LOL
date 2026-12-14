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

## 2. Champion level: the account's, earned (Task 17)

A champion's level comes from upgrades (`UserChampions.UpgradeChampion`, `ChampionData.UpgradeCosts`): the original
paid them with the champion's shards (gacha boxes, the battle pass) and coins. A champion starts at level 0
(`UserChampions.AddChampion`), and a champion a player does not own is level 0 too (`GetChampionLevel`). Since Task 17
the shards and coins are **earned** (matches, the battle pass, spins: `docs/port/backend.md` §10, brainstorm 1.30) and
the champion screens' Upgrade button spends them at the original's costs; a signed-in player plays each champion at
the account's level (`lobby::Signed::levels` → `Room::set_next_levels`), from level 3 with its passive
(`PlayerAbilities.SetupAbilities`) and every number at that level's value. **Offline** (the client's in-process
room) a signed-in player's champion plays the account's last known level too (`wallet::Purse`, `Joining::set_levels`
→ `Room::set_next_levels`) **(inferred**: the original's offline modes used the logged-in user's champion level, its
`ChampionLevel` player property). Unsigned players, offline rooms without a known level, bots and simcli play
`abilities::DEFAULT_LEVEL` (0), so scenario hashes do not change. A client never sends a level; the server (offline:
the in-process room) sets it. Tests: `-p rusty1v1-server --test champions` (shards and coins earned, three upgrades
over HTTP, the next match plays Quick at level 3 with its passive, the other account at 0), `-p rusty1v1-client
sim::tests::offline_plays_the_accounts_level`. (Task 16 had everyone at level 0, Super's decision of 2026-12-10, until levels could
be earned.)

**Friendly battles** (Task 20): in a party's custom game with "Friendly Match" on, every player plays their champion
at the party's level instead (`PartyInfo.CustomChampionLevel`, 0..10, 10 by default, the leader's choice in
`PartyFriendlyBattleUI`; `PlayerChampion.Awake`, `DEC/PlayerChampion.cs:26`). The server reads it from the party
(`lobby::Signed::friendly`) and the lobby sets every champion's level for that room; details and tests in
`docs/port/backend.md` §9.3. The family tests use level 10 (and some level 0) to check the per-level tables, which
every level reads the same way.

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
`tron`, Jade Dragon = `jade`, Poseidon = `poseidon`. Numbers quoted at level 10 (players play level 0, §2), power score 0.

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
| `TickBombIntervals` sounds, tints, vibration, `HUDEffect` | `CombustBehaviour.cs:102-106, 174-182`, `Combust UX.asset` | client: `CombustTick` at each interval (§6); the tints and the HUD effect since Task 20 (below); vibration not planned (no device) |
| Inescapable Heat: the **static** `BurnStatus.OnBurnApplied` (a new burn, not a refresh) gives every living holder `+35 %` speed for 3 s (`RefreshDuration`), whoever burnt whom; `SetCanBeTriggered` does nothing | `AB/InescapableHeatBehaviour.cs:17-27`, `InescapableHeatPassive.cs:20-22`, `BurnStatus.cs:41` | 1:1 (a burn on a Pyro speeds that Pyro up too) |

Test: a player 3 m away takes 6 burns + 80 by 3 s, 4 more burns after: 180.

**Tints and the HUD effect (Task 20, `ability_fx_combust.rs`; `--without ability-fx` switches them off).** Numbers
from `Combust UX.asset` and the match scene's `HUDEffects/Burning`, read by `tools/scripts/skin_fx_assets.py`
(`fx_skins/skins.ron`: `tints`, `combust_ticks`, `burning`); the tint itself is `PlayerEffects.PlayTintEffect`
([skins.md](skins.md) §6.1).

| What | Original | Here |
|---|---|---|
| Tick bomb tint | `CombustBehaviour.ApplyBombTintEffect` at each `TickBombIntervals` time (1, 1.5, 2, 2.25, 2.5, 2.6, 2.7, 2.8, 2.9 s after the press): `TickBombTint` on the user: white, `EaseInDuration` 0.05, `EaseOutDuration` 0, `IsInstant`: full white for 0.05 s | 1:1 (`ticks_passed`, `skin_fx::tint_amount`) |
| Burn tint | `BurnStatus.OnApply` and every damage tick (`OnUpdate`): `BurnPlayerTint` on the burning player: (1, 0.317, 0), 0.5 s in, 0.5 s out; a new one replaces the running one | 1:1 timing; the tick is seen as ability damage to a player who was already burning **(inferred** mapping: the sim has no burn-tick event**)** |
| `Burning` HUD effect | `BurnStatus.OnApply` .. `OnRemove` on the burning player's own client: `HUDEffectsManager.PlayEffect(Burning)` / `StopEffect`. `HUDEffect.SetEffectState` plays `ElectricityStart` (the `Background` image, the sliced `white_vignette` in (1, 0.305, 0), alpha 0 to 0.25 in 1/6 s) or `ElectricityEnd` (back to 0 in 1/6 s, then the object is switched off) and starts or stops the UI particle system (`UIParticle`, 50 canvas pixels per unit: flames of `fire2_6x3` born on a circle of radius 21 around the screen, flying inwards, 50 a second) | image: a full-screen UI node under the HUD, sliced with the sprite's border (217.6, 156.5 px, 3.68 canvas pixels each, the canvas as wide as the screen), alpha from the clips (`Hud`). Particles: the system through the particle port on a plane 0.3 m in front of the camera, a canvas pixel there a canvas pixel on screen **(inferred** stand-in for `UIParticle`: it is drawn in the 3D pass, so scene post-processing applies and something nearer than 0.3 m would cover it**)**. Self-contained: the HUD effects' general machinery is the HUD's |
| Dash tint | `DashBehaviour.cs:77`: `Dash UX.asset` `TintEffect` (0.787, 0.900, 1), 0.1 s in, 0.5 s out | 1:1 |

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
| Zone particles' radius, HUD effects, sounds | `ElectroOrbZone.cs:88-175` | client: `ElectroField` resized like `SetRadius`, `PlasmaFieldSpawn` / `PlasmaFieldLoop` (§6); HUD effects missing |

### Dragon's Grasp (Jade Dragon) + Spiritual Presence

| Rule | Original | Status |
|---|---|---|
| Channel `AnimationLockDelay` 0.5 s; the chain along the shot ray: speed 65, life 0.65 s, a 1.5 m sphere against player bodies and heads, then a 0.1 m sphere against terrain | `AB/DragonsGraspBehaviour.cs:89-104`, `DragonsGraspProjectile.prefab` (`_seperateTerrainCollision`) | 1:1 (players are checked first over the whole step, as the original) |
| A living enemy: `InterruptAbilities`, `ImmobilizeStatus` 0.5 s, damage `DamagePercent * 0.01` = 0.1 → 20 (`DamagingProjectile`) | `DragonsGraspBehaviour.cs:116-161, 163-179`, `AB/DragonsGraspAbility.cs:60-63`, `DEC/Justplay/Projectiles/DamagingProjectile.cs:10-38` | 1:1 |
| Immobilised: turned towards the grasper at `PlayerRotationSpeed` 720 deg/s, no input | `DragonsGraspBehaviour.cs:133-145` | 1:1 for the body (the sim's look is the body's: inferred) |
| Then pulled to `grasper + forward * 2 + right * 0.5` over `hit + ImmobilizeDuration + PullDuration - now` (0.4 s), `MoveTowards` per fixed step, then down onto the ground under the head | `DragonsGraspBehaviour.cs:49-71, 147-160` | 1:1; the `SweepTest` push-off (`PullCollisionHitOffset`) is left to the body's own collision (inferred); dummies are moved directly (inferred) |
| A teammate stops it without effect; a dead player or a build refunds (`RefundOnMiss` 5.5 s); nothing hit by the end of its life refunds | `DragonsGraspBehaviour.cs:106-113, 118-122, 163-179` | 1:1 (`abilities::reduce_cooldown`); a build also takes the 20 (`ProcessHitDamage` on `HitType.Building`) |
| Props, the Barrier Shockwave's barrier | `DragonsGraspProjectile.prefab` (`Barrier` layer) | props: refund, no damage (inferred); barriers: missing (defence family) |
| Chain and dragon-head VFX, `ChainsEffectDuration` HUD | `DragonsGraspBehaviour.cs:181-243` | client: `DragonsGraspProjectile` (its skull and trail), `ImmobilizeVFX`, `PullVFX` (§6); the chain on the hit: `DragonsGraspChainSnapVFX` (Task 18, §6 "Lines"); the skin's own dragon (`JadeDragonSkinVFX`) missing (skin parts); the HUD missing |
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
| Beam VFX, camera zoom and shake, crosshair, aim assist | `AquaCannonBehaviour.cs:136-196, 340-400`, `LaserLengthController` | client: `PoseidonAquaCannon` at the nozzle, stretched to the beam (§6); zoom, shake and aim assist missing |

### Electrostorm and Smoke Cloud (no champion)

| Rule | Original | Status |
|---|---|---|
| Electrostorm: channel 0.7 s with `PowerUp`; 0.2 s later, if alive, a storm following the user, `Radius` 7 + `_colliderMarginSize` 0.5 (class default: its prefab is not in the export), `Duration` 4 s (slot duration 4 s, cooldown 18 s) | `AB/ElectrostormAbility.cs:20-44`, `DEC/ElectrostormBehaviour.cs:55-90` | 1:1 |
| Its damage (`DamagePerSecond * TickInterval` = 5, i.e. 1000 a tick) never happens: `ElectrostormAbility` is not an `IDamagingAbility`, `Abilities.GetAbility(id) as IDamagingAbility` is null and `ProcessHitDamage` throws on it for the first player in the storm (the user himself) | `DamagingAreaBehaviour.cs:116`, `CombatHelper.cs:112-115` | 1:1: the storm hurts nobody |
| Smoke Cloud: a cloud at the user's feet, mesh scaled to `CloudRadius` 10, for `CloudDuration` 9 s (slot duration too, cooldown 11 s); its only rule is cosmetic (allies inside see out, `_obscuringElement`) | `AB/SmokeCloudAbility.cs:13-29`, `SmokeCloudBehaviour.cs:26-53` | 1:1 in the state; client: `SmokeCloudSpawn` (§6); a grey sphere of that radius (stand-in: no prefab in the build); Task 18: hidden while one is inside one's own side's cloud (`ToggleObscuringElements`, the trigger taken as the radius, inferred); the indicators missing |

Both are tested by giving a kit the ability directly (`abilities::kit_mut(...).slots[0].ability`).

### Client (`ability_fx_offence.rs`)

Task 17: the original's sounds and particle effects through `ability_art.rs` (§6, cited per moment in the code).
Task 18: the chain between grasper and victim is `DragonsGraspChainSnapVFX` (§6 "Lines"); the Smoke Cloud's sphere
stays a stand-in (no prefab in the build), hidden for its side's players inside it. Without
`ignored/assets/abilities/` (optional) Task 16's stand-ins are drawn instead, redrawn from the state each frame: the
heat wave as a translucent orange sphere, burns as a flame ball over the head, the orb and the chain's head as
glowing balls, zones and storms as translucent domes with their edge, the cannon as a glow while it charges and a
blue beam, Ocean's Fury as a blue ring; short flashes on the family's events.

Animator (owned by the champions UI): Combust `SetTrigger(AppearAnimationID)` = `Combust` on the press
(`CombustBehaviour.cs:84`); Electro Orb `SetTrigger(FireProjectileAnimation)` = `FireOrb` on the press
(`ElectroOrbAbility.cs:76`); Dragon's Grasp `SetTrigger(AnimationID)` = `DragonsGrasp` on the press
(`DragonsGraspBehaviour.cs:102`); Aqua Cannon `SetBool(FireAnimation)` = `AquaCannon` true on the press, false at the
end or cancel (`AquaCannonBehaviour.cs:136, 190`: `Event::CannonCharge` / `CannonEnd`); Electrostorm's channel sets
`PowerUp` (`Kit::power_up`). The other channels pass `playAnimation: false`.

## Defence (B3)

`crates/sim/src/abilities/defence.rs`; the client's look in `crates/client/src/ability_fx_defence.rs`. Every number
is the champion's level-10 value from `abilities.ron` (players play level 0, §2) (the original's assets), `DEC` = `ignored/decompiled/1v1`,
`AB` = `DEC/Justplay/Gameplay/Abilities`, `GO` = `EXP/GameObject` (the prefabs).

### Constructs as targets (shared hook)

The barrier, a soldier and a snowball are `IDamageable`s that are no player, build or prop (`HitType.Barrier`, or
`Friend` for the owner's side). They are `Target::Construct(id)`:

| Where | What | Original |
|---|---|---|
| `abilities::construct_solids(w, shooter)` | the colliders a shooter meets: the barrier's two boxes (left out for its owner and his teammates), a soldier's capsule, a snowball's sphere | `CombatHelper.HasHitBarrier` (`DEC/CombatHelper.cs:144-165`), `HitscanWeaponModel.ShouldIgnoreHit` |
| `World::cast` | hitscan and melee rays take the nearest construct like a piece | `HitscanWeaponModel.GetTargetsFromRaycastNonAlloc`: one target, the first sorted hit |
| `projectile::sweep` | projectiles stop on a construct | `Projectile.HandleCollisions` (`DEC/Justplay/Projectiles/Projectile.cs:206-221`) |
| `World::apply_hit` | a weapon's `DamageToPlayers` x the shooter's `OffenceMultiplier`, no headshot, no damage modifiers | `CalculateDamageResult` (`DEC/CombatHelper.cs:256-276`) |
| `projectile::explode` | constructs in the radius take a weapon's player damage, an ability's damage, or a prop's `DamageToBuildings` less falloff; a barrier between a player and the blast shields him | `ExplosionProcessor.ApplyDamage`, `IsTargetObscured` (obstruction layers hold `Barrier`, `docs/map/combat.md` §3.6) |
| `abilities::hit_construct` → `defence::hit_construct` | only an enemy player's damage counts | the `*TakeHitRPC`s' `!player.IsOnMyTeam(_owner)` |

A soldier or snowball of one's own side still stops one's shots (a `Friend` hit deals nothing) - 1:1. Another
family's construct (Shadow Clone's decoy) can add its colliders to `construct_solids` and its damage to
`hit_construct` under its own ids. Without champions the hooks return at once: no world without a champion changed.

### Barrier Shockwave (Sentinel)

| Rule | Status |
|---|---|
| `Perform` → `PerformAbility`: `ChannelAbility(ChannelDuration 0.5, playAnimation: false)` (no `PowerUp`), the owner's `BarrierAppear` trigger, the barrier up | 1:1 (`AB/BarrierShockwaveBehaviour.cs:160-181`) |
| The barrier each frame: owner's centre + aim direction x `BarrierDistance` 1.5 + up x `BarrierHeightOffset` 0.5, `LookRotation(aim)` (pitched) | 1:1 (`HandleBarrierMovement`, `:272-279`); the aim point is `PlayerIK.AimPosition`: camera position + camera forward x 100, no ray cast (**1:1** since Task 18, `DEC/PlayerIK.cs:130`; was the camera ray's end within 1000 m, inferred). Bots use the same (the original's `GetBotVisualAimingPoint` lerp is not ported) |
| Its colliders: boxes 6.5 x 3 x 0.1 and 6 x 2.5 x 0.1 (0.2 m behind), triggers | 1:1 (`GO/BarrierShockwave.prefab`); taken relative to the root **(inferred)** |
| Enemy shots, projectiles and blasts hit it; the owner's and his teammates' pass | 1:1 (`HasHitBarrier`; layer `PlayerNoCollision` for teammates) |
| `BarrierShockwaveHitRPC`: an enemy's damage is soaked (`_damageSoaked += damage`, `_hitCount++`) | 1:1 (`:260-270`) |
| Players behind it are shielded from blasts | 1:1 (obstruction layers) |
| After `Duration` 4 s: the shockwave, an `OverlapBox` of `ShockwaveWidth` 6.5 x `ShockwaveHeight` 3 x `ShockwaveRange` 6 ahead of the owner's centre, turned like the barrier | 1:1 (`CalculateHits`, `:193-210`); the overlap tests the head sphere and body capsule |
| Each enemy player in it: `RoundToInt(soaked x DamageSoakedMultiplier 0.3)` + `CalculateAbilityDamage(BaseDamagePercent 10 %)` = 20, x defence x offence; knockback `forward x 400 + up x 150` | 1:1 (`ApplyHit`, `:212-229`); banker's rounding like `Mathf.RoundToInt` |
| The owner dies: the barrier goes without a shockwave | 1:1 (`OnPlayerDisabled`) |
| Cooldown after the duration (`IDurationAbility`) | 1:1 (the core) |
| `ZoomSettings` (distance 3.5, FOV 50, right offset 0.257, 0.7 s) while the barrier is up, then back | 1:1 when not aiming (`CameraManager.SetActiveZoomInfo`, `ResetActiveZoomInfo`); the sim's camera (`Aim::zoom_to`), so the shot rays follow. Aiming during it returns to the default camera, not to these **(inferred)**: the rig has no `_activeZoomInfo` |
| `DespawnDelay`, sounds, VFX | client: the shield's meshes, `_barrierVFX`, `_blastVFX`, `_hitVFXPrefab`, the three sounds, the absorb pitched up per hit (§6); `DespawnDelay` (the barrier lingering 1 s after the blast) not drawn |

### Protective Armor (Sentinel's passive)

| Rule | Status |
|---|---|
| `TimeSinceInCombat` = min(`TimeSinceAttacked`, `TimeSinceDamaged`): 0 at spawn, a fired weapon (not consumable or restorative) and a player's damage reset it | 1:1 (`DEC/PlayerController.cs:261`, `WeaponsController.cs:1150-1153`, `PlayerHealth.cs:476-479`) |
| Over `TimeOutOfCombatUntilTrigger` 6 s (strictly): the status, damage taken x (1 - 90 %) | 1:1 (`AB/ProtectiveArmorBehaviour.cs:69-76`, `DEC/Justplay/Gameplay/ProtectiveArmorStatus.cs:122-137`) |
| A player's damage: it lingers `LingerDuration` 0.5 s, then goes (once) | 1:1 (`OnDamageTaken`, `:151-160`) |
| `CanBeTriggered = false` (LOL Ball) removes it | 1:1 (`:49-63`) |

### Royal Decree (Caesar)

| Rule | Status |
|---|---|
| `ChannelAbility(ChannelTime 0.8, false)`, the summon trigger (`SummonAnimation` of the UX data: `Charge`, B4's finding) | 1:1 (`AB/RoyalDecreeBehaviour.cs:36-63`) |
| Spawn `SpawnDistance` 3 ahead of the feet, or where a ray from the centre meets `GroundLayerMask`; facing the owner | 1:1; the soldier's rigidbody falling is a snap to what is under the point **(inferred)** |
| 2 stocks (`MaxStock`), `ReuseDelay` 0.8 s | 1:1 (the core) |
| `MaxCapacity` 2: a third soldier removes the oldest | 1:1 (`AB/RoyalDecreeSoldier.cs:433-440`) |
| Health `(int)MaxHealth x HPMult` (1.0); it starts at 0 and grows with the construction over `TimeToConstruct` 3 s; then `ConstructionCompleteDelay` 0.9 s getting up | 1:1 (`ResetValues`, `HandleConstruction`, `:443-464, 592-612`); its first `Update` is the tick after the summon |
| Capsule r 0.5, h 2: shots hit it; an enemy's damage `_hp -= damage`, it falls below 0 (not at 0) | 1:1 (`GO/RoyalDecree.prefab`, `RoyalDecreeTakeHitRPC`, `:359-371`) |
| `FindTarget`: enemy players (not invisible) within `DetectionRadius` 42 (centres) in sight (`GroundLayerMask` linecast); the last found wins | 1:1 (`:500-550`) |
| `ShouldStopFollowingTarget`: dead, untargetable or out of range | 1:1 |
| Turns `Lerp(rot, target, dt x RotationSpeed 20)` (whole at 20 Hz) | 1:1 |
| `CanFireAtTarget`: off cooldown and `IsPlayerInFieldOfView(42, 10°, 135°)` | 1:1 (`DEC/Justplay/Bots/BotUtils.cs:102-125`) |
| `FireAtTarget`: `Fire` trigger, cooldown `1 / FirePerSecond` (0.5 s); the javelin at `OnFireAnimationEvent` 0.209 s later (clip `Grenade_throw with event`, `FireSpeed` 1) | 1:1 (the clip's event); the hand's position (centre + 0.75 forward + 0.6 up) **(inferred)** |
| Javelin: speed 55, no gravity, size 0.2, lifetime 10 s, `ProcessHitDamage(ability, DamageMultiplier 0.05)` = 10 on players, 10 on builds and constructs | 1:1 (`JavelinProjectileData`, `DEC/Justplay/Projectiles/DamagingProjectile.cs`); props stop it without damage **(inferred)**: `Prop` is not on its layers but the sweep cannot pass them |
| The owner's emote within `EmoteRange` 5 of a built, idle soldier: it emotes `EmoteTime` 3 s facing him | 1:1 (`:621-656`) |
| Owner dies, is downed or dives; a Clash round ends: soldiers fall; `DeathAnimationTime` 1 s dissolve without a collider | 1:1 (`:466-488`, `RoyalDecreeBehaviour.OnRoundOver`) |
| Soldiers block players' movement: a non-kinematic `Rigidbody` (mass 999, `m_Constraints` 122 = x, z and all rotations frozen) with the solid capsule on layer 8 `Player`, which the physics matrix (`ProjectSettings/DynamicsManager.asset`) makes collide with `OurPlayer` (the local player, `PlayerController.cs:431`) and `BotPlayer` (`:426`), so every player and bot, the owner included; the collider goes off when it falls (`RoyalDecreeSoldier.cs:300`) | 1:1 since Task 17 (`abilities::body_solids`, the player sweep's extra colliders; test `royal_decree_soldiers_block_players`). Not ground: `groundLayer` leaves `Player` out, so one standing on a soldier is not grounded. No scenario hash changed (no scenario walks into a soldier) |
| Health bar, dissolve, sounds | client: the four sounds, `_spawnVFX` while it builds, `_destroyVFX`, the gold soldier with the enemy rim (§6); health bar and the dissolve shader missing |

### City Of Gold (Caesar's passive)

| Rule | Status |
|---|---|
| The owner's builds: `MaxHealth = RoundToInt(material health x (1 + BonusHPPercentage 60 / 100))` | 1:1 (`AB/CityOfGoldPassive.cs:14-20`, `DEC/Building.cs:645-650`); `World::place` |
| Holds with the ball (`SetCanBeTriggered` does nothing) | 1:1 |
| The gold building material (`CityOfGoldUXData.BuildingMaterial` -> `Golden_0.asset` -> `Builds_Golden_0.mat`) | client: the owner's pieces in `FadeToonShader` with the golden numbers and `Stone_builds_color_map_0.png` (§6) |

### Snowball (Frosty)

| Rule | Status |
|---|---|
| `Perform`: movement overridden, gravity off, `IsChannellingAbility` held (`Kit::channel_held`) until the ball bursts; persistent ability (`abilities::finish` at the end) | 1:1 (`AB/SnowballAbility.cs:40-51`, `DEC/SnowballBehaviour.cs:116-137`) |
| Ball at the centre, size `InitializeSize` 2 (sphere r 0.5 x size), health `(int)MaxHealth x SnowballHPMult` (100), mass 1 with gravity | 1:1 (`ResetValues`, `GO/Snowball.prefab`) |
| `MoveRigidbody`: `velocity = Lerp(velocity, input in the player's frame x MovementForce 20, fixedDeltaTime)` | 1:1 (`:398-410`); the angular velocity is only the look (not ported) |
| `GrowInSize`: speed² >= `SpeedToGrowThreshold` 0.5: size += (level step distance)² x `SizeIncreasePerDistance`² up to `MaxSize` 5 | 1:1 (`:412-432`; the step is the sim's 0.05 s like the original's `fixedDeltaTime`) |
| The rigidbody's step: gravity 9.81, push out of map and builds | **(inferred)**: no PhysX; the push-out removes the velocity into the surface |
| `OnCollisionEnter`: impulse >= `ForceForCrash` 10, or another player's body (tagged `Player`: enemies, their soldiers and balls) bursts it | 1:1 rule; the impulse is the removed normal velocity x mass **(inferred)** |
| The rider's feet follow the ball's centre; `SnapPositionDistance` 5 | 1:1 (`LateUpdate`, `TrySnapToPlayerPosition`) |
| Enemy damage soaks into its health; below 0 it bursts | 1:1 (`SnowballTakeHitRPC`) |
| Ability1 again bursts it; `Cancel` too; owner dies, downed or dives: bursts | 1:1 (`HandleInputs`, `CancelSnowball`, `:374-396`); all after the 0.2 s `_collisionGracePeriod` (`_canExplode`) |
| Burst: blast radius `size x ExplosionRadiusMult` 1.2, `DamageToPlayers` = lerp(`ExplosionMinDamageMult` 0.1, `ExplosionMaxDamageMult` 0.5, size 2..5) as the ability multiplier, `ExplosionDamageToBuildings` 150, force 100 / up 175, VFX `Snowball`, no falloff, the source not immune to force; the rider `ApplyKnockback(up x 175)`; then cooldown | 1:1 (`CollideSnowballRPC`, `:262-303`) |
| Aiming stops (`SetWeaponZoom(isManual)`); `CameraSettings` (distance 10, FOV 50, 0.7 s) until the burst | 1:1 (`InitializeCamera` / `ResetCamera`, `Aim::zoom_to`); back to the default over the camera's zoom-out time **(inferred)** |
| Falling while riding: the original sets `IsGrounded` at the start; the rider's fall height after the ball is the port's usual | **(inferred)** |
| Rolling sound volume, health bar, `HideBarrierHud` | client: `SnowballRoll` louder with speed (`CalculateRollingSoundVolume`, on the ground assumed), `SnowballAppear`, `SnowballExplode`, the snowball's mesh and VFX (§6); health bar and `HideBarrierHud` not ported |

### Frosty Recovery (Frosty's passive)

| Rule | Status |
|---|---|
| Damage from another player, off cooldown: `_currentCooldown = Cooldown` 25 s and an ice chunk | 1:1 (`AB/FrostyRecoveryBehaviour.cs:89-108`); one's own damage does not count (`value.IsMine()`) |
| The chunk: from the centre, `insideUnitSphere` levelled, normalised x `SidewaysForce` 4, + `UpForce` 8 up; `GravityScale` 10, lifetime 10 s, size 0.2; stops on map geometry and builds (its `_collisionLayers`) | 1:1 (`ProjectileData`, `GO/FrostyRecoveryProjectile.prefab`); the direction comes from the world's generator **(inferred)** |
| It leaves Frosty Goo where it lands; the goo rests on what is under it | 1:1 (`FrostyRecoveryProjectile.HandleCollisionEnter`); the rest **(inferred)** like `items.rs` |
| Goo: taken on touch after 0.5 s (sphere r 0.6, 0.5 m up), not when downed; the dropper heals `ceil(MaxHealth x HealPercentage 50 %)` (health, then armour); an enemy takes it for nothing; teammates cannot | 1:1 (`AB/FrostyRecoveryPickup.cs:237-264`, `GO/FrostyRecoveryPickup.prefab`, `PlayerHealth.HealPlayer`) |
| Gone after `Duration` 10 s, or when the dropper dies | 1:1 (`OnTimeout`, `OnPlayerDisabled`) |
| Off-screen indicator, sounds, VFX | client: `FrostyRecoverySFX`, `ActivationVFX`, the chunk's VFX, the goo's snow mound and its green (dropper) / red (enemies) loot ray (§6); the off-screen indicator missing |

### Client (`ability_fx_defence.rs`)

Task 17: the original's sounds, particle effects and prefab meshes through `ability_art.rs` (§6). The soldier is
**(inferred)** Caesar's own Leader skin (`lol.1v1.playerskins.pack.65`) in `Mythic_Gold_2_0.mat`, idling: the
original's `SM_Chr_Captain_Male_01` is no baked skin here (it would need `charbake`), and its throw and emote clips
are not played. Without `ignored/assets/abilities/` (optional), Task 16's stand-ins: the barrier as a translucent
blue 6.5 x 3 m pane; the shockwave as a fading box of its area; Protective Armor as a pale shell; soldiers as gold
capsules (see-through while building or dissolving; also until Caesar's skin has loaded); javelins as rods; the
snowball as a white sphere of its size and its burst as a fading sphere (the `Exploded` event draws the usual blast
too); the ice chunk and the goo as light-blue spheres.

Animator triggers these abilities fire (for B4's Abilities layer): `BarrierAppear` on `Used` of Barrier Shockwave
(`BarrierShockwaveBehaviour.PerformAbility`); the summon trigger (`RoyalDecreeUXData.SummonAnimation`, taken as
`Charge`, from the UX asset's `SummonAnimation`; B3 had guessed `ThrowBall`) on `Used` of Royal Decree; no `PowerUp` for any of them (`playAnimation: false`). The Snowball plays no
owner trigger.

For the master: the barrier's `ZoomSettings` and the Snowball's `CameraSettings` are set on the sim's camera
(`camera.rs` `Aim::zoom_to`, a small public wrapper), not in this file: the camera is the sim's and the shot rays
come from it. Keeping them as the original's `_activeZoomInfo` across aiming would need a field in `Aim`.

Tests: `cargo test -p rusty1v1-sim --test abilities_defence` (one per ability and passive, numbers worked out in
the comments, plus determinism and restore). Scenarios: `ability_barrier_shockwave`, `ability_royal_decree`,
`ability_snowball`.

## Mobility (B1)

Code: `crates/sim/src/abilities/mobility.rs` (state: `mobility::State`, per player a `Player` and the Shadow Clone
decoys; hashed and snapshotted), client `crates/client/src/ability_fx_mobility.rs`. Tests:
`cargo test -p rusty1v1-sim --test abilities_mobility` (15, numbers worked out in each). Scenarios:
`tools/simcli/scenarios/ability_{dash,leap,bat_swarm,shadow_clone}.ron` (Sprint and Slice belong to no champion: the
tests give them to a kit). `DEC/` = `ignored/decompiled/1v1/`, `A/` = `DEC/Justplay/Gameplay/Abilities/`. Numbers are
quoted at level 10 (players play level 0, §2).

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
| Sound `Dash`, `DashEffect`, tint (0.79, 0.90, 1) | sound and `DashFX` (§6); the tint missing |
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
| `LeapSFX`, `SpawnVFX` | sound and `LeapVFX` (§6) |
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
| `BatSwarmActivationSFX`, `AppearVFX`, `BatSwarmVFX`, camera settings, HUD effect 3 | sound, `BatSwarmAppearVFX` both times, `BatSwarmVFX` while flying (§6; the body hidden instead of faded); camera/HUD: not done here (owned elsewhere) |
| The Thirst: every hit the player deals (weapon, ability, blast; not on oneself) heals `Max(RoundToInt(Damage * DamageSiphonPercent * 0.01), 1)` health (15 %), banker's rounding, up to the max, never armor | 1:1 (`A/TheThirstBehaviour.cs:26-35`, `PlayerHealth.cs:528-541, 688-710`); `Damage` is the hit before clamping (the core now passes it, see below); (inferred) not on a dead body |

### Shadow: Shadow Clone + Ambush

| Rule | Status |
|---|---|
| A decoy (`ShadowCloneController`) where the player stands, with the player's velocity, for `DecoyDuration` (3 s) | 1:1 (`A/ShadowCloneBehaviour.cs:129-134`, `ShadowCloneController.cs:119-152`, `vThirdPersonDummy.cs`); it moves as a body without input (the player's motor) |
| Any hit by an enemy dissipates it: hitscan, melee, projectiles (`Target::Decoy`), blasts; so does a prop's blast, whoever set it off | 1:1 (`HitShadowCloneRPC`, `:154-175`); the owner's and teammates' shots pass (`PlayerNoCollision`); a blast that is no weapon or ability damages on every client (`ExplosionProcessor.ShouldProcessDamage`, `E/ExplosionProcessor.cs:40-56`) |
| Knockback (`IKnockbackable`, Task 20): a blast that reaches the decoy and does not dissipate it (its owner's or a teammate's weapon or ability) throws it: `GetExplosionKnockbackVector` from its root (`Force` × the falloff curve away from the blast, not downwards on the ground, + `UpForce`, × 0.75 on the ground), then the player's `ApplyKnockback` on the decoy's own body: velocity × 0.2 on the ground (0.8 in the air), the impulse over its mass of **1** (a player's is 40, so the same blast throws it 40 times as fast), `|force| × 0.0005` s without control | 1:1 (`E/ExplosionProcessor.cs:118-161`, `ShadowCloneController.cs:114-117`, `vThirdPersonMotor.cs:447-454`; `GameObject/ShadowClone.prefab`: `Rigidbody.m_Mass` 1, `KnockbackMultiplier` 1). Only the explosion processor calls `IKnockbackable`; every other knockback takes a `PlayerController`. **(inferred)** whose view: `ApplyForce` runs on the master client, and the decoy is on the `Player` layer (inside `ExplosionHitLayers`) only where the viewer is not on its owner's team; the sim plays such a master. On the owner's own client as master nothing would happen. `mobility::blast`, `Decoy::knockback` |
| Teleport along the horizontal velocity (forward under √0.05) over `TeleportDistance` (7), a sphere of 0.5 cast from the centre against `TeleportColliderMask` (Default, 7, Wall, Ramp, Roof, Ground, InvisibleWall: map solids and pieces but floors; no props, no players), stopping 0.5 short | 1:1 (`:73-102`); the cast is sampled every half radius and bisected, a solid it starts in ignored as in Unity |
| Invisible (`StatusKind::Invisible`) and not targettable for `InvisibilityDuration` (1.5 s), `SpeedMultiplier` (30 %) faster, weapons away for 1.5 + `ReappearDuration` 0.5 s | 1:1 (`PerformInvisibility`, `:45-71`) |
| Everyone's renderers dissolve (the owner's too); owner and teammates see `InvisibilityEffect`; `ShadowCloneDisappear` (owner), `ShadowCloneReappear`, `ReappearEffect`, a 0.5 s dissolve back | sounds, `ShadowInvisibilityFX`, `ShadowCloneReappearFX`, `_dissipationEffect` (§6); hidden body 1:1; the reappear is instant (no dissolve shader) |
| The decoy drawn as the owner (skin, rim outline, indicator, a weapon clone) | the owner's character in its skin, idling **(inferred)**; the owner's name tag for the others and the enemy rim (§6); the weapon clone missing |
| Ambush: a weapon hit whose direction (hit point − `DamagerPos`) is within `BackAttackAngle` (60°) of the victim's forward adds `BonusDamageMultiplier` (0.3) of the damage, `ceil` below 1 else rounded; only the shooter's own passive | 1:1 (`A/AmbushDamageModifier.cs:20-35`) through the core's `damage_bonus`; **(inferred)** `DamagerPos` = the shooter's camera pivot (the shot ray's origin) |
| `SuccessfulHitVFX` at the hit, `AmbushSFX` (shooter), ` <sprite=0>` on the damage number | sound and `AmbushHitFX` (§6; the client recomputes the rule on the hit); damage-number sprite: missing (HUD) |

### Unused: Sprint and Slice

| Rule | Status |
|---|---|
| Sprint: `ApplySpeedMultiplier(SpeedBonusPercentage)` (160) for `SpeedDuration` (4 s, `IDurationAbility`), removed if alive | 1:1 (`A/SprintAbility.cs:14-47`) |
| Sprint's sounds, effects, animator float, camera | no UX asset on disk: the scene's group `SprintStart` at the start **(inferred** by name**)**, `Event::Sprint` (stand-in ring) |
| Slice: `ToggleSliceState(true)` channels the **last** slice's `_sliceDuration` + `PostDashActionDelay` (it runs before the new duration is set: 0.35 s the first time) | 1:1 (`A/SliceBehaviour.cs:67-84, 103-116`) |
| Direction: the camera's forward (with pitch); velocity `direction * Speed` (70) for `Distance / Speed` (3 ticks, 10.5 m), then stopped | 1:1 (`:38-45, 86-92`) |
| Each fixed step a sphere of `SliceHitboxSize` (1) from `_previousPosition` (one step ahead, never moved) for the distance to the body: living players of other teams, once each, get the hit effect; `ProcessHitDamage(PercentageDamage)` then throws on a null (`SliceAbility` is no `IDamagingAbility`), so **no damage**, like Electrostorm | 1:1 (`:38-57, 141-154`): reaches 2.5-8 m ahead, so a player right in front is not cut (as the original) |
| `PercentageDamage` 20 would be ceil(200 × 20) = 4000, but the call throws first (`_ability as IDamagingAbility` is null): **no damage** | 1:1 (`SliceBehaviour.cs:148`; fixed by the master) |
| Trail, hit effect, sound, `SliceAnimation` bool, camera | no UX asset on disk: the scene's group `Slice` **(inferred** by name**)**; trail and hit: stand-ins |

### Bots

Bots have no champion (§1). The original's Battle Royale bots skip players that are not `IsTargettable`
(`DEC/Justplay/Bots/BotUtils.cs:50`, `BotAttacking.cs:149`); Bat Swarm and Shadow Clone's invisibility clear it
(`SetTargettableState`). Ported in `brbots::viable_target` and the attack state's check (`mobility::targettable`).
Zombies and tutorial bots never look at it in the original either.

### Shared changes (B1)

- `player::Mods`: `air_control`, `use_gravity`, `collide` (defaults change nothing).
- Task 20: `mobility::Decoy::knockback` (new state, hashed only while it runs; **the snapshot's format changes**),
  `projectile::knockback_vector`.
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

## 5. Champions UI and client hooks (B4)

What a player sees of champions outside the sim: `crates/client/src/champions.rs` (the screens), `hud.rs` (the
ability slot, the kill feed), `animator.rs` / `character.rs` (the Abilities layer), `cli.rs` (`--champion`), the
profile and the backend (`champion`, `champion_skins`). Code: `DEC/Justplay/Champions/UI/*`, `DEC/UserChampions.cs`,
`DEC/PlayerChampionService.cs`, `DEC/PlayerSkinService.cs`, `DEC/ServerSkinsEntry.cs`,
`DEC/Justplay/Gameplay/Abilities/UI/AbilitySlotUI.cs`, `DEC/KillFeedItem.cs`.

### 5.1 The screens (converted, `ui.ron`)

`datagen` converts `ChampionSelectionScreen` #110830 (`champion_selection`, its 12 pre-built cards kept: the screen
fills them by index), `ChampionOverviewScreen` #17096 (`champion_overview`, without `LoadoutPlayer` #129905: stats
and weapon / armor slots, loadouts are off), its background `OverviewScreenBackground` #38041 (without the four
seasonal backgrounds), `ChampionAbilitiesDetailsScreen` #61991 (without its `LoadoutPlayer` #50234) and
`AbilitiesDetailsScreenBackground` #21864. `ui.ron` also gets `ability_icons` (every `* UX.asset`'s `ID` → `Icon`
sprite) and those sprites. `ui_assets.py` adds each ability's `DisplayName` / `DescriptionFormat` and each
champion's `UpgradeTexts` to `texts_en.ron` (texts stay out of git). Menu flags (`_menuScreens`, ScreenName 33, 34,
35): navigation, Back, Home, no settings button, as the locker.

| Original | Here | |
|---|---|---|
| `ChampionsLobbyButton` → `ChampionSelection` (`OnClickScreenSwitcher` 34) | the lobby's left side shows only it; its level-up badge (`UpgradeBadge`) when some champion can be upgraded (`HandleLevelUpBadge`); no new badge (nothing new) | 1:1 (Task 17); shown offline too **(inferred)**: the original shows it only with a `ServerUser`, here the local profile stands in (as for the locker) |
| `ChampionSelectionScreen.OnEnable`: "Champions {owned}/{all}", `ChampionCard.Init` per champion, the rest hidden, featured banner | "Champions 11/11"; each card: name, "Lvl. n", the level segments (`i < n`), the default skin's thumbnail, the tick on the champion played, below level 10 the shard bar (`ChampionShardProgressionBar`: "{shards}/{cost}" of `UpgradeCosts[n]`, filled `min(shards / cost, 1)`, the level-up green when it can be upgraded, else the champion slider's orange), the upgrade badge (`UpgradeBadge (1)`) when `CanChampionBeUpgraded`, `MaxLevelState` at 10; no "find in" or new badge; banner hidden (remote config) | 1:1 (Task 17: n = the account's level, `Purse`, else 0); order = `abilities.ron` (by asset name) **(inferred)**: the original's is the backend's product order; card colour stays the scene's (rarity is backend data); the shard bar's fill drops from the right (a `fillAmount`, as `progression.rs`) |
| `ChampionOverviewScreen` | name (both headers), "Lvl. n" and segments, active and passive (`ChampionAbilityDisplay`: name, "Active" / "Passive", icon, the lock and "Unlocks at level 3" below the passive's level), Select / Selected, arrows (`BrowseToChampionByOffset`, wrapping), the skin button (current and next skin) and the skins panel, the character in the shown skin; `DetailsPanel` opens the abilities screen | 1:1; the special header for Mythic skins **(inferred)**: `SkinType` is backend data; the character's camera is the locker preview's **(inferred)**, the original's is placed at run time |
| `ChampionUpgradeUI.RefreshDisplay` | the level-up badge (`InfoPanel/UpgradeBadge`) and `UpgradeButonActive` when `CanChampionBeUpgraded`, else `UpgradeButonInactive`; both with the level's LOL coin price (`_lolCoinsCostTexts`), white, or red when short (`HasEnoughCurrency`); `MaxedButton` ("You've reached Max Level") at level 10 over the inactive button; below 10 the shard bar (`HeroUpgradeProgress`); no unlock or "find in" button (owned), no tutorial `MockButtonActive` | 1:1 (Task 17). `UpgradeClicked` → `POST /me/champions/upgrade` (`backend.md` §10): one level per click, the new wallet repaints the screens; a click while one is on its way does nothing (the original counted clicks and sent them together, `FlushUpgrades`). Its sound (`_upgradeSoundClip`) is not ported. Offline or not signed in: level 0, 0 shards, the inactive button with its price in red (nothing can be spent) |
| `TryButton` (not owned) | hidden | everything is owned |
| `ChampionSkinsDisplay` / `ChampionSkinItem` | the champion's skins (thumbnail, rarity colour, name, never locked); a click previews it on the character and in the header; closing the panel (the darkener), the arrows, the details or leaving equips it (`EquipSelectedSkin`) | 1:1; the darkener has no `ButtonBehaviourOnAction`, so the port makes it clickable |
| `ChampionAbilitiesInfoScreen` | the info line, both abilities with description (`GetDescription(level)`) and "Cooldown: n" for the active, the passive's lock below level 3, the 10 upgrade cards (long text, the upgraded ability's icon, "Lvl. n", filled up to the level, locked above it: `championLevel > displayedLevel`) | 1:1, at the account's level (Task 17) |
| `ChampionsNavigationBar` (selection, overview, the locker) | Champions, Overview (`ShowEquippedChampionOverview`), Locker; the current one active | Loadout tab hidden (loadouts are off); the locker now shows the bar too |
| `SeenContentManager` new badges, `PressOnPlayIndicator` tutorials, analytics | not ported | no seen-content store, no tutorials |

The menu screens show each champion at the signed-in account's level (`champions::level`: `UserChampions.
GetChampionLevel` from `wallet::Purse`, else 0; never a hard-coded one): out of a match there is no kit to read. In a
match the HUD reads the kit (`Kit::level`) for cooldowns and durations. Coins: the champion screens have no currency
bar (`_menuScreens` `ShowCurrency` 0, `ui.md` §3); the only coins they show are the upgrade price, as the original.

Layout fixes the conversion cannot express (`champions::prepare`): the selection's list is centred at its preferred
1100 width with the grid's three fixed columns (the layout gave it its minimum width at the left, and the scaled
cells' rounding wrapped the third), its `Background` covers the screen at 2:1 (`AspectRatioFitter` Envelope
Parent), the skins panel's darkener is made clickable, and the upgrade cards' icons (no sprite in the scene, so
drawn white) get an image.

Texts the C# formats (`"Lvl. {0}"`, `"Cooldown: {0}"`, `"Champions {0}/{1}"`, `Ability.Type`) are the decompiled
defaults without their TMP size and colour tags (not drawn, `ui.md` §8.2); the scene's values differ only in those
tags. Champion names are the asset names **(inferred)**: `ChampionProductData.DisplayName` is backend data.

### 5.2 Skins per champion (inferred)

`ChampionProductData.Skins` and `DefaultSkin` are remote config (`combat.md` §3.6). On disk: the five packs named
after a champion (`lol.1v1.playerskins.pack.<champion>.<variant>`: Quick 10, Violet 3, Fang 2, Poseidon 2, Sentinel 1)
and six numbered Mythic skins whose names carry a champion's internal name, the one its ability icons use
(`Midas_Active_0` is Royal Decree's icon, `Voltage_*` Electro Orb's, `Blaze_*` Combust's, `Ryujin_*` Dragon's
Grasp's, `Shadow_*` Shadow Clone's, `Frost_*` Snowball's) and four of their packs' animators too (`MidasAnimator`,
`VoltageAnimator`, `ShadowAnimator`, `FrostAnimator`): 65 Leader (Midas) → Caesar, 66 Cyborg Ninja (Voltage) →
Electro, 67 Rock Golem (Blaze) → Pyro, 68 Samurai Warrior (Ryujin) → Jade Dragon, 69 Ninja (Shadow) → Shadow, 293
Snowman (Frost) → Frosty; exactly the six champions no other skin is named after (`champions::NUMBERED`). A
champion's default skin is its `.default` skin, else its only one. `Default` and the two zombies belong to no
champion. Order: `GetSkinsOrdered` (owned, available, rarity: Mythic first, else `skins.ron`'s).

The mapping lives in `rusty1v1_protocol::api::champion_skins` (`champion_of`, `skins_of`, `default_of`,
`NUMBERED`), shared by the client, the room and the backend.

**Equipping** (`PlayerChampionService.SelectChampion`, `PlayerSkinService.EquipSkin`, `ServerSkinsEntry`): Select
sets `Profile::champion`, and the character then wears that champion's skin (`EquippedChampionSkin` =
`GetEquippedChampionSkin(champion)`: its equipped skin, else its default); a skin equipped in a champion's panel or
the locker is kept for that champion (`Profile::champion_skins`) and worn at once when that champion is the one
played.

**A champion wears only its own skins, 1:1** (Task 17, Super's decision of 2026-12-11, brainstorm 1.30;
`PlayerSkinManager.IsInvalidChampionSkin` → `ChangeSkin`, `DEC/PlayerSkinManager.cs:162-167, 243-251`: a player with
a champion asking for a skin that is not one of `ChampionProductData.Skins` wears the champion's `DefaultSkin`).
Every skin stays unlocked; the rule only says which champion wears it. Where it applies:

| Where | Original | Here |
|---|---|---|
| A match | `ChangeSkin` on every player with a champion | the room: `Room::hello` puts `champion_skins::wear(champion, skin)` in the roster (every human has a champion; a bot has none and wears its own), online and offline alike; a client asking for another champion's skin gets its champion's default (`lobby::tests::a_player_wears_only_its_champions_skins`) |
| The lobby character, the profile avatar, the `Hello` | `MenuPlayer`: `EquippedChampionSkin`, changed only for a skin of the equipped champion (`OnSkinEquipped`) | `champions::worn` (the played champion's equipped skin, else its default) |
| The champion screens | `ChampionSkinsDisplay`: the champion's skins | unchanged (they always listed only the champion's own) |
| The locker's Skins category | (off in the build; `GetAllSkins` and `EquipSkin` into the skin's champion) | the played champion's skins only, equip = `EquipSkin` (`ui.md` §8.3) **(inferred**: the same rule without equips that change nothing on screen) |
| The backend | `ServerSkinsEntry`, kept valid by its server | `PUT /me/profile` and the import keep the rule (`champion_skins::fix`), and the migration `0601_champion_skins` brings v0.16.0 accounts under it (`backend.md` §5) |
| The local profile | — | the same fix once the data is loaded (`champions::fix_profile`) |

`Default` and the two zombie skins belong to no champion: in the original only players without a champion wear them
(bots: the Zombies mode's zombies, `BotController._skinIdsOptions`); a player with a champion asking for one wears
its champion's default. The same here: bots keep them, humans never wear them, and the locker no longer lists them.

**Stored**: the local profile, and signed in the server's (`Cosmetics::champion`, `champion_skins`, `PUT
/me/profile` and the import, like the skin and pickaxe; `backend.md` §5); the backend checks the champion ids
against `abilities.ron` and the skins against `skins.ron` (unknown → 400).

### 5.3 Before a match, and mode select

The champion is chosen on these screens before queueing (the lobby's button, Select); Play sends it in the `Hello`
(`--champion` first, else the profile's). Mode select has nothing champion-specific: `ModeInfo` has only
`AbilityCooldownMultiplier` (0.1 in WeaponTest, 1 elsewhere, ported by the core) and `UltimateChargeRate` (no
ultimates); `ChangeModeButton`, `ModeUI`, `ModesMenuSettings` and the mode select screens never read a champion.
Champions appear elsewhere only in quests (`ChallengeConditionType.WithChampion`, `Challenge.cs:145-180`),
progression events (`ProgressionEventConditionType.Champion`) and friendly battles' `CustomChampionLevel`.

### 5.4 The HUD ability slot (`AbilitySlotUI`)

`WebProV1/Abilities/AbilitiesParent/Slot1` (`_slotIndex` 0, `Ability1`); `UltimateSlotUI` stays hidden (no
ultimates). Shown with a champion (`_hideIfEmpty`). Read each frame from `abilities::kit`:

| Original | Here |
|---|---|
| `LoadAbilityIcon`: `AbilityUXData.Icon` | the `ability_icons` sprite in `Container/Image` (disabled in the scene, so drawn as a fitted child) |
| animator `OnCooldown` (= `IsOnCooldown`, no stock) → `AbilitySlotOnCooldown` (`CooldownFrame` on) | `CooldownFrame` while `stock == 0` |
| `CooldownCountdown`: `CeilToInt(CurrentCooldown)`, fill `CurrentCooldown / maxValue` (the cooldown when it started) | the same; `maxValue` = the slot's cooldown when it was first seen with no stock |
| `IsActivated` → `AbilitySlotActivated` (`Activated` on), not while on cooldown (Any State order) | the same, from `Slot::activated` |
| `HandleDurationAbility`: `1 - passed / GetDuration` | from `Slot::ends` and the class's duration key |
| `UpdateAbilityStockUI` (`MaxStock > 1`): the stock, the ring `1 - CurrentCooldown / GetCooldown` while one is missing | the same |
| `AbilityUsed` trigger → `AbilitySlotUsed` (the outline to 1.33 and fading out over 0.33 s) | on `AbilityEvent::Used` (linear) |
| `ActionDisplay` of action 52 | `Keymap::label(Ability(0))`: the player's binding (Q by default) |
| `ActiveAbilityFailed` | nothing: no UI subscribes to it in the original (`PlayerAbilities.cs:45, 146, 316` only) |

The cooldown, duration and stock images are radial fills (`Image.Type` Filled, Radial 360 from the top; the
cooldown #8587 and duration #6017 counter-clockwise, the stock ring #4916 clockwise, `NormalMap.unity`), drawn as
such since Task 17 by `ui::radial` (a UI material that cuts the sprite to the sector, `ui.md` "Task 17 (B5)").

### 5.5 The Abilities animator layer

`animator::LAYERS` runs "Abilities" (override, full-body mask, weight 1; in the Bevy graph between UpperBody and
the layers above, Unity's layer 2). Parameters: `PowerUp` = `Kit::power_up` while channelling
(`ChannelAbility(.., playAnimation: true)`, Bat Swarm's), `AquaCannon` = an Aqua Cannon slot activated
(`AquaCannonBehaviour.cs:136, 190`), and on `AbilityEvent::Used` the trigger of the ability's class, set at once as
each `Perform` does (`animator::ability_trigger`):

| Ability | Trigger | Source |
|---|---|---|
| Dragon's Grasp | `DragonsGrasp` | `DragonsGraspBehaviour.cs:102` (`AnimationID`) |
| Electro Orb | `FireOrb` | `ElectroOrbAbility.cs:76` (`FireProjectileAnimation`) |
| Royal Decree | `Charge` | `RoyalDecreeBehaviour.cs:46` (`SummonAnimation`) |
| Combust | `Combust` | `CombustBehaviour.cs:84` (`AppearAnimationID`) |
| Barrier Shockwave | `BarrierAppear` | `BarrierShockwaveBehaviour.cs:108` |

Never set: `Dash` / `Slice` (bools named by UX assets: Dash's name is empty, Slice has no UX asset), `Visor` (the
unshipped Lock-On Visor ultimate), `ThrowBall` (LOL Ball's `LOLBallHandBall`, not an ability). The other abilities'
behaviours set no animator parameter. The families' own reports may add timing; the master reconciles.

### 5.6 The kill feed

`DamageCause::Ability` with a killer shows the ability's icon (`KillFeedItem.SetIconByDamageSource`:
`Abilities.TryGetAbility(id)` → `AbilityUXData.Icon`), unturned; an unregistered ability (Aqua Cannon, Ocean's Fury)
is not found there, so the default icon (`hud::ability_feed_icon`).

### 5.7 `--champion`

`--champion <id>` natively, `&champion=` in the page URL: an id, an id without `lol.1v1.champions.` (`violet`,
`tron`) or a name (`"Jade Dragon"`); unknown stops the boot with the list (as `--skin`). It plays over the profile's
choice (the menus' Play too, `MatchSetup::cli_champion`) without changing it. The same fix applies to `--skin`:
the menus' Play took the skin the profile had at launch (`MatchSetup::skin`) over the locker's later choice; now
only a `--skin` overrides the profile (`MatchSetup::cli_skin`).

### 5.8 Screenshots (`ignored/screenshots/task16/champions/`)

`01_lobby_champion_button` (the lobby with the champion button), `02_selection` (the 11 cards, 3 columns, Quick
ticked), `03_overview_violet` (Violet: name, Lvl. 10 (taken with the base's level 10), Leap and Death From Above, Select, max level, the skin button),
`04_overview_skins` (the skins panel, Dark Violet picked: on the character and in the header), `05_abilities` (Quick:
both abilities with descriptions and "Cooldown: 5", the upgrade cards with their icons), `06_lobby_after_select`
(Violet selected: the lobby wears Dark Violet), `07_locker_tabs` (the locker's champion tabs), `08_hud_ready` (Pyro's
Combust slot with its icon and Q), `09_hud_combust_pose` (the `Combust` trigger's CombustAppear pose, the slot
activated with its duration frame), `10_hud_cooldown` (the cooldown frame and seconds). Menus with `--auto` and a
`--server` on 127.0.0.1 with nothing listening (the local profile); the HUD from an offline `--script` (Pyro presses
the ability at tick 91).

### 5.9 Screenshots, Task 17 (`ignored/screenshots/task17/champions/`)

Signed in on a local server (`--server ws://127.0.0.1:19810/ws`) whose database was prepared by the ignored test
`prepare_screenshot_database` (`crates/server/tests/champions.rs`: account 1 has Quick 3, Violet 10, Fang 2 with its
next 100 shards, Jade Dragon 0 with 10 shards, 2000 coins); one `--auto` run, `target/shots.sh` in the worktree.
`00_lobby_upgrade_badge` (the champion button's level-up badge: Fang can be upgraded), `01_selection_mixed_levels`
(Lvl. 0/2, shard bars 0/25, Fang's full green 100/100 with the upgrade badge, Jade Dragon's 10/25),
`02_overview_pyro_lvl0` (level 0: the passive's lock and "Unlocks at level 3", the inactive Upgrade at 300 coins),
`03_overview_quick_lvl3_passive` (level 3: the passive unlocked, 40/250, 3000 coins in red), `04_abilities_quick_lvl3`
(the level's descriptions and "Cooldown: 8", upgrade cards 1-3 filled, 4 locked), `05_overview_fang_lvl2_upgradable`
(the level-up badge, green bar, the active Upgrade at 1200), `06_overview_fang_lvl3_after_upgrade` (after the click:
Lvl. 3, 0/250, 800 coins left so 3000 in red, the passive unlocked), `07_overview_violet_lvl10` (max level: "You've
reached max level", no shard bar), `08_locker_quick_skins` (Quick played: its 10 skins), `09_overview_violet_skins_panel`
(Dark Violet picked), `10_lobby_violet_dark` (Violet selected: the lobby wears Dark Violet), `11_locker_violet_skins`
(Violet played: her 3 skins, Dark Violet equipped).

## 6. Sounds and effects (Task 17, `ability_art.rs`)

The original's sounds, particle effects and prefab meshes, read from `ignored/assets/abilities/` (written by
`tools/scripts/ability_assets.py`, [assets.md](assets.md) "Ability sounds, effects and models"). **Optional**: without
the folder the abilities are silent and the families draw their Task 16 stand-ins; the log says so once. The family
files (`ability_fx_offence.rs`, `ability_fx_defence.rs`, `ability_fx_mobility.rs`) decide what plays when, from the
sim's events and state, and cite the original at each place; `ability_art.rs` plays it.

**Sounds.** Each name is a MasterAudio sound group (`AudioManager.PlayClip(name, ..)`, `DEC/AudioManager.cs:87-107`):
its clips (one picked at random when it has several variations), `groupMasterVolume` x the variation's volume,
looped or not, and its `AudioSource`'s 3D settings. `PlayClip(name)` without a place is 2D (`PlaySoundAndForget`):
played at the group's volume. With a place or transform it is 3D (`PlaySound3DAtVector3` / `AtTransform`): here the
volume is the group's times Unity's rolloff for the camera's distance (custom curve over distance / max distance,
logarithmic or linear), blended by the group's `spatialBlendType` (`ForceTo3D` for all of these); there is no stereo
panning **(inferred)**: the client plays every sound 2D, like the weapons' (`fx.rs`). Looping groups (and the
Aqua Cannon's blast, which the original stops) are entities kept while what they belong to lasts, their volume
following the distance each frame. Bevy plays OGG through its default `AudioPlayer`. Headless runs have no audio
device: `RUST_LOG=rusty1v1::ability_art=debug` logs `ability sound <group>` for every sound asked for.

**Effects (Task 18: Unity's particle system, `particles.rs`).** `ability_assets.py` writes every `ParticleSystem`
of an effect prefab as Unity serializes it (`abilities.ron` `version: 2`: each `MinMaxCurve` with its mode, scalars
and keys with tangents, each `MinMaxGradient` with its mode, colours and gradients) and the client evaluates them as
Unity does; each system is one dynamic mesh (and one for its trails), rebuilt each frame, a child of the effect's
entity. A client that finds an older file uses none of it (the log says to rerun the script).

| Part | How (the original) | Status |
|---|---|---|
| Curves | `AnimationCurve.Evaluate`: cubic Hermite between the two keys around `t` (the left key's out-slope, the right key's in-slope, x the keys' time apart), a stepped (infinite) tangent holds the left value, clamped outside the keys | 1:1; weighted tangents taken as plain (one key of all the effects has them) |
| `MinMaxCurve` | constant; curve x scalar; random between two curves (x scalar); random between two constants | 1:1 |
| Gradients, `MinMaxGradient` | colour and alpha keys blended apart, `Fixed` mode holds each key back to the one before; colour, gradient, two colours, two gradients, random colour of a gradient | 1:1 (blended in the project's gamma values) |
| When they are read | start values, rates, burst counts and gravity at the system's normalized time (looping: the cycle's); over-lifetime modules at the particle's normalized age; one random per particle and module, kept for its life (as Unity's per-particle random) | 1:1; the randoms are the client's own (a seed per effect), not Unity's |
| Main | duration, looping, start delay, lifetime, speed, size (3D), rotation (3D), `randomizeRotationDirection`, start colour, gravity modifier, local or world simulation, max particles | 1:1 |
| Emission | rate over time and distance, bursts (time, count, cycles, 0 cycles = all along, interval, probability) | 1:1 |
| Shape | sphere, hemisphere, cone, cone volume, box, circle, edge, rectangle (arc, radius thickness, position, rotation, scale, random direction); mesh and sprite shapes as a point | as Task 17 |
| Over lifetime | colour, size (separate axes), rotation (separate axes), velocity (linear local or world, orbital about the offset, radial, speed modifier), limit velocity (magnitude or per axis, dampen, drag), inherit velocity (initial or current, from the effect's own movement) | 1:1; dampen made framerate independent at 30 per second **(inferred)** |
| Texture sheet | grid tiles, whole sheet or one row (fixed or random), frame over time, start frame, cycles | 1:1 (frames as fractions of the sheet, as serialized) |
| Trails | `TrailModule` particles mode: a ribbon behind each particle (`ratio` of them) through points at least `minVertexDistance` apart, kept `lifetime` x the particle's life, in world or local space; width `widthOverTrail` x the particle's size, colour the particle's x colour over lifetime x `colorOverTrail`; texture stretched, tiled or per segment; trails outlive their particle unless `dieWithParticles`; drawn with the renderer's second material, also for render mode None | 1:1 except ribbon mode, taken as particles mode **(inferred)** (width and colour over the trail run along its length, head to end) |
| Sub-emitters | birth (following its parent) and death sub-emitters with their probability, the sub-system emitting from the parent's place as it would on its own; inherits colour and size when asked | 1:1 for birth and death; collision/trigger/manual are never started |
| Noise (Task 20) | curl noise ("the noise algorithm is based on curl noise", Unity manual, Noise module): the curl of a potential of three smooth noises, so the flow has no sources or sinks; per octave the frequency x `octaveScale` and the strength x `octaveMultiplier`; `scrollSpeed` moves the field in time; `damping` ties the strength to the frequency (divided by it); `quality` low / medium / high samples it in 1D / 2D / 3D; `remap` passes each value through its curve; `positionAmount` moves the particle, `rotationAmount` turns it and `sizeAmount` scales it | the module's numbers 1:1; **(inferred)**: Unity's own noise function and its normalisation are not published, so the paths differ (ours: a smooth value noise by central differences); rotation and size follow the flow's first axis. `--without ability-fx`: Task 18's value-noise wander |
| Force over lifetime (Task 20) | an acceleration per axis, in the emitter's or the world's axes; `randomizePerFrame` draws a new value between the two constants or curves every frame (manual, Force over Lifetime module) | 1:1; used by `BatSwarmVFX` (-25 .. 25 per axis, world, randomized) and the Fang skin's bats |
| Rotation by speed (Task 20) | an angular velocity read where the particle's speed lies in `range` (manual, Rotation by Speed module) | 1:1; used by `PoseidonOceansFury`'s bubbles, the snowball's snow and the pieces' creation effects |
| Collision (Task 20) | planes (each a Transform: its up axis is the normal) or the world; the particle is a sphere of half its size x `radiusScale`; on a hit it is put back on the surface, the velocity into the surface bounces back x `bounce`, the whole velocity loses `dampen`, the particle loses `lifetimeLoss` of its lifetime and dies when it is then slower than `minKillSpeed` or faster than `maxKillSpeed` (manual, Collision module) | planes 1:1; world: a ray along the step against the sim's solid map colliders and build pieces, the normal from two rays beside it (not the avatars; `collidesWith` and the quality settings are not read). **(inferred)**: the order of bounce and dampen. **No drawn system of the abilities, skins or pieces has the module on** (`BatSwarmVFX`'s `FogLivelyBlack` has, but its GameObject is inactive): ported for the weapon effects, covered by tests only |
| Lights (Task 20) | a copy of the module's `Light` on `ratio` of the particles (at random, or every 1/ratio-th), at most `maxLights`; its colour x the particle's (`color`), its range x the particle's size (`range`) x `rangeCurve`, its intensity x the particle's alpha (`intensity`) x `intensityCurve` (manual, Lights module) | 1:1 selection and numbers; drawn as Bevy point lights without shadows under the effect (a Unity intensity of 1 as the sun's 7500 lux at 1 m). Used by `BarrierShockwave`'s `StartGlow`, `DashFX`'s `Glow`, `DragonsGraspImmobilizeVFX`, `DragonsGraspPullVFX`, `SnowballExplosionVFX`. **The toon shader reads only the sun**, so characters, pieces and the ground are not lit by them yet: only `StandardMaterial` surfaces are (the rendering area's shader; Task 22 judges) |
| Renderer | billboard, stretched (length and velocity scale), horizontal, vertical, mesh (the mesh's GLB copied per particle in the emitter's axes) | as Task 17 |
| Materials | each shader as its pass in the build (blend states read with UnityPy from the build's `unitybuiltinshaders` and `abilitiesuxdata` bundles): Particles/Standard Unlit (texture x `_Color` x vertex colour, + `_EmissionMap` x `_EmissionColor` with `_EMISSION`, blended by its `_SrcBlend`/`_DstBlend`), Legacy Particles/Additive (x 2 `_TintColor`, additive), Mobile Particles Additive / Alpha Blended / Multiply (no colour property), `UI/Unlit/Transparent` (only `FallBack "UI/Default"`: alpha blended, x `_Color`), UI/Unlit/Detail (as UI/Default), `UI/Additive` (One One), PolygonArsenal's soft additive, URP Particles/Unlit (`_BaseColor`, by its blend), RubfishVFX's water and `UnlitVfxShader` as before; a material without a texture is white (the shaders' default); Unity's built-in `Default-Particle` texture (`{fileID: 10300}`, not in the export) is read from the build's `abilitiesuxdata` bundle with UnityPy; each texture repeats or clamps as its import setting (`wrapU`) says | 1:1 colour and blending; not done: soft particles, camera fading, `UI/Unlit/Detail`'s detail texture, `UnlitVfxShader`'s colour ramp; blending is in linear light (the original's project is gamma) |
| Not done | size and colour by speed, custom data, external forces (no system of the abilities, skins or pieces uses any of them), triggers (the Fang skin's smoke has the module on with no collider list), sorting fudge, the billboard's maximum screen size | missing |

Special shaders are approximated as before: RubfishVFX's fresnel water (the cannon) is its `_MainColor` at opacity
0.6 **(inferred)**; the barrier's `SentinelShield` shader graph a see-through sheet of its `_MainTexColor` at opacity
0.35 **(inferred)**; Protective Armor's `HexShield` its hex texture glowing in `_ColorA`; the soldiers' `Dissolve` is
left out. Behaviours that resize their effect at run time are followed: Combust's `SetAuraSize` (`_particles`' shape
radius, `_shieldVFX` x `_shieldVfxScale`), the plasma zone's `SetRadius` (`_particleRadiusGrow`, `_particleSizeGrow`),
the Aqua Cannon's `LaserLengthController` (stretched parts and end point), the snowball's size. Prefab meshes (the
barrier's shield, the snowball, the goo's mound, the javelin, the `Hex Shield Bubble`) are AssetRipper's GLBs of the
prefabs with their glTF materials, turned like every AssetRipper GLB, the prefab's inactive nodes hidden.

**Combust's colour (Task 18).** Task 17 drew the heat wave's shield (`ShieldSoftRed`, `shield_magic_ADD.mat`) as
additive because of its name: an orange sphere added over the sky, a pale lilac dome. Its shader is Particles/Standard
Unlit in `Fade` mode (`_SrcBlend` 5 / `_DstBlend` 10, alpha blended) with `_EMISSION` on: `shield_magic` x the start
colour (1, 0.385, 0), plus the `Noise` emission map x `_EmissionColor` (1, 0, 0). Now it is an orange-red sphere
whose red glow pulses with the emission texture, fading in and out over its 1 s life (alpha keys 0, 1 at 0.5, 0).
The rest of `CombustAura` (`Sparks`, `ChargeupRays`, `Dust`, `ChargeupDust`) and `BurnStatusVFX` keep their own
materials; their colour over lifetime is now Unity's gradients and curves (Hermite) instead of straight lines.

**Lines (Task 18).** `DragonsGraspChainSnapVFX` is in the export after all (Task 17 looked for a particle system;
it is a `LineRenderer`): a line from the grasper (`FollowPos` of the grasper + the victim's centre offset) to the
victim, `FX_Chains.mat` (`chains_loop.png` tiled once per metre, `_Color` (0.081, 0.736, 0)), width 0.7, and its legacy
clip `DragonsGraspChainSnapAnim` (1 s): the line grows from the grasper (scale 0 to 1 by 0.417 s), flashes white
and twice as wide at 0.417-0.45 s, then thins to nothing at 0.833 s; the pool takes it back at 2 s
(`PoolObjectDespawner._delay`). Spawned on the hit (`DragonsGraspHitRPC`, `DragonsGraspBehaviour.cs:131`), its ends
follow both players. The material's shader is `FadeToonShader` (lit): drawn unlit **(inferred)**.

**Projectiles (Task 18).** The Electro Orb's and Dragon's Grasp's projectile effects go at once with the projectile
(`MF_AutoPool.Despawn` deactivates the pooled GameObject, particles and trails with it); Task 17 let their particles
live on, so the grasp's skull (6 s life) hung where it hit. Other effects stop emitting and fade as before.

**Screenshots, Task 18** (`ignored/screenshots/task18/fx/{before,after}/`, the same offline `--script` runs with the
base build and the old `abilities.ron` (before) and this one with the new file (after), a local server named on each
command line): `01_combust_{56,60,85,100}` and `01b_combust_side_*` (from 9 m: before a pale lilac dome, after an
orange-red sphere with its red emission and the burns' flames on the dummies), `02_electro_orb_{55,80}` (the zone's
lightning trails and white `Dust` diamonds, untextured as in the prefab), `03_dragons_grasp_*` and
`03b_dragons_grasp_side_{62,66,70,74}` (the skull and its tapering trail in flight; on the hit the projectile goes and
the green chain line runs from Jade to the victim, thinning out by 0.83 s), `04_aqua_cannon_*`, `05_barrier_*`
(unchanged: the shield model), `06_royal_decree_*` (a warmer gold aura), `07_snowball_*`, `08_dash_*` (fainter:
`DashFX`'s glow is alpha blended at alpha 0.14, its skin tint missing as before), `09_leap_*`, `10_bat_swarm_*` (the
bats' sub-emitted multiply smoke in Unity's `Default-Particle`), `11_shadow_clone_*`.

| Ability | Sounds (group: when, 2D/3D) | Effects and meshes | Status |
|---|---|---|---|
| Combust | `CombustAppear` (press, 3D, `CombustBehaviour.cs:82`), `CombustLoop` (looped while the wave lasts, `:83`, stopped `OnDisable`), `CombustTick` (each `TickBombIntervals` time, `:174-182`) | `CombustAura` following Pyro, sized to `HeatWaveRange`; `BurnStatusVFX` on every burning player (`BurnStatus.cs:33`) | sounds 1:1; effects 1:1 (Task 18, the noise inferred) |
| Inescapable Heat | none (no `SFXGroup`) | none | 1:1 |
| Electro Orb | `ElectroOrbFire` (3D, `ElectroOrbAbility.cs:78`), `ElectroOrbProjectileLoopSFX` (looped with the orb, `ElectroOrbProjectile.cs:26`), `PlasmaFieldSpawn` / `PlasmaFieldLoop` (the zone, `ElectroOrbZone.cs:92-93`) | `ElectroOrbMuzzle`, `ElectroOrbProjectile`, `ElectroField` (`SetRadius`) | sounds 1:1; effects 1:1 (Task 18, `particles.rs`) |
| Conductivity | `ConductivitySFX` (2D, the owner, `ConductivityBehaviour.cs:59-61`) | HUD effect 6: missing (HUD) | sound 1:1 |
| Dragon's Grasp | `DragonsGraspActivationSFX` (3D, `:103`), `DragonsGraspChainSFX` / `DragonsGraspPullSFX` (3D at the grasper if mine, else the victim, `:125, 146`) | `DragonsGraspProjectile` (the skull mesh particle, sparks, its trails) flying, `DragonsGraspImmobilizeVFX` while held, `DragonsGraspPullVFX` while pulled; the chain: `DragonsGraspChainSnapVFX` (its line and clip, above); the Jade Dragon skin's own dragon (`JadeDragonSkinVFX`: head, path and `LineRenderer`, which the ability hides and lerps back) is a skin part: missing | sounds 1:1; effects 1:1 (Task 18) |
| Spiritual Presence | none | the Jade skin's `Spiritual_Presence_VFX` part switched on: missing (skin parts) | missing |
| Aqua Cannon | `CannonWindUpSFX` (3D, `AquaCannonBehaviour.cs:160`), `CannonBlastSFX` (3D, until the beam ends, `:164-179`) | `PoseidonAquaCannon` at the nozzle (`LookRotation(-direction)`), stretched to the beam | sounds 1:1; effect 1:1 (Task 18) |
| Ocean's Fury | `OceansFuryStartSFX` (3D, `OceansFuryBehaviour.cs:89`) | `PoseidonOceansFury` while on | sound 1:1; effect 1:1 (Task 18) |
| Electrostorm | `ElectrostormSpawn` / `ElectrostormLoop` (`ElectrostormBehaviour.cs:61-62`; the prefab's names are not in the export: the scene's groups by name **(inferred)**) | `ElectroField` at the storm's radius **(inferred)**: its prefab is not in the export | inferred |
| Smoke Cloud | `SmokeCloudSpawn` (3D, `SmokeCloudAbility.cs:17`; group name inferred, no UX asset) | grey sphere of `CloudRadius` **(inferred)**: no prefab in the build either (Task 18 searched the AssetRipper export and every Addressables bundle: `Smoke Cloud.asset` has no UX data, only a `SmokeCloudAppear` clip, used by `ElectrostormVFX`); hidden for one's own side inside it (`_obscuringElement`); the allied/enemy indicators: missing | stand-in; the inside rule 1:1 |
| Barrier Shockwave | `BarrierShockwaveAppear` (3D, `BarrierShockwaveBehaviour.cs:110`), `BarrierShockwaveAbsorb` (3D at the hit, pitch `1 + hits x 0.05`, `:205`), `BarrierShockwaveBlast` (3D, `:113`) | the shield's meshes (`barrier.glb`) with `_barrierVFX`; `Hit_VFX_Shield` at each soaked hit; `_blastVFX` at the shockwave | sounds 1:1; effects 1:1 (Task 18); `DespawnDelay` not drawn |
| Protective Armor | `BarrierShockwaveAppear` (3D, on, `ProtectiveArmorStatus.cs:33`), `ShadowCloneDisappear` (3D, when a player's damage starts its linger, `:49-54`) | `ProtectiveArmorVFX` while on | sounds 1:1; effect 1:1 (Task 18) |
| Royal Decree | `RoyalDecreeSummonSFX` (3D, `RoyalDecreeBehaviour.cs:47`), `RoyalDecreeConstructionSFX` (looped while it builds, `RoyalDecreeSoldier.cs:346, 516`), `RoyalDecreeThrowSFX` (`:594`), `RoyalDecreeDestroySFX` (`:295`) | `_spawnVFX` (`AuraChargeYellow`) while building, `_destroyVFX` (`FlashExplosionGold`), the javelin's mesh; the soldier: Caesar's Leader skin in `Mythic_Gold_2_0.mat` with the enemy rim (`:517-518`) **(inferred** body**)** | sounds 1:1; soldier approximated |
| City Of Gold | none | the owner's pieces in `Builds_Golden_0.mat` | 1:1 numbers (toon shader approximated as for every piece) |
| Snowball | `SnowballAppear` (`SnowballBehaviour.cs:315`), `SnowballRoll` (looped, louder with speed, `:364, 461-474`), `SnowballExplode` (`:283`) | the snowball's mesh at its size with its snow VFX; `SnowballExplosionVFX` at the burst | sounds 1:1 (grounded assumed); effects 1:1 (Task 18) |
| Frosty Recovery | `FrostyRecoverySFX` (3D at the chunk, `FrostyRecoveryProjectile.cs:29`) | `ActivationVFX` at Frosty, the chunk's VFX, the goo's mound with `LootRayGreen` (its dropper) / `LootRayRed` (enemies) (`FrostyRecoveryPickup.cs:77-78`) | sound 1:1; effects 1:1 (Task 18) |
| Dash | `Dash` (3D, `DashBehaviour.cs:53`) | `DashFX` | sound 1:1; effect 1:1 (Task 18); tint 1:1 (Task 20) |
| On The Run | `OnTheRunSFX` (2D, the owner, `OnTheRunBehaviour.cs:74-76`) | speed lines: HUD (missing) | sound 1:1 |
| Leap | `LeapSFX` (3D, `LeapAbility.cs:34`) | `LeapVFX` | sound 1:1; effect 1:1 (Task 18) |
| Death From Above | `DeathFromAboveSFX` (2D, the owner, `:110-112`) | HUD effect 4 (missing) | sound 1:1 |
| Bat Swarm | `BatSwarmActivationSFX` (3D, start and end, `BatSwarmBehaviour.cs:65, 77`) | `BatSwarmAppearVFX` both times, `BatSwarmVFX` while flying | sound 1:1; effects 1:1 (Task 18) |
| The Thirst | none | none | 1:1 |
| Shadow Clone | `ShadowCloneDisappear` (2D, the owner, `ShadowCloneBehaviour.cs:61`), `ShadowCloneReappear` (3D, `:66`) | `ShadowInvisibilityFX` (the owner and teammates), `ShadowCloneReappearFX`, `_dissipationEffect`; the decoy's name tag and rim (below) | sounds 1:1; effects 1:1 (Task 18, `particles.rs`) |
| Ambush | `AmbushSFX` (2D, the shooter, `AmbushBehaviour.cs:35`) | `AmbushHitFX` at the hit | sound 1:1; effect 1:1 (Task 18) |
| Sprint | `SprintStart` (3D, `SprintAbility.cs:20`; group name inferred, no UX asset) | stand-in ring | inferred |
| Slice | `Slice` (3D, `SliceBehaviour.cs:81`; group name inferred) | stand-ins | inferred |

**The decoy as the player.** `ShadowCloneController.InitializeShadowClone` (`:120-150`) gives the decoy the owner's
indicator (`InitPlayerIndicator`: his nickname, `CopyValues` of his own indicator) and `ToggleRendererRimOutline(
PlayerColors.GetRimOutlineForPlayer(_owner))`. Here the others see the owner's name tag over the decoy, drawn as
`net.rs` draws a player's (the owner's own decoy has none, as his own indicator); and the decoy gets the enemy rim of
`PlayerColors.asset` (`EnemyRimOutline`: colour (1, 0.212, 0.322), `RimMin` 0.1, `RimMax` 0.5) for players of
another side. So that the decoy cannot be told from its owner, enemy players get the same rim, as in the original
(`PlayerSkinManager.UpdateSilhouettesAndOutlines`: every other player, teammates cleared); one's own and teammates'
bodies keep their material's own rim (`_cachedRimOutlineData`). The rim is the toon shader's (`toon.rs`), set on each
avatar's own material copies.

**City Of Gold.** `CityOfGoldPassive.Initialize` sets `PlayerBuildingManager.BuildingMaterial` to the UX asset's
`BuildingMaterial` (`Golden_0.asset`, `lol.1v1.buildsmaterial.golden`), whose material is `Builds_Golden_0.mat`:
`FadeToonShader` (like the bricks' `Builds_Brick.mat`) with `_Color` (1, 0.722, 0), `_HColor` (0.726, 0.524, 0),
`_SColor` (0.553, 0.461, 0.329), `_SpecularColor` (1, 0.720, 0), ramp 0.5 / 0.2 and `_BaseMap`
`Stone_builds_color_map_0.png`. Every piece whose creator has the passive (champion level 3 and up) is drawn with it.

**`--champion-level <0..10>`** (offline only): the level the in-process room gives the champion (`Room::
set_next_levels`), so passives (level 3) can be seen offline; for tests and screenshots.

**Screenshots** (`ignored/screenshots/task17/fx/`, offline `--script` runs of the `ability_*` scenarios, headless with
lavapipe; captures run the effects on the sim's clock, one tick per frame): `01_combust_{60,85}` (the heat wave's
embers and rays, burns on the dummies), `02_electro_orb_{55,80}` (the orb in flight, the plasma zone), `03_dragons_
grasp_{62,70,79}` (the skull flying, the victim held, pulled), `04_aqua_cannon_{54,90}` (from the side: the water
beam), `05_barrier_*` (the shield and its blast), `06_royal_decree_{45,150,170}` (the spawn aura, the gold soldiers),
`07_snowball_{80,107}` (the ball, the burst), `08_dash`, `09_leap`, `10_bat_swarm_{36,55}` (the bats),
`11_shadow_clone_{50,76,105}` (the invisibility effect, the own decoy without tag or rim, the dissipation),
`12_protective_armor_180` (the hex bubble), `13_city_of_gold_50` (the golden box), `14_oceans_fury_100`,
`15_ambush_93` (a back hit: 30 + 30 % = 39), `16_decoy_viewer_*` (online, a viewer and a Shadow on a local server,
an overhead camera: from 52 to 70 a second `Shadow` tag stands where the decoy is; the owner's body is not drawn there
either while his skin loads on the viewer, so this capture shows the tags, not the bodies), `17_no_ability_art_85`
(without the folder: the stand-ins). The enemy rim shows on every dummy of the offline captures.
Passives need `--champion-level 10`. Sounds: the runs' logs (`RUST_LOG=rusty1v1::ability_art=debug`) list every group
asked for; there is no audio device headless.
