//! player.ron (PlayerFile) and input_actions.ron (InputActionsFile).
//!
//! Reads `<re>/player/{player_params.csv, curves.json, PolyPlayer_components.txt, rewired_actions.csv}` and
//! `<re>/hitboxes/colliders.json` (the hit colliders, Task 20).
//! curves.json has no wrap modes, so `m_PreInfinity`/`m_PostInfinity` are read from the original
//! YAML at `<re>/../ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/<source>`.
use crate::scene::{flow, Scene};
use crate::util::{cited, export, read_csv, ron, yaml_value, Row, Table};
use crate::{Output, Res};
use glam::Vec3;
use rusty1v1_data::coords;
use rusty1v1_data::curve::{Curve, Keyframe, WrapMode};
use rusty1v1_data::files;
use rusty1v1_data::input::{ActionKind, Bindings, InputAction, InputActionsFile};
use rusty1v1_data::player::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let player = player_file(re)?;
    player.validate()?;
    let input = input_file(re)?;
    input.validate()?;
    Ok(vec![
        Output {
            rel: files::PLAYER,
            text: ron(&player)?,
        },
        Output {
            rel: files::INPUT_ACTIONS,
            text: ron(&input)?,
        },
    ])
}

/// The one row with this (component, field).
fn row<'a>(t: &'a Table, comp: &str, field: &str) -> Res<&'a Row> {
    let mut it = t
        .rows
        .iter()
        .filter(|r| r.str("component").ok() == Some(comp) && r.str("field").ok() == Some(field));
    match (it.next(), it.next()) {
        (Some(r), None) => Ok(r),
        (None, _) => Err(format!("{}: no row {comp},{field}", t.path.display()).into()),
        _ => Err(format!("{}: duplicate rows {comp},{field}", t.path.display()).into()),
    }
}

fn f(t: &Table, comp: &str, field: &str) -> Res<f32> {
    row(t, comp, field)?.f32("value")
}

/// A constant embedded in a `[code]` row's text: checks the text still says `needle`, returns `v`.
fn code(t: &Table, comp: &str, field: &str, needle: &str, v: f32) -> Res<f32> {
    let r = row(t, comp, field)?;
    let s = r.str("value")?;
    if s.contains(needle) {
        Ok(v)
    } else {
        Err(format!(
            "{}:{}: {comp},{field} = {s:?} no longer contains {needle:?}",
            t.path.display(),
            r.line
        )
        .into())
    }
}

fn nums(s: &str) -> Res<Vec<f32>> {
    s.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E')))
        .filter(|p| !p.is_empty() && *p != "e" && *p != "E")
        .map(|p| p.parse::<f32>().map_err(|e| format!("{s:?}: {e}").into()))
        .collect()
}

/// `x=0 y=0.56 z=0` (Unity) -> Bevy-space Vec3.
fn vec3(t: &Table, comp: &str, field: &str) -> Res<Vec3> {
    let s = row(t, comp, field)?.str("value")?;
    match nums(s)?[..] {
        [x, y, z] => Ok(coords::pos(Vec3::new(x, y, z))),
        _ => Err(format!("{comp},{field}: {s:?} is not x=.. y=.. z=..").into()),
    }
}

fn capsule(t: &Table, comp: &str) -> Res<Capsule> {
    Ok(Capsule {
        radius: f(t, comp, "m_Radius")?,
        height: f(t, comp, "m_Height")?,
        direction: row(t, comp, "m_Direction")?.i32("value")?.into(),
        center: vec3(t, comp, "m_Center")?,
    })
}

