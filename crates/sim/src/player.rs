//! Avatars: human players and static dummies share the `PolyPlayer` rules
//! (`docs/map/player.md`). This file is the movement step: speed tiers, jump, gravity, air
//! control and a kinematic capsule controller (sweep in sub-steps + slide + ground probe).
//!
//! Differences from the original (Unity Rigidbody + PhysX, `player.md` §0.1, §12 q7): see
//! `docs/port/sim.md` "Movement". In short: velocity is integrated at the fixed 0.05 s step
//! instead of per frame; the capsule is three spheres; ground contact is a downward probe that
//! snaps the feet down within the original's grounded hysteresis instead of extra gravity
//! pulling the body down; there is no friction-material swapping and no step-up (the prefab has
//! `CheckForStepOffset = 0`, `player.md` §3.2).
use glam::{Vec2, Vec3};

use crate::collide::Obb;
use crate::event::SimEvent;
use crate::input::PlayerInput;
use crate::world::{ticks, Config, EntityId, Hasher};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AvatarKind {
    Human,
    /// AimTrainer `BotController` with `_isStaticBot` (`docs/map/modes.md` §8.2): never moves or
    /// attacks; `respawn_delay` = `_shouldRespawn` delay; `die_in_one_hit` = `IsTargetMode`.
    Dummy { respawn_delay: Option<f32>, die_in_one_hit: bool },
}

#[derive(Debug, Clone)]
pub struct Avatar {
    pub id: EntityId,
    pub kind: AvatarKind,
    /// Feet position (the Unity transform position), Bevy space.
    pub pos: Vec3,
    pub vel: Vec3,
    /// Look/body yaw and look pitch, radians (`PlayerInput` convention).
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub crouched: bool,
    /// Ticks of jump velocity left (`jumpCounter`, `vThirdPersonMotor.ControlJumpBehaviour`).
    pub jump_ticks: u32,
    /// `jumpTimePassed`: air time feeding the air-control lerp (`AirControl`).
    pub air_time: f32,
    /// Y where the avatar left the ground (`PlayerController._lastGroundedYPosition`).
    pub fall_start_y: Option<f32>,
    /// `channelSpeedMultiplier`: `1 + BonusMoveSpeedMultiplier` of the held weapon
    /// (`WeaponsController.cs:1378`, `PlayerController.PlayerSpeedMultiplier`).
    pub speed_mult: f32,
}

impl Avatar {
    pub fn new(id: EntityId, kind: AvatarKind, pos: Vec3, yaw: f32) -> Self {
        Self {
            id,
            kind,
            pos,
            vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            grounded: false,
            crouched: false,
            jump_ticks: 0,
            air_time: 0.0,
            fall_start_y: None,
            speed_mult: 1.0,
        }
    }

    /// Unit look direction from yaw and pitch.
    pub fn look_dir(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(-sy * cp, sp, -cy * cp)
    }

    /// Horizontal forward and right (body yaw = camera yaw).
    pub fn basis(&self) -> (Vec3, Vec3) {
        let (s, c) = self.yaw.sin_cos();
        (Vec3::new(-s, 0.0, -c), Vec3::new(c, 0.0, -s))
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.id as u64);
        h.vec3(self.pos);
        h.vec3(self.vel);
        h.f32(self.yaw);
        h.f32(self.pitch);
        h.bool(self.grounded);
        h.bool(self.crouched);
        h.u64(self.jump_ticks as u64);
        h.f32(self.air_time);
        h.f32(self.fall_start_y.unwrap_or(f32::NAN));
        h.f32(self.speed_mult);
    }
}

/// The solid capsule as three spheres (centres relative to the feet) and their radius, in world
/// units: root `CapsuleCollider` standing, `LegsCollider` crouched (`player.md` §3.1), times the
/// root scale 0.95.
pub fn body_spheres(cfg: &Config, crouched: bool) -> ([Vec3; 3], f32) {
    let b = &cfg.player.body;
    let c = if crouched { &b.legs_capsule } else { &b.capsule };
    let s = b.root_scale;
    let (r, half) = (c.radius * s, (c.height * s / 2.0 - c.radius * s).max(0.0));
    let y = c.center.y * s;
    ([Vec3::new(0.0, y - half, 0.0), Vec3::new(0.0, y, 0.0), Vec3::new(0.0, y + half, 0.0)], r)
}

