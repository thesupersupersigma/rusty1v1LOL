//! weapons.ron / armor.ron / abilities.ron from `combat/*.csv` (docs/map/combat.md).
//!
//! Cross-checks while generating: the `L1/*`/`Lmax/*` (`L0/*`/`Lmax/*`) summary columns against the
//! level tables, `building/weapon_building_damage.csv` against weapon levels, and
//! `player/armor_levels.csv` against armor levels. The few values no CSV has (database
//! loadout lists, ability registry and base damage) are read from the original YAML.
use crate::util::{read_csv, ron, Row, Table};
use crate::{Output, Res};
use rusty1v1_data::combat::*;
use rusty1v1_data::files;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    // The AssetRipper export sits next to `re` (`ignored/ripped/...` beside `ignored/re`).
    let rip = re.join("../ripped/unity/AssetRipper_export_20261111_234728");
    let weapons = weapons(re, &rip)?;
    let armor = armor(re)?;
    let abilities = abilities(re, &rip)?;
    weapons.validate()?;
    armor.validate()?;
    abilities.validate()?;
    Ok(vec![
        Output {
            rel: files::WEAPONS,
            text: ron(&weapons)?,
        },
        Output {
            rel: files::ARMOR,
            text: ron(&armor)?,
        },
        Output {
            rel: files::ABILITIES,
            text: ron(&abilities)?,
        },
    ])
}

// ---------------------------------------------------------------- weapons

