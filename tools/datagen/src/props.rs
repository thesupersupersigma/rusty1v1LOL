//! `props.ron` (`rusty1v1_data::props`): the map scenes' `ExplosionSpawner` settings, `ExplosiveProp`s and
//! `MovingPlatform`s (scene YAML), and the projectile weapons' projectile prefabs (`weapons.csv`
//! `Stats/ProjectilePrefab`, the prefab YAML) with their weapon prefab's lock-on settings.
use crate::scene::Scene;
use crate::training::{behaviours, bevy_pos, field, file_id, ids, num, Mb, GAME_GUID};
use crate::util::{export, read_csv, ron};
use crate::{Output, Res};
use rusty1v1_data::combat::{ExplosionData, ExplosionVfxType};
use rusty1v1_data::curve::{Curve, Keyframe, WrapMode};
use rusty1v1_data::files;
use rusty1v1_data::props::*;
use std::collections::HashMap;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let classes: HashMap<String, String> = read_csv(&re.join("script_guids.csv"))?
        .rows
        .iter()
        .filter(|r| r.str("guid").is_ok_and(|g| g == GAME_GUID))
        .map(|r| {
            Ok((
                format!("{}:{}", r.str("guid")?, r.str("file_id")?),
                r.str("class")?.to_owned(),
            ))
        })
        .collect::<Res<_>>()?;
    let assets = export(re).join("Assets");
    let layers = layer_names(&export(re).join("ProjectSettings/TagManager.asset"))?;

    let mut explosions: Option<(String, ExplosionsConfig)> = None;
    let mut scenes = Vec::new();
    for &(_, _, scene) in crate::map::MAPS {
        let path = assets.join(format!("Scenes/{scene}.unity"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let s = Scene::read(&path)?;
        let mbs = behaviours(&text, &classes);
        let of = |class: &str| -> Vec<&Mb> {
            let mut v: Vec<&Mb> = mbs.values().filter(|m| m.class == class).collect();
            v.sort_by_key(|m| s.path(m.go).unwrap_or_default());
            v
        };
        for m in of("JustPlay.Explosions.ExplosionSpawner") {
            let c = explosions_config(m.body).map_err(|e| format!("{scene}: {e}"))?;
            match &explosions {
                None => explosions = Some((scene.to_owned(), c)),
                Some((first, e)) if *e != c => {
                    return Err(format!("{scene}: ExplosionsConfig differs from {first}'s").into())
                }
                _ => {}
            }
        }
        let mut explosive = Vec::new();
        for m in of("JustPlay.Gameplay.Props.ExplosiveProp") {
            if !s.active(m.go)? {
                continue;
            }
            let b = m.body;
            let origin = file_id(field(b, "_explosionOrigin").unwrap_or_default());
            explosive.push(ExplosiveProp {
                path: s.path(m.go)?,
                origin: bevy_pos(s.world(origin)?.0),
                center: bevy_pos(s.world(s.go_tr[&m.go])?.0),
                max_health: num(b, "_maxHealth")? as i32,
                explosion_delay: num(b, "_explosionDelay")?,
                zone_appearance_time: num(b, "_damageZoneAppearanceTime")?,
                explosion: explosion_data(b).map_err(|e| format!("{scene}: {e}"))?,
            });
        }
        let mut platforms = Vec::new();
        for m in of("JustPlay.Gameplay.Props.MovingPlatform") {
            if !s.active(m.go)? {
                continue;
            }
            let own = s.go_tr[&m.go];
            let waypoints = ids(m.body, "_waypoints")
                .into_iter()
                .map(|t| {
                    // A waypoint under the platform would move with it; none is.
                    let mut up = t;
                    while up != 0 {
                        if up == own {
                            return Err(format!("{scene}: a waypoint is under its platform").into());
                        }
                        up = s.tr(up)?.father;
                    }
                    Ok(bevy_pos(s.world(t)?.0))
                })
                .collect::<Res<_>>()?;
            platforms.push(MovingPlatform {
                path: s.path(m.go)?,
                position: bevy_pos(s.world(own)?.0),
                waypoints,
                speed: num(m.body, "_speed")?,
                leave_force_mult: num(m.body, "_leavePlatformForceMult")?,
            });
        }
        if !explosive.is_empty() || !platforms.is_empty() {
            scenes.push(SceneProps {
                scene: scene.to_owned(),
                explosive,
                platforms,
            });
        }
    }

    let mut projectiles = Vec::new();
    for row in &read_csv(&re.join("combat/weapons.csv"))?.rows {
        let prefab = row.str("Stats/ProjectilePrefab")?;
        if prefab.is_empty() {
            continue;
        }
        let weapon = row.str("Id")?.to_owned();
        let text =
            std::fs::read_to_string(assets.join(prefab)).map_err(|e| format!("{prefab}: {e}"))?;
        let mbs = behaviours(&text, &classes);
        let (class, b) = mbs
            .values()
            .find_map(|m| {
                let c = match m.class.as_str() {
                    "JustPlay.Projectiles.DamagingProjectile" => ProjectileClass::Damaging,
                    "JustPlay.Projectiles.ExplodingProjectile" => ProjectileClass::Exploding,
                    "JustPlay.Projectiles.BezierCurveHomingProjectile" => {
                        ProjectileClass::BezierHoming
                    }
                    _ => return None,
                };
                Some((c, m.body))
            })
            .ok_or_else(|| format!("{prefab}: no projectile component the port knows"))?;
        // The port's projectile: every client checks collisions, one sphere cast (`Projectile.HandleCollisions`).
        for (k, want) in [
            ("_onlyOwnerChecksCollisions", "0"),
            ("_seperateTerrainCollision", "0"),
        ] {
            if field(b, k) != Some(want) {
                return Err(format!("{prefab}: {k} is not {want}").into());
            }
        }
        let bits: u32 = nested(b, "_collisionLayers", "m_Bits")?.parse()?;
        let bezier = (class == ProjectileClass::BezierHoming)
            .then(|| -> Res<[f32; 5]> {
                Ok([
                    num(b, "_minAngleX")?,
                    num(b, "_maxAngleX")?,
                    num(b, "_minAngleY")?,
                    num(b, "_maxAngleY")?,
                    num(b, "_controlPointDistanceFromStart")?,
                ])
            })
            .transpose()?;
        let model = row.str("model_prefab")?;
        let mtext =
            std::fs::read_to_string(assets.join(model)).map_err(|e| format!("{model}: {e}"))?;
        let lock_on = behaviours(&mtext, &classes)
            .values()
            .find(|m| m.class == "Equipment.Weapons.HomingProjectileWeaponModel")
            .map(|m| -> Res<[f32; 4]> {
                Ok([
                    num(m.body, "_viewportMarginX")?,
                    num(m.body, "_viewportMarginY")?,
                    num(m.body, "_detectionInterval")?,
                    num(m.body, "_timeToLockOn")?,
                ])
            })
            .transpose()?;
        projectiles.push(ProjectilePrefab {
            weapon,
            prefab: prefab.to_owned(),
            class,
            size: num(b, "_projectileSize")?,
            layers: (0..32)
                .filter(|i| bits >> i & 1 == 1)
                .map(|i| {
                    layers
                        .get(i)
                        .filter(|n| !n.is_empty())
                        .cloned()
                        .ok_or_else(|| format!("{prefab}: unnamed layer {i}").into())
                })
                .collect::<Res<_>>()?,
            bezier,
            lock_on,
        });
    }

    let file = PropsFile {
        explosions: explosions.ok_or("no ExplosionSpawner in the map scenes")?.1,
        projectiles,
        scenes,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::PROPS,
        text: ron(&file)?,
    }])
}

