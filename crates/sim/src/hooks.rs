//! Player hooks (Task 26, `docs/port/external-modes.md`): what an external game mode does to a player beyond
//! the rules of its `modes.ron` row: gravity, speed, launches, flying, swimming in the air, gliding, bounces,
//! pushes, locked inputs, passing through things, switching solid groups. Offline only: a hook is a command the
//! player's own process queues on its local room (`Room::hook`), applied at the start of the next tick; no
//! network message carries one, and the state they leave is not in snapshots ([`Hooks`] is skipped by serde).
//! Units: metres, seconds, +Y up.
use glam::{Vec2, Vec3};

use crate::player::{Avatar, Dive, Mods};
use crate::world::{ticks, EntityId, Hasher, World};
use crate::{GroupId, PlayerInput, SimEvent};

/// One change to a player (or to every player), applied at the start of the next tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerHook {
    /// Times the gravity and the extra gravity (`player.ron`); 1 = normal. Stays until changed.
    GravityScale(f32),
    /// Times the ground and air speed; 1 = normal.
    SpeedScale(f32),
    /// The jump's upward speed (m/s) in place of `player.ron`'s `jump_height` while `Some`.
    JumpSpeed(Option<f32>),
    /// Sets the vertical speed (m/s), keeping the horizontal one; leaves the ground.
    SetVerticalVelocity(f32),
    /// Sets the velocity (m/s); leaves the ground.
    SetVelocity(Vec3),
    Locomotion(Locomotion),
    /// While `Some`: every landing bounces ([`Bounce`]).
    Bounce(Option<Bounce>),
    /// While `Some`: a steady push ([`Push`]).
    Push(Option<Push>),
    /// Inputs ignored while `true`: jump, crouch, moving (`steer`), firing and building (`fire`).
    InputLock {
        jump: bool,
        crouch: bool,
        steer: bool,
        fire: bool,
    },
    /// Seconds without colliding with anything (and never grounded); 0 = colliding again now.
    CollisionOff(f32),
    /// Switches a [`crate::WorldSetup`] group of solids on or off (for every player; the target is ignored).
    SolidGroup(GroupId, bool),
    /// Moves the feet there, at rest and in the air (as `Room::teleport`).
    Teleport(Vec3),
    /// Every hook above back to normal.
    Reset,
}

/// How the body moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locomotion {
    /// The mode's own rules.
    #[default]
    Walk,
    /// The god-mode flight (`World::god_mode`): `player.ron`'s `fly_speed` along the look, up on jump, down on
    /// crouch, no gravity, no landing.
    Fly,
    /// Steering in three dimensions at [`Swim`]'s speed with its easing, gravity times [`PlayerHook::GravityScale`]
    /// (make it small or 0), so the body drifts; it still collides and lands.
    Swim,
    /// The Battle Royale glide (`Dive::Gliding`) whenever in the air.
    Glide,
}

/// [`PlayerHook::Bounce`]: on every landing the vertical speed becomes `up` (m/s) and `up` is multiplied by
/// `decay`; landings within `rearm` seconds of a bounce do nothing; `gravity` multiplies the gravity while it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounce {
    pub up: f32,
    pub decay: f32,
    pub rearm: f32,
    pub gravity: f32,
}

/// [`PlayerHook::Push`]: `acceleration` (m/s²) along `direction` for `secs` seconds. Its horizontal part builds a
/// push speed the walking and the air control are relative to (a moving floor, a wind), which `friction` (1/s)
/// slows on the ground; its vertical part adds to the gravity. The acceleration with the friction is at most
/// `max_acceleration` (m/s²). When it ends the push speed is kept as the body's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Push {
    pub acceleration: f32,
    pub direction: Vec3,
    pub secs: f32,
    pub friction: f32,
    pub max_acceleration: f32,
}

/// [`Locomotion::Swim`]'s tunables (ours: nothing in 1v1.LOL swims), [`crate::WorldSetup::swim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swim {
    /// Top steering speed, m/s.
    pub speed: f32,
    /// How fast the velocity eases towards the steering (1/s).
    pub easing: f32,
}

impl Default for Swim {
    fn default() -> Self {
        Self {
            speed: 4.0,
            easing: 2.0,
        }
    }
}

