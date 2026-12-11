//! `weapons.ron`, `armor.ron`, `abilities.ron`: combat tables (docs/map/combat.md §0, §3).
//!
//! Field names are the C# field names in snake_case, so `DamageSettings.MaxDamageDistance`
//! becomes `damage.max_damage_distance`. Sources are the Task 01 CSVs in `ignored/re/combat/`
//! (each row's `source` column = the original `.asset`), classes under
//! `ignored/decompiled/1v1/Justplay/Equipment/` and `.../Justplay/Gameplay/Abilities/`.
//! Not kept: presentation-only fields (sounds, prefab/sprite/graphics references, UI description
//! text), except the `AnimationSettings` the player's animator needs (Task 08).
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A C# int enum: known variants by their C# name, anything else kept as `Unknown(value)`.
macro_rules! unity_enum {
    ($(#[$m:meta])* $name:ident { $($var:ident = $val:literal),+ $(,)? }) => {
        $(#[$m])*
        #[allow(clippy::upper_case_acronyms)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $($var,)+
            /// Value not in the C# enum, preserved as-is.
            Unknown(i32),
        }
        impl $name {
            pub fn from_i32(v: i32) -> Self {
                match v {
                    $($val => Self::$var,)+
                    v => Self::Unknown(v),
                }
            }
        }
    };
}

unity_enum!(
    /// C# `WeaponType` (`DEC/WeaponType.cs`).
    WeaponType { None = 0, Melee = 1, AssaultRifle = 2, Shotgun = 3, SniperRifle = 4, SMG = 5, Pistol = 6, Trap = 7, Recovery = 8, Special = 9 }
);
unity_enum!(
    /// C# `WeaponAttackType` (`DEC/WeaponAttackType.cs`).
    AttackType { Hitscan = 0, Projectile = 1, Melee = 2, SelfUse = 3 }
);
unity_enum!(
    /// C# `JustPlay.Equipment.WeaponFireRateDescription` (UI bar).
    FireRateDescription { Slow = 1, Medium = 2, Fast = 3, VeryFast = 4 }
);
unity_enum!(
    /// C# `JustPlay.Equipment.WeaponRangeDescription` (UI bar).
    RangeDescription { Close = 1, Medium = 2, Far = 3, VeryFar = 4 }
);
unity_enum!(
    /// C# `CrosshairType` (`DEC/CrosshairType.cs`).
    CrosshairType { None = 0, Melee = 1, AR = 2, Shotgun = 3, SMG = 4, Pinpoint = 5, Pistol = 6, Misc = 7, GrenadeLauncher = 8, RPG = 9, Flamethrower = 10, Seeker = 11 }
);
unity_enum!(
    /// C# `JustPlay.Equipment.WeaponRaycastType`.
    RaycastType { Ray = 0, Sphere = 1, Box = 2 }
);
unity_enum!(
    /// C# `PlayerChannelType` (byte).
    ChannelType { Potion = 0, OpenBox = 1, Revive = 2, Railgun = 3 }
);
unity_enum!(
    /// C# `ScopeType`.
    ScopeType { Sniper = 0, RedDot = 1 }
);
unity_enum!(
    /// C# `RestorationType`.
    RestorationType { None = 0, HealthAndArmor = 1, Health = 2, Armor = 3 }
);
unity_enum!(
    /// C# `JustPlay.Explosions.ExplosionVFXType` (byte).
    ExplosionVfxType { Invisible = 0, Standard = 1, Snowball = 2 }
);
unity_enum!(
    /// C# `RarityType`. Default-kit weapons store `-1` (= `Unknown(-1)`, no rarity).
    Rarity { Common = 0, Uncommon = 1, Rare = 2, Epic = 3, Legendary = 4, Mythic = 5 }
);
unity_enum!(
    /// C# `WeaponSkinType`.
    SkinType { None = 0, Melee = 1, ByID = 2 }
);
unity_enum!(
    /// C# `JustPlay.Equipment.EquipmentDisplaySize`.
    DisplaySize { Small = -1, Medium = 0, Large = 1 }
);
unity_enum!(
    /// C# `JustPlay.Equipment.ArmorType` (only `BodyArmor` assets exist).
    ArmorType { BodyArmor = 0, Helmet = 1 }
);

/// C# class of the weapon prefab's `WeaponModel` component (`weapons.csv` `model_class`);
/// a class name, not an int, so there is no `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelClass {
    HitscanWeaponModel,
    HybridHitscanWeaponModel,
    ProjectileWeaponModel,
    HomingProjectileWeaponModel,
    MeleeWeaponModel,
    SelfUseWeaponModel,
    LOLBallHandBall,
}

fn finite(at: &dyn Fn() -> String, vals: &[(&str, f32)]) -> Result<(), DataError> {
    for (n, v) in vals {
        ensure_finite(*v, || format!("{}.{n}", at()))?;
    }
    Ok(())
}

