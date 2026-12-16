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
use glam::{Quat, Vec2, Vec3};
use rusty1v1_data::building::BuildingType;

use crate::camera::{self, Aim, Eye, Kick};
use crate::collide::Solid;
use crate::combat::WeaponState;
use crate::event::SimEvent;
use crate::input::PlayerInput;
use crate::world::{ticks, Config, EntityId, Hasher, PieceId};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AvatarKind {
    Human,
    /// AimTrainer `BotController` with `_isStaticBot` (`docs/map/modes.md` §8.2): never moves or
    /// attacks; `respawn_delay` = `_shouldRespawn` delay; `die_in_one_hit` = `IsTargetMode`.
    Dummy {
        respawn_delay: Option<f32>,
        die_in_one_hit: bool,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// Where this body appeared (`PlayerBoundaries._initialPosition`; a respawn is a new one).
    pub spawn: Vec3,
    /// `channelSpeedMultiplier`: `1 + BonusMoveSpeedMultiplier` of the held weapon
    /// (`WeaponsController.cs:1378`, `PlayerController.PlayerSpeedMultiplier`).
    pub speed_mult: f32,

    // Health (`PlayerHealth`, `player.md` §6.1).
    pub health: i32,
    pub armor: i32,
    /// `_maxHealth` / `_maxArmor` (100/100; loadout armor bonuses are not used in Practice).
    pub max_health: i32,
    pub max_armor: i32,
    pub alive: bool,
    /// Ticks until a dead avatar respawns (`None`: it does not).
    pub respawn_ticks: Option<u32>,
    /// Ticks of spawn immunity left (`ImmunityTime`); hits are ignored meanwhile.
    pub immune_ticks: u32,

    // Weapons (`WeaponsController`).
    pub weapons: Vec<WeaponState>,
    /// Current hotbar slot (0 = pickaxe).
    pub slot: u8,
    /// Fire was held last tick (tap-to-fire weapons need a fresh press).
    pub fire_held: bool,
    /// Ticks until a started melee swing casts its hit (the `MeleeSwingHit` animation event, Task 20).
    pub swing: Option<u8>,
    /// Aiming down sights and the camera zoom.
    pub aim: Aim,
    /// Recoil and camera shake.
    pub kick: Kick,
    /// The door panel the body touched last tick (auto-open happens on first contact).
    pub door_touch: Option<PieceId>,

    // Building (`PlayerBuildingManager`).
    /// Piece selected while in the building state; `None` = combat state.
    pub building: Option<BuildingType>,
    /// Ramp `rotationModifier` in 90 deg steps (`Rotate` key).
    pub ramp_turns: u8,
    /// Seconds until the next placement (`timeFromLastBuild` vs `timeBetweenBuilds`).
    pub build_cooldown: f32,
    /// Building materials (`BuildingAmmo`); unused when the mode's are unlimited.
    pub materials: i32,

    // Battle Royale (Task 12, `docs/port/modes-br.md`).
    /// The drop from the waiting platform (`vThirdPersonMotor.IsDiving` / `IsGliding`).
    #[serde(default)]
    pub dive: Dive,
    /// A consumable being used or the railgun charging: (slot, ticks left) of its channel
    /// (`PlayerChannellingController`, `PlayerChannelType.Potion`, `.Railgun`).
    #[serde(default)]
    pub channel: Option<(u8, u32)>,
    /// `currentKnockbackDuration`: seconds of lost control after a knockback (Task 13, `projectile.rs`).
    #[serde(default)]
    pub knockback: f32,
    /// The emote or sticker playing (Task 13, `emote.rs`; `EmoteManager._isPlaying`).
    #[serde(default)]
    pub emote: Option<crate::emote::Playing>,
    /// `vThirdPersonMotor.isAutoFastDiving`: dive at full strength whatever the camera
    /// (`ToggleAutoFastDive`); off again when a dive ends (`SetDiveState(false)`).
    #[serde(default)]
    pub fast_dive: bool,
    /// Knocked down in a `HasDownedState` mode (`PlayerHealth.IsDowned`, `br.rs`): crawling, bleeding, waiting
    /// for a teammate's revive.
    #[serde(default)]
    pub downed: Option<Downed>,
    /// What an external mode's hooks left (Task 26, `hooks.rs`): offline only, never sent.
    #[serde(skip)]
    pub hooks: crate::hooks::Hooks,
}

/// `PlayerHealth._isDowned` and what runs while it is (`DEC/PlayerHealth.cs`, `DEC/PlayerRevive.cs`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Downed {
    /// `DownerId`: who knocked the player down (gets the kill if it bleeds out).
    pub by: Option<EntityId>,
    /// Ticks to the next `DownedBleed` hit (`HealthBleed`: wait 1 s, then hit).
    pub bleed: u32,
    /// A teammate reviving it: (reviver, ticks of `_timeToRevive` left) (`ChannelRevive`).
    pub revive: Option<(EntityId, u32)>,
}