/// What the hooks left on a player. The default changes nothing and hashes to nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hooks {
    pub gravity: f32,
    pub speed: f32,
    pub jump_speed: Option<f32>,
    pub locomotion: Locomotion,
    /// The bounce, the `up` of the next one, and the ticks before it is armed again.
    pub bounce: Option<(Bounce, f32, u32)>,
    /// The push, its ticks left and the push speed it built (horizontal, m/s).
    pub push: Option<(Push, u32, Vec2)>,
    pub lock: [bool; 4],
    /// Ticks left without collisions.
    pub collision_off: u32,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            gravity: 1.0,
            speed: 1.0,
            jump_speed: None,
            locomotion: Locomotion::Walk,
            bounce: None,
            push: None,
            lock: [false; 4],
            collision_off: 0,
        }
    }
}

impl Hooks {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(0x400C5);
        let mut f = |v: f32| h.f32(v);
        f(self.gravity);
        f(self.speed);
        f(self.jump_speed.unwrap_or(f32::NAN));
        if let Some((b, up, _)) = self.bounce {
            [b.up, b.decay, b.rearm, b.gravity, up]
                .into_iter()
                .for_each(&mut f);
        }
        if let Some((p, _, v)) = self.push {
            let d = p.direction;
            [
                p.acceleration,
                d.x,
                d.y,
                d.z,
                p.secs,
                p.friction,
                p.max_acceleration,
                v.x,
                v.y,
            ]
            .into_iter()
            .for_each(&mut f);
        }
        h.u64(self.locomotion as u64);
        h.u64(u64::from(self.bounce.map_or(u32::MAX, |b| b.2)));
        h.u64(u64::from(self.push.map_or(u32::MAX, |p| p.1)));
        self.lock.iter().for_each(|&l| h.bool(l));
        h.u64(u64::from(self.collision_off));
    }

    /// The tick's command with the locked inputs taken out.
    pub fn mask(&self, i: &PlayerInput) -> PlayerInput {
        let [jump, crouch, steer, fire] = self.lock;
        let mut i = *i;
        if jump {
            i.jump = false;
        }
        if crouch {
            i.crouch = false;
        }
        if steer {
            (i.move_x, i.move_y) = (0.0, 0.0);
        }
        if fire {
            (i.fire, i.place, i.build) = (false, false, None);
        }
        i
    }

    /// Folded into the tick's [`Mods`] (`World::act`).
    pub fn fold(&self, mods: &mut Mods) {
        mods.gravity *= self.gravity;
        mods.speed *= self.speed;
        if let Some((b, ..)) = self.bounce {
            mods.gravity *= b.gravity;
        }
        if self.collision_off > 0 {
            mods.collide = false;
        }
    }
}

impl World {
    /// Applies `hook` to player `to` (every human player when `None`). `Room::hook` calls it at the start of a
    /// tick; nothing else does.
    pub fn hook(&mut self, to: Option<EntityId>, hook: PlayerHook) {
        if let PlayerHook::SolidGroup(g, on) = hook {
            return self.set_solid_group(g, on);
        }
        let dt = self.cfg.dt;
        for a in self.avatars.iter_mut() {
            if to.is_some_and(|id| id != a.id) || a.kind != crate::player::AvatarKind::Human {
                continue;
            }
            apply(a, hook, dt);
        }
    }

    /// Switches a group of [`crate::Config::groups`] on or off: `static_solids` is made again from the groups on.
    pub fn set_solid_group(&mut self, g: GroupId, on: bool) {
        let changed = if on {
            self.solid_groups_off.remove(&g)
        } else {
            self.solid_groups_off.insert(g)
        };
        if changed {
            let off = &self.solid_groups_off;
            let solids = (self.cfg.groups.iter())
                .filter(|(g, _)| !off.contains(g))
                .map(|(_, s)| s.clone())
                .collect::<Vec<_>>();
            self.cfg.static_solids = solids.into();
        }
    }
}