fn non_negative(at: &dyn Fn() -> String, vals: &[(&str, f32)]) -> Result<(), DataError> {
    for (n, v) in vals {
        ensure(*v >= 0.0, || format!("{}.{n} = {v} is negative", at()))?;
    }
    Ok(())
}

fn unique<'a>(
    table: &str,
    what: &str,
    keys: impl Iterator<Item = &'a str>,
) -> Result<(), DataError> {
    let mut seen = BTreeSet::new();
    for k in keys {
        ensure(!k.is_empty(), || format!("{table}: empty {what}"))?;
        ensure(seen.insert(k), || {
            format!("{table}: duplicate {what} {k:?}")
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------- weapons

/// `data/original/weapons.ron`: `WeaponStatsDatabase` (`EXP/Resources/WeaponStatsDatabase.asset`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WeaponsFile {
    /// `_startingWeapons`: the classic 4-slot kit used when a mode does not use loadouts
    /// (read from the YAML, not a CSV). Weapon `id`s.
    pub starting_weapons: Vec<String>,
    /// `_defaultLoadout`: weapons of a player with no equipped loadout in `UsesLoadout` modes. Weapon `id`s.
    pub default_loadout: Vec<String>,
    /// `_loadoutMeleeWeapon`: inserted in slot 0 of every loadout. Weapon `id`.
    pub loadout_melee_weapon: String,
    /// One per `WeaponBaseData` asset (97), in `weapons.csv` row order (sorted by asset name).
    pub weapons: Vec<WeaponDef>,
}

/// One `JustPlay.Equipment.WeaponBaseData` (or `HybridWeaponBaseData`) asset, `weapons.csv` row.
/// Base fields come from `EquipmentBaseData`, gameplay constants from `WeaponStats`
/// (`DEC/Justplay/Equipment/WeaponStats.cs`), per-level stats from `_statsByLevel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponDef {
    /// Asset name (`.asset` file stem), e.g. `"Default Assault Rifle"`, `"SCAR"`.
    pub asset: String,
    /// `EquipmentBaseData.Id`, e.g. `"lol.1v1.weapons.ar.default"`, `"lol.1v1.weapons.scar"`;
    /// the key used by the database, loadouts and network messages.
    pub id: String,
    /// Original asset path inside the AssetRipper export.
    pub source: String,
    pub base_rarity: Rarity,
    pub base_level: i32,
    pub base_power_score: i32,
    /// `_doesRarityScaleWithLevel`.
    pub does_rarity_scale_with_level: bool,
    pub display_size: DisplaySize,
    pub skin_type: SkinType,
    pub model_class: ModelClass,
    /// Prefab `_defaultSpreadRatio` (hitscan models only).
    pub default_spread_ratio: Option<f32>,
    /// Prefab `_minDistanceForCrosshairRay` (hitscan models only).
    pub min_distance_for_crosshair_ray: Option<f32>,
    /// Prefab `_alwaysUseCrosshair` (hitscan models only).
    pub always_use_crosshair: Option<bool>,
    /// Prefab `_alwaysUseMuzzleBeam` (hitscan models only).
    pub always_use_muzzle_beam: Option<bool>,
    /// Asset name of the `WeaponModifier` attached to the prefab (`HellfireShotgunFireRate.asset`,
    /// `ShortyKnockback.asset`); its values are not in a CSV (docs/map/combat.md §3.1).
    pub weapon_modifier: Option<String>,
    pub weapon_type: WeaponType,
    pub attack_type: AttackType,
    pub fire_rate_description: FireRateDescription,
    pub range_description: RangeDescription,
    pub crosshair_type: CrosshairType,
    /// Pellets per shot. ACTk `ObscuredInt`; value is the decoded `fakeValue`.
    pub rounds_per_shot: i32,
    /// Metres; also the falloff denominator (`Range - MaxDamageDistance`).
    pub range: f32,
    pub equip_delay: f32,
    pub can_hold_to_fire: bool,
    pub uses_aim_assist: bool,
    pub uses_auto_shoot: bool,
    pub tap_to_fire: bool,
    pub auto_shoot_only_when_scoped: bool,
    pub can_zoom: bool,
    /// ACTk `ObscuredBool`; decoded `fakeValue`.
    pub uses_ammo: bool,
    /// ACTk `ObscuredBool`; decoded `fakeValue`.
    pub is_consumable: bool,
    /// ACTk `ObscuredBool`; decoded `fakeValue`.
    pub can_hit_allies: bool,
    /// ACTk `ObscuredBool`; decoded `fakeValue`.
    pub can_damage_self: bool,
    /// Melee: player damage = `(maxHP + maxArmor) * DamageToPlayers / 100`. ACTk `ObscuredBool`; decoded `fakeValue`.
    pub damage_scales_with_player_hp: bool,
    /// ACTk `ObscuredFloat`; decoded `fakeValue`.
    pub bonus_move_speed_multiplier: f32,
    pub max_targets_hit: i32,
    pub max_terrain_pierce_count: i32,
    pub camera_shake_intensity: f32,
    pub camera_shake_duration: f32,
    pub raycast_type: RaycastType,
    pub simulate_physics_casts_for_remote_players: bool,
    pub sphere_cast_size: f32,
    /// `BoxCastSize` (Unity `Vector2`, x, y).
    pub box_cast_size: [f32; 2],
    pub projectile: ProjectileData,
    pub shoot_from_camera: bool,
    pub does_explode_on_hit: bool,
    pub explosion: ExplosionData,
    pub has_channel_time: bool,
    pub channel_type: ChannelType,
    pub channel_time: f32,
    pub channel_move_speed_multiplier: f32,
    /// `ZoomSettings` (`CameraZoomSettings`).
    pub zoom: ZoomSettings,
    /// `_statsByLevel` from `weapon_levels.csv`; index 0 = level 1. 1 entry for BR/default
    /// weapons, 50 for gacha weapons.
    pub levels: Vec<WeaponLevel>,
    /// `HybridWeaponBaseData.ZoomedInStats` (Silver Bullet only): replaces the level stats while aiming.
    pub zoomed_in_stats: Option<WeaponLevel>,
    /// `HybridWeaponBaseData.ZoomedInDamageMultiplier` (applied to the base level damage while aiming).
    pub zoomed_in_damage_multiplier: Option<f32>,
    pub animation: WeaponAnimation,
}

/// `WeaponBaseData.AnimationSettings`: what the player's Animator does with the weapon
/// (`WeaponsController.cs`; `docs/port/character.md` §2 "The Practice weapons"). Trigger names are
/// `PlayerAnimator` parameters; empty = none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponAnimation {
    /// `PlayerMovesetID`: the `MovesetId` parameter while the aim pose is on.
    pub moveset_id: i32,
    /// `ShootAnimationType`: the `WeaponId` parameter (0 melee, 1 rifle, 2 shotgun).
    pub shoot_animation_type: i32,
    pub shoot_trigger: String,
    pub idle_trigger: String,
    pub aiming_trigger: String,
    pub reload_trigger: String,
    /// `AlignRightHandToAim`: `PlayerIK` turns the right hand until the weapon points at the aim.
    pub align_right_hand_to_aim: bool,
    /// `AlignRightUpperArmToAim`: the same for the right upper arm.
    pub align_right_upper_arm_to_aim: bool,
    /// `UseIKOnAiming`: the support (left) hand is put on the weapon's `_handIKTarget` while aiming.
    pub use_ik_on_aiming: bool,
    /// `DisableIKOnShot`: no support-hand IK for this weapon.
    pub disable_ik_on_shot: bool,
    /// `IdleRotation`, `AimingRotation`, `ReloadRotation`: Euler degrees the weapon model turns to in
    /// that state; zero = the model's own rotation (`PlayerIK.UpdateWeaponAnimationRotation`).
    pub idle_rotation: [f32; 3],
    pub aiming_rotation: [f32; 3],
    pub reload_rotation: [f32; 3],
}

/// C# `JustPlay.Projectiles.ProjectileData`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProjectileData {
    pub lifetime: f32,
    pub speed: f32,
    pub acceleration: f32,
    pub gravity_scale: f32,
    pub despawns_on_collision: bool,
    pub height_offset: f32,
}

