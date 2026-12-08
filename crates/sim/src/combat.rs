//! Weapons: per-slot state (magazine, fire-rate cooldown, reload) and the damage maths of
//! `CombatHelper` (`docs/map/combat.md` §3.4, `ignored/decompiled/1v1/CombatHelper.cs:249-306`).
//! Hit detection against the world lives in `world.rs` (it needs every entity).
use rusty1v1_data::combat::{AttackType, WeaponDef, WeaponLevel};
use std::borrow::Cow;

use crate::rng::Rng;
use crate::world::{ticks, Hasher};
use glam::Vec3;

/// One hotbar slot.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WeaponState {
    /// Index into `Config::kit`.
    pub def: usize,
    pub magazine: i32,
    /// Reserve ammo; ignored when the mode has unlimited ammo (`PerformReload` skips the subtraction).
    pub reserve: i32,
    /// Seconds until the next shot may fire (`CurrentFireRateTime` vs `60 / RPM`); carries the
    /// remainder so the average rate matches the RPM at a 0.05 s step.
    pub cooldown: f32,
    /// Ticks left in the current reload (or shell, for gradual reloads).
    pub reload_ticks: Option<u32>,
    /// The weapon's level (1; power cubes raise it, `WeaponLevelBoosterPickup`). Task 12.
    #[serde(default = "first_level")]
    pub level: i32,
}

fn first_level() -> i32 {
    1
}

impl WeaponState {
    /// Full magazine and `ceil(MaxAmmoCapacity * pct)` in reserve (`CombatHelper.GetWeaponInitialAmmoAndMag`,
    /// `combat.md` §3.2), `pct` = 100 with unlimited ammo.
    pub fn new(def_index: usize, def: &WeaponDef, unlimited: bool, start_pct: f32) -> Self {
        let a = &level(def).ammo;
        let pct = if unlimited { 100.0 } else { start_pct };
        let total = (a.max_ammo_capacity as f32 * pct / 100.0).ceil() as i32;
        let magazine = a.magazine_size.min(total);
        Self {
            def: def_index,
            magazine,
            reserve: total - magazine,
            cooldown: 0.0,
            reload_ticks: None,
            level: 1,
        }
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.def as u64);
        h.u64(self.magazine as u64);
        h.u64(self.reserve as u64);
        h.f32(self.cooldown);
        h.u64(self.reload_ticks.map_or(u64::MAX, |t| t as u64));
        // Only a raised level: earlier modes hash as before.
        if self.level != 1 {
            h.u64(self.level as u64);
        }
    }
}

/// The stats a weapon is used at: level 1 (`base_level` 1 for the whole classic kit; per-account
/// levels are a loadout feature).
pub fn level(def: &WeaponDef) -> &WeaponLevel {
    &def.levels[0]
}

/// The weapon at `level` (power cubes, `WeaponModel.AddLevels`): that level's stats
/// (`GetStatsForLevel`, the list starts at `base_level`), and above `LevelCap` +2.5 % player damage per
/// extra level. Level 1 (every weapon without power cubes) is the weapon as it is.
pub fn at_level(def: &WeaponDef, level: i32) -> Cow<'_, WeaponDef> {
    let n = def.levels.len() as i32;
    let i = level - def.base_level;
    if i <= 0 || n == 0 {
        return Cow::Borrowed(def);
    }
    let mut stats = def.levels[i.min(n - 1) as usize].clone();
    if i >= n {
        stats.damage.damage_to_players *= 1.0 + 0.025 * (i - n + 1) as f32;
    }
    let mut d = def.clone();
    d.levels = vec![stats];
    Cow::Owned(d)
}

/// The weapon as it fires: a hybrid (`HybridHitscanWeaponModel`, the Silver Bullet) swaps in its
/// zoomed stats while aiming, with the base magazine and `ZoomedInDamageMultiplier` times the base
/// damage.
pub fn firing(def: &WeaponDef, aiming: bool) -> Cow<'_, WeaponDef> {
    match (&def.zoomed_in_stats, def.zoomed_in_damage_multiplier) {
        (Some(zoomed), Some(mult)) if aiming => {
            let base = level(def);
            let mut stats = zoomed.clone();
            stats.ammo.magazine_size = base.ammo.magazine_size;
            stats.damage.damage_to_players = base.damage.damage_to_players * mult;
            let mut aimed = def.clone();
            aimed.levels = vec![stats];
            Cow::Owned(aimed)
        }
        _ => Cow::Borrowed(def),
    }
}

pub fn is_melee(def: &WeaponDef) -> bool {
    def.attack_type == AttackType::Melee
}