fn player_file(re: &Path) -> Res<PlayerFile> {
    let t = &read_csv(&re.join("player/player_params.csv"))?;
    let vtc = "vThirdPersonController";
    let ph = "PlayerHealth";
    let la = "LookAccelerationSettings(New; used by Instance)";
    let aa = "LegacyMagneticAimAssist";
    let curves = curves(re)?;
    let curve = |k: &str| {
        curves
            .get(k)
            .map(|c| c.0.clone())
            .ok_or_else(|| format!("curves.json: no curve {k}"))
    };

    let gravity = nums(row(t, "Physics/Time", "gravity")?.str("value")?)?;
    let &[0.0, gravity_y, 0.0] = &gravity[..] else {
        return Err(format!("gravity {gravity:?} is not (0, y, 0)").into());
    };
    let keep = nums(
        row(
            t,
            "vThirdPersonMotor.ApplyKnockback [code]",
            "velocity damping before impulse (grounded/air)",
        )?
        .str("value")?,
    )?;
    let [ground_velocity_keep, air_velocity_keep] = keep[..] else {
        return Err(format!("knockback damping {keep:?}").into());
    };
    let look = curves
        .get("LookAccelerationSettings._animationCurve")
        .ok_or("curves.json: no look acceleration curve")?;

    let hit = hit_dump(re)?;
    let anim = "vThirdPersonAnimator.OnAnimatorMove [code]";
    let tiers = "speed tier thresholds";
    Ok(PlayerFile {
        time: TimeParams {
            fixed_delta_time: f(
                t,
                "Physics/Time",
                "Fixed Timestep (s) => FixedUpdate = 20 Hz",
            )?,
            maximum_delta_time: f(t, "Physics/Time", "Maximum Allowed Timestep")?,
            gravity_y,
        },
        body: BodyParams {
            root_scale: root_scale(re)?,
            mass: f(t, "Rigidbody(PolyPlayer)", "m_Mass")?,
            capsule: capsule(t, "CapsuleCollider(PolyPlayer)")?,
            legs_capsule: placed(
                capsule(t, "CapsuleCollider(PolyPlayer/LegsCollider)")?,
                &hit,
                "PolyPlayer/LegsCollider",
            )?,
            crawl_capsule: placed(
                capsule(t, "CapsuleCollider(PolyPlayer/CrawlCollider)")?,
                &hit,
                "PolyPlayer/CrawlCollider",
            )?,
        },
        movement: MovementParams {
            strafe_sprint_speed: f(t, vtc, "strafeSprintSpeed")?,
            strafe_running_speed: f(t, vtc, "strafeRunningSpeed")?,
            strafe_walk_speed: f(t, vtc, "strafeWalkSpeed")?,
            crawl_speed: f(t, vtc, "crawlSpeed")?,
            fly_speed: f(t, vtc, "flySpeed")?,
            air_speed: f(t, vtc, "airSpeed")?,
            sprint_tier_factor: code(t, anim, tiers, "sprint?1.5", 1.5)?,
            crouch_tier_factor: code(t, anim, tiers, "crouch?0.5", 0.5)?,
            walk_tier_max: code(t, anim, tiers, "num<=0.5 walk", 0.5)?,
            run_tier_max: code(t, anim, tiers, "<=1 run", 1.0)?,
            ground_velocity_lerp_rate: code(
                t,
                "vThirdPersonMotor.ControlSpeed [code]",
                "ground velocity lerp (strafe)",
                "20*dt",
                20.0,
            )?,
            jump_height: f(t, vtc, "jumpHeight")?,
            jump_timer: f(t, vtc, "jumpTimer")?,
            jump_air_control: row(t, vtc, "jumpAirControl")?.bool("value")?,
            jump_forward: f(t, vtc, "jumpForward")?,
            air_control_power: f(t, vtc, "airControlPower")?,
            air_control_input_clamp: code(
                t,
                "vThirdPersonMotor.AirControl [code]",
                "air steering (FixedUpdate)",
                "=1.5",
                1.5,
            )?,
            custom_jump_air_control_power_timeout: f(t, vtc, "_customJumpAirControlPowerTimeout")?,
            bounce_height: f(t, vtc, "BounceHeight")?,
            bounce_timer: f(t, vtc, "BounceTimer")?,
            enable_extra_gravity: row(t, vtc, "EnableExtraGravity")?.bool("value")?,
            extra_gravity: f(t, vtc, "extraGravity")?,
            extra_gravity_near_ground_mult: code(
                t,
                "vThirdPersonMotor.CheckGround [code]",
                "extra gravity while airborne",
                "x2 in the near-ground band",
                2.0,
            )?,
            fall_stop_distance: f(t, vtc, "_fallStopDistance")?,
            ground_min_distance: f(t, vtc, "groundMinDistance")?,
            ground_max_distance: f(t, vtc, "groundMaxDistance")?,
            slope_limit: f(t, vtc, "slopeLimit")?,
        },
        dive: DiveParams {
            min_camera_angle: f(t, vtc, "_divingMinCameraAngle")?,
            max_camera_angle: f(t, vtc, "_divingMaxCameraAngle")?,
            min_vertical_velocity: f(t, vtc, "_divingMinVerticalVelocity")?,
            max_vertical_velocity: f(t, vtc, "_divingMaxVerticalVelocity")?,
            horizontal_speed_multiplier: f(t, vtc, "_divingHorizontalSpeedMultiplier")?,
            strength_control: f(t, vtc, "_divingStrengthControl")?,
            glide_max_vertical_velocity: f(t, vtc, "_glidingMaxVerticalVelocity")?,
            glide_horizontal_speed_multiplier: f(t, vtc, "_glidingHorizontalSpeedMultiplier")?,
            dive_to_glide_ease_speed: f(t, vtc, "_divingToGlidingEaseSpeed")?,
        },
        knockback: KnockbackParams {
            multiplier: f(t, vtc, "KnockbackMultiplier")?,
            ground_velocity_keep,
            air_velocity_keep,
            loss_of_control_mult: f(
                t,
                "vThirdPersonMotor [code]",
                "KNOCKBACK_LOSS_OF_CONTROL_MULT",
            )?,
        },
        health: HealthParams {
            max_health: row(t, ph, "_maxHealth")?.i32("value")?,
            max_armor: row(t, ph, "_maxArmor")?.i32("value")?,
            shield_regen: row(t, ph, "_shieldRegen")?.i32("value")?,
            regen_interval: f(t, ph, "_regenIntervalInSeconds")?,
            downed_immunity_duration: f(t, ph, "_downedImmunityDuration")?,
            downed_bleed_per_second: row(t, ph, "_downedBleedPerSecond")?.i32("value")?,
            downed_bleed_interval: code(
                t,
                "PlayerHealth.HealthBleed [code]",
                "downed bleed",
                "every 1 s",
                1.0,
            )?,
            revive_health_percent: row(t, ph, "_reviveHealthPercent")?.i32("value")?,
            time_to_revive: f(t, "PlayerRevive", "_timeToRevive")?,
            revive_radius: f(t, "SphereCollider(PolyPlayer/ReviveCollider)", "m_Radius")?,
            revive_center: vec3(t, "SphereCollider(PolyPlayer/ReviveCollider)", "m_Center")?,
            min_respawn_time: f(t, "PlayersManager [code]", "_minimumRespawnTime")?,
            hit_attribution_window: code(
                t,
                "PlayerHealth [code]",
                "PlayerHitTimeRange (last-hit attribution window)",
                "5 s",
                5.0,
            )?,
        },
        fall_damage: FallDamageParams {
            damage_distance: f(t, ph, "_fallDamageDistance")?,
            death_distance: f(t, ph, "_fallDeathDistance")?,
            curve: curve("PlayerHealth._fallDamageCurve")?,
        },
        look_acceleration: LookAccelerationParams {
            use_legacy: row(t, la, "_useLegacyLookAcceleration")?.bool("value")?,
            delta_factor: look
                .1
                .ok_or("curves.json: look acceleration has no deltaFactor")?,
            acceleration_factor: look
                .2
                .ok_or("curves.json: look acceleration has no accelerationFactor")?,
            curve: look.0.clone(),
        },
        aim_assist: AimAssistParams {
            direction_assistance_curve: curve(
                "LegacyMagneticAimAssist._aimDirectionAssistanceCurve",
            )?,
            reticule_friction_lower_bound: f(t, aa, "_reticuleFrictionLowerBound")?,
            reticule_friction_upper_bound: f(t, aa, "_reticuleFrictionUpperBound")?,
            optimal_target_direction_derivative_upper_bound: f(
                t,
                aa,
                "_optimalTargetDirectionDerivativeUpperBound",
            )?,
            assisting_displacement_multiplier_web: f(t, aa, "_assistingDisplacementMultiplierWeb")?,
            assisting_displacement_multiplier_mobile: f(
                t,
                aa,
                "_assistingDisplacementMultiplierMobile",
            )?,
        },
        camera: camera_params(re, t)?,
        aim: {
            let (melee_origin, melee_box_half, melee_bot_box_half) = melee(re)?;
            AimParams {
                camera_height: f(t, "vThirdPersonCamera", "_initHeight")?,
                crouch_camera_drop: code(
                    t,
                    "vThirdPersonController.Crouch [code]",
                    "camera height crouch offset",
                    "Height - 0.5",
                    0.5,
                )?,
                melee_origin,
                melee_box_half,
                melee_bot_box_half,
                melee_hit_time: melee_hit_time(re)?,
                // (inferred) stand-in for the animated gun muzzle: right and in front of the
                // chest at `MeleeHitOrigin`'s height, 0.25 m from the axis (capsule radius 0.285).
                muzzle: Vec3::new(0.158, melee_origin.y, -0.21),
            }
        },
        hit: hit_colliders(&hit)?,
    })
}