/// C# `JustPlay.Explosions.ExplosionData`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExplosionData {
    pub radius: f32,
    pub force: f32,
    pub up_force: f32,
    pub damage_to_players: f32,
    pub damage_to_buildings: f32,
    pub damage_fall_off: f32,
    pub vfx_type: ExplosionVfxType,
    pub is_percentage_damage: bool,
    pub is_source_immune_to_force: bool,
}

/// C# `JustPlay.Equipment.CameraZoomSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoomSettings {
    pub has_scope: bool,
    pub scope_type: ScopeType,
    pub field_of_view: f32,
    pub distance: f32,
    pub right_offset: f32,
    pub zoom_duration: f32,
}

/// C# `JustPlay.Equipment.WeaponLevelStats`, one `weapon_levels.csv` row
/// (or the `Zoomed/*` columns of `weapons.csv`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponLevel {
    pub rounds_per_minute: f32,
    /// Camera-only recoil (no effect on hit position).
    pub recoil_force: f32,
    pub recoil_duration: f32,
    pub recoil_return_force: f32,
    /// Shots per trigger pull (0/1 = single).
    pub burst_fire_count: i32,
    /// Seconds between burst shots.
    pub burst_fire_delay: f32,
    pub damage: DamageSettings,
    pub ammo: AmmoSettings,
    pub spread: SpreadSettings,
    pub power_score: i32,
    pub blueprints_to_upgrade: i32,
    /// `LOLCoinsToUpgrade`.
    pub lol_coins_to_upgrade: i32,
    /// `LOLTokensToUpgrade`.
    pub lol_tokens_to_upgrade: i32,
}

