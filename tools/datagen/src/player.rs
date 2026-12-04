//! player.ron (PlayerFile) and input_actions.ron (InputActionsFile).
//!
//! Reads `<re>/player/{player_params.csv, curves.json, PolyPlayer_components.txt, rewired_actions.csv}`.
//! curves.json has no wrap modes, so `m_PreInfinity`/`m_PostInfinity` are read from the original
//! YAML at `<re>/../ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/<source>`.
use crate::util::{read_csv, ron, Row, Table};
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
            legs_capsule: capsule(t, "CapsuleCollider(PolyPlayer/LegsCollider)")?,
            crawl_capsule: capsule(t, "CapsuleCollider(PolyPlayer/CrawlCollider)")?,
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
        aim: {
            let body = capsule(t, "CapsuleCollider(PolyPlayer)")?;
            let head = "CapsuleCollider(Spine_01/Spine_02/Spine_03/Neck/Head/HeadCollider)";
            AimParams {
                camera_height: f(t, "vThirdPersonCamera", "_initHeight")?,
                crouch_camera_drop: code(
                    t,
                    "vThirdPersonController.Crouch [code]",
                    "camera height crouch offset",
                    "Height - 0.5",
                    0.5,
                )?,
                head_radius: f(t, head, "m_Radius")? * 0.01, // (inferred) centimetre bone units
                head_center_y: body.center.y + body.height / 2.0, // (inferred) top of the root capsule
            }
        },
    })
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
    let export = re.join("../ripped/unity/AssetRipper_export_20261111_234728/ExportedProject");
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
    Ok(InputActionsFile { actions })
}
