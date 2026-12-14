//! `player.ron`: tunables of the player avatar (`docs/map/player.md`).
//!
//! Sources: `ignored/re/player/player_params.csv` (prefab fields of
//! `Assets/Resources/PolyPlayer.prefab`, ProjectSettings, and code constants quoted
//! from `ignored/decompiled/1v1/...`), `ignored/re/player/curves.json` (curve keys),
//! `ignored/re/player/PolyPlayer_components.txt` (root scale). ACTk `Obscured*` fields
//! are stored decoded (hiddenValue decoded = inspector `fakeValue`, `player.md` §0.6).
//! Positions are already converted to Bevy space (`coords::pos`).
use crate::curve::Curve;
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerFile {
    pub time: TimeParams,
    pub body: BodyParams,
    pub movement: MovementParams,
    pub dive: DiveParams,
    pub knockback: KnockbackParams,
    pub health: HealthParams,
    pub fall_damage: FallDamageParams,
    pub look_acceleration: LookAccelerationParams,
    pub aim_assist: AimAssistParams,
    /// Where shots start and where they count as headshots (Task 03).
    pub aim: AimParams,
    /// The third-person camera rig and the aim rays taken from it (Task 05).
    pub camera: CameraParams,
    /// The colliders a shot can hit, per stance (Task 20).
    pub hit: HitColliders,
}

/// The player's colliders on the layers of `WeaponsController._playersLayerMask` (Player, OurPlayer, PlayerHead,
/// PlayerHitCollider, BotPlayer), triggers included (`DynamicsManager.m_QueriesHitTriggers`): what a hitscan or
/// melee cast hits. Shapes, sizes and layers are the prefab's (`PolyPlayer.prefab`, the same in the skin packs
/// but for a few centimetres on three of them, `docs/port/sim.md`). (inferred): the bone colliders follow the
/// animation in the original; here they stand where the first frame of the stance's base-layer clip puts them
/// (`tools/scripts/player_hit_colliders.py`). Bevy space, metres from the player's transform, root scale applied,
/// facing -Z: the sim turns them with the body's yaw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitColliders {
    /// `IdleUnarmed`.
    pub standing: HitStance,
    /// `Crouch_Idle`; no root capsule (`vThirdPersonController.Crouch`).
    pub crouched: HitStance,
    /// `crawling_idle`; no root capsule (`SetCrawling`).
    pub downed: HitStance,
    /// `DiveFast`.
    pub diving: HitStance,
    /// `Gliding`.
    pub gliding: HitStance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitStance {
    /// `PlayerController.HeadPosition`: the `HeadCollider` object's position.
    pub head_position: Vec3,
    pub colliders: Vec<HitCollider>,
}

/// A capsule (a sphere when `a == b`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitCollider {
    /// The collider's object: `PolyPlayer` (the root capsule), `LegsCollider`, `CrawlCollider`, `HeadCollider`,
    /// `Spine_01`, `Ball_L`...
    pub name: String,
    /// Unity layer: 8 Player, 21 PlayerHead, 24 PlayerHitCollider.
    pub layer: u8,
    /// Tagged `Head`: a hit on it is a headshot (`PlayerController.GetHitInfo`).
    pub head: bool,
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
}

impl HitColliders {
    pub fn stances(&self) -> [(&'static str, &HitStance); 5] {
        [
            ("standing", &self.standing),
            ("crouched", &self.crouched),
            ("downed", &self.downed),
            ("diving", &self.diving),
            ("gliding", &self.gliding),
        ]
    }
}

/// `vThirdPersonCamera` + `CameraManager` on `MainCamera` (`Maps/NormalMap.unity`, `player.md` §4).
/// The camera sits at `pivot + normalize(-forward + right_offset * right) * distance` and looks
/// along `forward` (`vThirdPersonCamera.CameraMovement`). The aim rays start on its forward axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraParams {
    /// `Camera.fieldOfView`, vertical, degrees. csv `Camera(MainCamera),field of view`.
    pub fov_deg: f32,
    /// `Camera.nearClipPlane` (m). csv `Camera(MainCamera),near clip plane`.
    pub near: f32,
    /// `defaultDistance` (m). csv `vThirdPersonCamera,defaultDistance`.
    pub distance: f32,
    /// `rightOffset`: a weight added to `-forward` before normalising, not metres.
    /// csv `vThirdPersonCamera,rightOffset`.
    pub right_offset: f32,
    /// Kept before an obstacle (m): `CullingRayCast` then `cullingDistance -= 0.1f`.
    pub collision_margin: f32,
    /// Width / height of the near plane whose corners the collision rays go to. (inferred) 16:9;
    /// the original uses the window's.
    pub aspect: f32,
    /// `CameraManager._rayPose` ("RayPose") local z (m): building, edit and interact rays.
    pub build_ray_offset: f32,
    /// `CameraManager._shootRayPose` ("ShootRay") local z (m): shots from the hip.
    pub shot_ray_offset: f32,
    /// `CameraManager._rayZoomedPos` ("ShootRayZoom") local z (m): shots while aiming.
    pub aimed_shot_ray_offset: f32,
    /// Duration (s) of the zoom back to the default camera: `CameraManager.Awake` `0.5f`.
    pub zoom_out_duration: f32,
    /// Rewired `buttonShortPressTime` (s): aiming lasts at least this long (`UpdateZoomState`).
    pub aim_short_press: f32,
}