/// C# `JustPlay.Equipment.WeaponDamageSettings`. Damage to players is per pellet; damage to
/// buildings is flat (docs/map/combat.md §3.1, §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DamageSettings {
    pub is_restorative: bool,
    pub restoration_type: RestorationType,
    /// Potions: percent of max health restored.
    pub health_to_players: f32,
    /// Potions: percent of max armour restored.
    pub armor_to_players: f32,
    pub damage_to_players: f32,
    pub damage_to_buildings: f32,
    pub damage_to_self_mult: f32,
    pub can_headshot: bool,
    pub headshot_multiplier: f32,
    pub is_damage_affected_by_distance: bool,
    /// Full damage up to this distance (falloff starts here).
    pub max_damage_distance: f32,
    /// Distance where the falloff floor is reached (`CombatHelper.GetHitDistanceMultiplier`).
    pub min_damage_distance: f32,
}

/// C# `JustPlay.Equipment.WeaponAmmoSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AmmoSettings {
    pub ammo_per_shot: i32,
    /// Reserve + magazine.
    pub max_ammo_capacity: i32,
    pub magazine_size: i32,
    /// Seconds (per cycle when `is_reload_gradual`).
    pub reload_time: f32,
    pub is_reload_gradual: bool,
    pub bullets_per_reload: i32,
}

/// C# `JustPlay.Equipment.WeaponSpreadSettings` (viewport/direction offsets, docs/map/combat.md §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpreadSettings {
    pub do_shots_always_spread: bool,
    pub default_spread: f32,
    pub aiming_spread: f32,
    pub increase_per_shot: f32,
    pub spread_out_time: f32,
}

impl WeaponsFile {
    /// Weapon by `id` (e.g. `"lol.1v1.weapons.sniper.default"`).
    pub fn by_id(&self, id: &str) -> Option<&WeaponDef> {
        self.weapons.iter().find(|w| w.id == id)
    }

    /// Weapon by asset name (e.g. `"Default Sniper"`).
    pub fn by_asset(&self, asset: &str) -> Option<&WeaponDef> {
        self.weapons.iter().find(|w| w.asset == asset)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        unique("weapons", "id", self.weapons.iter().map(|w| w.id.as_str()))?;
        unique(
            "weapons",
            "asset",
            self.weapons.iter().map(|w| w.asset.as_str()),
        )?;
        let lists = [
            ("starting_weapons", &self.starting_weapons),
            ("default_loadout", &self.default_loadout),
        ];
        for (name, list) in lists {
            ensure(!list.is_empty(), || format!("weapons: {name} is empty"))?;
            for id in list {
                ensure(self.by_id(id).is_some(), || {
                    format!("weapons: {name} names unknown weapon {id:?}")
                })?;
            }
        }
        let melee = self.by_id(&self.loadout_melee_weapon);
        ensure(
            melee.is_some_and(|w| w.attack_type == AttackType::Melee),
            || {
                format!(
                    "weapons: loadout_melee_weapon {:?} is not a known melee weapon",
                    self.loadout_melee_weapon
                )
            },
        )?;
        for w in &self.weapons {
            w.validate()?;
        }
        Ok(())
    }
}