/// Height of the capsule's lowest point above the feet (negative: below the transform).
fn foot_offset(cfg: &Config, crouched: bool) -> f32 {
    let (s, r) = body_spheres(cfg, crouched);
    s[0].y - r
}

/// One movement step for a human avatar. Emits `Jumped`, `Landed` and `CrouchChanged`; returns
/// the fall height when it just landed (fall damage is the caller's, it needs health).
pub fn move_avatar(a: &mut Avatar, input: &PlayerInput, cfg: &Config, solids: &[Obb], events: &mut Vec<SimEvent>) -> Option<f32> {
    let m = &cfg.player.movement;
    let dt = cfg.dt;

    // Crouch is a toggle on the ground; jump while crouched only stands up (`player.md` §3.3).
    if input.crouch && (a.grounded || a.crouched) {
        a.crouched = !a.crouched;
        events.push(SimEvent::CrouchChanged { player: a.id, crouched: a.crouched });
    }
    let was_grounded = a.grounded;
    let start_y = a.pos.y;
    if input.jump && a.grounded {
        if a.crouched {
            a.crouched = false;
            events.push(SimEvent::CrouchChanged { player: a.id, crouched: false });
        } else {
            a.jump_ticks = ticks(m.jump_timer, dt);
            a.grounded = false;
            events.push(SimEvent::Jumped { player: a.id });
        }
    }

    let (fwd, right) = a.basis();
    let mut inp = Vec2::new(input.move_x, input.move_y);
    if inp.length() > 1.0 {
        inp = inp.normalize();
    }
    let mut vh = Vec2::new(a.vel.x, a.vel.z);
    if a.grounded {
        // Speed tier (`vThirdPersonAnimator.cs:130-160`): num = 1.5 * (crouch ? 0.5 : 1) * mult;
        // <= 0.5 walk, <= 1 run, else sprint; the chosen speed is scaled by the same mult.
        let mult = a.speed_mult;
        let num = m.sprint_tier_factor * if a.crouched { m.crouch_tier_factor } else { 1.0 } * mult;
        let base = if num <= m.walk_tier_max {
            m.strafe_walk_speed
        } else if num <= m.run_tier_max {
            m.strafe_running_speed
        } else {
            m.strafe_sprint_speed
        };
        let target = right * inp.x + fwd * inp.y;
        let target = Vec2::new(target.x, target.z) * base * mult;
        // `ControlSpeed`: Lerp(v, target, 20 * dt) (clamped like Vector3.Lerp).
        vh = vh.lerp(target, (m.ground_velocity_lerp_rate * dt).min(1.0));
        a.air_time = 0.0;
    } else if m.jump_air_control {
        // `AirControl` (FixedUpdate): Lerp(v, dir * jumpForward, jumpTimePassed * airControlPower).
        a.air_time += dt;
        let c = inp.clamp_length_max(m.air_control_input_clamp);
        let target = (fwd * c.y + right * c.x) * m.jump_forward;
        vh = vh.lerp(Vec2::new(target.x, target.z), (a.air_time * m.air_control_power).min(1.0));
    }

    let ground_before = ground_distance(a, cfg, solids);
    let mut vy = a.vel.y;
    if a.jump_ticks > 0 {
        // `ControlJumpBehaviour`: vertical velocity held at jumpHeight while the counter runs.
        a.jump_ticks -= 1;
        vy = m.jump_height;
    } else if a.grounded {
        vy = 0.0;
    } else {
        let near = ground_before.is_some_and(|g| g > m.fall_stop_distance && g < m.ground_min_distance);
        let extra = if m.enable_extra_gravity { m.extra_gravity * if near { m.extra_gravity_near_ground_mult } else { 1.0 } } else { 0.0 };
        vy += (cfg.player.time.gravity_y + extra) * dt;
    }
    a.vel = Vec3::new(vh.x, vy, vh.y);

    sweep(a, cfg, solids);

    // Ground check with the original's hysteresis (`CheckGround`, `player.md` §3.2): grounded at
    // <= `_fallStopDistance`; once grounded, stays so until the gap reaches `groundMinDistance`
    // (`groundMaxDistance` when moving fast), and here the feet snap down onto the ground.
    let gap = if a.jump_ticks > 0 { None } else { ground_distance(a, cfg, solids) };
    let fast = vh.length_squared() > 1.0;
    let keep = if fast { m.ground_max_distance } else { m.ground_min_distance };
    a.grounded = match gap {
        Some(g) if g <= m.fall_stop_distance && a.vel.y <= 0.0 => true,
        Some(g) if was_grounded && g < keep && a.vel.y <= 0.0 => {
            a.pos.y -= g;
            true
        }
        _ => false,
    };
    if a.grounded {
        a.vel.y = 0.0;
    }

    if was_grounded && !a.grounded {
        a.fall_start_y = Some(start_y);
    }
    if !was_grounded && a.grounded {
        let drop = a.fall_start_y.take().map_or(0.0, |y| y - a.pos.y);
        events.push(SimEvent::Landed { player: a.id, drop });
        return Some(drop);
    }
    None
}