/// Shot origin and hit volumes (`player.md` §4, §7, §8). Heights are local (multiply by
/// `body.root_scale` for world metres), measured from the player's feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AimParams {
    /// `vThirdPersonCamera._initHeight` (NormalMap scene): camera pivot above the feet
    /// (see [`CameraParams`]). csv `vThirdPersonCamera,_initHeight`. A world offset in the
    /// original (not scaled by the root scale).
    pub camera_height: f32,
    /// Pivot drop while crouched: `vThirdPersonController.Crouch` `camera.Height - 0.5`
    /// (csv `vThirdPersonController.Crouch [code]`).
    pub crouch_camera_drop: f32,
    /// `PolyPlayer/MeleeHitOrigin` local position, Bevy space (+z is behind): melee casts start
    /// here (`MeleeWeaponModel.CastHit`).
    pub melee_origin: Vec3,
    /// `MeleeWeaponModel._hitBoxCastExtends`: half extents (m) of the swing's box cast; the same
    /// on all melee prefabs.
    pub melee_box_half: Vec3,
    /// `MeleeWeaponModel._botsMeleeOverlapBoxExtents`: half extents (m) of the box a bot's swing overlaps
    /// (`HandleBotMeleeAttack`); the same on all melee prefabs.
    pub melee_bot_box_half: Vec3,
    /// When the swing's cast happens: the `MeleeSwingHit` event's time (s) in the clip `swing left`
    /// (`AnimationClip.m_Events`, 0.1299 s). `swing right`'s (0.1348 s) is the same number of 20 Hz steps;
    /// datagen checks that.
    pub melee_hit_time: f32,
    /// Stand-in for a held gun's `_weaponFireOrigin`, local units, Bevy space, turned by the look
    /// yaw. (inferred): the real muzzle follows the animated hand bone. Height of
    /// `MeleeHitOrigin`; kept inside the body capsule, so it never starts beyond a wall.
    pub muzzle: Vec3,
}

/// ProjectSettings (`player.md` §3.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeParams {
    /// `TimeManager.Fixed Timestep` (s): FixedUpdate = 20 Hz. csv `Physics/Time`.
    pub fixed_delta_time: f32,
    /// `TimeManager.Maximum Allowed Timestep` (s). csv `Physics/Time`.
    pub maximum_delta_time: f32,
    /// `DynamicsManager.m_Gravity.y` (m/s^2; x and z are 0). csv `Physics/Time,gravity`.
    pub gravity_y: f32,
}

/// Rigidbody and colliders of `PolyPlayer` (`player.md` §3.1). Collider sizes are local
/// (multiply by `root_scale` for world size).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyParams {
    /// Root `Transform.m_LocalScale` (uniform). `PolyPlayer_components.txt`.
    pub root_scale: f32,
    /// `Rigidbody.m_Mass` (kg). csv `Rigidbody(PolyPlayer)`.
    pub mass: f32,
    /// Root `CapsuleCollider`, solid while standing. csv `CapsuleCollider(PolyPlayer)`.
    pub capsule: Capsule,
    /// `LegsCollider` capsule, solid while crouched. csv `CapsuleCollider(PolyPlayer/LegsCollider)`, with its
    /// object's local position (0, -0.164, 0) and scale 1.02875 applied (Task 20): its bottom is level with the
    /// root capsule's.
    pub legs_capsule: Capsule,
    /// `CrawlCollider` capsule, solid while downed. csv `CapsuleCollider(PolyPlayer/CrawlCollider)`, placed as
    /// the legs capsule.
    pub crawl_capsule: Capsule,
}