impl WeaponDef {
    fn validate(&self) -> Result<(), DataError> {
        let at = || format!("weapons[{}]", self.id);
        let p = &self.projectile;
        let e = &self.explosion;
        let z = &self.zoom;
        finite(
            &at,
            &[
                ("range", self.range),
                ("equip_delay", self.equip_delay),
                (
                    "bonus_move_speed_multiplier",
                    self.bonus_move_speed_multiplier,
                ),
                ("camera_shake_intensity", self.camera_shake_intensity),
                ("camera_shake_duration", self.camera_shake_duration),
                ("sphere_cast_size", self.sphere_cast_size),
                ("box_cast_size.x", self.box_cast_size[0]),
                ("box_cast_size.y", self.box_cast_size[1]),
                ("projectile.lifetime", p.lifetime),
                ("projectile.speed", p.speed),
                ("projectile.acceleration", p.acceleration),
                ("projectile.gravity_scale", p.gravity_scale),
                ("projectile.height_offset", p.height_offset),
                ("explosion.radius", e.radius),
                ("explosion.force", e.force),
                ("explosion.up_force", e.up_force),
                ("explosion.damage_to_players", e.damage_to_players),
                ("explosion.damage_to_buildings", e.damage_to_buildings),
                ("explosion.damage_fall_off", e.damage_fall_off),
                ("channel_time", self.channel_time),
                (
                    "channel_move_speed_multiplier",
                    self.channel_move_speed_multiplier,
                ),
                ("zoom.field_of_view", z.field_of_view),
                ("zoom.distance", z.distance),
                ("zoom.right_offset", z.right_offset),
                ("zoom.zoom_duration", z.zoom_duration),
                (
                    "default_spread_ratio",
                    self.default_spread_ratio.unwrap_or(0.0),
                ),
                (
                    "min_distance_for_crosshair_ray",
                    self.min_distance_for_crosshair_ray.unwrap_or(0.0),
                ),
                (
                    "zoomed_in_damage_multiplier",
                    self.zoomed_in_damage_multiplier.unwrap_or(0.0),
                ),
            ],
        )?;
        non_negative(
            &at,
            &[
                ("range", self.range),
                ("equip_delay", self.equip_delay),
                ("sphere_cast_size", self.sphere_cast_size),
                ("projectile.lifetime", p.lifetime),
                ("projectile.speed", p.speed),
                ("explosion.radius", e.radius),
                ("channel_time", self.channel_time),
            ],
        )?;
        ensure(self.rounds_per_shot >= 1, || {
            format!("{}.rounds_per_shot = {} < 1", at(), self.rounds_per_shot)
        })?;
        ensure(self.max_targets_hit >= 1, || {
            format!("{}.max_targets_hit = {} < 1", at(), self.max_targets_hit)
        })?;
        ensure(self.max_terrain_pierce_count >= 0, || {
            format!("{}.max_terrain_pierce_count < 0", at())
        })?;
        ensure(
            self.zoomed_in_stats.is_some() == self.zoomed_in_damage_multiplier.is_some(),
            || {
                format!("{}: zoomed_in_stats and zoomed_in_damage_multiplier must be both set or both unset", at())
            },
        )?;
        ensure(!self.levels.is_empty(), || format!("{}: no levels", at()))?;
        for (i, l) in self.levels.iter().enumerate() {
            l.validate(self, &|| format!("{}.levels[{i}]", at()))?;
        }
        if let Some(l) = &self.zoomed_in_stats {
            l.validate(self, &|| format!("{}.zoomed_in_stats", at()))?;
        }
        Ok(())
    }
}

impl WeaponLevel {
    fn validate(&self, w: &WeaponDef, at: &dyn Fn() -> String) -> Result<(), DataError> {
        let d = &self.damage;
        let a = &self.ammo;
        let s = &self.spread;
        let vals = [
            ("rounds_per_minute", self.rounds_per_minute),
            ("recoil_force", self.recoil_force),
            ("recoil_duration", self.recoil_duration),
            ("recoil_return_force", self.recoil_return_force),
            ("burst_fire_delay", self.burst_fire_delay),
            ("damage.health_to_players", d.health_to_players),
            ("damage.armor_to_players", d.armor_to_players),
            ("damage.damage_to_players", d.damage_to_players),
            ("damage.damage_to_buildings", d.damage_to_buildings),
            ("damage.damage_to_self_mult", d.damage_to_self_mult),
            ("damage.headshot_multiplier", d.headshot_multiplier),
            ("damage.max_damage_distance", d.max_damage_distance),
            ("damage.min_damage_distance", d.min_damage_distance),
            ("ammo.reload_time", a.reload_time),
            ("spread.default_spread", s.default_spread),
            ("spread.aiming_spread", s.aiming_spread),
            ("spread.increase_per_shot", s.increase_per_shot),
            ("spread.spread_out_time", s.spread_out_time),
        ];
        finite(at, &vals)?;
        non_negative(at, &vals)?;
        ensure(self.rounds_per_minute > 0.0, || {
            format!("{}.rounds_per_minute must be > 0", at())
        })?;
        ensure(self.burst_fire_count >= 0, || {
            format!("{}.burst_fire_count < 0", at())
        })?;
        ensure(!d.can_headshot || d.headshot_multiplier >= 1.0, || {
            format!(
                "{}.damage.headshot_multiplier = {} < 1 with can_headshot",
                at(),
                d.headshot_multiplier
            )
        })?;
        if d.is_damage_affected_by_distance {
            // CombatHelper.GetHitDistanceMultiplier divides by (Range - MaxDamageDistance).
            ensure(
                d.max_damage_distance <= d.min_damage_distance && d.max_damage_distance < w.range,
                || {
                    format!(
                    "{}.damage: falloff needs max_damage_distance ({}) <= min_damage_distance ({}) and < range ({})",
                    at(),
                    d.max_damage_distance,
                    d.min_damage_distance,
                    w.range
                )
                },
            )?;
        }
        for (n, v) in [
            ("ammo_per_shot", a.ammo_per_shot),
            ("max_ammo_capacity", a.max_ammo_capacity),
            ("magazine_size", a.magazine_size),
            ("bullets_per_reload", a.bullets_per_reload),
        ] {
            ensure(v >= 0, || format!("{}.ammo.{n} = {v} < 0", at()))?;
        }
        ensure(a.magazine_size <= a.max_ammo_capacity, || {
            format!(
                "{}.ammo: magazine_size {} > max_ammo_capacity {}",
                at(),
                a.magazine_size,
                a.max_ammo_capacity
            )
        })?;
        for (n, v) in [
            ("power_score", self.power_score),
            ("blueprints_to_upgrade", self.blueprints_to_upgrade),
            ("lol_coins_to_upgrade", self.lol_coins_to_upgrade),
            ("lol_tokens_to_upgrade", self.lol_tokens_to_upgrade),
        ] {
            ensure(v >= 0, || format!("{}.{n} = {v} < 0", at()))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- armor

/// `data/original/armor.ron`: `ArmorStatsDatabase` (`EXP/Resources/ArmorStatsDatabase.asset`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ArmorFile {
    /// One per `ArmorBaseData` asset (10), in `armor.csv` row order (sorted by asset name).
    pub armors: Vec<ArmorDef>,
}

/// One `JustPlay.Equipment.ArmorBaseData` asset (`armor.csv` row). Bonuses are added to the
/// base 100/100 health/armour in `UsesLoadout` modes (docs/map/player.md §6.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmorDef {
    /// Asset name, e.g. `"Basic Armor"`.
    pub asset: String,
    /// `EquipmentBaseData.Id`, e.g. `"lol.1v1.armors.body.basic"`.
    pub id: String,
    pub source: String,
    pub armor_type: ArmorType,
    pub base_rarity: Rarity,
    pub base_level: i32,
    /// `_statsByLevel` from `armor_levels.csv`; index 0 = level 1 (50 levels).
    pub levels: Vec<ArmorLevel>,
}

/// C# `JustPlay.Equipment.ArmorLevelStats`, one `armor_levels.csv` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmorLevel {
    /// Added to max health.
    pub health_bonus: i32,
    /// Added to max armour (shield).
    pub shield_bonus: i32,
    pub power_score: i32,
    pub blueprints_to_upgrade: i32,
    pub lol_coins_to_upgrade: i32,
    pub lol_tokens_to_upgrade: i32,
    /// `WeaponStatModifiers` (`SerializableDictionary<WeaponType, WeaponStatModifier>`), in
    /// serialized key order; applied in `WeaponModel.LoadStatModifiers`.
    pub weapon_stat_modifiers: Vec<WeaponStatModifier>,
    pub player_stat_modifier: PlayerStatModifier,
}