/// `ProjectSettings/TagManager.asset` `layers:` (index = layer).
fn layer_names(path: &Path) -> Res<Vec<String>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text
        .lines()
        .skip_while(|l| l.trim() != "layers:")
        .skip(1)
        .map_while(|l| l.trim_start().strip_prefix("- "))
        .map(|n| n.trim().to_owned())
        .collect())
}

/// The value of `inner:` in the block under the top-level `outer:`.
fn nested<'a>(body: &'a str, outer: &str, inner: &str) -> Res<&'a str> {
    let head = format!("  {outer}:");
    let pre = format!("{inner}:");
    body.lines()
        .skip_while(|l| *l != head)
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .find_map(|l| l.trim().strip_prefix(pre.as_str()))
        .map(str::trim)
        .ok_or_else(|| format!("no {outer}.{inner}").into())
}

/// `_explosionData` of an `ExplosiveProp` (`DEC/Justplay/Explosions/ExplosionData.cs`).
fn explosion_data(b: &str) -> Res<ExplosionData> {
    let n = |k: &str| -> Res<f32> { Ok(nested(b, "_explosionData", k)?.parse()?) };
    Ok(ExplosionData {
        radius: n("Radius")?,
        force: n("Force")?,
        up_force: n("UpForce")?,
        damage_to_players: n("DamageToPlayers")?,
        damage_to_buildings: n("DamageToBuildings")?,
        damage_fall_off: n("DamageFallOff")?,
        vfx_type: ExplosionVfxType::from_i32(n("VFXType")? as i32),
        is_percentage_damage: n("IsPercentageDamage")? != 0.0,
        is_source_immune_to_force: n("IsSourceImmuneToForce")? != 0.0,
    })
}

/// `_explosionsConfig` of an `ExplosionSpawner`.
fn explosions_config(b: &str) -> Res<ExplosionsConfig> {
    let block: Vec<&str> = b
        .lines()
        .skip_while(|l| l.trim() != "KnockbackFallOffCurve:")
        .collect();
    let key = |l: &str, k: &str| -> Option<f32> { l.trim().strip_prefix(k)?.trim().parse().ok() };
    let mut keys = Vec::new();
    let mut wrap = [WrapMode::Clamp; 2];
    for (i, l) in block.iter().enumerate() {
        if l.trim() == "- serializedVersion: 3" {
            let get = |k: &str| -> Res<f32> {
                block[i..]
                    .iter()
                    .find_map(|l| key(l, k))
                    .ok_or_else(|| format!("curve key without {k}").into())
            };
            keys.push(Keyframe {
                time: get("time:")?,
                value: get("value:")?,
                in_tangent: get("inSlope:")?,
                out_tangent: get("outSlope:")?,
                in_weight: get("inWeight:")?,
                out_weight: get("outWeight:")?,
                weighted_mode: get("weightedMode:")? as i32,
                tangent_mode: get("tangentMode:")? as i32,
            });
        } else if let Some(v) = key(l, "m_PreInfinity:") {
            wrap[0] = WrapMode::from(v as i32);
        } else if let Some(v) = key(l, "m_PostInfinity:") {
            wrap[1] = WrapMode::from(v as i32);
            break;
        }
    }
    let after = |k: &str| -> Res<f32> {
        block
            .iter()
            .find_map(|l| key(l, k))
            .ok_or_else(|| format!("no {k}").into())
    };
    Ok(ExplosionsConfig {
        knockback_falloff: Curve {
            keys,
            pre_wrap: wrap[0],
            post_wrap: wrap[1],
        },
        grounded_mult: after("KnockbackGroundedTargetMultiplier:")?,
        up_force_mult: after("KnockbackUpForceMultiplier:")?,
    })
}