/// A Unity `CapsuleCollider`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Capsule {
    /// `m_Radius`.
    pub radius: f32,
    /// `m_Height` (total, including both caps).
    pub height: f32,
    /// `m_Direction`.
    pub direction: Axis,
    /// `m_Center`, Bevy space.
    pub center: Vec3,
}

/// Unity collider axis (`m_Direction` 0/1/2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
    Unknown(i32),
}

impl From<i32> for Axis {
    fn from(v: i32) -> Self {
        match v {
            0 => Self::X,
            1 => Self::Y,
            2 => Self::Z,
            v => Self::Unknown(v),
        }
    }
}

/// Ground movement, jump and air control (`player.md` §3.2). Prefab fields are
/// `vThirdPersonController` (csv component `vThirdPersonController`); code constants cite
/// their csv `[code]` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovementParams {
    /// `strafeSprintSpeed` (m/s, ACTk ObscuredFloat): standing speed (sprint is always on).
    pub strafe_sprint_speed: f32,
    /// `strafeRunningSpeed` (m/s, ACTk ObscuredFloat): crouched speed.
    pub strafe_running_speed: f32,
    /// `strafeWalkSpeed` (m/s, ACTk ObscuredFloat): when multipliers pull the tier factor <= `walk_tier_max`.
    pub strafe_walk_speed: f32,
    /// `crawlSpeed` (m/s, ACTk ObscuredFloat): downed.
    pub crawl_speed: f32,
    /// `flySpeed` (m/s, ACTk ObscuredFloat): god mode.
    pub fly_speed: f32,
    /// `airSpeed` (ACTk ObscuredFloat); unused by the code read.
    pub air_speed: f32,
    /// Tier factor while sprinting: `vThirdPersonAnimator.OnAnimatorMove` `sprint?1.5`.
    pub sprint_tier_factor: f32,
    /// Tier factor multiplier while crouched: `OnAnimatorMove` `crouch?0.5`.
    pub crouch_tier_factor: f32,
    /// Tier factor at or below which the walk speed is used: `OnAnimatorMove` `num<=0.5 walk`.
    pub walk_tier_max: f32,
    /// Tier factor at or below which the running speed is used (above: sprint): `OnAnimatorMove` `<=1 run`.
    pub run_tier_max: f32,
    /// Ground velocity lag: `velocity = Lerp(velocity, dir*speed, rate*dt)`. `vThirdPersonMotor.ControlSpeed` `20*dt`.
    pub ground_velocity_lerp_rate: f32,
    /// `jumpHeight` (m/s vertical velocity while jumping, ACTk ObscuredFloat).
    pub jump_height: f32,
    /// `jumpTimer` (s): how long `jump_height` is held.
    pub jump_timer: f32,
    /// `jumpAirControl` (bool in prefab).
    pub jump_air_control: bool,
    /// `jumpForward` (m/s): air-control target speed per unit input.
    pub jump_forward: f32,
    /// `airControlPower`: air lerp factor per second of air time.
    pub air_control_power: f32,
    /// Input magnitude clamp in air control: `vThirdPersonMotor.AirControl` `=1.5`.
    pub air_control_input_clamp: f32,
    /// `_customJumpAirControlPowerTimeout` (s).
    pub custom_jump_air_control_power_timeout: f32,
    /// `BounceHeight` (m/s): vertical velocity on `Bounce` pads.
    pub bounce_height: f32,
    /// `BounceTimer` (s).
    pub bounce_timer: f32,
    /// `EnableExtraGravity`.
    pub enable_extra_gravity: bool,
    /// `extraGravity` (m/s^2, added while airborne on top of `gravity_y`).
    pub extra_gravity: f32,
    /// Extra gravity multiplier in the near-ground band: `vThirdPersonMotor.CheckGround` `x2`.
    pub extra_gravity_near_ground_mult: f32,
    /// `_fallStopDistance` (m): grounded at or below this ground distance.
    pub fall_stop_distance: f32,
    /// `groundMinDistance` (m): airborne at or above this.
    pub ground_min_distance: f32,
    /// `groundMaxDistance` (m): airborne threshold when moving fast.
    pub ground_max_distance: f32,
    /// `slopeLimit` (deg).
    pub slope_limit: f32,
}