fn weapons(re: &Path, rip: &Path) -> Res<WeaponsFile> {
    let wt = read_csv(&re.join("combat/weapons.csv"))?;
    let lt = read_csv(&re.join("combat/weapon_levels.csv"))?;
    let mut levels_of = group(&lt, "Id", "level", 1)?;
    let mut weapons = Vec::new();
    for r in &wt.rows {
        let id = r.str("Id")?;
        let rows = levels_of
            .remove(id)
            .ok_or_else(|| format!("weapon_levels.csv: no rows for {id}"))?;
        check_count(r, &rows, id)?;
        same_level(&wt, r, "L1/", &lt, rows[0])?;
        same_level(&wt, r, "Lmax/", &lt, rows[rows.len() - 1])?;
        let zoomed = !r.str("Zoomed/RoundsPerMinute")?.trim().is_empty();
        weapons.push(WeaponDef {
            asset: r.str("asset")?.to_owned(),
            id: id.to_owned(),
            source: r.str("source")?.to_owned(),
            base_rarity: enm(r, "BaseRarity", Rarity::from_i32)?,
            base_level: r.i32("BaseLevel")?,
            base_power_score: r.i32("BasePowerScore")?,
            does_rarity_scale_with_level: r.bool("_doesRarityScaleWithLevel")?,
            display_size: enm(r, "DisplaySize", DisplaySize::from_i32)?,
            skin_type: enm(r, "SkinType", SkinType::from_i32)?,
            model_class: name(r, "model_class")?,
            default_spread_ratio: r.opt("model_defaultSpreadRatio")?,
            min_distance_for_crosshair_ray: r.opt("model_minDistanceForCrosshairRay")?,
            always_use_crosshair: opt_bool(r, "model_alwaysUseCrosshair")?,
            always_use_muzzle_beam: opt_bool(r, "model_alwaysUseMuzzleBeam")?,
            weapon_modifier: opt_str(r, "weapon_modifiers")?,
            weapon_type: enm(r, "Stats/WeaponType", WeaponType::from_i32)?,
            attack_type: enm(r, "Stats/AttackType", AttackType::from_i32)?,
            fire_rate_description: enm(
                r,
                "Stats/FireRateDescription",
                FireRateDescription::from_i32,
            )?,
            range_description: enm(r, "Stats/RangeDescription", RangeDescription::from_i32)?,
            crosshair_type: enm(r, "Stats/CrosshairType", CrosshairType::from_i32)?,
            rounds_per_shot: r.i32("Stats/RoundsPerShot")?,
            range: r.f32("Stats/Range")?,
            equip_delay: r.f32("Stats/EquipDelay")?,
            can_hold_to_fire: r.bool("Stats/CanHoldToFire")?,
            uses_aim_assist: r.bool("Stats/UsesAimAssist")?,
            uses_auto_shoot: r.bool("Stats/UsesAutoShoot")?,
            tap_to_fire: r.bool("Stats/TapToFire")?,
            auto_shoot_only_when_scoped: r.bool("Stats/AutoShootOnlyWhenScoped")?,
            can_zoom: r.bool("Stats/CanZoom")?,
            uses_ammo: r.bool("Stats/UsesAmmo")?,
            is_consumable: r.bool("Stats/IsConsumable")?,
            can_hit_allies: r.bool("Stats/CanHitAllies")?,
            can_damage_self: r.bool("Stats/CanDamageSelf")?,
            damage_scales_with_player_hp: r.bool("Stats/DamageScalesWithPlayerHP")?,
            bonus_move_speed_multiplier: r.f32("Stats/BonusMoveSpeedMultiplier")?,
            max_targets_hit: r.i32("Stats/MaxTargetsHit")?,
            max_terrain_pierce_count: r.i32("Stats/MaxTerrainPierceCount")?,
            camera_shake_intensity: r.f32("Stats/CameraShakeIntensity")?,
            camera_shake_duration: r.f32("Stats/CameraShakeDuration")?,
            raycast_type: enm(r, "Stats/RaycastType", RaycastType::from_i32)?,
            simulate_physics_casts_for_remote_players: r
                .bool("Stats/SimulatePhysicsCastsForRemotePlayers")?,
            sphere_cast_size: r.f32("Stats/SphereCastSize")?,
            box_cast_size: [r.f32("Stats/BoxCastSize/x")?, r.f32("Stats/BoxCastSize/y")?],
            projectile: ProjectileData {
                lifetime: r.f32("Stats/ProjectileData/Lifetime")?,
                speed: r.f32("Stats/ProjectileData/Speed")?,
                acceleration: r.f32("Stats/ProjectileData/Acceleration")?,
                gravity_scale: r.f32("Stats/ProjectileData/GravityScale")?,
                despawns_on_collision: r.bool("Stats/ProjectileData/DespawnsOnCollision")?,
                height_offset: r.f32("Stats/ProjectileData/HeightOffset")?,
            },
            shoot_from_camera: r.bool("Stats/ShootFromCamera")?,
            does_explode_on_hit: r.bool("Stats/DoesExplodeOnHit")?,
            explosion: ExplosionData {
                radius: r.f32("Stats/ExplosionData/Radius")?,
                force: r.f32("Stats/ExplosionData/Force")?,
                up_force: r.f32("Stats/ExplosionData/UpForce")?,
                damage_to_players: r.f32("Stats/ExplosionData/DamageToPlayers")?,
                damage_to_buildings: r.f32("Stats/ExplosionData/DamageToBuildings")?,
                damage_fall_off: r.f32("Stats/ExplosionData/DamageFallOff")?,
                vfx_type: enm(r, "Stats/ExplosionData/VFXType", ExplosionVfxType::from_i32)?,
                is_percentage_damage: r.bool("Stats/ExplosionData/IsPercentageDamage")?,
                is_source_immune_to_force: r.bool("Stats/ExplosionData/IsSourceImmuneToForce")?,
            },
            has_channel_time: r.bool("Stats/HasChannelTime")?,
            channel_type: enm(r, "Stats/ChannelType", ChannelType::from_i32)?,
            channel_time: r.f32("Stats/ChannelTime")?,
            channel_move_speed_multiplier: r.f32("Stats/ChannelMoveSpeedMultiplier")?,
            zoom: ZoomSettings {
                has_scope: r.bool("Stats/ZoomSettings/HasScope")?,
                scope_type: enm(r, "Stats/ZoomSettings/ScopeType", ScopeType::from_i32)?,
                field_of_view: r.f32("Stats/ZoomSettings/FieldOfView")?,
                distance: r.f32("Stats/ZoomSettings/Distance")?,
                right_offset: r.f32("Stats/ZoomSettings/RightOffset")?,
                zoom_duration: r.f32("Stats/ZoomSettings/ZoomDuration")?,
            },
            levels: rows
                .iter()
                .map(|l| weapon_level(l, ""))
                .collect::<Res<_>>()?,
            zoomed_in_stats: if zoomed {
                Some(weapon_level(r, "Zoomed/")?)
            } else {
                None
            },
            zoomed_in_damage_multiplier: r.opt("ZoomedInDamageMultiplier")?,
            animation: weapon_animation(r, rip)?,
        });
    }
    if let Some(id) = levels_of.keys().next() {
        return Err(
            format!("weapon_levels.csv: rows for {id:?} which is not in weapons.csv").into(),
        );
    }
    check_building_damage(re, &weapons)?;

    let db = yaml(rip, "Resources/WeaponStatsDatabase.asset")?;
    Ok(WeaponsFile {
        starting_weapons: yaml_list(&db, "_startingWeapons")?,
        default_loadout: yaml_list(&db, "_defaultLoadout")?,
        loadout_melee_weapon: yaml_scalar(&db, "_loadoutMeleeWeapon")?,
        weapons,
    })
}