/// One entry of `WeaponStatModifiers`: C# `JustPlay.Equipment.WeaponStatModifier` for `weapon_type`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WeaponStatModifier {
    pub weapon_type: WeaponType,
    pub bonus_ammo_capacity: i32,
    pub bonus_magazine_size_multiplier: f32,
    pub bonus_reload_speed_multiplier: f32,
    /// Multiplies `DamageToPlayers` only (so inert for potions, docs/map/combat.md §3.5).
    pub bonus_damage_multiplier: f32,
}

/// C# `JustPlay.Equipment.PlayerStatModifier`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlayerStatModifier {
    /// Shield regen every 5 s = `ceil(MaxArmor * BonusShieldRegen)`.
    pub bonus_shield_regen: f32,
    pub bonus_material_harvest_multiplier: f32,
}

impl ArmorFile {
    pub fn validate(&self) -> Result<(), DataError> {
        unique("armor", "id", self.armors.iter().map(|a| a.id.as_str()))?;
        unique(
            "armor",
            "asset",
            self.armors.iter().map(|a| a.asset.as_str()),
        )?;
        for a in &self.armors {
            ensure(!a.levels.is_empty(), || {
                format!("armor[{}]: no levels", a.id)
            })?;
            let mut prev = (0, 0);
            for (i, l) in a.levels.iter().enumerate() {
                let at = || format!("armor[{}].levels[{i}]", a.id);
                // Each level is +15 % of level 1 (rounded up), so bonuses never shrink.
                ensure(l.health_bonus >= prev.0 && l.shield_bonus >= prev.1, || {
                    format!(
                        "{}: health/shield bonus {}/{} lower than the previous level",
                        at(),
                        l.health_bonus,
                        l.shield_bonus
                    )
                })?;
                prev = (l.health_bonus, l.shield_bonus);
                for (n, v) in [
                    ("power_score", l.power_score),
                    ("blueprints_to_upgrade", l.blueprints_to_upgrade),
                    ("lol_coins_to_upgrade", l.lol_coins_to_upgrade),
                    ("lol_tokens_to_upgrade", l.lol_tokens_to_upgrade),
                ] {
                    ensure(v >= 0, || format!("{}.{n} = {v} < 0", at()))?;
                }
                let p = &l.player_stat_modifier;
                let vals = [
                    ("bonus_shield_regen", p.bonus_shield_regen),
                    (
                        "bonus_material_harvest_multiplier",
                        p.bonus_material_harvest_multiplier,
                    ),
                ];
                finite(&at, &vals)?;
                non_negative(&at, &vals)?;
                let mut types = Vec::new();
                for m in &l.weapon_stat_modifiers {
                    ensure(!types.contains(&m.weapon_type), || {
                        format!("{}: duplicate modifier for {:?}", at(), m.weapon_type)
                    })?;
                    types.push(m.weapon_type);
                    let vals = [
                        (
                            "bonus_magazine_size_multiplier",
                            m.bonus_magazine_size_multiplier,
                        ),
                        (
                            "bonus_reload_speed_multiplier",
                            m.bonus_reload_speed_multiplier,
                        ),
                        ("bonus_damage_multiplier", m.bonus_damage_multiplier),
                    ];
                    finite(&at, &vals)?;
                    non_negative(&at, &vals)?;
                    ensure(m.bonus_ammo_capacity >= 0, || {
                        format!("{}: bonus_ammo_capacity < 0", at())
                    })?;
                    // ReloadTime *= 1 - bonus: 1 or more would make reloads instant or negative.
                    ensure(m.bonus_reload_speed_multiplier < 1.0, || {
                        format!("{}: bonus_reload_speed_multiplier >= 1", at())
                    })?;
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- abilities

/// `data/original/abilities.ron`: `Abilities` registry (`EXP/Resources/Abilities.asset`) plus
/// every `Ability` asset found by Task 01 (24 registered + 2 unregistered).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AbilitiesFile {
    /// `_baseAbilityDamageModifier`: ability damage = `ceil((PowerScore * psm + this) * multiplier)`.
    pub base_ability_damage_modifier: f32,
    /// `_baseAbilityPowerScoreMultiplier` (`psm` above).
    pub base_ability_power_score_multiplier: f32,
    /// In `abilities.csv` row order (sorted by asset name).
    pub abilities: Vec<AbilityDef>,
    /// `GameProperties.DefaultChampion`: what a player without one plays (`PlayerChampion.Awake`).
    pub default_champion: String,
    /// `EXP/Resources/Champions.asset` (`champions.csv`), sorted by asset name.
    pub champions: Vec<ChampionDef>,
}

/// One `ChampionData` (`DEC/Justplay/Champions/ChampionData.cs`). Which skins belong to it comes from the backend
/// (docs/map/combat.md §3.6, `docs/port/abilities.md` §5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChampionDef {
    /// Asset name, e.g. `"Quick"`.
    pub asset: String,
    /// `ChampionData.ID`, e.g. `"lol.1v1.champions.quick"` (Electro's is `...tron`).
    pub id: String,
    /// `ActiveAbility` / `PassiveAbility` / `UltimateAbility`: ids in `abilities` (no ultimate is assigned).
    pub active: Option<String>,
    pub passive: Option<String>,
    pub ultimate: Option<String>,
    pub base_power_score: i32,
    pub power_score_increase_per_level: i32,
    /// `UpgradeCosts[level]`: what going from `level` to `level + 1` costs (`UserChampions.UpgradeChampion`,
    /// `DEC/UserChampions.cs:36-61`); 11 entries, the last (level 10, the top) 0. `LOLTokens` is 0 everywhere in the
    /// build's assets, so only shards and coins are kept.
    #[serde(default)]
    pub upgrade_costs: Vec<UpgradeCost>,
}

/// One `ChampionUpgradeCosts` (`DEC/Justplay/Champions/ChampionUpgradeCosts.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UpgradeCost {
    /// The champion's own shards (`UserChampions.ChampionShards`).
    pub shards: u32,
    /// LOL coins (`CurrencyType.LC`).
    pub coins: u32,
}

/// One `Ability` ScriptableObject (`abilities.csv` row; class under
/// `DEC/Justplay/Gameplay/Abilities/`). Abilities have class-specific fields, so values are kept
/// as name -> number maps keyed by the C# field name. Nested structs are flattened as
/// `"Struct.Field"` (e.g. `"ExplosionData.Radius"`, `"ProjectileData.Speed"`); bools and enum
/// ints are stored as numbers (`1.0` = true).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AbilityDef {
    /// Asset name (`m_Name`), e.g. `"Dash"`.
    pub asset: String,
    /// `Ability.ID`, e.g. `"lol.1v1.abilities.dash"`.
    pub id: String,
    /// C# class, e.g. `"DashAbility"`.
    pub class: String,
    /// C# class of the `[SerializeReference]` per-level data, e.g. `"DashLevelData"`.
    pub level_data_class: String,
    /// Derives from `PassiveAbility` (class name ends in `Passive`) rather than an active ability.
    pub passive: bool,
    /// Listed in `Abilities._abilities`. Unregistered abilities (Aqua Cannon, Ocean's Fury) are
    /// not found by `Abilities.TryGetAbility` at runtime (docs/map/combat.md §6 Q2).
    pub registered: bool,
    pub source: String,
    /// Class-level serialized numbers (not per level), e.g. Dash `PostDashDelay`.
    pub constants: BTreeMap<String, f32>,
    /// Class-level `LayerMask` fields (`m_Bits`), e.g. Dragons Grasp `GroundLayer`.
    pub layer_masks: BTreeMap<String, u32>,
    /// `LevelData.TriggerAbility` (same at every level): `id` of the ability whose hit triggers this passive.
    pub trigger_ability: Option<String>,
    /// `dataPerLevel` from `ability_levels.csv`: index = champion level 0..10 (`Ability.GetLevelData`
    /// clamps). Every level has the same keys (e.g. `Cooldown`, `Duration`, class fields).
    pub levels: Vec<BTreeMap<String, f32>>,
}

impl AbilityDef {
    /// The level's value of `key` (`Ability.GetLevelData` clamps the level to the table); 0 if it has none.
    pub fn value(&self, level: u8, key: &str) -> f32 {
        let l = &self.levels[(level as usize).min(self.levels.len() - 1)];
        l.get(key).copied().unwrap_or(0.0)
    }