fn apply(a: &mut Avatar, hook: PlayerHook, dt: f32) {
    let h = &mut a.hooks;
    match hook {
        PlayerHook::GravityScale(g) => h.gravity = g,
        PlayerHook::SpeedScale(s) => h.speed = s,
        PlayerHook::JumpSpeed(v) => h.jump_speed = v,
        PlayerHook::SetVerticalVelocity(vy) => launch(a, Vec3::new(a.vel.x, vy, a.vel.z)),
        PlayerHook::SetVelocity(v) => launch(a, v),
        PlayerHook::Locomotion(l) => h.locomotion = l,
        PlayerHook::Bounce(b) => h.bounce = b.map(|b| (b, b.up, 0)),
        PlayerHook::Push(p) => {
            if let Some((_, _, v)) = h.push.take() {
                a.vel += Vec3::new(v.x, 0.0, v.y);
            }
            a.hooks.push = p.map(|p| (p, ticks(p.secs, dt), Vec2::ZERO));
        }
        PlayerHook::InputLock {
            jump,
            crouch,
            steer,
            fire,
        } => h.lock = [jump, crouch, steer, fire],
        PlayerHook::CollisionOff(secs) => h.collision_off = ticks(secs, dt),
        PlayerHook::SolidGroup(..) => {}
        PlayerHook::Teleport(to) => (a.pos, a.vel, a.grounded) = (to, Vec3::ZERO, false),
        PlayerHook::Reset => *h = Hooks::default(),
    }
}

/// A velocity written from outside, as a knockback writes it (`projectile.rs`): off the ground, no jump held.
fn launch(a: &mut Avatar, v: Vec3) {
    (a.vel, a.grounded, a.jump_ticks) = (v, false, 0);
}

/// Before the movement step (`World::act`): the push, the glide, the swim's steering; the timers.
pub(crate) fn before_move(
    a: &mut Avatar,
    input: &PlayerInput,
    w: (&crate::world::Config, f32),
    mods: &mut Mods,
    events: &mut Vec<SimEvent>,
) {
    let (cfg, dt) = w;
    let h = &mut a.hooks;
    h.collision_off = h.collision_off.saturating_sub(1);
    if let Some((_, _, t)) = &mut h.bounce {
        *t = t.saturating_sub(1);
    }
    if let Some((p, t, v)) = &mut h.push {
        let mut acc = p.direction.normalize_or_zero() * p.acceleration;
        if a.grounded {
            acc -= Vec3::new(v.x, 0.0, v.y) * p.friction;
        }
        let acc = acc.clamp_length_max(p.max_acceleration);
        *v += Vec2::new(acc.x, acc.z) * dt;
        // Upwards more than the gravity pulls: off the ground.
        if a.grounded && acc.y + cfg.player.time.gravity_y * h.gravity > 0.0 {
            (a.grounded, a.jump_ticks) = (false, 0);
        }
        a.vel.y += acc.y * dt;
        *t = t.saturating_sub(1);
        if *t == 0 {
            a.vel += Vec3::new(v.x, 0.0, v.y);
            h.push = None;
        }
    }
    match h.locomotion {
        Locomotion::Glide if !a.grounded && a.dive == Dive::None => {
            a.dive = Dive::Gliding;
            events.push(SimEvent::DiveChanged {
                player: a.id,
                dive: Dive::Gliding,
            });
        }
        Locomotion::Swim => {
            let (fwd, right, _) = crate::camera::axes(input.yaw, input.pitch);
            let mut steer = fwd * input.move_y + right * input.move_x;
            steer.y += f32::from(u8::from(input.jump)) - f32::from(u8::from(input.crouch));
            let target = steer.clamp_length_max(1.0) * cfg.swim.speed * h.speed;
            let mut v = a.vel.lerp(target, (cfg.swim.easing * dt).min(1.0));
            v.y += cfg.player.time.gravity_y * h.gravity * dt;
            mods.velocity = Some(v);
        }
        _ => {}
    }
}

/// After the movement step: a landing bounces.
pub(crate) fn landed(a: &mut Avatar, dt: f32) {
    let Some((b, up, t)) = &mut a.hooks.bounce else {
        return;
    };
    if *t > 0 {
        return;
    }
    a.vel.y = *up;
    a.grounded = false;
    *up *= b.decay;
    *t = ticks(b.rearm, dt).max(1);
}