/// Battle-royale dive and glide (`player.md` §3.3), `vThirdPersonController` prefab fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiveParams {
    /// `_divingMinCameraAngle` (deg).
    pub min_camera_angle: f32,
    /// `_divingMaxCameraAngle` (deg).
    pub max_camera_angle: f32,
    /// `_divingMinVerticalVelocity` (m/s, downwards).
    pub min_vertical_velocity: f32,
    /// `_divingMaxVerticalVelocity` (m/s, downwards).
    pub max_vertical_velocity: f32,
    /// `_divingHorizontalSpeedMultiplier`.
    pub horizontal_speed_multiplier: f32,
    /// `_divingStrengthControl` (1/s smoothing).
    pub strength_control: f32,
    /// `_glidingMaxVerticalVelocity` (m/s, downwards).
    pub glide_max_vertical_velocity: f32,
    /// `_glidingHorizontalSpeedMultiplier`.
    pub glide_horizontal_speed_multiplier: f32,
    /// `_divingToGlidingEaseSpeed` (1/s).
    pub dive_to_glide_ease_speed: f32,
}

/// Knockback (`player.md` §3.2), `vThirdPersonMotor.ApplyKnockback`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnockbackParams {
    /// `vThirdPersonController.KnockbackMultiplier` (prefab).
    pub multiplier: f32,
    /// Velocity kept when hit on the ground: csv `velocity damping before impulse` `0.2`.
    pub ground_velocity_keep: f32,
    /// Velocity kept when hit in the air: same row, `0.8`.
    pub air_velocity_keep: f32,
    /// `vThirdPersonMotor.KNOCKBACK_LOSS_OF_CONTROL_MULT`: loss-of-control s per unit of force.
    pub loss_of_control_mult: f32,
}

/// Health, shield (armor), downed, revive, respawn (`player.md` §6). `PlayerHealth` prefab
/// fields unless noted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthParams {
    /// `_maxHealth` (ACTk ObscuredInt). Loadout armor adds to it (combat area).
    pub max_health: i32,
    /// `_maxArmor` (ACTk ObscuredInt).
    pub max_armor: i32,
    /// `_shieldRegen` (ACTk ObscuredInt): armor healed per regen tick.
    pub shield_regen: i32,
    /// `_regenIntervalInSeconds` (s).
    pub regen_interval: f32,
    /// `_downedImmunityDuration` (s).
    pub downed_immunity_duration: f32,
    /// `_downedBleedPerSecond` (HP per tick, ACTk ObscuredInt).
    pub downed_bleed_per_second: i32,
    /// Bleed tick (s): `PlayerHealth.HealthBleed` `every 1 s`.
    pub downed_bleed_interval: f32,
    /// `_reviveHealthPercent` (ACTk ObscuredInt).
    pub revive_health_percent: i32,
    /// `PlayerRevive._timeToRevive` (s; prefab overrides the script default 2).
    pub time_to_revive: f32,
    /// `ReviveCollider` `SphereCollider.m_Radius` (m, local).
    pub revive_radius: f32,
    /// `ReviveCollider` `SphereCollider.m_Center`, Bevy space.
    pub revive_center: Vec3,
    /// `PlayersManager._minimumRespawnTime` (s, code constant).
    pub min_respawn_time: f32,
    /// `PlayerHealth.PlayerHitTimeRange` (s, code constant): last-hit attribution window.
    pub hit_attribution_window: f32,
}

/// Fall damage (`player.md` §3.4): with `x = drop - damage_distance`, if `x >= 0` damage =
/// `curve(x / (death_distance - damage_distance)) * max_health`, pierces armor. Whether a
/// mode enables it lives in `modes.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FallDamageParams {
    /// `PlayerHealth._fallDamageDistance` (m).
    pub damage_distance: f32,
    /// `PlayerHealth._fallDeathDistance` (m).
    pub death_distance: f32,
    /// `PlayerHealth._fallDamageCurve` (curves.json).
    pub curve: Curve,
}