    /// A class-level constant; 0 if it has none.
    pub fn constant(&self, key: &str) -> f32 {
        self.constants.get(key).copied().unwrap_or(0.0)
    }
}

impl AbilitiesFile {
    /// An ability and its index.
    pub fn by_id(&self, id: &str) -> Option<(usize, &AbilityDef)> {
        self.abilities.iter().enumerate().find(|(_, a)| a.id == id)
    }

    /// A champion and its index.
    pub fn champion(&self, id: &str) -> Option<(usize, &ChampionDef)> {
        self.champions.iter().enumerate().find(|(_, c)| c.id == id)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        finite(
            &|| "abilities".to_owned(),
            &[
                (
                    "base_ability_damage_modifier",
                    self.base_ability_damage_modifier,
                ),
                (
                    "base_ability_power_score_multiplier",
                    self.base_ability_power_score_multiplier,
                ),
            ],
        )?;
        ensure(
            self.base_ability_damage_modifier > 0.0
                && self.base_ability_power_score_multiplier >= 0.0,
            || {
                "abilities: base damage modifier must be > 0 and power score multiplier >= 0"
                    .to_owned()
            },
        )?;
        unique(
            "abilities",
            "id",
            self.abilities.iter().map(|a| a.id.as_str()),
        )?;
        unique(
            "abilities",
            "asset",
            self.abilities.iter().map(|a| a.asset.as_str()),
        )?;
        for a in &self.abilities {
            let at = || format!("abilities[{}]", a.id);
            if let Some(t) = &a.trigger_ability {
                ensure(
                    t != &a.id && self.abilities.iter().any(|b| &b.id == t),
                    || {
                        format!(
                            "{}: trigger_ability {t:?} is not another known ability",
                            at()
                        )
                    },
                )?;
            }
            for (k, v) in &a.constants {
                ensure_finite(*v, || format!("{}.constants.{k}", at()))?;
            }
            ensure(!a.levels.is_empty(), || format!("{}: no levels", at()))?;
            let keys: Vec<&String> = a.levels[0].keys().collect();
            for (i, l) in a.levels.iter().enumerate() {
                ensure(l.keys().eq(keys.iter().copied()), || {
                    format!("{}.levels[{i}]: keys differ from level 0", at())
                })?;
                for (k, v) in l {
                    ensure_finite(*v, || format!("{}.levels[{i}].{k}", at()))?;
                }
                for k in ["Cooldown", "Duration"] {
                    if let Some(v) = l.get(k) {
                        ensure(*v >= 0.0, || {
                            format!("{}.levels[{i}].{k} = {v} is negative", at())
                        })?;
                    }
                }
            }
        }
        unique(
            "champions",
            "id",
            self.champions.iter().map(|c| c.id.as_str()),
        )?;
        ensure(self.champion(&self.default_champion).is_some(), || {
            format!(
                "abilities: default_champion {:?} is not a champion",
                self.default_champion
            )
        })?;
        for c in &self.champions {
            for (slot, id, passive) in [
                ("active", &c.active, false),
                ("passive", &c.passive, true),
                ("ultimate", &c.ultimate, false),
            ] {
                if let Some(id) = id {
                    ensure(
                        self.by_id(id).is_some_and(|(_, a)| a.passive == passive),
                        || {
                            format!(
                                "champions[{}].{slot}: {id:?} is not a fitting ability",
                                c.id
                            )
                        },
                    )?;
                }
            }
        }
        Ok(())
    }
}