/// One `WeaponLevelStats`; `p` is the column prefix (`""` in weapon_levels.csv, `"Zoomed/"` in weapons.csv).
fn weapon_level(r: &Row, p: &str) -> Res<WeaponLevel> {
    let c = |n: &str| format!("{p}{n}");
    Ok(WeaponLevel {
        rounds_per_minute: r.f32(&c("RoundsPerMinute"))?,
        recoil_force: r.f32(&c("RecoilForce"))?,
        recoil_duration: r.f32(&c("RecoilDuration"))?,
        recoil_return_force: r.f32(&c("RecoilReturnForce"))?,
        burst_fire_count: r.i32(&c("BurstFireCount"))?,
        burst_fire_delay: r.f32(&c("BurstFireDelay"))?,
        damage: DamageSettings {
            is_restorative: r.bool(&c("DamageSettings/IsRestorative"))?,
            restoration_type: enm(
                r,
                &c("DamageSettings/RestorationType"),
                RestorationType::from_i32,
            )?,
            health_to_players: r.f32(&c("DamageSettings/HealthToPlayers"))?,
            armor_to_players: r.f32(&c("DamageSettings/ArmorToPlayers"))?,
            damage_to_players: r.f32(&c("DamageSettings/DamageToPlayers"))?,
            damage_to_buildings: r.f32(&c("DamageSettings/DamageToBuildings"))?,
            damage_to_self_mult: r.f32(&c("DamageSettings/DamageToSelfMult"))?,
            can_headshot: r.bool(&c("DamageSettings/CanHeadshot"))?,
            headshot_multiplier: r.f32(&c("DamageSettings/HeadshotMultiplier"))?,
            is_damage_affected_by_distance: r
                .bool(&c("DamageSettings/IsDamageAffectedByDistance"))?,
            max_damage_distance: r.f32(&c("DamageSettings/MaxDamageDistance"))?,
            min_damage_distance: r.f32(&c("DamageSettings/MinDamageDistance"))?,
        },
        ammo: AmmoSettings {
            ammo_per_shot: r.i32(&c("AmmoSettings/AmmoPerShot"))?,
            max_ammo_capacity: r.i32(&c("AmmoSettings/MaxAmmoCapacity"))?,
            magazine_size: r.i32(&c("AmmoSettings/MagazineSize"))?,
            reload_time: r.f32(&c("AmmoSettings/ReloadTime"))?,
            is_reload_gradual: r.bool(&c("AmmoSettings/IsReloadGradual"))?,
            bullets_per_reload: r.i32(&c("AmmoSettings/BulletsPerReload"))?,
        },
        spread: SpreadSettings {
            do_shots_always_spread: r.bool(&c("SpreadSettings/DoShotsAlwaysSpread"))?,
            default_spread: r.f32(&c("SpreadSettings/DefaultSpread"))?,
            aiming_spread: r.f32(&c("SpreadSettings/AimingSpread"))?,
            increase_per_shot: r.f32(&c("SpreadSettings/IncreasePerShot"))?,
            spread_out_time: r.f32(&c("SpreadSettings/SpreadOutTime"))?,
        },
        power_score: r.i32(&c("PowerScore"))?,
        blueprints_to_upgrade: r.i32(&c("BlueprintsToUpgrade"))?,
        lol_coins_to_upgrade: r.i32(&c("LOLCoinsToUpgrade"))?,
        lol_tokens_to_upgrade: r.i32(&c("LOLTokensToUpgrade"))?,
    })
}