/// Touch look acceleration (`player.md` §4), `Resources/lookacceleration/LookAccelerationSettings.asset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookAccelerationParams {
    /// `LookAccelerationSettings._useLegacyLookAcceleration` (the legacy curve is not exported).
    pub use_legacy: bool,
    /// `_deltaFactor` (curves.json `deltaFactor`).
    pub delta_factor: f32,
    /// `_accelerationFactor` (curves.json `accelerationFactor`).
    pub acceleration_factor: f32,
    /// `_animationCurve` (curves.json).
    pub curve: Curve,
}

/// `LegacyMagneticAimAssist` prefab fields (`player.md` §12 q5; `_aimAssistMaximums` not exported).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AimAssistParams {
    /// `_aimDirectionAssistanceCurve` (curves.json).
    pub direction_assistance_curve: Curve,
    /// `_reticuleFrictionLowerBound`.
    pub reticule_friction_lower_bound: f32,
    /// `_reticuleFrictionUpperBound`.
    pub reticule_friction_upper_bound: f32,
    /// `_optimalTargetDirectionDerivativeUpperBound`.
    pub optimal_target_direction_derivative_upper_bound: f32,
    /// `_assistingDisplacementMultiplierWeb`.
    pub assisting_displacement_multiplier_web: f32,
    /// `_assistingDisplacementMultiplierMobile`.
    pub assisting_displacement_multiplier_mobile: f32,
}

/// Every value finite and `>= 0` (`> 0` when `strict`).
fn non_neg(table: &str, strict: bool, vals: &[(&str, f32)]) -> Result<(), DataError> {
    for &(name, v) in vals {
        ensure_finite(v, || format!("player.{table}.{name}"))?;
        ensure(if strict { v > 0.0 } else { v >= 0.0 }, || {
            format!(
                "player.{table}.{name} = {v} must be {}",
                if strict { "> 0" } else { ">= 0" }
            )
        })?;
    }
    Ok(())
}

impl Capsule {
    fn validate(&self, name: &str) -> Result<(), DataError> {
        non_neg(
            name,
            true,
            &[("radius", self.radius), ("height", self.height)],
        )?;
        ensure(self.center.is_finite(), || {
            format!("player.body.{name}.center is not finite")
        })?;
        ensure(!matches!(self.direction, Axis::Unknown(_)), || {
            format!("player.body.{name}.direction {:?}", self.direction)
        })
    }
}

