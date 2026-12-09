# Combat map: weapons, damage, abilities, equipment

Area owner: combat agent (read-only reverse engineering of the Unity 2022.3 MONO build, `1v1.dll`). Author tag: `thesupersupersigma`.
Short paths: `DEC/` = `ignored/decompiled/1v1/`, `EXP/` = `ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets/`, `RE/` = `ignored/re/combat/`.
**(inferred)** = guessed, not read from code or data. Bulk data lives in `RE/` (gitignored); this page only keeps tables and short excerpts.

Deliverables in `RE/`: `weapons.csv` (97 rows, 192 columns, one row per `WeaponBaseData`), `weapon_levels.csv` (1,371 rows, every level of every weapon), `abilities.csv` (26 ability assets), `ability_levels.csv` (286 rows), `champions.csv` (11), `armor.csv` (10), `armor_levels.csv` (500), `damage_pipeline.md` (step-by-step with line refs). Every CSV has a `source` column with the originating `.asset` path. Scripts: `tools/scripts/combat_yaml.py` (Unity-YAML loader + GUID joins), `combat_weapons.py`, `combat_armor.py`, `combat_abilities.py`, `combat_tables.py`.

## 0. Where the numbers actually come from

* **Weapons**: `EXP/Resources/WeaponStatsDatabase.asset` lists 97 `WeaponBaseData` ScriptableObjects (GUID join -> `EXP/MonoBehaviour/<name>.asset`, class `JustPlay.Equipment.WeaponBaseData`, one is `HybridWeaponBaseData`). Per-weapon constants live in `Stats` (`WeaponStats`), per-level numbers in `_statsByLevel` (`WeaponLevelStats`: RPM, recoil, burst, `DamageSettings`, `AmmoSettings`, `SpreadSettings`, power score, upgrade costs). 71 assets have one level (BR tier variants `*_br_1..5`, defaults, potions, pickaxes); **26 "gacha" weapons have 50 levels** (damage grows `+15 % of level-1 damage per level`: Lv50 = 8.35x; magazine/RPM/spread/reload do not scale; `DamageToBuildings` does not scale).
* **No runtime balance override ships in normal play.** `WeaponStatsDatabase.UpdateBRBalanceData()` / `UpdateGachaBalanceData()` download CSVs from a DigitalOcean Spaces bucket (`justbuild.nyc3.cdn.digitaloceanspaces.com/1v1Files/Gacha/BR%20Weapon%20Balance.csv`, `.../Gacha%20Weapons%20v2.csv`, armour: `.../Gacha%20Armor%20v2.csv`) and overwrite `_statsByLevel`, but the only callers are the dev menu (`1v1.DevSettings/.../GameDevSettings.cs:146`, `GameUIController.cs:103`) and the offline `WeaponTestScene` (`TestSceneWeaponHandler.cs:28`). So the YAML values *are* the shipped balance **(inferred: the shipped data was baked from those sheets; the sheet columns are named `_statsByLevel/0/...` and `Cumulative Stat Increase`)**. Never contacted by this task.
* **Rarity, price, obtainability, localisation names are NOT in the weapon asset.** `EquipmentProductData` (DEC/`EquipmentProductData.cs`) takes `Rarity/PackType/Location/BaseLevel/IsObtainable` from a remote `EquipmentRemoteData` (backend/Firebase). The `BaseRarity` column in `weapons.csv` is the asset default; BR tier N maps to rarity N (Common..Legendary). `EquipmentStatsFactory.DisableRarityScaling` defaults to `true`, so rarity does not scale with level.
* **Armour**: `EXP/Resources/ArmorStatsDatabase.asset` -> 10 `ArmorBaseData` (`EXP/MonoBehaviour/*Armor.asset`), 50 levels each.
* **Abilities**: `EXP/Resources/Abilities.asset` registers 24 `Ability` ScriptableObjects (+2 unregistered), each with 11 per-level `[SerializeReference]` structs (index = champion level 0..10). `EXP/Resources/Champions.asset` -> 11 `ChampionData`. The `EXP/Scripts/Gameplay/AbilitiesSystem/Data/**` and `EXP/Scripts/Equipment/**/Graphics` folders contain only **UX / graphics** assets (VFX, SFX, hotbar icons), no gameplay numbers.
* Pickup/loot prefab values are in `EXP/GameObject/*.prefab` (e.g. `AmmoPickupable.prefab: _ammoRecoveryPercentage 15`, `WeaponLevelBoosterPickupable.prefab: _levelsToAdd 1, _ultimateChargeToAdd 5` - the C# defaults 25/3 are overridden).
* Player health/armour/revive numbers: `EXP/Resources/PolyPlayer.prefab` (`PlayerHealth`, `WeaponsController`, `PlayerRevive`). `PUN2Player.prefab` is only a 6 KB stub.

## 1. Key classes and how they connect

```mermaid
flowchart LR
  subgraph Data[ScriptableObjects]
    WSD[WeaponStatsDatabase] --> WBD[WeaponBaseData<br/>Stats + _statsByLevel]
    ASD[ArmorStatsDatabase] --> ABD[ArmorBaseData]
    AB[Abilities] --> AA[Ability: Active/Passive<br/>dataPerLevel x11]
    CH[Champions] --> CD[ChampionData]
  end
  subgraph Player[PolyPlayer prefab]
    PC[PlayerController] --> WC[WeaponsController<br/>slots, equip, fire, drop]
    PC --> PH[PlayerHealth<br/>health+armor, down, die]
    PC --> PA[PlayerAbilities<br/>2 slots, cooldown, ult charge]
    PC --> PCH[PlayerChannellingController]
    PC --> SE[PlayerStatusEffects]
    PC --> PSM[PlayerStatModifiers<br/>armour -> weapon mods]
    PC --> CHEAT[PlayerCheatsMonitor]
  end
  WC --> WM["WeaponModel (abstract)"]
  WM --> HS[HitscanWeaponModel] & PJ[ProjectileWeaponModel] & ML[MeleeWeaponModel] & SU[SelfUseWeaponModel] & LB[LOLBallHandBall]
  HS --> HY[HybridHitscanWeaponModel]
  PJ --> HO[HomingProjectileWeaponModel]
  HS & PJ & ML & SU --> CHL[CombatHelper<br/>hit info, damage maths]
  CHL -->|IDamageable.TakeDamage| TK{{RPC TakeHit / HitBuildingRemote /<br/>HitDestructiblePropRPC}}
  TK --> PH
  PJ --> PM[ProjectileManager] --> PR[Projectile / DamagingProjectile / ExplodingProjectile]
  PR --> ES[ExplosionSpawner -> ExplosionProcessor]
  PA --> AA
  WBD --> WM
  ABD --> PSM
  CD --> PA
```

* `WeaponStatsDatabase.CreateWeapons` instantiates the weapon prefab (addressable `EquipmentGraphicData/<id>` -> `Prefab`) via `MF_AutoPool`, then `WeaponModel.Initialize(baseData, level)` copies `GetStatsForLevel(level)` into `WeaponModel.Stats`.
* Model class per weapon (from the prefab component, `RE/weapons.csv` column `model_class`): Hitscan 83, Melee 5, Projectile 4, Homing 1 (Seeker), SelfUse 2 (potions), HybridHitscan 1 (Silver Bullet), LOLBallHandBall 1.
* `IDamageable` (`DEC/Justplay/Gameplay/IDamageable.cs`) is implemented by `PlayerController`, `Building`, `DestructibleProp`, `RoyalDecreeSoldier`, `ShadowCloneController`, `BarrierShockwaveBehaviour` (the barrier). Hit types: `None, Building, Enemy, Friend, Other, Prop, Self, Barrier` (`HitType.cs`).

## 2. Per-frame / per-tick flow

| Where | Runs on | What |
|---|---|---|
| `WeaponsController.Update` (`WeaponsController.cs:371`) | every client, every frame | cooldown bookkeeping (`TimeSinceAttacked`); camera target: crosshair state; **local player only**: aim-point raycast, slot selection (keys 1..5 + scroll), zoom, reload key, aim assist, auto-shoot, fire button -> `TryFireWeapon`, drop key |
| `WeaponsController.FixedUpdate` | all | animator moveset blend |
| `WeaponModel.AttackCooldownCoroutine` / `ReloadCoroutine` (`WeaponModel.cs:381,414`) | firing/owning client(s) | `CurrentFireRateTime += Time.deltaTime` until `60/RPM/FireRateMultiplier`; reload: wait `ReloadTime/ReloadSpeedMultiplier` then `PerformReload` (gradual weapons add `BulletsPerReload` per cycle) |
| `FireWeaponAsync` (UniTask, `WeaponsController.cs:1169`) | all clients | burst: `fireCount` shots spaced by `BurstFireDelay` |
| `Projectile.Update` + `FixedUpdate` | all clients | closed-form position each frame; sphere-cast collision test every **0.02 s**, only the owner acts on it |
| `PlayerAbilities.Update` -> `PlayerAbilitySlot.Update` | all clients | ultimate charge `+= dt * ModeInfo.UltimateChargeRate`, cooldown countdown `-= dt`, reuse-delay countdown |
| `PlayerStatusEffects.Update` | all clients | `OnUpdate` of each effect (burn ticks), duration countdown |
| `PlayerHealth` coroutines | owner client | `ShieldRegenCoroutine` (every `_regenIntervalInSeconds` = **5 s**, heals `_shieldRegen`), `HealthBleed` (1 s ticks, downed), `ImmunityCoRoutine` |
| `PlayerChannellingController.ChannelCoroutine` | owner | counts channel time then invokes the fire action |
| `Pickupable` coroutines | all | `_pickupDelay` 1 s before pickable, 0.1 s fly-to-player animation, despawn |
| Explosions | all clients, one frame | `OverlapSphere` once on `SpawnExplosionRPC` |

No `FixedUpdate`-driven combat physics; timing uses `Time.deltaTime` and `PhotonNetwork.Time` (the Photon server clock) for anything that must agree across clients (ability durations via `AbilityUtils.GetNetworkSyncedAbilityDuration(duration, sentTimestamp)`).

## 3. Data (real values)

### 3.1 Weapon summary (level-1 values; gacha weapons show Lv50 damage in brackets)

Columns: damage is per pellet to players (`x10` = 10 pellets); building damage is flat (`DamageToBuildings`); falloff = `MaxDamageDistance->MinDamageDistance` (full damage up to the first, floor reached at the second, see the formula quirk in section 3.4); spread = `DefaultSpread/AimingSpread/+IncreasePerShot` (viewport/direction offset, see 3.4); raw DPS = damage x pellets x shots/s with no falloff, headshots or reload (burst weapons use `N / (60/RPM + (N-1)*BurstFireDelay)`). Hitscan unless noted. Source: `RE/weapons.csv` (`source` column = exact `.asset`).

| Weapon | Type | Attack | Dmg to players (x pellets) | Dmg to buildings | Headshot x | RPM | Mag/Max ammo | Reload s | Spread def/aim/+shot | Range m (falloff max->min dist) | Raw DPS |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 9mm Pistol | Pistol | Hitscan | 14 (Lv50 116.9) | 24 | 2 | 250 | 16/100 | 1.5 | 0.025/0.01/+0.002 | 120 (15->30) | 58.33 |
| Auto Pistol | Pistol | Hitscan | 8 (Lv50 66.8) | 15 | 2 | 100 | 25/200 | 1.9 | 0.03/0.02/+0.02 | 120 (15->30) | 50 |
| Automatic Shotgun | Shotgun | Hitscan | 5x10 (Lv50 41.75) | 4 | 1.75 | 84 | 7/70 | 1.3 | 0.05/0.05/+0 | 30 (5->15) | 70 |
| Automatic Sniper | SniperRifle | Hitscan | 19 (Lv50 158.7) | 38 | 1.5 | 170 | 6/60 | 3.4 | 0.1/0/+0 | 300 (85->200) | 53.83 |
| Burst AR | AssaultRifle | Hitscan | 12 (Lv50 100.2) | 22 | 1.5 | 120 | 28/300 | 2.8 | 0.02/0.01/+0.006625 | 180 (25->60) | 55.38 |
| Default Assault Rifle Tutorial | AssaultRifle | Hitscan | 30 | 30 | 2 | 333.3 | 30/300 | 2.24 | 0.0125/0.0125/+0.00275 | 180 (45->90) | 166.7 |
| Default Assault Rifle | AssaultRifle | Hitscan | 30 | 30 | 2 | 333.3 | 30/300 | 2.24 | 0.0125/0.0125/+0.00275 | 180 (45->90) | 166.7 |
| Default Pickaxe BR | Melee | Melee | 10 | 75 | - | 100 | 0/0 | 0 | 0/0/+0 | 3 (none) | 16.67 |
| Default Pickaxe Loadout | Melee | Melee | 10 | 75 | - | 100 | 0/0 | 0 | 0/0/+0 | 3 (none) | 16.67 |
| Default Pickaxe | Melee | Melee | 10 | 75 | - | 100 | 0/0 | 0 | 0/0/+0 | 3 (none) | 16.67 |
| Default Shotgun | Shotgun | Hitscan | 10x10 | 5 | 2 | 46.15 | 5/100 | 0.6 | 0.025/0.02/+0 | 30 (5.7->30) | 76.92 |
| Default Sniper | SniperRifle | Hitscan | 125 | 1000 | 2 | 180 | 1/100 | 3 | 0.1/0/+0 | 300 (none) | 375 |
| Desert Eagle | Pistol | Hitscan | 28 (Lv50 233.8) | 90 | 2 | 100 | 6/60 | 2.4 | 0.01/0/+0 | 120 (25->80) | 46.67 |
| Flamethrower | Special | Hitscan | 11 (Lv50 91.85) | 12 | - | 600 | 200/200 | 3 | 0/0/+0 | 6 (1->4) | 110 |
| Grenade Launcher | Special | Projectile | 30 (Lv50 250.5) | 70 | - | 50 | 6/100 | 2.5 | 0.025/0.015/+0.002 | 120 (0.1->5) | 25 |
| Healing Potion | Recovery | SelfUse | 0 | 0 | - | 300 | 3/3 | 0 | 0/0/+0 | 0 (none) | 0 |
| Hellfire Shotgun | Shotgun | Hitscan | 8x5 (Lv50 66.8) | 15 | 1.85 | 50 | 12/90 | 3.2 | 0.05/0.05/+0 | 20 (10->20) | 57.14 |
| Kunai | Special | Projectile | 18 (Lv50 150.3) | 28 | 2.5 | 180 | 16/96 | 1.5 | 0/0/+0 | 80 (30->80) | 54 |
| LOLBall | Special | SelfUse | 0 | 0 | - | 60 | 1/1 | 0 | 0/0/+0 | 800 (none) | 0 |
| MK-7 Rifle | AssaultRifle | Hitscan | 12 (Lv50 100.2) | 24 | 2 | 450 | 30/300 | 2.3 | 0.0175/0/+0.0055 | 180 (45->120) | 90 |
| Micro SMG | SMG | Hitscan | 9 (Lv50 75.15) | 16 | 1.5 | 650 | 33/300 | 2.5 | 0.035/0.025/+0.0025 | 140 (15->30) | 97.5 |
| Military Sniper | SniperRifle | Hitscan | 35 (Lv50 292.2) | 70 | 2 | 40 | 3/30 | 2.8 | 0.1/0/+0 | 300 (115->200) | 23.33 |
| Pickaxe | Melee | Melee | 6 (Lv50 50.1) | 30 | - | 100 | 0/0 | 0 | 0/0/+0 | 3 (none) | 10 |
| Plasma Rifle | AssaultRifle | Projectile | 14 (Lv50 116.9) | 24 | 1.5 | 400 | 40/400 | 2.5 | 0.0125/0.00625/+0.00275 | 180 (25->80) | 93.33 |
| Pump Shotgun | Shotgun | Hitscan | 6.6x10 (Lv50 55.11) | 5 | 1.85 | 46 | 5/50 | 1.3 | 0.045/0.045/+0 | 30 (10->20) | 50.6 |
| RPG | Special | Projectile | 60 (Lv50 501) | 120 | - | 25 | 3/30 | 2.5 | 0/0/+0 | 120 (0.1->5) | 25 |
| Railgun | SniperRifle | Hitscan | 60 (Lv50 501) | 140 | 2 | 40 | 1/15 | 3 | 0/0/+0 | 300 (none) | 40 |
| SCAR | AssaultRifle | Hitscan | 10 (Lv50 83.5) | 22 | 1.5 | 450 | 30/300 | 2.3 | 0.0125/0.00625/+0.00275 | 180 (25->80) | 75 |
| Seeker | Special | Projectile | 9 (Lv50 75.15) | 19 | - | 180 | 16/96 | 2 | 0/0/+0 | 50 (20->50) | 27 |
| Shield Potion | Recovery | SelfUse | 0 | 0 | - | 300 | 3/3 | 0 | 0/0/+0 | 0 (none) | 0 |
| Silver Bullet | Pistol | Hitscan | 15 (Lv50 125.3) | 25 | 2 | 250 | 10/80 | 2 | 0.025/0/+0.002 | 120 (15->30) | 62.5 |
| Spec Ops AR | AssaultRifle | Hitscan | 22 (Lv50 183.7) | 37 | 1.5 | 180 | 30/300 | 1.8 | 0.0125/0.00625/+0.00275 | 180 (25->80) | 66 |
| Tactical SMG | SMG | Hitscan | 10 (Lv50 83.5) | 20 | 1.5 | 500 | 25/250 | 2.3 | 0.025/0.0125/+0.005 | 140 (20->40) | 83.33 |
| Tesla Cannon | Special | Hitscan | 10 (Lv50 83.5) | 11 | - | 400 | 40/240 | 2.5 | 0/0/+0 | 6 (none) | 66.67 |
| The Predator | SMG | Hitscan | 6 (Lv50 50.1) | 14 | 2 | 250 | 30/300 | 2.5 | 0.03/0.015/+0.005 | 120 (15->30) | 50 |
| The Shorty | Shotgun | Hitscan | 7.2x10 (Lv50 60.12) | 6 | 1.85 | 46 | 3/30 | 1.6 | 0.05/0.05/+0 | 30 (10->20) | 55.2 |
| Zombie Pickaxe | Melee | Melee | 20 | 75 | - | 100 | 0/0 | 0 | 0/0/+0 | 2.25 (none) | 33.33 |

Weapon-specific facts not visible in the table (all from `weapons.csv`):
* **Burst**: Auto Pistol (BR + gacha) 5 shots @0.05 s, Burst AR 3 @0.075 s, The Predator 3 @0.06 s, Hellfire Shotgun 2 @0.2 s (x5 pellets each).
* **Gradual reload** (`IsReloadGradual`, 1 shell per cycle): every shotgun (Pump, Automatic, Shorty, Default Shotgun). Firing cancels the reload.
* **Pierce**: Railgun hits 2 players and 1 wall (`MaxTargetsHit 2`, `MaxTerrainPierceCount 1`), 1.5 s channel (`PlayerChannelType.Railgun`, move x0.7), camera shake 0.06 for 0.5 s. Flamethrower (sphere cast r 0.8, 8 targets, range 6, 600 RPM, 200-round mag) and Tesla Cannon (box cast 5x3, 8 targets, range 6, `SimulatePhysicsCastsForRemotePlayers`) pierce players.
* **Projectile weapons** (`ProjectileData`): RPG speed 20, life 10 s, explosion r 3 m, force 300/up 300, falloff 0.25; Grenade Launcher speed 25, accel -6, gravity 8, life 10 s, explosion r 2.55; Kunai speed 100, life 4 s, fired from the camera ray (`ShootFromCamera`), headshot x2.5; Seeker speed 50, life 2.5 s, homing (lock-on 0.6 s); Plasma Rifle speed 90, life 4 s. Explosive weapons: `CanHitAllies` and `CanDamageSelf` (RPG self x0.75, Grenade x0.5), `DamageToBuildings` 120 / 70.
* **Hybrid** (Silver Bullet): when aiming, replaces stats with `ZoomedInStats`: 80 RPM, damage = base x 2 = 30, `AmmoPerShot 2`, recoil 4, falloff 25->80.
* **Unique effects** (`weapon_modifiers` column): The Shorty (all tiers) knockback on fire: `_knockbackForce 500`, direction influence (0, 0.35, 0) pushes the *shooter* backwards; Hellfire Shotgun: stacking fire rate on enemy hit `+20 %/stack`, max 6 stacks, 1.5 s (`EXP/MonoBehaviour/HellfireShotgunFireRate.asset`, `ShortyKnockback.asset`).
* **Melee** (Pickaxe family): `DamageScalesWithPlayerHP` -> player damage = `(attackerMaxHP + attackerMaxArmor) * DamageToPlayers / 100` = 20 for the default pickaxe at 100/100 (`Default Pickaxe` 10 %, `Pickaxe` 6 %, `Zombie Pickaxe` 20 % = 40), building damage flat 75 / 30 / 75; swing hit is triggered by an animation event (`MeleeSwingHit`), `BoxCast` with half-extents `(0.4,0.3,1.2)` (`_hitBoxCastExtends`, so a 0.8x0.6x2.4 m box) after a pyramid ray test, over range 3 (zombie 2.25); `BonusMoveSpeedMultiplier 0.25` while the pickaxe is out; no ammo, no headshot.
* **Healing items**: Healing Potion (+50 % max health) and Shield Potion (+50 % max armour), 3 per pickup, 2.5 s channel at x0.65 speed. `LOLBall` (hand ball for LOL Ball mode).
* **Sniper default** (`Default Sniper`): 125 dmg (x2 head), 1000 to buildings, 1 round, 3 s reload, scope FOV 15, `DoShotsAlwaysSpread` with spread 0.1 (so unscoped shots scatter; aiming spread 0).
* All hitscan weapons share the prefab fields `_defaultSpreadRatio 0.5`, `_minDistanceForCrosshairRay 3`; Flamethrower sets `_alwaysUseCrosshair`, Cyber Tesla skin sets `_alwaysUseMuzzleBeam` (`weapons.csv` `model_*` columns).

#### BR tier variants (`*_br_1..5`, one level each, rarity = tier)

| BR family | Dmg tier1..5 | RPM | Mag | Reload s tier1..5 | Range | Rarity tier1..5 |
|---|---|---|---|---|---|---|
| 9mm Pistol | 14/15/16/17/19 | 250 | 16 | 1.5/1.45/1.4/1.35/1.3 | 120 | Com/Unc/Rar/Epi/Leg |
| Auto Pistol | 8/9/10/11/12 | 100 | 25 | 1.9/1.85/1.8/1.75/1.7 | 120 | Com/Unc/Rar/Epi/Leg |
| Automatic Shotgun | 4/4.5/5/5.5/6 x10 | 84 | 7 | 1.3/1.25/1.2/1.15/1.1 | 30 | Com/Unc/Rar/Epi/Leg |
| Automatic Sniper | 19/22/24/27/29 | 170 | 6 | 3.4/3.2/3/2.8/2.6 | 300 | Com/Unc/Rar/Epi/Leg |
| Burst AR | 13/14/16/18/19 | 120 | 28 | 2.8/2.7/2.6/2.5/2.4 | 180 | Com/Unc/Rar/Epi/Leg |
| Desert Eagle | 30/35/40/45/50 | 50 | 6 | 2.4/2.3/2.2/2.1/2 | 120 | Com/Unc/Rar/Epi/Leg |
| Micro SMG | 9/10/11/12/13 | 650 | 33 | 2.5/2.4/2.3/2.2/2 | 140 | Com/Unc/Rar/Epi/Leg |
| Pump Shotgun | 5.6/6.3/7/7.7/8.4 x10 | 46 | 5 | 1.3/1.25/1.2/1.15/1.1 | 30 | Com/Unc/Rar/Epi/Leg |
| SCAR | 16/17/19/21/22 | 350 | 30 | 2.3/2.2/2.1/2/1.8 | 180 | Com/Unc/Rar/Epi/Leg |
| Sniper Rifle | 35/38/40/43/45 | 40 | 3 | 2.8/2.7/2.6/2.2/2 | 300 | Com/Unc/Rar/Epi/Leg |
| Tactical SMG | 12/13/14/15/16 | 500 | 25 | 2.3/2.2/2.1/2/1.9 | 140 | Com/Unc/Rar/Epi/Leg |
| The Shorty | 6/6.7/7.4/8.1/9 x10 | 46 | 3 | 1.6/1.55/1.5/1.45/1.4 | 30 | Com/Unc/Rar/Epi/Leg |

### 3.2 Ammo, magazines, hotbar, slots

* `AmmoSettings`: `AmmoPerShot` (always 1 except Silver Bullet zoomed = 2), `MagazineSize`, `MaxAmmoCapacity` (reserve + magazine), `ReloadTime`, `IsReloadGradual`, `BulletsPerReload`. Ammo is one pool per weapon (no ammo types); `AmmoPickup` adds `15 %` of every weapon's `MaxAmmoCapacity` (`AddPercentageAmmoToAllWeapons`, prefab `AmmoPickupable`), only if some weapon is missing ammo.
* Start ammo: `ceil(MaxAmmoCapacity * pct)`, `pct = IsWeaponAmmoUnlimited ? 100 : StartingWeaponAmmoPercentage` (`WeaponModel.Initialize`, `CombatHelper.GetWeaponInitialAmmoAndMag`). Classic modes (1v1, Clash, Box Fight, Zone Wars, Practice...) have **unlimited ammo** (reserve never depletes: `PerformReload` skips the subtraction), BR/Showdown modes have 20 % start ammo and finite reserve (`modes.csv`). `DelayUntilAmmoIsConsumed` (5 s in Showdown, 10 s Showdown_FTUE) = no ammo use during the first seconds.
* Slots: `ModeInfo.MaxWeaponSlots` = **4** (classic) or **6** (BR/Showdown/WeaponTest). Hotbar actions: pickaxe key = slot 0, then actions 21, 22, 27, 34, 35 = slots 1..5 (`WeaponsController.UpdateChosenWeapon`, `1523-1601`); scroll wheel cycles. `AllowSniper` can forbid sniper slots. `MaxWeaponSlots - 1` limits non-pickaxe slots in `AreAllWeaponSlotsOccupied`.
* Starting weapons: if `ModeInfo.UsesLoadout` (needs mode `_usesLoadout` **and** the remote flag `FirebaseEquipmentData.AreLoadoutsEnabled`) and the mode does not drop weapons from boxes: the owner's photon property `EquippedWeapons` (default `9mmpistol`, `scar`; `WeaponStatsDatabase._defaultLoadout`) with the pickaxe (`defaultpickaxe_loadout`) inserted in slot 0. Otherwise `WeaponStatsDatabase._startingWeapons` = Pickaxe, Default Shotgun, Default Assault Rifle, Default Sniper (the classic 4-slot kit), or a per-mode `StartingWeapons` list (empty in every shipped mode).
* Swap/pickup/drop: `WeaponPickup` (manual = interact key, auto = walk-over when it is an upgrade of the same family `FindIdenticalWeaponIndex`) -> RPC `PickUpRemote(requesterId, mode)` on the pickup's PhotonView (All) -> picker adds to an empty slot or swaps with the current slot (the old weapon becomes a new pickup created by the **master client**, `PickupableManager.CreateWeaponDrop`). Consumables stack into an existing slot until `MaxAmmoCapacity`. Drop (key 48, only if `ModeInfo.CanDropWeapons` and match in progress): RPC `DropWeaponRemote`; on death with `DoWeaponsDropOnDeath` all droppable weapons plus ammo/material/power-core pickups are spawned (master) with impulse `dir*4 + up*3`. Melee cannot be dropped (`CanBeDropped = AttackType != Melee`).
* Power cube (`WeaponLevelBoosterPickup`): `+1` level to every multi-level weapon (`AddLevels`; above the cap `+2.5 %` damage per extra level) and `+5` ultimate charge.
* Armour stat modifiers per weapon type (section 3.5) are applied in `WeaponModel.LoadStatModifiers`: `+BonusAmmoCapacity`, `MagazineSize += ceil(MagazineSize * bonus)`, `ReloadTime *= 1 - bonus`, `DamageToPlayers *= 1 + bonus`.

### 3.3 Mode flags that change combat (from `ignored/re/modes.csv`)

| Mode group | Slots | Ammo | Start HP/armour | Spawn immunity | Downed | Fall dmg | Drop weapons | Ult charge rate | Ability cooldown mult |
|---|---|---|---|---|---|---|---|---|---|
| 1v1, Custom, AimTrainer, Practice (17 classic) | 4 | unlimited | 100/100 | 2 s (Clash 1 s) | no | no | no | 1 | 1 |
| Clash / Box Fight / Gulag / Arena / BattleRoyale (builder BR) / Zone Wars / Vikings / Deathmatch (44) | 4 | unlimited | 100/100 | 1-2 s | no | yes | no | 1 | 1 |
| Grand / Mini / FirstMatch BR + Bots practice (9+3) | 6 | finite, 20 % start | 100/0 | 5 s (practice bots 2 s) | duo variants only | yes | yes | 1 | 1 |
| Showdown family (9) | 6 | finite, 20 % start | 100/0 | 5 s | team variants | yes | yes | 1 (7 in `Showdown`) | 1 |
| WeaponTest | 6 | unlimited | 100/100 | 2 s | no | no | yes | 7 | **0.1** |

Plus: `Siphon` (heal on kill: 1v1 30, `1v1_Custom` 200, Arena/BattleRoyale/Box Fight Big/Zone Wars/Deathmatch/Snow Zone/Vikings 50, Zombies and FreeForAll 10, all others 0), `LOLBall` armour 0, Zombies ImmunityTime 5. Full per-mode values: `ignored/re/modes.csv` (modes agent).

### 3.4 Shot spread, recoil, falloff (exact rules)

* **Spread**: `offset = uniform(-n, n)` on each of x, y, z with `n = (aiming ? AimingSpread : DefaultSpread) * (1 + crosshairRatio * IncreasePerShot)`; for the local camera player the offset is applied in viewport space by `CameraManager.CreateShootRayFromCamera(offset)`, for remote clients it is added to the normalised direction. `crosshairRatio` = `CrosshairController.GetSpreadRatio()` = crosshair UI size `- 10` (UI size clamps 10..50; `_slowSpreadPower 2 / _fastSpreadPower 5` and decrease powers `-1 / -2` drive growth/shrink, `SpreadOutOverTime(SpreadOutTime)` is called after each shot **(inferred: `SetSpread` internals not traced)**) - a **UI-pixel** quantity, so true bloom depends on screen layout **(inferred: effect is small; at most +8 % for the 9mm)**. Seeded `Random.InitState((int)(sentTime % 1 * 100000) + pelletIndex)` so all clients see the same pattern. Weapons with `DoShotsAlwaysSpread` keep their spread at ratio 0 (shotguns, snipers, Desert Eagle, Hellfire).
* **Recoil** is camera-only (no effect on hit position): `AddRecoil(normalize(rand(-0.5,0.5), 1) * RecoilForce * RecoilMultiplier, RecoilDuration, RecoilReturnForce)`; values per weapon in `weapons.csv` (`L1/RecoilForce` etc., e.g. RPG 4/0.2/2.6, Railgun 6/0.25/1, 9mm 0.7/0.1/2.6). No per-shot pattern table exists.
* **Falloff** (`CombatHelper.GetHitDistanceMultiplier`, `CombatHelper.cs:296-306`): `mult = max(0, 1 - |clamp(d, 0, Min) - Max| / (Range - Max))` for `d > Max`. Not a lerp between Max and Min: the floor is `1 - (Min-Max)/(Range-Max)` (9mm 0.857, SCAR 0.645 at >=80 m, RPG at 5 m: 1 - 4.9/119.9 = 0.96).
* **Headshot**: collider tagged `Head` on the player model (layer `PlayerHead`, mask includes it); multiplier per weapon (1.5-2.5), pellet-wise for shotguns. Melee, flamethrower, Tesla, projectile-AoE and potions have none.

### 3.5 Armour (`RE/armor.csv`, 50 levels each, +15 %/level of the level-1 value, rounded up)

Armour adds `HealthBonus` / `ShieldBonus` to the base 100/100 at match start (loadout modes only) and passes stat modifiers.

| Armor | Type | Rarity | HP bonus Lv1->Lv50 | Shield bonus Lv1->Lv50 | Weapon modifier | Player modifier |
|---|---|---|---|---|---|---|
| Basic Armor | BodyArmor | Common | 70->585 | 70->585 | - | - |
| Buckshot Armor | BodyArmor | Rare | 73->610 | 62->518 | Shotgun:BonusReloadSpeedMultiplier=0.25 | - |
| Construction Armor | BodyArmor | Common | 62->518 | 84->702 | - | BonusMaterialHarvestMultiplier=0.25 |
| Duelist Armor | BodyArmor | Uncommon | 62->518 | 73->610 | Pistol:BonusMagazineSizeMultiplier=0.25 | - |
| Energy Armor | BodyArmor | Epic | 73->610 | 50->418 | - | BonusShieldRegen=0.1 |
| Marksman Armor | BodyArmor | Uncommon | 67->560 | 67->560 | SniperRifle:BonusReloadSpeedMultiplier=0.25 | - |
| Medic Armor | BodyArmor | Common | 67->560 | 67->560 | Recovery:BonusAmmoCapacity=3 | - |
| Mercenary Armor | BodyArmor | Rare | 67->560 | 67->560 | AssaultRifle:BonusMagazineSizeMultiplier=0.25 | - |
| Raider Armor | BodyArmor | Uncommon | 73->610 | 62->518 | SMG:BonusMagazineSizeMultiplier=0.25 | - |
| Recovery Armor | BodyArmor | Common | 67->560 | 67->560 | Recovery:BonusDamageMultiplier=0.25 | - |

`Recovery Armor` is described as a heal bonus but is stored as `BonusDamageMultiplier 0.25` on weapon type Recovery; `WeaponModel.LoadStatModifiers` only multiplies `DamageToPlayers` (0 for potions) while heals use `HealthToPlayers/ArmorToPlayers`, so that bonus is **inert in the shipped code (inferred from `WeaponModel.cs:443-454`, `CombatHelper.CalculateHealResult`)**; `Medic Armor` (+3 capacity) does work (consumables use `MagazineSize = MaxAmmoCapacity`).

Only body armour exists in the data (`ArmorType` has `Helmet` but no helmet asset). `FriendlyBattleArmor` = first entry of `_armorsData` (**Basic Armor**), used in friendly custom battles with `PhotonUtils.GetCustomArmorLevel()`.

### 3.6 Champions and abilities (`RE/abilities.csv`, `RE/champions.csv`)

Every champion has one active ability, one passive (unlocked at champion level >= 3, `PlayerAbilities.SetupAbilities`) and an **ultimate slot that is empty for all 11 champions** (`UltimateAbility {fileID: 0}`). Ultimate classes (`HyperModeUltimate`, `LockOnVisorUltimate`, `IUltimateAbility`) and their UX assets (`Quick/Hyper Mode UX`, `Violet/Lock-On Visor UX`) are in the build, but there are no `Ability` ScriptableObjects for them: ultimates are **disabled/unshipped (inferred)** and their numbers cannot be read. Active slot cap `MAX_ACTIVE_ABILITIES = 2`. Level data array has 11 entries; `ChampionLevel` 0..10 indexes it (`Ability.GetLevelData` clamps). Active input actions 52 / 54. Champion upgrade costs (shards / LOL coins) identical for all champions:

| Champion | Active | Passive | Ultimate | Upgrade shards (Lv1..10) | Upgrade LOL coins |
|---|---|---|---|---|---|
| Caesar | Royal Decree | City Of Gold | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Electro | Electro Orb | Conductivity | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Fang | Bat Swarm | The Thirst | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Frosty | Snowball | Frosty Recovery | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Jade Dragon | Dragons Grasp | Spiritual Presence | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Poseidon | Aqua Cannon | Ocean's Fury | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Pyro | Combust | Inescapable Heat | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Quick | Dash | On The Run | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Sentinel | Barrier Shockwave | Protective Armor | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Shadow | Shadow Clone | Ambush | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |
| Violet | Leap | Death From Above | (none assigned) | 25/50/100/250/500/1000/2000/4000/5000/8000/0 | 300/600/1200/3000/6000/12000/24000/48000/60000/100000/0 |

Which skins belong to which champion is **not local** (`Champions.asset _championSkins: []`; `ChampionProductData.Skins` comes from the backend, `InvalidSkinCheatDetector` checks it).

**Ability list** (cooldown and duration are seconds; level data shown for champion level 0 -> 10; "none" = registered in `Abilities.asset` but referenced by no champion, prefab or scene, i.e. unused/WIP **(inferred)**; Poseidon's two abilities have assets but are **missing from the `Abilities.asset` registry**, so `Abilities.GetAbility("lol.1v1.abilities.aqua_cannon")` returns null at runtime, see open questions):

| Ability | Class | Kind | Champion | Cooldown s (Lv0->Lv10) | Duration | Level data (Lv0->Lv10) |
|---|---|---|---|---|---|---|
| Ambush | AmbushPassive | passive | Shadow (passive) | - | - | BonusDamageMultiplier 0.1->0.3 |
| Aqua Cannon | AquaCannonAbility | active | Poseidon (active) | 22->17 | 3 | ChargeTime 0.5; FireRate 0.1; NonPlayerHitRadius 0.15; PlayerHitRadius 0.3; MaxDistance 60; DpsPercentage 0.8; BuildingsFlatDamage 75 |
| Barrier Shockwave | BarrierShockwaveAbility | active | Sentinel (active) | 16->13 | 3 | BaseDamagePercent 10; DamageSoakedMultiplier 0.1->0.3; ShockwaveRange 6; ShockwaveWidth 6.5->6.5; ShockwaveHeight 3 |
| Bat Swarm | BatSwarmAbility | active | Fang (active) | 16->12 | 3 | FlySpeedBonusPercent 35->65; InitialSpeedBurstPercent 100; InitialSpeedBurstDuration 1 |
| City Of Gold | CityOfGoldPassive | passive | Caesar (passive) | - | - | BonusHPPercentage 20->60 |
| Combust | CombustAbility | active | Pyro (active) | 15->11 | - | HeatWaveRange 6->7.5; HeatWaveDuration 3; BurnReapplyInterval 1; BurnDuration 3; BurnTickInSeconds 0.5; BurnDamagePercentPerSecond 10; ExplosionData {Radius=6,Force=1000,UpForce=600,DamageToPlayers=40,DamageToBuildings=150,VFXType=1,IsSourceImmuneToForce=1}->{Radius=7.5,Force=1000,UpForce=600,DamageToPlayers=40,DamageToBuildings=150,VFXType=1,IsSourceImmuneToForce=1} |
| Conductivity | ConductivityPassive | passive | Electro (passive) | - | - | HealPercentagePerSecond 2->6 |
| Dash | DashAbility | active | Quick (active) | 9->5 | - | Distance 7.5->9; Speed 65; MaxStock 3; ReuseDelayTime 0.25 |
| Death From Above | DeathFromAbovePassive | passive | Violet (passive) | - | - | GravityMultiplier 0.015; SpeedMultiplier 0.15; SlowDownDuration 1.5->3; PlayerKnockbackMultiplier 0.1 |
| Dragons Grasp | DragonsGraspAbility | active | Jade Dragon (active) | 14->11 | - | ProjectileData {Lifetime=0.55,Speed=55,DespawnsOnCollision=1}->{Lifetime=0.65,Speed=65,DespawnsOnCollision=1}; DamagePercent 10; ImmobilizeDuration 0.5; PullDuration 0.4; RefundOnMiss 7->5.5 |
| Electro Orb | ElectroOrbAbility | active | Electro (active) | 12->9 | - | ZoneDamageMultiplier 0.1; ZoneTickInterval 0.25; ZoneDuration 4; ZoneSize 5.5->6.5; ZoneSlowData {PercentageAmount=-20,Duration=0.5}->{PercentageAmount=-30,Duration=0.5} |
| Electrostorm | ElectrostormAbility | active | none (unreferenced) | 18->18 | 4 | Radius 7; DamagePerSecond 20; TickInterval 0.25 |
| Frosty Recovery | FrostyRecoveryPassive | passive | Frosty (passive) | 25->25 | 10 | HealPercentage 20->50 |
| Inescapable Heat | InescapableHeatPassive | passive | Pyro (passive) | - | - | StatusData {PercentageAmount=15,Duration=3}->{PercentageAmount=35,Duration=3} |
| Leap | LeapAbility | active | Violet (active) | 12->7 | - | LeapHeight 22.5; LeapDistance 4; ReloadPercentage 33->100; MaxStocks 2 |
| Ocean's Fury | OceansFuryPassive | passive | Poseidon (passive) | - | - | HealthPercentTreshold 0.5; IncomingDamageReductionPercentage 0.2->0.4; OutgoingDamageIncreasePercentage 0.2->0.4 |
| On The Run | OnTheRunPassive | passive | Quick (passive) | - | - | SpeedMultiplier 15->45; TimeUntilTrigger 6 |
| Protective Armor | ProtectiveArmorPassive | passive | Sentinel (passive) | - | - | StatusData {DamageReductionPercentage=30,LingerDuration=0.5}->{DamageReductionPercentage=90,LingerDuration=0.5}; TimeOutOfCombatUntilTrigger 6 |
| Royal Decree | RoyalDecreeAbility | active | Caesar (active) | 16->12 | - | HPMult 0.5->1; DetectionRadius 32->42; FirePerSecond 2; DamageMultiplier 0.05; TimeToConstruct 3; MaxCapacity 2 |
| Shadow Clone | ShadowCloneAbility | active | Shadow (active) | 15->10 | - | SpeedMultiplier 30; TeleportDistance 5->7; DecoyDuration 3; InvisibilityDuration 1.5 |
| Slice | SliceAbility | active | none (unreferenced) | 12->12 | - | Distance 10; Speed 70; PercentageDamage 20 |
| Smoke Cloud | SmokeCloudAbility | active | none (unreferenced) | 15->11 | - | CloudRadius 5->10; CloudDuration 5->9 |
| Snowball | SnowballAbility | active | Frosty (active) | 16->13 | - | SnowballHPMult 0.5->1; MovementForce 16->20; TorqueForce 160; InitializeSize 2; MaxSize 5; SizeIncreasePerDistance 0.2; ExplosionRadiusMult 1.2; ExplosionForce 100; ExplosionUpForce 175; ExplosionMinDamageMult 0.1; ExplosionMaxDamageMult 0.5; ExplosionDamageToBuildings 150 |
| Spiritual Presence | SpiritualPresencePassive | passive | Jade Dragon (passive) | - | - | StatusData {Duration=5,DamageReductionPercentage=30}->{Duration=5,DamageReductionPercentage=60} |
| Sprint | SprintAbility | active | none (unreferenced) | 12->8 | - | SpeedBonusPercentage 80->160; SpeedDuration 2->4 |
| The Thirst | TheThirstPassive | passive | Fang (passive) | - | - | DamageSiphonPercent 0->15 |

Ability maths (all from code, `DEC/Justplay/Gameplay/Abilities/*`):
* **Ability damage** = `ceil((OwnerPowerScore * 0.4 + 200) * multiplier)` (`CombatHelper.CalculateAbilityDamage`; `Abilities.asset`: `_baseAbilityDamageModifier 200`, `_baseAbilityPowerScoreMultiplier 0.4`), then x target `DefenceMultiplier`, x attacker `OffenceMultiplier`. `PowerScore` = sum of equipped item power scores + champion (client-reported photon property). At power score 0 the multipliers read directly as `200 x multiplier`.
* **Ultimate charge / cooldown**: slot `CurrentCooldown = GetCooldown(level) * ModeInfo.AbilityCooldownMultiplier` (applied after the ability's own duration for `IDurationAbility`); `IStockAbility` (Dash 3 charges, Leap 2) have a reuse delay (Dash 0.25 s, Leap 0.5 s) and recharge one stock per cooldown. Diving resets every cooldown. Ultimate charge (unused here) would grow `1/s * UltimateChargeRate`, plus `weaponDamage * (L1dmg/Ldmg) / 15` per damage dealt, `abilityMultiplier / 0.2` per ability hit, `+5` per power cube.
* **Aqua Cannon** (Poseidon): channel; player cannot move; cannon `MaxDistance 60`, ticks every `FireRate 0.1 s` for `Duration 3->5 s` after `ChargeTime 0.5 s`; player damage per tick `= ability damage(DpsPercentage 0.8 * 0.1 = 0.08)` = 16 at power 0 (~160 dps, hit radius 0.3 players / 0.15 other), buildings flat `75` per tick.
* **Barrier Shockwave** (Sentinel): channel 0.5 s then a barrier (layer `Barrier`, 1.5 m in front, blocks all enemy shots, soaks damage dealt to it) for `Duration 3->4 s`; then a box shockwave `6.5 (w) x 3 (h) x 6 (range)` m that deals `soaked * DamageSoakedMultiplier (0.1->0.3) + ability damage(BaseDamagePercent 10 % = 20 at power 0)` and knockback `(400 forward, 150 up)`.
* **Combust** (Pyro): channel 1.25 s, aura radius `HeatWaveRange 6->7.5` for `HeatWaveDuration 3 s` applying Burn (`BurnDamagePercentPerSecond 10` -> ability damage per second 20 at power 0, ticks every 0.5 s, reapplied each 1 s, lasts 3 s), then a self-centred explosion radius 6->7.5, ability multiplier 0.4 (=80 at power 0), buildings 150, force 1000/up 600, owner immune to the force.
* **Dragon's Grasp** (Jade): projectile speed 55->65, life 0.55->0.65 s; first player hit takes `10 %` ability damage (20), is immobilised 0.5 s and pulled over 0.4 s; refunds `7->5.5 s` of cooldown on a miss.
* **Electro Orb** (Electro): projectile speed 15 (accel 2, life 10 s); on contact a plasma zone (radius 5.5->6.5, 4 s) deals `0.1` ability multiplier every 0.25 s (=20, 80 dps) and slows `-20 % -> -30 %`; the passive Conductivity heals the owner `2->6 %` armour per second inside it.
* **Royal Decree** (Caesar): channel 0.8 s, builds a soldier for 3 s (max 2 alive), HP `0.5->1.0 x owner MaxHealth`, detection radius 32->42 m, javelins 2/s, speed 55, each = ability multiplier 0.05 (=10); passive City of Gold `+20->60 %` HP on the owner's buildings.
* **Snowball** (Frosty): the player becomes a rolling snowball (HP `0.5->1.0 x MaxHealth`, force 16->20), size 2 -> 5 as it rolls (+0.2/m), explodes on contact with radius `size * 1.2`, ability multiplier lerp `0.1 -> 0.5` by size, buildings 150, force 100/up 175. Passive Frosty Recovery: taking damage drops an ice chunk (25 s cooldown, lasts 10 s) restoring `20->50 %` HP/armour.
* **Dash** (Quick): 3 stocks, distance 7.5->9 m at speed 65, cooldown 9->5 s; passive On The Run `+15->45 %` speed after 6 s out of combat (`TimeSinceInCombat = min(TimeSinceAttacked, TimeSinceDamaged)`).
* **Leap** (Violet): launch `(LeapDistance 4 horizontal, LeapHeight 22.5 up)` with air-control override 0.8 s, 2 stocks (reuse 0.5 s), instantly reloads `33->100 %` of every weapon magazine (`ForceReloadAllWeapons`); passive Death From Above: slow-fall while aiming in the air (gravity x0.015, speed x0.15, 1.5->3 s).
* **Bat Swarm** (Fang): `3->4 s` flight, `+35->65 %` speed (initial burst `+100 %` for 1 s), **invulnerable** (`PlayerHealth.SetPlayerImmunity`); passive The Thirst: heals `0->15 %` of damage dealt (min 1 HP).
* **Shadow Clone** (Shadow): teleport 5->7 m at speed multiplier 30, invisible 1.5 s, decoy lasts 3 s (`ShadowCloneController` is an `IDamageable`); passive Ambush: `+10->30 %` damage when the hit point is within 60 deg of the victim's facing (back attack), via `AmbushDamageModifier` (added in `CalculateHitResult`).
* **Passives that modify damage**: Ocean's Fury (Poseidon) below 50 % HP: damage taken x(1-0.2..0.4), damage dealt x(1+0.2..0.4) via `DefenceMultiplier/OffenceMultiplier`; Protective Armor (Sentinel) out of combat 6 s: `-30..90 %` damage taken, lingers 0.5 s after being hit; Inescapable Heat: `+15..35 %` speed 3 s when an enemy is ignited; Spiritual Presence: `-30..60 %` damage taken for 5 s after landing Dragon's Grasp.

### 3.7 Explosion config (shared)

`ExplosionsConfig` is serialised on an `ExplosionSpawner` in the map scenes (e.g. `EXP/Scenes/Maps/BoxFight.unity` ~line 1382646): hit layers = Barrier, BuildingCulling, Player, Wall, Ramp, Floor, Roof, Building, OurPlayer, Prop, BotPlayer; obstruction layers (player behind these is not hurt) = Default, Barrier, Wall, Ramp, Floor, Roof, Building, Ground, Prop; knockback falloff curve 1.0 -> 0.87 (at 0.9 radius) -> 0.50 (edge); `KnockbackGroundedTargetMultiplier 0.75`; `KnockbackUpForceMultiplier 1`. Radius, force and up-force come from `ExplosionData` (per weapon/ability).

### 3.8 Port: projectiles, explosions, explosive props (Task 13)

Code: `crates/sim/src/projectile.rs`, tests `crates/sim/tests/projectile.rs`, scenario
`tools/simcli/scenarios/weapons_rpg_barrels.ron`; data `data/original/props.ron` (`tools/datagen/src/props.rs`):
the scenes' `ExplosionSpawner` config, the projectile prefabs, the explosive props and moving platforms.

The non-hitscan weapons of `weapons.ron` (every other weapon, Flamethrower and Tesla Cannon included, is
`HitscanWeaponModel` with a sphere/box cast; potions and the LOL ball are `SelfUse`):

| Weapon | Model class | Projectile class | `_projectileSize` | Speed / accel / gravity / life | Hits | Damage |
|---|---|---|---|---|---|---|
| RPG | `ProjectileWeaponModel` | `ExplodingProjectile` | 0.4 | 20 / 0 / 0 / 10 s | blast r 3, force 300 / up 300 | 60 players, 120 builds, self x0.75 |
| Grenade Launcher | `ProjectileWeaponModel` | `ExplodingProjectile` | 0.25 | 25 / -6 / 8 / 10 s | blast r 2.55, force 300 / up 300 | 30 players, 70 builds, self x0.5 |
| Kunai | `ProjectileWeaponModel` (`ShootFromCamera`) | `DamagingProjectile` | 0.2 | 100 / 0 / 0 / 4 s | body and head | 18, x2.5 head, 28 builds |
| Plasma Rifle | `ProjectileWeaponModel` | `DamagingProjectile` | 0.2 | 90 / 0 / 0 / 4 s | body and head | 14, x1.5 head, 24 builds |
| Seeker | `HomingProjectileWeaponModel` | `BezierCurveHomingProjectile` | 0.2 | 50 / 0 / 0 / 2.5 s | body and head; lock-on | 9, 19 builds |

1:1 (cited):
* Firing (`WeaponsController.cs:1121-1124`, `ProjectileWeaponModel.cs:9-24`): from the gun (camera for
  `ShootFromCamera`) plus `HeightOffset` up, towards the aim point, no spread; recoil and shake as every weapon.
* Flight (`Projectile.cs:164-191`): `start + dir*(speed*t' + accel*t'^2/2) - up*gravity*t^2/2`, `t'` capped where
  the acceleration has cancelled the speed; despawned after `Lifetime`; a sphere of `_projectileSize` swept from
  the last check to the new position every fixed step (`FixedUpdate`, the 0.02 s timer fires once per 0.05 s step);
  the shooter is passed through; `_collisionLayers` from the prefab (`PlayerHead` only for Kunai, Plasma, Seeker:
  RPG and grenade hit bodies, never heads).
* `DamagingProjectile.cs:10-38`: the weapon hit (`CalculateDamageResult`) with the distance from the start point;
  builds and props take `DamageToBuildings`. `ExplodingProjectile.cs:55-70`: an explosion at the touched point.
* `ExplosionProcessor.cs`: every player, piece and prop within the radius once; weapon blasts spare the source's
  teammates (not the source) and deal the weapon's damage with the distance multiplier from the blast to the
  target's root (`GetHitInfo(collider, weapon, explosionPos)`: RPG `1 - (clamp(d, 0, 5) - 0.1) / 119.9`, so
  57.6..60); self-hits `ceil(d * DamageToSelfMult)` (`PlayerHealth.cs:442-445`). **The weapons' `ExplosionData`
  `DamageFallOff` 0.25 is not used** (only non-weapon blasts read it). Props' blasts (`GetExplosionDamage`):
  `base - base * dist(centre) * DamageFallOff / Radius`, truncated, `base` = percent of max health when
  `IsPercentageDamage`; they hit everyone, teammates and the one who set them off included (`ShouldProcessDamage`
  returns true for an empty weapon id), attributed to `DestroyedBy` (`DamageCause::Explosion`).
  Players behind obstruction layers take no damage but are still pushed.
* Knockback (`GetExplosionKnockbackVector`, `vThirdPersonMotor.ApplyKnockback`): `dir * Force * curve(d/r) + up *
  UpForce`, not downwards on the ground, x0.75 on the ground; velocity x0.2 (ground) / x0.8 (air), `+force/40`,
  `|force| * 0.0005` s of lost control (ground lerp `dt` instead of `20 dt`, air control x0.2). Not on the
  source when `IsSourceImmuneToForce`, not on teammates of a weapon blast.
* Seeker (`HomingProjectileWeaponModel`): while held, `GetLockOnTarget` every 0.5 s (enemy centre in view within
  0.1 / 0.15 of the screen centre, within range, not behind ground or builds, nearest the centre), locked 0.6 s
  after the target last changed; a locked shot follows a quadratic Bezier to the target's centre
  (`BezierCurveHomingProjectile.cs`). Bots never lock (`WeaponUser.IsMine()` without bots).
* Explosive props (`DestructibleProp.cs`, `ExplosiveProp.cs`): `_maxHealth`; hitscan, melee and projectile hits deal
  `DamageToBuildings` (`HitType.Prop`); at 0 health the damaging player is `DestroyedBy`, the prop primes and
  explodes `_explosionDelay` later at `_explosionOrigin` after its colliders go; further hits are ignored; chains
  through other props in the radius. No respawn (nothing re-enables a `DestructibleProp`). Scenes: WeaponTest 12
  barrels (50 hp, r 5, 400/300, 100 %/300, 1 s), Clash_City 4, Clash_Western 8, BR_City 15, BR_Western 19,
  BR_Dragons_Island 5 (cars and barrels), LOLBall_City 8, LOLBall_Western 7 (cars: r 10, 500/400, 100 %/600).
* A consequence of the scene, kept: WeaponTest's barrels at y 0 have their `_explosionOrigin` under the
  zero-thick `Map/GroundFloor` (layer Ground, y 0.09), so `IsTargetObscured` keeps their blasts off players on
  the floor (they are still pushed); the six at y 0.09 hurt.

**(inferred)**: the sweep is sampled every half radius and bisected (no PhysX); map triggers are not hit
(`m_QueriesHitTriggers` is on in the original: scene trigger boxes on Default/Wall layers would stop
projectiles); the obscured line is cast from the target back to the blast (a blast on a surface does not count
that surface); the blast's player overlap is against the body capsule; dummies are damaged but not pushed;
the Bezier angles use the world's generator (not `Random.InitState(remoteStartTime * 10)`); the lock-on
viewport uses the sim camera's aspect; props without a collider in the map data are hit by distance to their
centre; the 32-collider `OverlapSphere` cap is not applied.

Client (`crates/client/src/fx.rs`, placeholders, **the original's projectile meshes, trails and explosion
prefabs are not ported**): projectiles as a glowing ball of the prefab size with a short trail, explosions as a
fireball growing to the radius, exploded props hidden, primed props' `DamageZoneIndicator` disc growing to the
blast's diameter over `_damageZoneAppearanceTime`, platforms drawn where the clock puts them.

## 4. What it sends over the network

The network agent owns the exhaustive catalogue; these are the combat RPCs (sender -> targets) and payloads. All on the owner's PhotonView unless noted. Positions are Unity `Vector3` (Photon built-in), `PhotonMessageInfo.SentServerTime` is used as the shared shot timestamp.

| RPC (class) | Target | Payload | Used for |
|---|---|---|---|
| `FireWeaponRemote` (`WeaponsController`) x2 overloads | All | hitscan/melee/potions: `aimPoint, isAiming, fireCount(byte), weaponIndex(byte)`; projectile: `fireOrigin, aimPoint, playerVelocity, isAiming, fireCount, weaponIndex` | trigger pull; every client simulates the shot; shooter resolves hits |
| `TakeHit` (`PlayerHealth`) x5 overloads | All (on victim's view) | (a) weapon: `damagerId, damageSourceId, weaponLevel, damagerPos, shotsCounter, headShotCounter, damage`; (b) ability: `attackerId, abilityId, damage, damagerPos`; (c) fall: `damage, pos, creatorId, pierceArmor` (sender must be the owner); (d) environment/bleed/storm: `sourceId, damage, DamagerType, pos` (sender must be owner); (e) recompute: `sourceId, weaponLevel, pos, creatorId` | **the damage message**; victim applies the number |
| `TakeRestorativeHit` x2 | All | `healerId, sourceId, weaponLevel, pos, shots, headshots` / `healerId, sourceId, healAmount, restorationType` | potions, shield regen (`HealPlayerWithRPC`) |
| `PlayerDown` | All | none | owner declares downed |
| `OnHitRemote` (`WeaponsController`) | All | `playerHitId, hitPoint, hitNormal, HitType(byte), DamageLayer(byte), isHeadshot` | melee hit effects only |
| `SwitchWeaponRemote`, `SwapWeaponSlotsRPC`, `DropWeaponRemote`, `ToggleReloadRemote(bool, ammo, mag)`, `ToggleAimingRemote(bool)`, `TriggerChannelAnimation(string)` | All | see names | inventory/animation sync; reload RPC re-syncs ammo counts |
| `ChannelStateChangedRPC` (`PlayerChannellingController`) | Others | `channelType, bool` | potion/railgun channel UI |
| `PerformActiveAbilityRPC(slot)`, `CancelActiveAbilityRPC(slot)` (`PlayerAbilities`) | All | slot index (timestamp = SentServerTime) | ability activation; each client runs `ability.Perform` itself |
| `SpawnAbilityProjectileRPC`, `DespawnProjectileRPC`, `ProjectileEventRPC` (`ProjectileManager`) | All | `sourceId, abilityId, level, pos, velocity, dir` / `projectileId` / `projectileId, IProjectileEventData` | ability projectiles; Seeker lock-on |
| `ProjectileCollisionRPC` (`ProjectileManager`) | **Others** | `projectileId, position, hitId, DamageableIDType` | owner's collision result |
| `SpawnExplosionRPC` (`ExplosionSpawner`) | All | `sourceId, weaponId, position, ExplosionData` (custom type 88: radius, force, upForce, damages, falloff, vfx, flags) | explosions |
| `PickUpRemote(requesterId, PickupMode)` (`Pickupable`) | All | ids | pickup claim (client decides; race possible) |
| `HitBuildingRemote` (`BuildingNetworkController`), `HitDestructiblePropRPC` | All | `buildingId, damage, playAnimation, hitWithMelee, playerId` / `damageSourceId, damage` | building/prop damage |
| `RoyalDecreeTakeHitRPC`, `BarrierShockwaveHitRPC`, `HitShadowCloneRPC` | All | `attackerId, damage[, point]` | ability constructs |

Photon custom types registered in `PhotonCustomTypeRegister`: `ExplosionData` = 88, `PUNPlayerLoadoutSlot` (`ItemID`, `ItemLevel`) = 83, `HomingProjectileLockOnEvent{TargetID}` = 76. Pickups are `PhotonNetwork.Instantiate`d with `InstantiationData = [dropperId, impulse Vector3, weaponId, ammo, magazine, level, skinId, rarity]`. Room/player properties used by combat: photon player props `EquippedWeapons`, `EquippedArmor` (arrays of `PUNPlayerLoadoutSlot`), `EquippedWeaponSkins`, `Health`, `Armor`, `PowerScore`, `ChampionID`, `Skin` and the champion level (`PlayerChampion.ChampionLevel`, source not traced, **inferred** to be a photon property too) (all set by the client from backend data; nothing validates them except the passive cheat detectors).

**Who decides a hit**: the **shooter's client** for hitscan, melee, projectile collisions, weapon explosions and ability hits (it runs the raycast/overlap, builds `HitInfo`, computes the final integer damage and sends `TakeHit`); the **victim's owner** decides down/death and applies fall/bleed/storm damage; the **master client** spawns pickups/drops and applies non-player explosion damage. There is no server-side check. Full step-by-step with line numbers: `RE/damage_pipeline.md`.

## 5. Unity-dependent vs pure game logic

| Pure logic (ports straight across) | Needs an engine/Bevy-side replacement |
|---|---|
| All `WeaponStats` / `ArmorLevelStats` / ability level data; level scaling; damage maths (`CalculateHitResult`, falloff, headshot, rounding); ability damage formula; absorption order; heal formulas; cooldown/stock/ultimate bookkeeping; ammo/magazine/reload state machine (time-based, `dt`); fire-rate gating; burst scheduling; hotbar/slot/pickup/drop rules; status-effect stack rules; cheat-detector predicates; projectile trajectory (closed form: `v0*t + a*t^2/2 - g*t^2/2`) and lifetimes; explosion damage/knockback maths; seeded spread pattern | `Physics.Raycast/SphereCast/BoxCast/OverlapSphere/Linecast` against layered colliders (**needs a collision world**: player capsules + head hitbox, building piece colliders, props, ground); `PhotonView`/`[PunRPC]`/`SentServerTime` (replace with server messages + server clock); Animator (shoot/reload/aim triggers and `AnimationEvent` driven melee hit timing and reload completion), IK for hand alignment, camera (`CreateShootRayFromCamera`, recoil, FOV zoom, scope), `CrosshairController` (UI-size-driven spread), aim assist (`LegacyMagneticAimAssist`, `AimAssistEnemyFollower`), auto-aim spheres, particle/VFX/audio, `MF_AutoPool`, `Rigidbody` knockback (`ApplyKnockback`) and ability movement (Dash, Leap, Snowball, Slice use `Rigidbody`/`CharacterController` velocity), `OnTriggerEnter` based aura/zone tracking (Combust, DamagingArea, Aqua Cannon contact points), UniTask delays (replace with sim ticks) |

No NavMesh, no `Time.timeScale` and no Burst jobs were found in combat code (grep of `BurstCompile/IJob` over DEC/1v1 returned nothing).

## 6. Open questions

1. **Ultimates**: are `HyperModeUltimate` / `LockOnVisorUltimate` really unshipped? Their `Ability` assets are absent from the export and from `Abilities.asset`; the champion records have `UltimateAbility` null. If they ship later via remote data their numbers are unknown. `IsUltimate` UI paths exist (`AbilitySlotUI`).
2. **Poseidon abilities not in the `Abilities.asset` registry** (`aqua_cannon`, `oceans_fury`): `Abilities.TryGetAbility` fails for them, which affects `ExplosionProcessor`/`DamagingProjectile` ability lookups and `WeaponMismatchCheatDetector` (would treat Aqua Cannon damage as a weapon mismatch). Probably Poseidon is not enabled (remote flag) in this build **(inferred)**; the champion asset still exists in `Champions.asset`.
3. **Rarity/prices/obtainability** and which `UsesLoadout` flag is on in production (`FirebaseEquipmentData.AreLoadoutsEnabled`) are remote config; the backend map should record defaults. Whether the default classic kit (Pickaxe / Default Shotgun / AR / Sniper) or the 2-weapon loadout is what 1v1 uses depends on it.
4. **Cheat thresholds** (`ErrorMargin`, occurrence counts, flying/landing times) are Firebase remote config, not in the client.
5. Real values of the crosshair UI-size spread (screen-resolution dependent) and the `CameraManager.CreateShootRayFromCamera` offset convention were not fully traced (camera is the player agent's area).
6. Skin -> champion/ability mapping (`ChampionProductData.Skins`), weapon skin gameplay impact (none found: skins swap meshes/materials/particles only; skin prefabs reuse the same model classes) is not in client data.
7. Whether BR tier selection per drop (which `_br_N`) is weighted: loot tables are in the modes agent's scope (`PickupableSpawner`, `LootBoxContentService`).
8. `DestructibleProp` max health, `Trap` damage and zombie/bot melee numbers (`BotDifficultySettings`, 3 assets) belong to modes/bots.

## 7. Rust/Bevy port notes

* **Engine-free `rusty1v1-sim` crate (shared by client and dedicated server)**: `WeaponStats`/`WeaponLevelStats`/`AmmoSettings` structs generated from `weapons.csv`+`weapon_levels.csv` (include `RoundsPerShot`, `BurstFireCount/Delay`, falloff triple `(Max, Min, Range)`, `ExplosionData`, `ProjectileData`); pure functions: `hit_distance_multiplier`, `calculate_hit_result(base, headshots, shots, defence, offence, modifiers)`, `apply_hit(health, armor, damage, pierce, downed)`, `heal(...)`, `ability_damage(power_score, mult)`, `explosion_damage/knockback`, `spread_offset(sent_time, pellet, spread, ratio)` (port the exact seeded generator or define a new deterministic one: the original uses Unity's `Random.InitState`, which cannot be reproduced bit-exactly **(inferred)**), fire-rate/reload/magazine state machine driven by a fixed tick, cooldown/stock slot logic, status effects, projectile closed-form integrator, hotbar/pickup rules. Keep the Obscured* wrappers out (they are an anti-memory-scan device only).
* **Server (`rusty1v1-server`)** should become the hit authority: receive fire intents (weapon slot, aim point/direction, `isAiming`, timestamp), validate against its own ammo/fire-rate/equip state, raycast against a server-side collision world (player capsules with a head sub-collider, building AABBs/OBBs, props, terrain) with the same layer semantics (shooter ignores itself, teammates' barriers; piercing rules), then emit authoritative health/armour/death events. Because the client believes the shooter, keep the original `damage`-carrying message only for a compat mode. Lag compensation window in the original projectile code is 0.5 s.
* **Bevy side (`rusty1v1-client`)**: collision queries via `bevy_rapier3d`/`avian3d` (ray, shape cast, overlap sphere/box) mirrored in the server's lighter world; weapon/hand animation via Bevy animation graph with events for reload completion and melee hit frames; camera zoom/recoil/shake; crosshair; aim assist; VFX/audio hooks driven by the sim's events (`HitEvent{point,normal,type,layer,headshot,damage}`); pickups as entities with a trigger sphere; knockback/dash/leap/snowball need the player-controller crate's velocity API (player map).
* **Data loading**: ship `weapons.csv`/`armor.csv`/`abilities.csv` (or RON/JSON generated from them) rather than parsing Unity YAML at runtime; `tools/scripts/combat_*.py` regenerate them.
* **First playable slice** for combat: Pickaxe + Default Shotgun/AR/Sniper (the classic 4-slot kit) with hitscan, headshots, falloff, health 100 + armour 100, reload, pickaxe vs building damage 75, plus the healing/shield potion. Abilities, projectiles, explosions, gacha levels can follow.

## 8. Facts other areas must agree with

| Fact | Value | Source |
|---|---|---|
| Default max health / armour | 100 / 100 (BR modes start 100 / 0; armour pieces add `HealthBonus/ShieldBonus`; Basic Armor L1 +70/+70, L50 +585/+585) | `PolyPlayer.prefab` PlayerHealth, `modes.csv`, `armor.csv` |
| Damage absorption order | armour first, overflow to health; downed: health only; storm/bleed/fall pierce armour | `PlayerHealth.cs:453-578` |
| Downed bleed / revive | 5 HP/s, 1 s downed immunity, revive takes 5 s, back to 100 % max health | `PolyPlayer.prefab` |
| Fall damage | free fall 12.6 m, lethal 22.5 m, `curve(over/9.9) * MaxHealth`, only if `IsFallDamageEnabled` | `PolyPlayer.prefab` (player agent owns) |
| Spawn immunity | `ModeInfo.ImmunityTime`: 1-2 s classic, 5 s BR/Showdown | `modes.csv` |
| Shield regen | `ceil(MaxArmor * BonusShieldRegen)` every 5 s (Energy Armor 0.1; base 0) | `PlayerHealth.cs:299,585` |
| Building damage per weapon | flat `DamageToBuildings` (default pickaxes 75, gacha `Pickaxe` 30, default sniper 1000, RPG 120, Grenade 70, Railgun 140); no headshot, no falloff for buildings except via the same distance multiplier | `weapons.csv` |
| Pickaxe player damage | `(attackerMaxHP+maxArmor) * pct/100` (default pickaxe 10 % -> 20) | `CombatHelper.cs:249-256` |
| Default AR | 30 dmg, x2 head, 333.33 RPM, 30 mag, reload 2.24, range 180, falloff 45->90 | `Default Assault Rifle.asset` |
| Default Shotgun | 10 pellets x 10, x2 head, 46.15 RPM, 5 mag, gradual reload 0.6/shell, range 30 | `Default Shotgun.asset` |
| Default Sniper | 125 dmg, x2 head, 180 RPM, 1 mag, reload 3, range 300, building 1000 | `Default Sniper.asset` |
| Ability base damage | `ceil((PowerScore*0.4 + 200) * mult)` | `Abilities.asset` |
| Weapon slots | 4 classic, 6 BR | `modes.csv` |
| Ammo drop % | `AmmoPickup` 15 % of max ammo; power cube +1 weapon level +5 ult charge | `GameObject/*.prefab` |
| Hit layers | buildings = Barrier, BuildingCulling, Wall, Ramp, Floor, Roof, Trap, Building, Prop; players = Player, OurPlayer, PlayerHead, PlayerHitCollider, BotPlayer; other = Ground | `PolyPlayer.prefab`, `TagManager.asset` |
| Gacha scaling | +15 % of level-1 damage per level, Lv50 = 8.35x; beyond cap +2.5 %/level | `weapon_levels.csv`, `WeaponModel.cs:184-199` |
| Siphon (heal on kill) | 1v1 30, Arena/BR/Snow/Vikings 50, Farm/Zombies/FreeForAll 10 | `modes.csv` |
| Team damage | no friendly fire for weapons (Friend hits ignored unless `CanHitAllies`: RPG, Grenade Launcher, potions); explosions skip teammates but not self | `weapons.csv`, `ExplosionProcessor.cs:40-52` |