/// `vThirdPersonMotor.IsDiving` / `IsGliding` and `divingStrength` (`player.md` §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Dive {
    #[default]
    None,
    /// Diving, at `strength` (0..1: the fall speed between `_divingMin/MaxVerticalVelocity`).
    Diving { strength: f32 },
    /// Gliding: below `Map._glideStartingHeight`.
    Gliding,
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
            spawn: pos,
            speed_mult: 1.0,
            health: 0,
            armor: 0,
            max_health: 0,
            max_armor: 0,
            alive: true,
            respawn_ticks: None,
            immune_ticks: 0,
            weapons: Vec::new(),
            slot: 0,
            fire_held: false,
            swing: None,
            aim: Aim::default(),
            kick: Kick::default(),
            door_touch: None,
            building: None,
            ramp_turns: 0,
            build_cooldown: 0.0,
            materials: 0,
            dive: Dive::None,
            channel: None,
            knockback: 0.0,
            emote: None,
            fast_dive: false,
            downed: None,
            hooks: Default::default(),
        }
    }

    /// `ApplyHit` (`player.md` §6.1, `PlayerHealth.cs:453-578`): ignored while dead or immune;
    /// armor absorbs first unless `pierce`, the rest comes off health; both clamp at 0.
    /// Returns (health lost, armor lost), or `None` if the hit was ignored.
    pub fn apply_hit(&mut self, damage: i32, pierce: bool) -> Option<(i32, i32)> {
        if !self.alive || self.immune_ticks > 0 {
            return None;
        }
        let one_hit = matches!(
            self.kind,
            AvatarKind::Dummy {
                die_in_one_hit: true,
                ..
            }
        );
        let damage = if one_hit {
            self.health + self.armor
        } else {
            damage
        };
        // Downed: every hit comes off the (downed) health; the armor stays (`PlayerHealth.cs:500-503`).
        let armor_lost = if pierce || self.downed.is_some() {
            0
        } else {
            damage.min(self.armor)
        };
        let health_lost = (damage - armor_lost).min(self.health);
        self.armor -= armor_lost;
        self.health -= health_lost;
        Some((health_lost, armor_lost))
    }

    /// `HealPlayer`: health up to max, overshoot into armor (`player.md` §6.1).
    pub fn heal(&mut self, amount: i32) {
        let room = self.max_health - self.health;
        self.health += amount.min(room);
        self.armor = (self.armor + (amount - room).max(0)).min(self.max_armor);
    }

    /// Eye/camera pivot: feet + `_initHeight` (crouched: minus the crouch drop), `player.md` §4.
    pub fn eye(&self, cfg: &Config) -> Vec3 {
        let a = &cfg.player.aim;
        self.pos
            + Vec3::Y
                * (a.camera_height
                    - if self.crouched {
                        a.crouch_camera_drop
                    } else {
                        0.0
                    })
    }

    /// The stance whose reference pose the hit colliders stand in: crawling, crouched, diving, gliding, else
    /// standing. The body's own capsules go by it too.
    pub fn hit_stance<'a>(&self, cfg: &'a Config) -> &'a rusty1v1_data::player::HitStance {
        let h = &cfg.player.hit;
        match self.dive {
            _ if self.downed.is_some() => &h.downed,
            _ if self.crouched => &h.crouched,
            Dive::Diving { .. } => &h.diving,
            Dive::Gliding => &h.gliding,
            Dive::None => &h.standing,
        }
    }

    /// Every collider of this avatar a shot can hit (`player.hit`, `docs/port/sim.md` "Hitboxes"), in world
    /// space, in the stance's reference pose: only for a body that has not been animated yet
    /// ([`crate::World::hit_colliders`]).
    pub fn hit_colliders<'a>(&self, cfg: &'a Config) -> impl Iterator<Item = HitCapsule> + 'a {
        let (pos, rot) = (self.pos, Quat::from_rotation_y(self.view().0));
        let hit = self.hit_stance(cfg).colliders.iter();
        hit.map(move |c| HitCapsule::from(c).placed(pos, rot))
    }

    /// `PlayerController.HeadPosition` (the `HeadCollider` object) in the stance's reference pose.
    pub fn head_position(&self, cfg: &Config) -> Vec3 {
        self.pos + Quat::from_rotation_y(self.view().0) * self.hit_stance(cfg).head_position
    }

    /// Where the avatar views: its look plus the recoil offset (the body follows the camera).
    pub fn view(&self) -> (f32, f32) {
        camera::kicked(self.yaw, self.pitch, self.kick.recoil)
    }

    /// What this avatar's camera is computed from.
    pub fn camera_eye(&self, cfg: &Config) -> Eye {
        Eye {
            pivot: self.eye(cfg),
            yaw: self.yaw,
            pitch: self.pitch,
            zoom: self.aim.zoom,
            recoil: self.kick.recoil,
            shake: self.kick.shake,
        }
    }

    /// Unit view direction.
    pub fn look_dir(&self) -> Vec3 {
        let (yaw, pitch) = self.view();
        camera::axes(yaw, pitch).0
    }

    /// A point of the body given in local units (Bevy space), turned with the view yaw
    /// (the body follows the camera).
    fn body_point(&self, cfg: &Config, local: Vec3) -> Vec3 {
        self.pos + Quat::from_rotation_y(self.view().0) * (local * cfg.player.body.root_scale)
    }

    /// Where melee casts start (`WeaponsController.MeleeHitOrigin`).
    pub fn melee_origin(&self, cfg: &Config) -> Vec3 {
        self.body_point(cfg, cfg.player.aim.melee_origin)
    }

    /// The held gun's muzzle: (inferred) stand-in (`player.aim.muzzle`), lowered with the camera
    /// pivot while crouched.
    pub fn muzzle(&self, cfg: &Config) -> Vec3 {
        let drop = if self.crouched {
            cfg.player.aim.crouch_camera_drop
        } else {
            0.0
        };
        self.body_point(cfg, cfg.player.aim.muzzle) - Vec3::Y * drop
    }

    /// Horizontal forward and right (body yaw = camera yaw).
    pub fn basis(&self) -> (Vec3, Vec3) {
        let (s, c) = crate::math::sin_cos(self.view().0);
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
        h.vec3(self.spawn);
        h.f32(self.speed_mult);
        h.u64(self.health as u64);
        h.u64(self.armor as u64);
        h.bool(self.alive);
        h.u64(self.respawn_ticks.map_or(u64::MAX, |t| t as u64));
        h.u64(self.immune_ticks as u64);
        h.u64(self.slot as u64);
        h.bool(self.fire_held);
        self.aim.hash_into(h);
        self.kick.hash_into(h);
        h.u64(self.door_touch.map_or(u64::MAX, |p| p as u64));
        for w in &self.weapons {
            w.hash_into(h);
        }
        h.u64(
            self.building
                .map_or(u64::MAX, |b| crate::building::kind_index(b) as u64),
        );
        h.u64(self.ramp_turns as u64);
        h.f32(self.build_cooldown);
        h.u64(self.materials as u64);
        // Only while it happens: earlier modes hash as before.
        if let Some(t) = self.swing {
            h.u64(0x5A1E0000 | t as u64);
        }
        match self.dive {
            Dive::None => {}
            Dive::Diving { strength } => h.f32(strength),
            Dive::Gliding => h.u64(0x611DE),
        }
        if let Some((slot, t)) = self.channel {
            h.u64(slot as u64);
            h.u64(t as u64);
        }
        if self.knockback > 0.0 {
            h.f32(self.knockback);
        }
        if let Some(e) = self.emote {
            h.u64(0xE307E);
            h.u64(e.emote as u64);
            h.u64(e.start);
            h.u64(e.end);
        }
        if self.fast_dive {
            h.u64(0xFA57);
        }
        if let Some(d) = self.downed {
            h.u64(d.by.map_or(u64::MAX, |b| b as u64));
            h.u64(d.bleed as u64);
            let (r, t) = d.revive.unwrap_or((EntityId::MAX, 0));
            h.u64(r as u64);
            h.u64(t as u64);
        }
        // Task 26: only once a hook changed something.
        if !self.hooks.is_default() {
            self.hooks.hash_into(h);
        }
    }
}