/// Moves by `vel * dt` in sub-steps no longer than half the capsule radius, pushing out of every
/// box after each one and removing the velocity into the contact (slide).
fn sweep(a: &mut Avatar, cfg: &Config, solids: &[Obb]) {
    let (spheres, r) = body_spheres(cfg, a.crouched);
    let dist = a.vel.length() * cfg.dt;
    // shortcut: at most 64 sub-steps (77 m/s); a body falling off the map is not handled (no map bounds in the pack yet)
    let n = ((dist / (r * 0.5)).ceil() as usize).clamp(1, 64);
    let h = cfg.dt / n as f32;
    for _ in 0..n {
        a.pos += a.vel * h;
        for _ in 0..4 {
            let mut hit = false;
            for s in spheres {
                for b in solids {
                    if let Some((nrm, depth)) = b.sphere_contact(a.pos + s, r) {
                        a.pos += nrm * depth;
                        let vn = a.vel.dot(nrm);
                        if vn < 0.0 {
                            a.vel -= nrm * vn;
                        }
                        hit = true;
                    }
                }
            }
            if !hit {
                break;
            }
        }
    }
}

/// Gap between the capsule bottom and walkable ground below it, up to the largest grounded
/// threshold (`groundMaxDistance`); `None` if nothing is that close. The original sphere-casts
/// down from the capsule (`CheckGround`); here the bottom sphere is lowered and bisected.
pub fn ground_distance(a: &Avatar, cfg: &Config, solids: &[Obb]) -> Option<f32> {
    let m = &cfg.player.movement;
    let walkable = m.slope_limit.to_radians().cos();
    let (spheres, r) = body_spheres(cfg, a.crouched);
    let bottom = a.pos + spheres[0];
    // Only boxes whose nearest surface lies below the unlowered sphere count as ground, so a
    // probe sinking through a thin collider keeps seeing it as ground.
    let below: Vec<&Obb> = solids
        .iter()
        .filter(|b| {
            let n = (bottom - b.closest_point(bottom)).normalize_or_zero();
            n.y >= walkable
        })
        .collect();
    let touches = |d: f32| below.iter().any(|b| b.sphere_contact(bottom - Vec3::Y * d, r).is_some_and(|(_, depth)| depth > 1e-5));
    let max = m.ground_max_distance;
    if !touches(max) {
        return None;
    }
    let (mut lo, mut hi) = (0.0f32, max);
    if touches(0.0) {
        return Some(0.0);
    }
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if touches(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(lo)
}

/// Feet height when standing on a flat surface at `surface_y`.
pub fn rest_height(cfg: &Config, surface_y: f32) -> f32 {
    surface_y - foot_offset(cfg, false)
}