impl PlayerFile {
    pub fn validate(&self) -> Result<(), DataError> {
        let t = &self.time;
        non_neg(
            "time",
            true,
            &[
                ("fixed_delta_time", t.fixed_delta_time),
                ("maximum_delta_time", t.maximum_delta_time),
            ],
        )?;
        ensure(t.fixed_delta_time <= t.maximum_delta_time, || {
            "player.time: fixed_delta_time > maximum_delta_time".into()
        })?;
        ensure(t.gravity_y < 0.0, || {
            format!("player.time.gravity_y = {} must be < 0", t.gravity_y)
        })?;

        let b = &self.body;
        non_neg(
            "body",
            true,
            &[("root_scale", b.root_scale), ("mass", b.mass)],
        )?;
        b.capsule.validate("capsule")?;
        b.legs_capsule.validate("legs_capsule")?;
        b.crawl_capsule.validate("crawl_capsule")?;

        let m = &self.movement;
        non_neg(
            "movement",
            true,
            &[
                ("strafe_sprint_speed", m.strafe_sprint_speed),
                ("strafe_running_speed", m.strafe_running_speed),
                ("strafe_walk_speed", m.strafe_walk_speed),
                ("crawl_speed", m.crawl_speed),
                ("fly_speed", m.fly_speed),
                ("sprint_tier_factor", m.sprint_tier_factor),
                ("crouch_tier_factor", m.crouch_tier_factor),
                ("walk_tier_max", m.walk_tier_max),
                ("run_tier_max", m.run_tier_max),
                ("ground_velocity_lerp_rate", m.ground_velocity_lerp_rate),
                ("jump_height", m.jump_height),
                ("jump_timer", m.jump_timer),
                ("fall_stop_distance", m.fall_stop_distance),
                ("ground_min_distance", m.ground_min_distance),
                ("ground_max_distance", m.ground_max_distance),
                ("slope_limit", m.slope_limit),
            ],
        )?;
        non_neg(
            "movement",
            false,
            &[
                ("air_speed", m.air_speed),
                ("jump_forward", m.jump_forward),
                ("air_control_power", m.air_control_power),
                ("air_control_input_clamp", m.air_control_input_clamp),
                (
                    "custom_jump_air_control_power_timeout",
                    m.custom_jump_air_control_power_timeout,
                ),
                ("bounce_height", m.bounce_height),
                ("bounce_timer", m.bounce_timer),
                (
                    "extra_gravity_near_ground_mult",
                    m.extra_gravity_near_ground_mult,
                ),
            ],
        )?;
        ensure_finite(m.extra_gravity, || "player.movement.extra_gravity".into())?;
        ensure(m.extra_gravity <= 0.0, || {
            format!(
                "player.movement.extra_gravity = {} must be <= 0",
                m.extra_gravity
            )
        })?;
        ensure(
            m.crawl_speed <= m.strafe_walk_speed
                && m.strafe_walk_speed <= m.strafe_running_speed
                && m.strafe_running_speed <= m.strafe_sprint_speed,
            || "player.movement: speeds must be crawl <= walk <= running <= sprint".into(),
        )?;
        ensure(m.walk_tier_max < m.run_tier_max, || {
            "player.movement: walk_tier_max must be < run_tier_max".into()
        })?;
        ensure(
            m.fall_stop_distance < m.ground_min_distance
                && m.ground_min_distance <= m.ground_max_distance,
            || {
                "player.movement: need fall_stop_distance < ground_min_distance <= ground_max_distance".into()
            },
        )?;
        ensure(m.slope_limit < 90.0, || {
            format!(
                "player.movement.slope_limit = {} must be < 90",
                m.slope_limit
            )
        })?;

        let d = &self.dive;
        non_neg(
            "dive",
            true,
            &[
                ("max_camera_angle", d.max_camera_angle),
                ("min_vertical_velocity", d.min_vertical_velocity),
                ("max_vertical_velocity", d.max_vertical_velocity),
                ("horizontal_speed_multiplier", d.horizontal_speed_multiplier),
                ("strength_control", d.strength_control),
                ("glide_max_vertical_velocity", d.glide_max_vertical_velocity),
                (
                    "glide_horizontal_speed_multiplier",
                    d.glide_horizontal_speed_multiplier,
                ),
                ("dive_to_glide_ease_speed", d.dive_to_glide_ease_speed),
            ],
        )?;
        non_neg("dive", false, &[("min_camera_angle", d.min_camera_angle)])?;
        ensure(d.min_camera_angle < d.max_camera_angle, || {
            "player.dive: min_camera_angle >= max_camera_angle".into()
        })?;
        ensure(d.min_vertical_velocity <= d.max_vertical_velocity, || {
            "player.dive: min_vertical_velocity > max_vertical_velocity".into()
        })?;

        let k = &self.knockback;
        non_neg(
            "knockback",
            false,
            &[
                ("multiplier", k.multiplier),
                ("ground_velocity_keep", k.ground_velocity_keep),
                ("air_velocity_keep", k.air_velocity_keep),
                ("loss_of_control_mult", k.loss_of_control_mult),
            ],
        )?;
        ensure(
            k.ground_velocity_keep <= 1.0 && k.air_velocity_keep <= 1.0,
            || "player.knockback: velocity keep factors must be <= 1".into(),
        )?;

        let h = &self.health;
        ensure(h.max_health > 0, || {
            format!("player.health.max_health = {} must be > 0", h.max_health)
        })?;
        ensure(
            h.max_armor >= 0 && h.shield_regen >= 0 && h.downed_bleed_per_second >= 0,
            || {
                "player.health: max_armor, shield_regen, downed_bleed_per_second must be >= 0"
                    .into()
            },
        )?;
        ensure((1..=100).contains(&h.revive_health_percent), || {
            format!(
                "player.health.revive_health_percent = {} must be 1..=100",
                h.revive_health_percent
            )
        })?;
        non_neg(
            "health",
            true,
            &[
                ("regen_interval", h.regen_interval),
                ("downed_bleed_interval", h.downed_bleed_interval),
                ("revive_radius", h.revive_radius),
            ],
        )?;
        non_neg(
            "health",
            false,
            &[
                ("downed_immunity_duration", h.downed_immunity_duration),
                ("time_to_revive", h.time_to_revive),
                ("min_respawn_time", h.min_respawn_time),
                ("hit_attribution_window", h.hit_attribution_window),
            ],
        )?;
        ensure(h.revive_center.is_finite(), || {
            "player.health.revive_center is not finite".into()
        })?;

        let f = &self.fall_damage;
        non_neg(
            "fall_damage",
            true,
            &[
                ("damage_distance", f.damage_distance),
                ("death_distance", f.death_distance),
            ],
        )?;
        ensure(f.damage_distance < f.death_distance, || {
            "player.fall_damage: damage_distance >= death_distance".into()
        })?;

        let l = &self.look_acceleration;
        non_neg(
            "look_acceleration",
            false,
            &[
                ("delta_factor", l.delta_factor),
                ("acceleration_factor", l.acceleration_factor),
            ],
        )?;

        let am = &self.aim;
        non_neg("aim", true, &[("camera_height", am.camera_height)])?;
        non_neg(
            "aim",
            false,
            &[("crouch_camera_drop", am.crouch_camera_drop)],
        )?;
        ensure(am.crouch_camera_drop < am.camera_height, || {
            "player.aim: crouch_camera_drop >= camera_height".into()
        })?;

        ensure(
            [
                am.melee_origin,
                am.melee_box_half,
                am.melee_bot_box_half,
                am.muzzle,
            ]
            .iter()
            .all(|v| v.is_finite())
                && am.melee_box_half.min_element() > 0.0
                && am.melee_bot_box_half.min_element() > 0.0
                && am.melee_hit_time.is_finite()
                && am.melee_hit_time >= 0.0,
            || "player.aim: melee_origin / melee boxes / melee_hit_time / muzzle".into(),
        )?;
        for (name, st) in self.hit.stances() {
            ensure(st.head_position.is_finite(), || {
                format!("player.hit.{name}.head_position")
            })?;
            // One head, and a body: a stance nobody can hit, or without headshots, is a broken table.
            ensure(st.colliders.iter().filter(|c| c.head).count() == 1, || {
                format!("player.hit.{name}: not exactly one head collider")
            })?;
            ensure(st.colliders.iter().any(|c| !c.head), || {
                format!("player.hit.{name}: no body collider")
            })?;
            for c in &st.colliders {
                ensure(
                    c.a.is_finite() && c.b.is_finite() && c.radius.is_finite() && c.radius > 0.0,
                    || format!("player.hit.{name}.{}: not a capsule", c.name),
                )?;
            }
        }
        let c = &self.camera;
        non_neg(
            "camera",
            true,
            &[
                ("fov_deg", c.fov_deg),
                ("near", c.near),
                ("distance", c.distance),
                ("right_offset", c.right_offset),
                ("collision_margin", c.collision_margin),
                ("aspect", c.aspect),
                ("build_ray_offset", c.build_ray_offset),
                ("shot_ray_offset", c.shot_ray_offset),
                ("aimed_shot_ray_offset", c.aimed_shot_ray_offset),
                ("zoom_out_duration", c.zoom_out_duration),
                ("aim_short_press", c.aim_short_press),
            ],
        )?;
        ensure(c.fov_deg < 180.0, || "player.camera.fov_deg >= 180".into())?;

        let a = &self.aim_assist;
        non_neg(
            "aim_assist",
            false,
            &[
                (
                    "reticule_friction_lower_bound",
                    a.reticule_friction_lower_bound,
                ),
                (
                    "reticule_friction_upper_bound",
                    a.reticule_friction_upper_bound,
                ),
                (
                    "optimal_target_direction_derivative_upper_bound",
                    a.optimal_target_direction_derivative_upper_bound,
                ),
                (
                    "assisting_displacement_multiplier_web",
                    a.assisting_displacement_multiplier_web,
                ),
                (
                    "assisting_displacement_multiplier_mobile",
                    a.assisting_displacement_multiplier_mobile,
                ),
            ],
        )?;
        ensure(
            a.reticule_friction_lower_bound <= a.reticule_friction_upper_bound,
            || "player.aim_assist: reticule_friction_lower_bound > upper_bound".into(),
        )?;

        for (name, c) in [
            ("fall_damage.curve", &f.curve),
            ("look_acceleration.curve", &l.curve),
            (
                "aim_assist.direction_assistance_curve",
                &a.direction_assistance_curve,
            ),
        ] {
            ensure(!c.keys.is_empty(), || format!("player.{name} has no keys"))?;
            c.validate().map_err(|e| match e {
                DataError::Invalid(m) => DataError::Invalid(format!("player.{name}: {m}")),
                e => e,
            })?;
        }
        Ok(())
    }
}