/// A collider a shot can hit, in world space: a capsule (a sphere when `a == b`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitCapsule {
    pub a: Vec3,
    pub b: Vec3,
    pub r: f32,
    /// Tagged `Head`: a headshot.
    pub head: bool,
    /// Unity layer: 8 Player, 21 PlayerHead, 24 PlayerHitCollider.
    pub layer: u8,
}

impl From<&rusty1v1_data::player::HitCollider> for HitCapsule {
    fn from(c: &rusty1v1_data::player::HitCollider) -> Self {
        Self {
            a: c.a,
            b: c.b,
            r: c.radius,
            head: c.head,
            layer: c.layer,
        }
    }
}

impl HitCapsule {
    /// The capsule of a body at `pos` turned by `rot`.
    pub fn placed(self, pos: Vec3, rot: Quat) -> Self {
        Self {
            a: pos + rot * self.a,
            b: pos + rot * self.b,
            ..self
        }
    }
}

/// The solid capsule as three spheres (centres relative to the feet) and their radius, in world
/// units: root `CapsuleCollider` standing, `LegsCollider` crouched (`player.md` §3.1), times the
/// root scale 0.95.
pub fn body_spheres(cfg: &Config, crouched: bool) -> ([Vec3; 3], f32) {
    let b = &cfg.player.body;
    let c = if crouched {
        &b.legs_capsule
    } else {
        &b.capsule
    };
    let s = b.root_scale;
    let (r, half) = (c.radius * s, (c.height * s / 2.0 - c.radius * s).max(0.0));
    let y = c.center.y * s;
    (
        [
            Vec3::new(0.0, y - half, 0.0),
            Vec3::new(0.0, y, 0.0),
            Vec3::new(0.0, y + half, 0.0),
        ],
        r,
    )
}