/// Seconds between shots: `60 / RoundsPerMinute`.
pub fn fire_interval(def: &WeaponDef) -> f32 {
    60.0 / level(def).rounds_per_minute
}

/// `CombatHelper.GetHitDistanceMultiplier` (`combat.md` §3.4): 1 up to `MaxDamageDistance`, then
/// `max(0, 1 - |clamp(d, 0, MinDamageDistance) - Max| / (Range - Max))`. Not a lerp to Min.
pub fn distance_multiplier(def: &WeaponDef, d: f32) -> f32 {
    let s = &level(def).damage;
    if !s.is_damage_affected_by_distance || d <= s.max_damage_distance {
        return 1.0;
    }
    let span = def.range - s.max_damage_distance;
    (1.0 - (d.clamp(0.0, s.min_damage_distance) - s.max_damage_distance).abs() / span).max(0.0)
}

/// `Mathf.RoundToInt` (round half to even), with the game's `< 1 -> CeilToInt` rule so any hit
/// deals at least 1 (`CombatHelper.CalculateHitResult`).
pub fn round_damage(x: f32) -> i32 {
    if x < 1.0 {
        x.ceil() as i32
    } else {
        x.round_ties_even() as i32
    }
}

/// Per-pellet damage to a player: `DamageToPlayers`, or `(maxHP + maxArmor) * DamageToPlayers / 100`
/// for `DamageScalesWithPlayerHP` weapons (pickaxes; `CombatHelper.cs:249-256`).
pub fn player_base_damage(
    def: &WeaponDef,
    attacker_max_health: i32,
    attacker_max_armor: i32,
) -> f32 {
    let d = level(def).damage.damage_to_players;
    if def.damage_scales_with_player_hp {
        (attacker_max_health + attacker_max_armor) as f32 * (d / 100.0)
    } else {
        d
    }
}

/// Final integer damage of combined pellets on one target (`CombatHelper.CalculateHitResult`):
/// `(base * headshots * headshotMult + base * (shots - headshots)) * distanceMult`, rounded.
/// Damage modifiers (abilities, armor perks) are 0 in Practice.
pub fn hit_damage(
    base: f32,
    shots: u32,
    headshots: u32,
    headshot_mult: f32,
    dist_mult: f32,
) -> i32 {
    let heads = base * headshots as f32 * headshot_mult;
    let body = base * (shots - headshots) as f32;
    round_damage((heads + body) * dist_mult)
}

/// Building damage: flat `DamageToBuildings` per pellet, no headshots, same distance rule.
pub fn building_damage(def: &WeaponDef, shots: u32, dist_mult: f32) -> i32 {
    round_damage(level(def).damage.damage_to_buildings * shots as f32 * dist_mult)
}

/// Spread offset added to the normalised aim direction (`RangedWeaponModel.GetShotOffset`,
/// `HitscanWeaponModel.GetShotHitInfos`): each axis uniform in `[-n, n]` with
/// `n = (aiming ? AimingSpread : DefaultSpread) * (1 + ratio * IncreasePerShot)`; no offset when the
/// ratio is 0 (forced to 0 for weapons without `DoShotsAlwaysSpread` when it is ~0).
///
/// `ratio`: the original shooter uses the crosshair's UI size (frame-rate and layout dependent);
/// every other client uses the weapon's `_defaultSpreadRatio` (0.5). The authoritative sim uses the
/// latter (`docs/port/sim.md`, deliberate difference).
pub fn spread_offset(def: &WeaponDef, aiming: bool, rng: &mut Rng) -> Vec3 {
    let s = &level(def).spread;
    let mut ratio = def.default_spread_ratio.unwrap_or(0.0);
    if !s.do_shots_always_spread && ratio.abs() < 1e-6 {
        ratio = 0.0;
    }
    if ratio == 0.0 {
        return Vec3::ZERO;
    }
    let n = if aiming {
        s.aiming_spread
    } else {
        s.default_spread
    } * (1.0 + ratio * s.increase_per_shot);
    if n == 0.0 {
        return Vec3::ZERO;
    }
    Vec3::new(rng.range(n), rng.range(n), rng.range(n))
}

/// Ticks one reload cycle takes.
pub fn reload_ticks(def: &WeaponDef, dt: f32) -> u32 {
    ticks(level(def).ammo.reload_time, dt).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_matches_unity() {
        assert_eq!(round_damage(0.2), 1);
        assert_eq!(round_damage(2.5), 2);
        assert_eq!(round_damage(3.5), 4);
        assert_eq!(hit_damage(10.0, 10, 2, 2.0, 1.0), 120);
    }
}