/// `<re>/hitboxes/colliders.json` (`tools/scripts/player_hit_colliders.py`).
#[derive(Deserialize)]
struct HitDump {
    prefab_colliders: Vec<PrefabCollider>,
    stances: HashMap<String, StanceDump>,
}

#[derive(Deserialize)]
struct PrefabCollider {
    path: String,
    position: [f32; 3],
    scale: [f32; 3],
}

#[derive(Deserialize)]
struct StanceDump {
    head_position: [f32; 3],
    colliders: Vec<ColliderDump>,
}

#[derive(Deserialize)]
struct ColliderDump {
    name: String,
    layer: u8,
    head: bool,
    a: [f32; 3],
    b: [f32; 3],
    radius: f32,
}

fn hit_dump(re: &Path) -> Res<HitDump> {
    let path = re.join("hitboxes/colliders.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?)
}

/// A root-level capsule with its object's local position and (uniform) scale applied: still in the root's
/// local units.
fn placed(c: Capsule, hit: &HitDump, path: &str) -> Res<Capsule> {
    let o = hit
        .prefab_colliders
        .iter()
        .find(|o| o.path == path)
        .ok_or_else(|| format!("colliders.json: no {path}"))?;
    let [s, sy, sz] = o.scale;
    if s != sy || s != sz {
        return Err(format!("{path}: scale {:?} is not uniform", o.scale).into());
    }
    Ok(Capsule {
        radius: c.radius * s,
        height: c.height * s,
        center: c.center * s + Vec3::from(o.position),
        ..c
    })
}

/// The stances' colliders, Unity axes to Bevy's.
fn hit_colliders(hit: &HitDump) -> Res<HitColliders> {
    let pos = |p: [f32; 3]| coords::pos(Vec3::from(p)) + Vec3::ZERO; // + 0 drops -0.0
    let stance = |name: &str| -> Res<HitStance> {
        let s = hit
            .stances
            .get(name)
            .ok_or_else(|| format!("colliders.json: no stance {name}"))?;
        Ok(HitStance {
            head_position: pos(s.head_position),
            colliders: s
                .colliders
                .iter()
                .map(|c| HitCollider {
                    name: c.name.clone(),
                    layer: c.layer,
                    head: c.head,
                    a: pos(c.a),
                    b: pos(c.b),
                    radius: c.radius,
                })
                .collect(),
        })
    };
    Ok(HitColliders {
        standing: stance("standing")?,
        crouched: stance("crouched")?,
        downed: stance("downed")?,
        diving: stance("diving")?,
        gliding: stance("gliding")?,
    })
}

/// The time of the `MeleeSwingHit` event in `swing left.anim`; `swing right.anim`'s must be the same number of
/// fixed steps (the sim keeps one delay).
fn melee_hit_time(re: &Path) -> Res<f32> {
    let dt: f32 = 0.05;
    let time = |clip: &str| -> Res<f32> {
        let path = export(re).join("Assets/AnimationClip").join(clip);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut lines = text.lines().skip_while(|l| l.trim() != "m_Events:").skip(1);
        let t = lines
            .next()
            .and_then(|l| l.trim().strip_prefix("- time: "))
            .ok_or_else(|| format!("{clip}: no event"))?;
        if !lines.take(2).any(|l| l.trim() == "data: MeleeSwingHit") {
            return Err(format!("{clip}: the first event is not MeleeSwingHit").into());
        }
        Ok(t.parse()?)
    };
    let (left, right) = (time("swing left.anim")?, time("swing right.anim")?);
    if (left / dt).round() != (right / dt).round() {
        return Err(
            format!("swing left {left} s and swing right {right} s differ in steps").into(),
        );
    }
    Ok(left)
}

/// The camera rig: scalar fields from the Task 01 table, the aim-ray transforms from the
/// scene, and the constants that only exist in code.
fn camera_params(re: &Path, t: &Table) -> Res<CameraParams> {
    let project = export(re);
    let scene = Scene::read(&project.join("Assets/Scenes/Maps/NormalMap.unity"))?;
    // `CameraManager._rayPose` / `_shootRayPose` / `_rayZoomedPos`: children of the camera.
    let ray = |name: &str| -> Res<f32> {
        let p = scene.local_pos(scene.find(&format!("vThirdPersonCamera/{name}"))?)?;
        if p.x != 0.0 || p.y != 0.0 {
            return Err(format!("{name} at {p} is not on the camera's forward axis").into());
        }
        Ok(p.z as f32)
    };
    let press = yaml_value(
        &project.join("Assets/GameObject/Input Manager.prefab"),
        "_buttonShortPressTime",
    )?;
    Ok(CameraParams {
        fov_deg: f(t, "Camera(MainCamera)", "field of view")?,
        near: f(t, "Camera(MainCamera)", "near clip plane")?,
        distance: f(t, "vThirdPersonCamera", "defaultDistance")?,
        right_offset: f(t, "vThirdPersonCamera", "rightOffset")?,
        collision_margin: cited(re, "vThirdPersonCamera.cs", "cullingDistance -= 0.1f;", 0.1)?,
        aspect: 16.0 / 9.0, // (inferred)
        build_ray_offset: ray("RayPose")?,
        shot_ray_offset: ray("ShootRay")?,
        aimed_shot_ray_offset: ray("ShootRayZoom")?,
        zoom_out_duration: cited(re, "CameraManager.cs", "TPCamera.rightOffset, 0.5f);", 0.5)?,
        aim_short_press: press.parse()?,
    })
}

/// `MeleeHitOrigin` of the player prefab and the box-cast half extents of the melee prefabs.
fn melee(re: &Path) -> Res<(Vec3, Vec3, Vec3)> {
    let assets = export(re).join("Assets");
    let player = Scene::read(&assets.join("Resources/PolyPlayer.prefab"))?;
    let p = player.local_pos(player.find("PolyPlayer/MeleeHitOrigin")?)?;
    let (mut half, mut bot) = (None, None);
    // Every `MeleeWeaponModel` prefab of weapons.csv (`model_prefab`).
    for prefab in ["Pickaxe_0.prefab", "Axe FireAxe.prefab"] {
        for (key, slot) in [
            ("_hitBoxCastExtends", &mut half),
            ("_botsMeleeOverlapBoxExtents", &mut bot),
        ] {
            let v = yaml_value(&assets.join("GameObject").join(prefab), key)?;
            let m = flow(&v)?;
            let h = Vec3::new(m["x"] as f32, m["y"] as f32, m["z"] as f32);
            if slot.replace(h).is_some_and(|old| old != h) {
                return Err(format!("{prefab}: {key} differs").into());
            }
        }
    }
    let origin = coords::pos(p.as_vec3()) + Vec3::ZERO; // + 0 drops -0.0
    Ok((
        origin,
        half.ok_or("no melee prefab")?,
        bot.ok_or("no melee prefab")?,
    ))
}

/// First `m_LocalScale` under `== PolyPlayer ` in the Task 01 component dump; must be uniform.
fn root_scale(re: &Path) -> Res<f32> {
    let path = re.join("player/PolyPlayer_components.txt");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let line = text
        .lines()
        .skip_while(|l| !l.starts_with("== PolyPlayer "))
        .find(|l| l.trim_start().starts_with("m_LocalScale = "))
        .ok_or_else(|| format!("{}: no root m_LocalScale", path.display()))?;
    match nums(line)?[..] {
        [x, y, z] if x == y && y == z => Ok(x),
        _ => Err(format!("{}: root scale {line:?} is not uniform", path.display()).into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonCurve {
    source: String,
    keys: Vec<JsonKey>,
    delta_factor: Option<f32>,
    acceleration_factor: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonKey {
    time: f32,
    value: f32,
    in_slope: f32,
    out_slope: f32,
    in_weight: f32,
    out_weight: f32,
    weighted_mode: i32,
    tangent_mode: i32,
}

/// curves.json name (`Class._field`) -> (curve, deltaFactor, accelerationFactor).
type Curves = HashMap<String, (Curve, Option<f32>, Option<f32>)>;

fn curves(re: &Path) -> Res<Curves> {
    let path = re.join("player/curves.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let json: HashMap<String, JsonCurve> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let export = export(re);
    let mut out = HashMap::new();
    for (name, c) in json {
        let field = name
            .split_once('.')
            .ok_or_else(|| format!("curves.json: name {name:?} is not Class.field"))?
            .1;
        let (pre, post) = wrap_modes(&export.join(&c.source), field)?;
        let keys = c
            .keys
            .iter()
            .map(|k| Keyframe {
                time: k.time,
                value: k.value,
                in_tangent: k.in_slope,
                out_tangent: k.out_slope,
                in_weight: k.in_weight,
                out_weight: k.out_weight,
                weighted_mode: k.weighted_mode,
                tangent_mode: k.tangent_mode,
            })
            .collect();
        out.insert(
            name,
            (
                Curve {
                    keys,
                    pre_wrap: pre,
                    post_wrap: post,
                },
                c.delta_factor,
                c.acceleration_factor,
            ),
        );
    }
    Ok(out)
}

/// `m_PreInfinity` / `m_PostInfinity` of the only `<field>:` curve in a Unity YAML file.
fn wrap_modes(yaml: &Path, field: &str) -> Res<(WrapMode, WrapMode)> {
    let text = std::fs::read_to_string(yaml).map_err(|e| format!("{}: {e}", yaml.display()))?;
    let head = format!("{field}:");
    let starts: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim() == head)
        .map(|(i, _)| i)
        .collect();
    let [start] = starts[..] else {
        return Err(format!(
            "{}: expected one {head:?}, found {}",
            yaml.display(),
            starts.len()
        )
        .into());
    };
    let get = |key: &str| -> Res<WrapMode> {
        let l = text
            .lines()
            .skip(start)
            .find_map(|l| l.trim().strip_prefix(key))
            .ok_or_else(|| format!("{}: no {key} after {head}", yaml.display()))?;
        Ok(WrapMode::from(l.trim().parse::<i32>().map_err(|e| {
            format!("{}: {key} {l:?}: {e}", yaml.display())
        })?))
    };
    Ok((get("m_PreInfinity:")?, get("m_PostInfinity:")?))
}

fn input_file(re: &Path) -> Res<InputActionsFile> {
    let t = read_csv(&re.join("player/rewired_actions.csv"))?;
    let list = |r: &Row, col: &str| -> Res<Vec<String>> {
        Ok(r.str(col)?
            .split(" | ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect())
    };
    let mut actions = Vec::new();
    for r in &t.rows {
        let name = r.str("name")?.to_owned();
        // RewiredConsts_field duplicates `name` in every row; refuse to drop it if that ever changes.
        if r.str("RewiredConsts_field")? != name {
            return Err(format!(
                "{}:{}: RewiredConsts_field differs from name",
                t.path.display(),
                r.line
            )
            .into());
        }
        let kind = match r.str("type")? {
            "Button" => ActionKind::Button,
            "Axis" => ActionKind::Axis,
            s => return Err(format!("{}:{}: unknown type {s:?}", t.path.display(), r.line).into()),
        };
        actions.push(InputAction {
            id: r.i32("action_id")?,
            name,
            descriptive_name: r.str("descriptive_name")?.to_owned(),
            kind,
            category: r.str("action_category")?.to_owned(),
            behavior_id: r.i32("input_behavior_id")?,
            bindings: Bindings {
                keyboard: list(r, "keyboard(map cat 0)")?,
                mouse: list(r, "mouse(map cat 0)")?,
                gamepad_default: list(r, "gamepad(map cat 0)")?,
                gamepad_shooting: list(r, "gamepad(map cat 1)")?,
                gamepad_navigation: list(r, "gamepad(map cat 2)")?,
                touch_default: list(r, "touch(map cat 0)")?,
                touch_shooting: list(r, "touch(map cat 1)")?,
            },
        });
    }
    Ok(InputActionsFile {
        actions,
        pads: pads(re)?,
    })
}

/// Rewired's hardware definitions in the export: the gamepads people have, then `StandardizedGamepad_Our`, the
/// definition Rewired gives a gamepad it does not know (Windows Gaming Input, SDL2, Linux, WebGL).
const PAD_FILES: [&str; 6] = [
    "MicrosoftXbox360",
    "MicrosoftXboxOne",
    "SonyDualShock4",
    "SonyDualSense",
    "NintendoSwitchProController",
    "StandardizedGamepad_Our",
];

/// Each definition's stick dead zone: the `axisDeadZone` most of its platform maps give the stick axes
/// (`elementIdentifier` 0-3; a few console maps differ), and its `productGUID`s (`PPPPVVVV`: product, vendor).
fn pads(re: &Path) -> Res<Vec<rusty1v1_data::input::PadDef>> {
    let dir = crate::util::export(re).join("Assets/MonoBehaviour");
    PAD_FILES
        .iter()
        .map(|f| {
            let path = dir.join(format!("{f}.asset"));
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let (mut name, mut element, mut in_guids) = (String::new(), None::<u32>, false);
            let mut zones: Vec<(String, u32)> = Vec::new();
            let mut ids = Vec::new();
            for line in text.lines() {
                let t = line.trim();
                // A list's first key carries the dash.
                let key = t.strip_prefix("- ").unwrap_or(t);
                if let Some(n) = line.strip_prefix("  controllerName: ") {
                    name = n.trim().to_owned();
                } else if let Some(e) = key.strip_prefix("elementIdentifier: ") {
                    element = e.parse().ok();
                } else if let (Some(z), Some(0..=3)) = (key.strip_prefix("axisDeadZone: "), element)
                {
                    match zones.iter_mut().find(|x| x.0 == z) {
                        Some(x) => x.1 += 1,
                        None => zones.push((z.to_owned(), 1)),
                    }
                    element = None;
                } else if t.starts_with("productGUID:") {
                    in_guids = true;
                } else if let (true, Some(g)) = (in_guids, t.strip_prefix("- ")) {
                    let g = g.trim();
                    if let (8, Ok(n)) = (g.len(), u32::from_str_radix(g, 16)) {
                        let id = ((n & 0xffff) as u16, (n >> 16) as u16);
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                } else {
                    in_guids = false;
                }
            }
            // The stick axes of maps that set no dead zone (0) do not count.
            let zone = zones
                .iter()
                .filter(|z| z.0 != "0")
                .max_by_key(|z| z.1)
                .ok_or_else(|| format!("{}: no stick dead zone", path.display()))?;
            ids.sort_unstable();
            Ok(rusty1v1_data::input::PadDef {
                name,
                stick_dead_zone: zone.0.parse()?,
                ids,
            })
        })
        .collect()
}