/// Height of the capsule's lowest point above the feet (negative: below the transform).
fn foot_offset(cfg: &Config, crouched: bool) -> f32 {
    let (s, r) = body_spheres(cfg, crouched);
    s[0].y - r
}

/// What abilities and status effects change in a movement step (`abilities::mods`, Task 16). The
/// default changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mods {
    /// `generalSpeedMultiplier`: the product of `ApplySpeedMultiplier(1 + pct / 100)` (statuses, passives);
    /// it scales the speed like the weapon's `channelSpeedMultiplier` (`vThirdPersonController.cs:243-276`).
    pub speed: f32,
    /// Times the gravity (and the extra gravity) while airborne (Death From Above's slow fall).
    pub gravity: f32,
    /// No walking or jumping from the input (immobilised, a channel that roots).
    pub rooted: bool,
    /// The body's velocity for this step, replacing the input, jump and gravity (a dash, a pull, a flight).
    pub velocity: Option<Vec3>,
    /// `OverrideAirControl`: the air control power in place of `airControlPower` (a leap, a slow fall).
    pub air_control: Option<f32>,
    /// `Rigidbody.useGravity`: off, only the extra gravity pulls (Death From Above's slow fall).
    pub use_gravity: bool,
    /// The body's colliders: off, it passes through everything and is never grounded (Bat Swarm's flight).
    pub collide: bool,
    /// `vThirdPersonMotor.isGodMode` (waiting to dive, Task 20): `CheckGround` returns at once, so the
    /// grounded state stays as it was: no landing, no fall, the dive does not end.
    pub god: bool,
}