/// The building area's table repeats per-level damage/RPM; it must agree with ours.
fn check_building_damage(re: &Path, weapons: &[WeaponDef]) -> Res<()> {
    // It has 96 rows: Silver Bullet (the one `HybridWeaponBaseData`) is missing there.
    let t = read_csv(&re.join("building/weapon_building_damage.csv"))?;
    for r in &t.rows {
        let id = r.str("weapon_id")?;
        let w = weapons
            .iter()
            .find(|w| w.id == id)
            .ok_or_else(|| format!("{}:{}: unknown weapon {id}", t.path.display(), r.line))?;
        let per_level = |f: fn(&WeaponLevel) -> f32| w.levels.iter().map(f).collect::<Vec<f32>>();
        for (col, ours) in [
            (
                "damage_to_buildings_by_level",
                per_level(|l| l.damage.damage_to_buildings),
            ),
            (
                "damage_to_players_by_level",
                per_level(|l| l.damage.damage_to_players),
            ),
            (
                "rounds_per_minute_by_level",
                per_level(|l| l.rounds_per_minute),
            ),
        ] {
            let theirs = r
                .str(col)?
                .split(';')
                .map(|s| s.trim().parse::<f32>())
                .collect::<Result<Vec<_>, _>>()?;
            // That table prints rounded values (18.2 for the YAML's 18.199999).
            let close = |(a, b): (&f32, &f32)| (a - b).abs() <= 1e-4 * b.abs().max(1.0);
            if theirs.len() != ours.len() || !theirs.iter().zip(&ours).all(close) {
                return Err(format!(
                    "{}:{}: {col} for {id} disagrees with weapon_levels.csv",
                    t.path.display(),
                    r.line
                )
                .into());
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- armor

fn armor(re: &Path) -> Res<ArmorFile> {
    let at = read_csv(&re.join("combat/armor.csv"))?;
    let lt = read_csv(&re.join("combat/armor_levels.csv"))?;
    let mut levels_of = group(&lt, "Id", "level", 1)?;
    let mut armors = Vec::new();
    for r in &at.rows {
        let id = r.str("Id")?;
        let rows = levels_of
            .remove(id)
            .ok_or_else(|| format!("armor_levels.csv: no rows for {id}"))?;
        check_count(r, &rows, id)?;
        same_level(&at, r, "L1/", &lt, rows[0])?;
        same_level(&at, r, "Lmax/", &lt, rows[rows.len() - 1])?;
        let levels = rows
            .iter()
            .map(|l| {
                Ok(ArmorLevel {
                    health_bonus: l.i32("HealthBonus")?,
                    shield_bonus: l.i32("ShieldBonus")?,
                    power_score: l.i32("PowerScore")?,
                    blueprints_to_upgrade: l.i32("BlueprintsToUpgrade")?,
                    lol_coins_to_upgrade: l.i32("LOLCoinsToUpgrade")?,
                    lol_tokens_to_upgrade: l.i32("LOLTokensToUpgrade")?,
                    weapon_stat_modifiers: modifiers(l.str("WeaponStatModifiers")?).map_err(
                        |e| format!("{}:{}: WeaponStatModifiers: {e}", lt.path.display(), l.line),
                    )?,
                    player_stat_modifier: PlayerStatModifier {
                        bonus_shield_regen: l.f32("PlayerStatModifier/BonusShieldRegen")?,
                        bonus_material_harvest_multiplier: l
                            .f32("PlayerStatModifier/BonusMaterialHarvestMultiplier")?,
                    },
                })
            })
            .collect::<Res<_>>()?;
        armors.push(ArmorDef {
            asset: r.str("asset")?.to_owned(),
            id: id.to_owned(),
            source: r.str("source")?.to_owned(),
            armor_type: enm(r, "ArmorType", ArmorType::from_i32)?,
            base_rarity: enm(r, "BaseRarity", Rarity::from_i32)?,
            base_level: r.i32("BaseLevel")?,
            levels,
        });
    }
    if let Some(id) = levels_of.keys().next() {
        return Err(format!("armor_levels.csv: rows for {id:?} which is not in armor.csv").into());
    }

    // The player area extracted the same levels independently.
    let pt = read_csv(&re.join("player/armor_levels.csv"))?;
    let total: usize = armors.iter().map(|a| a.levels.len()).sum();
    if pt.rows.len() != total {
        return Err(format!(
            "{}: {} rows, combat/armor_levels.csv has {total}",
            pt.path.display(),
            pt.rows.len()
        )
        .into());
    }
    for r in &pt.rows {
        let (id, lvl) = (r.str("armor_id")?, r.parse::<usize>("level")?);
        let l = armors
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| a.levels.get(lvl.wrapping_sub(1)))
            .ok_or_else(|| {
                format!(
                    "{}:{}: unknown armor level {id} {lvl}",
                    pt.path.display(),
                    r.line
                )
            })?;
        let p = &l.player_stat_modifier;
        let same = r.i32("HealthBonus")? == l.health_bonus
            && r.i32("ShieldBonus")? == l.shield_bonus
            && r.f32("BonusShieldRegen")? == p.bonus_shield_regen
            && r.f32("BonusMaterialHarvestMultiplier")? == p.bonus_material_harvest_multiplier;
        if !same {
            return Err(format!(
                "{}:{}: {id} level {lvl} disagrees with combat/armor_levels.csv",
                pt.path.display(),
                r.line
            )
            .into());
        }
    }
    Ok(ArmorFile { armors })
}

/// `Type:Field=v,Field=v;Type:...` as written by `tools/scripts/combat_armor.py` (zero fields omitted).
fn modifiers(s: &str) -> Res<Vec<WeaponStatModifier>> {
    let mut out = Vec::new();
    for entry in s.split(';').map(str::trim).filter(|e| !e.is_empty()) {
        let (ty, fields) = entry
            .split_once(':')
            .ok_or_else(|| format!("{entry:?} has no ':'"))?;
        let mut m = WeaponStatModifier {
            weapon_type: from_name(ty)?,
            bonus_ammo_capacity: 0,
            bonus_magazine_size_multiplier: 0.0,
            bonus_reload_speed_multiplier: 0.0,
            bonus_damage_multiplier: 0.0,
        };
        for f in fields.split(',') {
            let (k, v) = f
                .split_once('=')
                .ok_or_else(|| format!("{f:?} has no '='"))?;
            match k {
                "BonusAmmoCapacity" => m.bonus_ammo_capacity = v.parse()?,
                "BonusMagazineSizeMultiplier" => m.bonus_magazine_size_multiplier = v.parse()?,
                "BonusReloadSpeedMultiplier" => m.bonus_reload_speed_multiplier = v.parse()?,
                "BonusDamageMultiplier" => m.bonus_damage_multiplier = v.parse()?,
                _ => return Err(format!("unknown WeaponStatModifier field {k:?}").into()),
            }
        }
        out.push(m);
    }
    Ok(out)
}

// ---------------------------------------------------------------- abilities

/// `abilities.csv` columns that are identity/text, not class fields.
const ABILITY_META: [&str; 9] = [
    "asset",
    "class",
    "source",
    "levels",
    "m_Name",
    "ID",
    "DisplayName",
    "DescriptionFormat",
    "levelDataClass",
];

fn abilities(re: &Path, rip: &Path) -> Res<AbilitiesFile> {
    let at = read_csv(&re.join("combat/abilities.csv"))?;
    let lt = read_csv(&re.join("combat/ability_levels.csv"))?;
    let mut levels_of = group(&lt, "ID", "level_index", 0)?;

    // Unity guid of each ability asset (from its .meta), to resolve the registry and TriggerAbility.
    let mut id_of_guid = HashMap::new();
    for r in &at.rows {
        let meta = std::fs::read_to_string(rip.join(format!("{}.meta", r.str("source")?)))?;
        id_of_guid.insert(yaml_scalar_at(&meta, "guid", "")?, r.str("ID")?.to_owned());
    }
    let reg = yaml(rip, "Resources/Abilities.asset")?;
    let mut registered = Vec::new();
    for item in yaml_list(&reg, "_abilities")? {
        let guid = item
            .split("guid: ")
            .nth(1)
            .and_then(|s| s.split(',').next())
            .ok_or_else(|| format!("Abilities.asset: bad entry {item:?}"))?;
        registered.push(
            id_of_guid
                .get(guid)
                .ok_or_else(|| format!("Abilities.asset: guid {guid} is not in abilities.csv"))?
                .clone(),
        );
    }

    let mut abilities = Vec::new();
    for r in &at.rows {
        let id = r.str("ID")?;
        let rows = levels_of
            .remove(id)
            .ok_or_else(|| format!("ability_levels.csv: no rows for {id}"))?;
        check_count(r, &rows, id)?;
        same_level(&at, r, "L0/", &lt, rows[0])?;
        same_level(&at, r, "Lmax/", &lt, rows[rows.len() - 1])?;

        let mut constants = BTreeMap::new();
        let mut layer_masks = BTreeMap::new();
        for h in &at.headers {
            let v = r.str(h)?.trim();
            if v.is_empty()
                || ABILITY_META.contains(&h.as_str())
                || ["L0/", "Lmax/", "varies/"].iter().any(|p| h.starts_with(p))
            {
                continue;
            }
            if !v.starts_with('{') {
                constants.insert(
                    h.clone(),
                    v.parse::<f32>()
                        .map_err(|e| format!("abilities.csv {id} {h}: {e}"))?,
                );
                continue;
            }
            let d = py_dict(v)?;
            if let Some((_, bits)) = d.iter().find(|(k, _)| k == "m_Bits") {
                layer_masks.insert(h.clone(), bits.parse::<u32>()?);
            } else if d.iter().any(|(k, _)| k == "guid") {
                // shortcut: asset reference (DashPhysicMaterial, a PhysicMaterial); its values are not decoded.
            } else {
                flatten(&mut constants, h, &d)?;
            }
        }

        let mut trigger_ability: Option<String> = None;
        let mut levels = Vec::new();
        for l in &rows {
            let mut m = BTreeMap::new();
            for h in &lt.headers[4..] {
                let v = l.str(h)?.trim();
                if v.is_empty() {
                    continue;
                }
                if h == "TriggerAbility" {
                    let d = py_dict(v)?;
                    let guid = &d
                        .iter()
                        .find(|(k, _)| k == "guid")
                        .ok_or("TriggerAbility without guid")?
                        .1;
                    let t = id_of_guid
                        .get(guid)
                        .ok_or_else(|| format!("{id}: TriggerAbility guid {guid} unknown"))?;
                    if trigger_ability.as_ref().is_some_and(|x| x != t) {
                        return Err(format!("{id}: TriggerAbility differs between levels").into());
                    }
                    trigger_ability = Some(t.clone());
                } else if v.starts_with('{') {
                    flatten(&mut m, h, &py_dict(v)?)?;
                } else {
                    m.insert(
                        h.clone(),
                        v.parse::<f32>()
                            .map_err(|e| format!("ability_levels.csv:{} {h}: {e}", l.line))?,
                    );
                }
            }
            levels.push(m);
        }

        let class = r.str("class")?;
        abilities.push(AbilityDef {
            asset: r.str("m_Name")?.to_owned(),
            id: id.to_owned(),
            class: class.to_owned(),
            level_data_class: r.str("levelDataClass")?.to_owned(),
            passive: class.ends_with("Passive"),
            registered: registered.iter().any(|x| x == id),
            source: r.str("source")?.to_owned(),
            constants,
            layer_masks,
            trigger_ability,
            levels,
        });
    }
    if let Some(id) = levels_of.keys().next() {
        return Err(
            format!("ability_levels.csv: rows for {id:?} which is not in abilities.csv").into(),
        );
    }
    Ok(AbilitiesFile {
        base_ability_damage_modifier: yaml_scalar(&reg, "_baseAbilityDamageModifier")?.parse()?,
        base_ability_power_score_multiplier: yaml_scalar(&reg, "_baseAbilityPowerScoreMultiplier")?
            .parse()?,
        champions: champions(re, &abilities)?,
        // `GameProperties.DefaultChampion` (`DEC/Lol/OneVsOne/Settings/GameProperties.cs:211`), a code constant.
        default_champion: "lol.1v1.champions.quick".to_owned(),
        abilities,
    })
}

/// `champions.csv` (Task 01, from `Champions.asset`): abilities by asset name, resolved to ids.
fn champions(re: &Path, abilities: &[AbilityDef]) -> Res<Vec<ChampionDef>> {
    let t = read_csv(&re.join("combat/champions.csv"))?;
    let id_of = |r: &Row, h: &str| -> Res<Option<String>> {
        let name = r.str(h)?.trim();
        if name.is_empty() {
            return Ok(None);
        }
        let a = abilities
            .iter()
            .find(|a| a.asset == name)
            .ok_or_else(|| format!("champions.csv: {h} {name:?} is not an ability"))?;
        Ok(Some(a.id.clone()))
    };
    let mut out = Vec::new();
    for r in &t.rows {
        out.push(ChampionDef {
            asset: r.str("asset")?.to_owned(),
            id: r.str("ID")?.to_owned(),
            active: id_of(r, "Active")?,
            passive: id_of(r, "Passive")?,
            ultimate: id_of(r, "Ultimate")?,
            base_power_score: r.str("BasePowerScore")?.parse()?,
            power_score_increase_per_level: r.str("PowerScoreIncreasePerLevel")?.parse()?,
            upgrade_costs: {
                let list = |h: &str| -> Res<Vec<u32>> {
                    r.str(h)?
                        .split(';')
                        .map(|v| Ok(v.trim().parse()?))
                        .collect()
                };
                let (shards, coins) = (list("upgrade_shards")?, list("upgrade_coins")?);
                if shards.len() != 11 || coins.len() != 11 {
                    return Err(format!(
                        "champions.csv: {} needs 11 upgrade costs",
                        r.str("asset")?
                    )
                    .into());
                }
                shards
                    .into_iter()
                    .zip(coins)
                    .map(|(shards, coins)| UpgradeCost { shards, coins })
                    .collect()
            },
        });
    }
    out.sort_by(|a, b| a.asset.cmp(&b.asset));
    Ok(out)
}

/// Python dict repr as written by the Task 01 scripts: `{'Radius': 6, 'Force': 1000}` (flat, no commas in values).
fn py_dict(s: &str) -> Res<Vec<(String, String)>> {
    let inner = s
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or_else(|| format!("not a dict: {s:?}"))?;
    inner
        .split(", ")
        .map(|kv| {
            let (k, v) = kv
                .split_once(": ")
                .ok_or_else(|| format!("bad dict entry {kv:?} in {s:?}"))?;
            Ok((
                k.trim_matches('\'').to_owned(),
                v.trim_matches('\'').to_owned(),
            ))
        })
        .collect()
}

/// Nested struct fields as `"Outer.Field"` numbers.
fn flatten(m: &mut BTreeMap<String, f32>, outer: &str, d: &[(String, String)]) -> Res<()> {
    for (k, v) in d {
        m.insert(
            format!("{outer}.{k}"),
            v.parse::<f32>()
                .map_err(|e| format!("{outer}.{k} = {v:?}: {e}"))?,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------- shared helpers

/// Level rows grouped by `key`, each group checked to be `first, first+1, ...` in file order.
fn group<'a>(
    t: &'a Table,
    key: &str,
    level: &str,
    first: usize,
) -> Res<HashMap<&'a str, Vec<&'a Row>>> {
    let mut m: HashMap<&str, Vec<&Row>> = HashMap::new();
    for r in &t.rows {
        let rows = m.entry(r.str(key)?).or_default();
        let want = first + rows.len();
        if r.parse::<usize>(level)? != want {
            return Err(
                format!("{}:{}: {level} should be {want}", t.path.display(), r.line).into(),
            );
        }
        rows.push(r);
    }
    Ok(m)
}

fn check_count(r: &Row, rows: &[&Row], id: &str) -> Res<()> {
    let n: usize = r.parse("levels")?;
    if n != rows.len() {
        return Err(format!("{id}: `levels` says {n}, level table has {}", rows.len()).into());
    }
    Ok(())
}

/// Summary columns `<prefix><col>` of `sum` (where present and non-empty) must equal `lvl`'s `<col>`.
fn same_level(st: &Table, sum: &Row, prefix: &str, lt: &Table, lvl: &Row) -> Res<()> {
    for c in &lt.headers[4..] {
        let col = format!("{prefix}{c}");
        if !st.headers.contains(&col) {
            continue;
        }
        let (a, b) = (sum.str(&col)?.trim(), lvl.str(c)?.trim());
        if a.is_empty() {
            continue; // Lmax is blank for single-level items
        }
        let same = match (a.parse::<f32>(), b.parse::<f32>()) {
            (Ok(x), Ok(y)) => x == y,
            _ => a == b,
        };
        if !same {
            return Err(format!(
                "{}:{}: {col} = {a:?} but {}:{} {c} = {b:?}",
                st.path.display(),
                sum.line,
                lt.path.display(),
                lvl.line
            )
            .into());
        }
    }
    Ok(())
}

/// A C# enum written by name (`Pistol`) or as its int (`3`, `-1`).
fn enm<T: DeserializeOwned>(r: &Row, col: &str, from_i32: fn(i32) -> T) -> Res<T> {
    match r.str(col)?.trim().parse::<i32>() {
        Ok(v) => Ok(from_i32(v)),
        Err(_) => name(r, col),
    }
}

fn name<T: DeserializeOwned>(r: &Row, col: &str) -> Res<T> {
    from_name(r.str(col)?.trim()).map_err(|e| format!("line {} column {col:?}: {e}", r.line).into())
}

/// Variant by its C# name, via the RON deserializer (variant names are the C# names).
fn from_name<T: DeserializeOwned>(s: &str) -> Res<T> {
    rusty1v1_data::io::from_ron(s, Path::new(s))
        .map_err(|e| format!("unknown variant {s:?}: {e}").into())
}

fn opt_bool(r: &Row, col: &str) -> Res<Option<bool>> {
    if r.str(col)?.trim().is_empty() {
        Ok(None)
    } else {
        r.bool(col).map(Some)
    }
}

fn opt_str(r: &Row, col: &str) -> Res<Option<String>> {
    let s = r.str(col)?.trim();
    Ok((!s.is_empty()).then(|| s.to_owned()))
}

/// `AnimationSettings`: moveset, shoot type and the shoot/reload triggers from weapons.csv, the
/// idle and aiming triggers (not in the CSV) from the weapon's asset.
fn weapon_animation(r: &Row, rip: &Path) -> Res<WeaponAnimation> {
    let path = rip.join(r.str("source")?);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let trigger = |key: &str| -> Res<String> {
        let mut hits = text
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix(key)?.strip_prefix(':'));
        match (hits.next(), hits.next()) {
            (Some(v), None) => Ok(v.trim().to_owned()),
            _ => Err(format!("{}: {key} must occur exactly once", path.display()).into()),
        }
    };
    let flag = |key: &str| -> Res<bool> {
        match trigger(key)?.as_str() {
            "0" => Ok(false),
            "1" => Ok(true),
            v => Err(format!("{}: {key} is {v:?}, not 0 or 1", path.display()).into()),
        }
    };
    // `{x: 0, y: 90, z: 0}`
    let vec3 = |key: &str| -> Res<[f32; 3]> {
        let v = trigger(key)?;
        let parts: Vec<f32> = v
            .trim_matches(['{', '}'])
            .split(',')
            .filter_map(|p| p.split_once(':')?.1.trim().parse().ok())
            .collect();
        <[f32; 3]>::try_from(parts)
            .map_err(|_| format!("{}: {key} is {v:?}, not a vector", path.display()).into())
    };
    let a = WeaponAnimation {
        align_right_hand_to_aim: flag("AlignRightHandToAim")?,
        align_right_upper_arm_to_aim: flag("AlignRightUpperArmToAim")?,
        use_ik_on_aiming: flag("UseIKOnAiming")?,
        disable_ik_on_shot: flag("DisableIKOnShot")?,
        idle_rotation: vec3("IdleRotation")?,
        aiming_rotation: vec3("AimingRotation")?,
        reload_rotation: vec3("ReloadRotation")?,
        moveset_id: r.i32("Anim/PlayerMovesetID")?,
        shoot_animation_type: r.i32("Anim/ShootAnimationType")?,
        shoot_trigger: r.str("Anim/ShootAnimationTrigger")?.trim().to_owned(),
        idle_trigger: trigger("IdleAnimationTrigger")?,
        aiming_trigger: trigger("AimingAnimationTrigger")?,
        reload_trigger: r.str("Anim/ReloadAnimationTrigger")?.trim().to_owned(),
    };
    // The CSV and the asset must agree where both have it.
    if trigger("ShootAnimationTrigger")? != a.shoot_trigger
        || trigger("ReloadAnimationTrigger")? != a.reload_trigger
    {
        return Err(format!(
            "{}: AnimationSettings differ from weapons.csv",
            path.display()
        )
        .into());
    }
    Ok(a)
}

fn yaml(rip: &Path, rel: &str) -> Res<String> {
    let p: PathBuf = rip.join("ExportedProject/Assets").join(rel);
    std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()).into())
}

/// `  key:` followed by `  - item` lines (top-level list of a MonoBehaviour).
fn yaml_list(text: &str, key: &str) -> Res<Vec<String>> {
    let head = format!("  {key}:");
    let mut lines = text.lines().skip_while(|l| l.trim_end() != head);
    lines
        .next()
        .ok_or_else(|| format!("YAML key {key} not found"))?;
    Ok(lines
        .take_while(|l| l.starts_with("  - "))
        .map(|l| l[4..].trim().to_owned())
        .collect())
}

/// `  key: value` of a MonoBehaviour.
fn yaml_scalar(text: &str, key: &str) -> Res<String> {
    yaml_scalar_at(text, key, "  ")
}

fn yaml_scalar_at(text: &str, key: &str, indent: &str) -> Res<String> {
    let head = format!("{indent}{key}: ");
    text.lines()
        .find_map(|l| l.strip_prefix(&head))
        .map(|v| v.trim().to_owned())
        .ok_or_else(|| format!("YAML key {key} not found").into())
}