impl Default for Mods {
    fn default() -> Self {
        Self {
            speed: 1.0,
            gravity: 1.0,
            rooted: false,
            velocity: None,
            air_control: None,
            use_gravity: true,
            collide: true,
            god: false,
        }
    }
}

/// One movement step for a human avatar. Emits `Jumped`, `Landed` and `CrouchChanged`; returns
/// the fall height when it just landed (fall damage is the caller's, it needs health). `bodies` block the
/// body but are no ground: rigidbodies on the `Player` layer, which `groundLayer` leaves out (Royal Decree's
/// soldiers).
#[allow(clippy::too_many_arguments)]
pub fn move_avatar(
    a: &mut Avatar,
    input: &PlayerInput,
    cfg: &Config,
    solids: &[&Solid],
    bodies: &[Solid],
    mods: &Mods,
    events: &mut Vec<SimEvent>,
) -> Option<f32> {
    let m = &cfg.player.movement;
    let dt = cfg.dt;
    let rooted_input;
    let input = if mods.rooted || mods.velocity.is_some() {
        rooted_input = PlayerInput {
            move_x: 0.0,
            move_y: 0.0,
            jump: false,
            ..*input
        };
        &rooted_input
    } else {
        input
    };
    // `currentKnockbackDuration -= Time.deltaTime` (`vThirdPersonMotor.cs:722-726`).
    a.knockback = (a.knockback - dt).max(0.0);

    // `FlyInput`: `FastDiveToggle` flips `isAutoFastDiving` (`vThirdPersonController.ToggleAutoFastDive`).
    if input.fast_dive {
        a.fast_dive = !a.fast_dive;
    }
    // Crouch is a toggle on the ground; jump while crouched only stands up (`player.md` §3.3).
    if input.crouch && (a.grounded || a.crouched) {
        a.crouched = !a.crouched;
        events.push(SimEvent::CrouchChanged {
            player: a.id,
            crouched: a.crouched,
        });
    }
    let was_grounded = a.grounded;
    let start_y = a.pos.y;
    if input.jump && a.grounded {
        if a.crouched {
            a.crouched = false;
            events.push(SimEvent::CrouchChanged {
                player: a.id,
                crouched: false,
            });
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
        // Crawling (downed): `ControlSpeed(crawlSpeed)` alone (`vThirdPersonAnimator.cs:133-135`).
        let mult = if a.downed.is_some() {
            1.0
        } else {
            a.speed_mult
        };
        let num = m.sprint_tier_factor
            * if a.crouched {
                m.crouch_tier_factor
            } else {
                1.0
            }
            * mult;
        let base = if a.downed.is_some() {
            m.crawl_speed
        } else if num <= m.walk_tier_max {
            m.strafe_walk_speed
        } else if num <= m.run_tier_max {
            m.strafe_running_speed
        } else {
            m.strafe_sprint_speed
        };
        let target = right * inp.x + fwd * inp.y;
        let mut target = Vec2::new(target.x, target.z) * base * mult;
        // A push (Task 26) moves the ground the body walks on.
        if let Some((_, _, v)) = a.hooks.push {
            target += v;
        }
        // `ControlSpeed`: Lerp(v, target, 20 * dt) (clamped like Vector3.Lerp); `dt` during a knockback
        // (`vThirdPersonMotor.cs:558`).
        let rate = if a.knockback > 0.0 {
            1.0
        } else {
            m.ground_velocity_lerp_rate
        };
        vh = vh.lerp(target, (rate * dt).min(1.0));
        a.air_time = 0.0;
    } else if a.dive != Dive::None {
        a.air_time += dt;
    } else if m.jump_air_control {
        // `AirControl` (FixedUpdate): Lerp(v, dir * jumpForward, jumpTimePassed * airControlPower).
        a.air_time += dt;
        let c = inp.clamp_length_max(m.air_control_input_clamp);
        let mut target = (fwd * c.y + right * c.x) * m.jump_forward * a.hooks.speed;
        if let Some((_, _, v)) = a.hooks.push {
            target += Vec3::new(v.x, 0.0, v.y);
        }
        // A knockback cuts the air control to a fifth (`vThirdPersonMotor.cs:662`).
        let k = if a.knockback > 0.0 { 0.2 } else { 1.0 };
        let power = mods.air_control.unwrap_or(m.air_control_power);
        vh = vh.lerp(
            Vec2::new(target.x, target.z),
            (a.air_time * power * k).min(1.0),
        );
    }

    let ground_before = ground_distance(a, cfg, solids);
    let mut vy = a.vel.y;
    if a.dive != Dive::None && !a.grounded {
        // `AirControl` writes the dive's velocity; the engine's gravity step comes after it.
        let v = dive_velocity(a, input, cfg);
        (vh, vy) = (Vec2::new(v.x, v.z), v.y + cfg.player.time.gravity_y * dt);
    } else if a.jump_ticks > 0 {
        // `ControlJumpBehaviour`: vertical velocity held at jumpHeight while the counter runs.
        a.jump_ticks -= 1;
        vy = a.hooks.jump_speed.unwrap_or(m.jump_height);
    } else if a.grounded {
        vy = 0.0;
    } else {
        let near =
            ground_before.is_some_and(|g| g > m.fall_stop_distance && g < m.ground_min_distance);
        let extra = if m.enable_extra_gravity {
            m.extra_gravity
                * if near {
                    m.extra_gravity_near_ground_mult
                } else {
                    1.0
                }
        } else {
            0.0
        };
        let g = if mods.use_gravity {
            cfg.player.time.gravity_y
        } else {
            0.0
        };
        vy += (g + extra) * mods.gravity * dt;
    }
    a.vel = Vec3::new(vh.x, vy, vh.y);
    if let Some(v) = mods.velocity {
        a.vel = v;
        a.jump_ticks = 0;
        if v.y > 0.0 {
            a.grounded = false;
        }
    }

    if mods.collide {
        let before = (a.pos, a.vel);
        sweep(a, cfg, solids, bodies);
        // A `WorldSetup`'s step height (Task 26): only walking, not jumping.
        if let Some(h) = cfg
            .step_height
            .filter(|_| was_grounded && a.jump_ticks == 0)
        {
            step_up(a, before, h, cfg, solids, bodies);
        }
    } else {
        a.pos += a.vel * dt;
    }
    // `PlayerBoundaries`, box modes: the body is held inside the map's box, before the ground
    // check, as the original's frames (3 per 20 Hz physics step) test the clamped position.
    // Above and below the box is `World::boundaries`.
    if cfg.mode.is_box_mode {
        let b = cfg.map.bounds;
        a.pos.x = a.pos.x.clamp(b.min.x, b.max.x);
        a.pos.z = a.pos.z.clamp(b.min.z, b.max.z);
    }
    if !mods.collide {
        a.grounded = false;
        return None;
    }
    if mods.god {
        // `HandleFalling` still runs (`PlayerController.cs:839-851`): a diver below the glide height glides.
        if matches!(a.dive, Dive::Diving { .. })
            && cfg.map.glide_height.is_some_and(|h| a.pos.y <= h)
        {
            a.dive = Dive::Gliding;
            events.push(SimEvent::DiveChanged {
                player: a.id,
                dive: Dive::Gliding,
            });
        }
        return None;
    }

    // Ground check with the original's hysteresis (`CheckGround`, `player.md` §3.2): grounded at
    // <= `_fallStopDistance`; once grounded, stays so until the gap reaches `groundMinDistance`
    // (`groundMaxDistance` when moving fast), and here the feet snap down onto the ground.
    let gap = if a.jump_ticks > 0 {
        None
    } else {
        ground_distance(a, cfg, solids)
    };
    let fast = vh.length_squared() > 1.0;
    let keep = if fast {
        m.ground_max_distance
    } else {
        m.ground_min_distance
    };
    // A grounded body pushed up a ramp keeps an upward residual velocity; it stays grounded. A body
    // resting on a turned box keeps a float-error residue of its push-out (~1e-6 m/s up): not a rise.
    a.grounded = match gap {
        Some(g)
            if (g <= m.fall_stop_distance && (a.vel.y <= 1e-4 || was_grounded))
                || (was_grounded && g < keep) =>
        {
            a.pos.y -= g;
            true
        }
        _ => false,
    };
    if a.grounded {
        a.vel.y = 0.0;
    }
    // `CheckGround`: landing ends the dive (`SetDiveState(false)`); `HandleFalling`: a diver below
    // `Map._glideStartingHeight` glides.
    match a.dive {
        Dive::None => {}
        _ if a.grounded => {
            a.dive = Dive::None;
            a.fast_dive = false;
            events.push(SimEvent::DiveChanged {
                player: a.id,
                dive: Dive::None,
            });
        }
        Dive::Diving { .. } if cfg.map.glide_height.is_some_and(|h| a.pos.y <= h) => {
            a.dive = Dive::Gliding;
            events.push(SimEvent::DiveChanged {
                player: a.id,
                dive: Dive::Gliding,
            });
        }
        _ => {}
    }

    // `HandleFalling` records Y on the first airborne step (also after a spawn in mid-air). A dive
    // clears it (`OnDiveStateChanged`) and it is not taken again before the landing: no fall damage.
    if !a.grounded && a.dive == Dive::None && (was_grounded || a.fall_start_y.is_none()) {
        a.fall_start_y = Some(start_y);
    }
    if !was_grounded && a.grounded {
        let drop = a.fall_start_y.take().map_or(0.0, |y| y - a.pos.y);
        events.push(SimEvent::Landed { player: a.id, drop });
        return Some(drop);
    }
    None
}

/// The velocity `vThirdPersonMotor.AirControl` writes while diving or gliding (strafing, `isStrafing`):
/// the strafe input (`speed` +0.5 sprinting above 0.5, `StrafeMovement`) times the speed multiplier and the
/// dive's (`ControlSpeed`), clamped to 1.5, never backwards while diving, times `jumpForward` and again the
/// dive's multiplier. Diving falls at `lerp(min, max, strength)`, the strength easing (`_divingStrengthControl`)
/// towards the camera's pitch between `_divingMin/MaxCameraAngle` while moving forward (0 otherwise); gliding
/// eases (`_divingToGlidingEaseSpeed`) towards `-_glidingMaxVerticalVelocity`, then the caps.
/// `isAutoFastDiving` (`FastDiveToggle`, action 36) sets the strength's target to 1 whatever the input and
/// camera (`vThirdPersonMotor.cs:639-652`).
fn dive_velocity(a: &mut Avatar, input: &PlayerInput, cfg: &Config) -> Vec3 {
    let (d, m, dt) = (&cfg.player.dive, &cfg.player.movement, cfg.dt);
    let gliding = a.dive == Dive::Gliding;
    let mult = if gliding {
        d.glide_horizontal_speed_multiplier
    } else {
        d.horizontal_speed_multiplier
    };
    let mut speed = input.move_y.clamp(-1.0, 1.0);
    if speed > 0.5 {
        speed += 0.5;
    }
    let dir = input.move_x.clamp(-1.0, 1.0);
    let mut v =
        (Vec2::new(dir, speed) * a.speed_mult * mult).clamp_length_max(m.air_control_input_clamp);
    if !gliding && v.y < 0.0 {
        v.y = 0.0;
    }
    let (fwd, right) = a.basis();
    let h = (fwd * v.y + right * v.x) * m.jump_forward * mult;
    match a.dive {
        Dive::Diving { strength } => {
            let angle = (-a.pitch.to_degrees()).clamp(d.min_camera_angle, d.max_camera_angle);
            let want = if a.fast_dive {
                1.0
            } else if v.y > 0.0 {
                (angle - d.min_camera_angle) / (d.max_camera_angle - d.min_camera_angle)
            } else {
                0.0
            };
            let strength = strength + (want - strength) * (dt * d.strength_control).min(1.0);
            a.dive = Dive::Diving { strength };
            let fall = d.min_vertical_velocity
                + (d.max_vertical_velocity - d.min_vertical_velocity) * strength;
            Vec3::new(h.x, -fall.min(d.max_vertical_velocity), h.z)
        }
        _ => {
            let to = Vec3::new(h.x, -d.glide_max_vertical_velocity, h.z);
            let v = a.vel.lerp(to, (d.dive_to_glide_ease_speed * dt).min(1.0));
            Vec3::new(v.x, v.y.max(-d.glide_max_vertical_velocity), v.z)
        }
    }
}

/// Moves by `vel * dt` in sub-steps no longer than half the capsule radius, pushing out of every
/// solid after each one and removing the velocity into the contact (slide).
fn sweep(a: &mut Avatar, cfg: &Config, solids: &[&Solid], bodies: &[Solid]) {
    let (spheres, r) = body_spheres(cfg, a.crouched);
    let dist = a.vel.length() * cfg.dt;
    // shortcut: at most 64 sub-steps (77 m/s; falls are cut off at the map bounds), raise it if
    // anything moves faster
    let n = ((dist / (r * 0.5)).ceil() as usize).clamp(1, 64);
    let h = cfg.dt / n as f32;
    for _ in 0..n {
        a.pos += a.vel * h;
        for _ in 0..4 {
            let mut hit = false;
            for s in spheres {
                for b in solids.iter().copied().chain(bodies) {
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

/// Steps onto a ledge up to `h` high (Task 26; 1v1.LOL has none): when the move from `pos`
/// with `vel` was held back, the same move lifted by `h` and then put down again onto walkable ground
/// is taken instead, if it gets further.
fn step_up(
    a: &mut Avatar,
    (pos, vel): (Vec3, Vec3),
    h: f32,
    cfg: &Config,
    solids: &[&Solid],
    bodies: &[Solid],
) {
    let want = Vec2::new(vel.x, vel.z) * cfg.dt;
    let gain = |p: Vec3| Vec2::new(p.x - pos.x, p.z - pos.z).dot(want);
    let plain = gain(a.pos);
    if want.length_squared() < 1e-8 || plain >= want.length_squared() * 0.99 {
        return;
    }
    let walked = (a.pos, a.vel);
    a.pos = pos + Vec3::Y * h;
    a.vel = Vec3::new(vel.x, 0.0, vel.z);
    sweep(a, cfg, solids, bodies);
    let moved = a.vel;
    a.vel = Vec3::new(0.0, -h / cfg.dt, 0.0);
    sweep(a, cfg, solids, bodies);
    if gain(a.pos) > plain + 1e-4 && ground_distance(a, cfg, solids).is_some() {
        a.vel = Vec3::new(moved.x, 0.0, moved.z);
    } else {
        (a.pos, a.vel) = walked;
    }
}

/// Gap between the capsule bottom and walkable ground below it, up to the largest grounded
/// threshold (`groundMaxDistance`); `None` if nothing is that close. The original sphere-casts
/// down from the capsule (`CheckGround`); here the bottom sphere is lowered and bisected.
pub fn ground_distance(a: &Avatar, cfg: &Config, solids: &[&Solid]) -> Option<f32> {
    let m = &cfg.player.movement;
    let walkable = crate::math::cos(m.slope_limit.to_radians());
    let (spheres, r) = body_spheres(cfg, a.crouched);
    let bottom = a.pos + spheres[0];
    // Only surfaces below the unlowered sphere count as ground, so a probe sinking through a
    // thin collider keeps seeing it as ground.
    let mut below = Vec::new();
    for s in solids {
        s.ground_parts(bottom, walkable, &mut below);
    }
    let touches = |d: f32| {
        below.iter().any(|b| {
            b.sphere_contact(bottom - Vec3::Y * d, r)
                .is_some_and(|(_, depth)| depth > 1e-5)
        })
    };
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
