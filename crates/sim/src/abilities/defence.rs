//! Defence family of abilities (Task 16, `docs/port/abilities.md` "Defence (B3)"): Barrier Shockwave (Sentinel) +
//! Protective Armor, Royal Decree (Caesar) + City Of Gold, Snowball (Frosty) + Frosty Recovery.
//!
//! The constructs (the barrier, the soldiers, the snowballs) are `IDamageable`s that weapons hit and blasts reach
//! (`abilities::construct_solids`, `Target::Construct`). The soldiers' javelins and Frosty Recovery's ice chunks are
//! this family's own projectiles (`ProjectileManager.SpawnAbilityProjectileRemotely`); an ice chunk leaves a pickup
//! (`FrostyRecoveryPickup`, "Frosty Goo"). Everything lives in [`State`] (hashed, snapshotted). What the original
//! waits for (`WaitAndExecute`, `WaitForSeconds`) counts in ticks; what it sums per frame counts in seconds of `dt`.
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use rusty1v1_data::combat::{ExplosionData, ExplosionVfxType};

use super::{AbilityEvent, Class, Reapply, Status, StatusKind};
use crate::collide::{Obb, Solid};
use crate::event::{DamageCause, SimEvent, Target};
use crate::input::PlayerInput;
use crate::player::{AvatarKind, Mods};
use crate::world::{ticks, EntityId, Hasher, World};

// Prefab values (`EXP/GameObject/*.prefab`).
/// `BarrierShockwave.prefab`: the barrier's two trigger `BoxCollider`s, (size, centre) in its own space (z: the aim).
const BARRIER_BOXES: [(Vec3, Vec3); 2] = [
    (Vec3::new(6.5, 3.0, 0.1), Vec3::ZERO),
    (Vec3::new(6.0, 2.5, 0.1), Vec3::new(0.0, 0.0, -0.2)),
];
/// `PlayerIK.AimPosition` of the owner: a fixed point this far along the camera's forward, no ray cast
/// (`_camTransform.position + _camTransform.forward * 100f`, `DEC/PlayerIK.cs:130`).
const AIM_DISTANCE: f32 = 100.0;
/// `RoyalDecree.prefab` `_mainCollider`: a capsule of radius 0.5 and height 2 standing on the soldier's feet.
pub const SOLDIER_RADIUS: f32 = 0.5;
pub const SOLDIER_HEIGHT: f32 = 2.0;
/// `Grenade_throw with event.anim` (the soldier's `_fireAnimation`, 0.933 s): `OnFireAnimationEvent` at 0.209 s of
/// the clip, played at `FireSpeed` = `max(0.933 * FirePerSecond / 2, 1)` (`RoyalDecreeSoldier.cs:425`).
const THROW_EVENT: f32 = 0.209_270_82;
const FIRE_CLIP: f32 = 0.933_333_4;
/// Where the javelin leaves the soldier's raised hand, from its centre: (forward, up) metres (inferred: the
/// `Javelin` bone's place is not in the data; kept clear of the soldier's own capsule).
const JAVELIN_FROM: (f32, f32) = (0.75, 0.6);
/// `JavelinProjectile.prefab` / `FrostyRecoveryProjectile.prefab` `_projectileSize`.
const SHOT_SIZE: f32 = 0.2;
/// `Snowball.prefab`: `SphereCollider` radius 0.5 (times the scale), `Rigidbody` mass 1 with gravity,
/// `_collisionGracePeriod` 0.2 s.
pub const BALL_RADIUS: f32 = 0.5;
const BALL_MASS: f32 = 1.0;
const BALL_GRACE: f32 = 0.2;
/// `FrostyRecoveryPickup.prefab`: taken on touch (`_pickUpOnTouch`) after `_pickupDelay` 0.5 s; its detection sphere
/// has radius 0.6, 0.5 m above its root.
const GOO_DELAY: f32 = 0.5;
const GOO_RADIUS: f32 = 0.6;
const GOO_CENTRE: f32 = 0.5;

/// This family's state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// The next id of a construct, shot or pickup.
    pub next: u32,
    pub barriers: Vec<Barrier>,
    pub soldiers: Vec<Soldier>,
    pub snowballs: Vec<Snowball>,
    pub shots: Vec<Shot>,
    pub goo: Vec<Goo>,
    /// Protective Armor holders: `PlayerController.TimeSinceInCombat` (the smaller of `TimeSinceAttacked` and
    /// `TimeSinceDamaged`), seconds.
    pub calm: BTreeMap<EntityId, f32>,
    /// Frosty Recovery holders: `FrostyRecoveryBehaviour._currentCooldown`, seconds.
    pub recovery: BTreeMap<EntityId, f32>,
}

/// `BarrierShockwaveBehaviour`: the barrier in front of its owner while it is up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Barrier {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    /// Its centre and the way it faces (the owner's aim).
    pub pos: Vec3,
    pub dir: Vec3,
    /// `_damageSoaked`, `_hitCount`.
    pub soaked: i32,
    pub hits: u32,
    /// The tick the barrier drops and the shockwave goes off (`Duration` after it went up).
    pub blast_at: u64,
}

/// `RoyalDecreeSoldier`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Soldier {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    /// Feet, and the way it faces (`PlayerInput` yaw convention).
    pub pos: Vec3,
    pub yaw: f32,
    /// `_hp`, `_maxHP`.
    pub hp: f32,
    pub max_hp: f32,
    /// `_constructionProgress`, 0..1.
    pub progress: f32,
    /// `_isGettingUp` ends at this tick (`ConstructionCompleteDelay` after the construction); `None` while building.
    pub up_at: Option<u64>,
    /// `_target`.
    pub target: Option<EntityId>,
    /// `_isFireOnCooldown` until this tick.
    pub reload_until: u64,
    /// The fire animation's `OnFireAnimationEvent` at this tick.
    pub throw_at: Option<u64>,
    /// `_isEmoting` until this tick.
    pub emote_until: u64,
    /// `IsDead`: the death animation ends (and the soldier goes) at this tick.
    pub dead_until: Option<u64>,
    /// The tick it was summoned: its first `Update` is the next one.
    pub born: u64,
}

/// `SnowballBehaviour`: the ball its owner rides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snowball {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub slot: u8,
    /// Centre, velocity, `_prevPosition`.
    pub pos: Vec3,
    pub vel: Vec3,
    pub prev: Vec3,
    /// `transform.localScale.x`: the sphere's radius is `0.5 * scale`.
    pub scale: f32,
    pub hp: f32,
    /// `_canExplode` from this tick (`_collisionGracePeriod`).
    pub armed_at: u64,
}

/// What a [`Shot`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShotKind {
    /// A soldier's javelin (`JavelinProjectileData`, a `DamagingProjectile`).
    Javelin,
    /// Frosty Recovery's ice chunk (`FrostyRecoveryProjectile`).
    Ice,
}

/// An ability projectile: `Projectile.GetPositionByTime` from `start` with `vel` and `GravityScale` `gravity`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub id: u32,
    pub kind: ShotKind,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub start: Vec3,
    pub vel: Vec3,
    pub gravity: f32,
    pub pos: Vec3,
    /// Ticks flown.
    pub age: u32,
}

/// `FrostyRecoveryPickup` ("Frosty Goo"): heals its dropper, enemies can take it away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goo {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub pos: Vec3,
    /// Takeable from this tick (`_pickupDelay`); gone at `until` (`Duration`).
    pub ready_at: u64,
    pub until: u64,
}

impl State {
    fn take_id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.next as u64);
        for b in &self.barriers {
            h.u64(b.id as u64);
            h.u64(b.owner as u64);
            h.u64(b.ability as u64);
            h.u64(b.level as u64);
            h.vec3(b.pos);
            h.vec3(b.dir);
            h.u64(b.soaked as u64);
            h.u64(b.hits as u64);
            h.u64(b.blast_at);
        }
        for s in &self.soldiers {
            h.u64(s.id as u64);
            h.u64(s.owner as u64);
            h.u64(s.ability as u64);
            h.u64(s.level as u64);
            h.vec3(s.pos);
            h.f32(s.yaw);
            h.f32(s.hp);
            h.f32(s.max_hp);
            h.f32(s.progress);
            h.u64(s.up_at.unwrap_or(u64::MAX));
            h.u64(s.target.map_or(u64::MAX, |t| t as u64));
            h.u64(s.reload_until);
            h.u64(s.throw_at.unwrap_or(u64::MAX));
            h.u64(s.emote_until);
            h.u64(s.dead_until.unwrap_or(u64::MAX));
            h.u64(s.born);
        }
        for b in &self.snowballs {
            h.u64(b.id as u64);
            h.u64(b.owner as u64);
            h.u64(b.ability as u64);
            h.u64(b.level as u64);
            h.u64(b.slot as u64);
            h.vec3(b.pos);
            h.vec3(b.vel);
            h.vec3(b.prev);
            h.f32(b.scale);
            h.f32(b.hp);
            h.u64(b.armed_at);
        }
        for s in &self.shots {
            h.u64(s.id as u64);
            h.u64(s.kind as u64);
            h.u64(s.owner as u64);
            h.u64(s.ability as u64);
            h.u64(s.level as u64);
            h.vec3(s.start);
            h.vec3(s.vel);
            h.f32(s.gravity);
            h.vec3(s.pos);
            h.u64(s.age as u64);
        }
        for g in &self.goo {
            h.u64(g.id as u64);
            h.u64(g.owner as u64);
            h.u64(g.ability as u64);
            h.u64(g.level as u64);
            h.vec3(g.pos);
            h.u64(g.ready_at);
            h.u64(g.until);
        }
        for (p, t) in &self.calm {
            h.u64(*p as u64);
            h.f32(*t);
        }
        for (p, t) in &self.recovery {
            h.u64(*p as u64);
            h.f32(*t);
        }
    }
}

/// This family's moments for the client (effects, sounds, animations): `AbilityEvent::Defence`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// The barrier went up (`ToggleBarrier(true)`, `AppearSound`; the owner's `BarrierAppear` trigger).
    BarrierUp { id: u32 },
    /// The barrier soaked a hit (`BarrierShockwaveHitRPC`: `AbsorbSound` pitched `1 + hits * 0.05`, `_hitVFXPrefab`).
    Absorbed {
        id: u32,
        point: Vec3,
        damage: i32,
        hits: u32,
    },
    /// The barrier dropped and the shockwave went off (`BlastSound`, `_blastVFX`).
    Shockwave { id: u32, pos: Vec3, dir: Vec3 },
    /// A soldier was summoned (`SummonSound`, the owner's summon trigger, `_spawnVFX`, `_constructionSFX`).
    Summoned { id: u32, pos: Vec3 },
    /// Its construction finished (the javelin appears, the rim outline).
    Built { id: u32 },
    /// The soldier's `Fire` trigger.
    Fire { id: u32 },
    /// A javelin left its hand (`_attackSFX`).
    Javelin { id: u32, shot: u32 },
    /// The soldier's `Emote` trigger.
    Emote { id: u32 },
    /// A soldier took damage (`RoyalDecreeTakeHitRPC`, its health bar).
    SoldierHit { id: u32, damage: i32 },
    /// A soldier fell (`DestroyRoyalDecreeRPC`: `_destroyVFX`, `_destructionSFX`, `Dead` trigger, dissolve).
    SoldierDied { id: u32 },
    /// The player became a snowball (`_appearSound`, the rolling sound, the camera).
    Rolling { id: u32 },
    /// The snowball took damage (`SnowballTakeHitRPC`).
    SnowballHit { id: u32, damage: i32 },
    /// The snowball burst (`CollideSnowballRPC`: `_explodeSound`; the blast itself is a `SimEvent::Exploded`).
    Crashed { id: u32, pos: Vec3, radius: f32 },
    /// Frosty Recovery threw an ice chunk (`ActivationSFX`, `ActivationVFX`).
    Ice { shot: u32 },
    /// A shot landed or ran out (`pos`: where it landed).
    ShotGone { shot: u32, pos: Option<Vec3> },
    /// Frosty Goo lies at `pos`.
    Goo { id: u32, pos: Vec3 },
    /// `by` took the goo (`heal`: what its dropper got back).
    GooTaken { id: u32, by: EntityId, heal: i32 },
    /// The goo timed out or its dropper died.
    GooGone { id: u32 },
}

fn st(w: &World) -> Option<&State> {
    w.abilities.as_ref().map(|a| &a.defence)
}

fn st_mut(w: &mut World) -> Option<&mut State> {
    w.abilities.as_mut().map(|a| &mut a.defence)
}

fn val(w: &World, a: u16, level: u8, key: &str) -> f32 {
    w.cfg.abilities.abilities[a as usize].value(level, key)
}

fn konst(w: &World, a: u16, key: &str) -> f32 {
    w.cfg.abilities.abilities[a as usize].constant(key)
}

fn ev(events: &mut Vec<SimEvent>, player: EntityId, e: Event) {
    super::push(events, player, AbilityEvent::Defence(e));
}

/// `CameraManager.SetActiveZoomInfo(settings)` for the player's camera: the ability's `prefix` settings (`Distance`,
/// `RightOffset`, `FieldOfView`, `ZoomDuration`), or `None`: back to the default (`ResetActiveZoomInfo`).
fn camera(w: &mut World, p: EntityId, ability: u16, prefix: Option<&str>) {
    let c = w.cfg.player.camera.clone();
    let (zoom, duration) = match prefix {
        Some(k) => (
            crate::camera::Zoom {
                distance: konst(w, ability, &format!("{k}.Distance")),
                right_offset: konst(w, ability, &format!("{k}.RightOffset")),
                fov_deg: konst(w, ability, &format!("{k}.FieldOfView")),
            },
            konst(w, ability, &format!("{k}.ZoomDuration")),
        ),
        None => (crate::camera::Zoom::default_of(&c), c.zoom_out_duration),
    };
    if let Some(a) = w.avatars.get_mut(p as usize) {
        a.aim.zoom_to(zoom, duration);
    }
}

/// `PlayerController.CenterPosition`.
fn centre(w: &World, p: EntityId) -> Vec3 {
    crate::ball::center(w, p)
}

fn alive(w: &World, p: EntityId) -> bool {
    w.avatars.get(p as usize).is_some_and(|a| a.alive)
}

/// `!player.IsOnMyTeam(owner)` (`IsOnMyTeam` is true for oneself).
fn enemy(w: &World, a: EntityId, owner: EntityId) -> bool {
    a != owner && !super::teammates(w, a, owner)
}

/// A `PlayerController` (players and bots; not the training dummies).
fn is_controller(w: &World, p: EntityId) -> bool {
    w.avatars
        .get(p as usize)
        .is_some_and(|a| a.kind == AvatarKind::Human)
}

/// `Quaternion.LookRotation(dir, Vector3.up)`: local z along `dir`, x level.
fn look_rotation(dir: Vec3) -> Quat {
    let z = dir.normalize_or(Vec3::NEG_Z);
    let x = Vec3::Y.cross(z).try_normalize().unwrap_or(Vec3::X);
    Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
}

/// `Vector3.Angle`, degrees (0 when either is zero).
fn angle_deg(a: Vec3, b: Vec3) -> f32 {
    let den = (a.length_squared() * b.length_squared()).sqrt();
    if den < 1e-15 {
        return 0.0;
    }
    libm::acosf((a.dot(b) / den).clamp(-1.0, 1.0)).to_degrees()
}

/// The first point of `a`..`b` where `touch` reports a contact (sampled every `r / 2`, refined by bisection, like
/// `projectile::sweep`); `touch` returns the touched surface point.
fn first_touch(a: Vec3, b: Vec3, r: f32, touch: impl Fn(Vec3) -> Option<Vec3>) -> Option<Vec3> {
    let n = ((a.distance(b) / (r * 0.5)).ceil() as usize).clamp(1, 4096);
    let mut prev = 0.0f32;
    for k in 1..=n {
        let f = k as f32 / n as f32;
        if touch(a.lerp(b, f)).is_some() {
            let (mut l, mut h) = (prev, f);
            for _ in 0..12 {
                let m = (l + h) / 2.0;
                if touch(a.lerp(b, m)).is_some() {
                    h = m;
                } else {
                    l = m;
                }
            }
            return touch(a.lerp(b, h));
        }
        prev = f;
    }
    None
}

/// Map geometry (not the props) and every build collider a sphere at `c` touches: the push-outs.
fn terrain_contacts(w: &World, c: Vec3, r: f32, builds_all: bool) -> Vec<(Vec3, f32)> {
    let near = |(lo, hi): (Vec3, Vec3)| {
        (c - Vec3::splat(r)).cmple(hi).all() && (c + Vec3::splat(r)).cmpge(lo).all()
    };
    let mut out = Vec::new();
    for s in w.cfg.static_solids.iter().filter(|s| near(s.aabb())) {
        if w.solid_target(s) == Target::World {
            out.extend(s.sphere_contact(c, r));
        }
    }
    for (_, shape) in w.piece_shapes().filter(|(_, s)| near(s.aabb)) {
        for s in shape.solids.iter().filter(|s| builds_all || s.blocks_shots) {
            out.extend(s.solid.sphere_contact(c, r));
        }
    }
    out
}

// ---------------------------------------------------------------- the core's hooks

/// `ActiveAbility.CanBePerformed` of this family's classes (none overrides it).
pub(crate) fn can_perform(_w: &World, _id: EntityId, _class: Class) -> bool {
    true
}

/// `ActiveAbility.Perform`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn perform(
    w: &mut World,
    id: EntityId,
    slot: usize,
    class: Class,
    _def: &rusty1v1_data::combat::AbilityDef,
    level: u8,
    events: &mut Vec<SimEvent>,
) {
    let Some(ability) = super::kit(w, id).and_then(|k| k.slots[slot].ability) else {
        return;
    };
    match class {
        Class::BarrierShockwave => barrier_up(w, id, ability, level, events),
        Class::RoyalDecree => summon(w, id, ability, level, events),
        Class::Snowball => roll(w, id, slot, ability, level, events),
        _ => {}
    }
}

/// `ICancelableAbility.Cancel`: the Snowball bursts (`CancelSnowball`).
pub(crate) fn cancel(
    w: &mut World,
    id: EntityId,
    _slot: usize,
    class: Class,
    events: &mut Vec<SimEvent>,
) {
    if class != Class::Snowball {
        return;
    }
    let ids: Vec<u32> = st(w).map_or(Vec::new(), |s| {
        s.snowballs
            .iter()
            .filter(|b| b.owner == id)
            .map(|b| b.id)
            .collect()
    });
    for b in ids {
        crash(w, b, events);
    }
}

/// Before anyone moves: the passives' clocks, the snowballs roll, the soldiers act, the shots fly, the goo is
/// taken, a barrier's time runs out.
pub(crate) fn before(w: &mut World, cmd: &mut [Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    if st(w).is_none() {
        return;
    }
    passives(w, events);
    let balls: Vec<u32> = st(w).map_or(Vec::new(), |s| s.snowballs.iter().map(|b| b.id).collect());
    for b in balls {
        roll_step(w, b, cmd, events);
    }
    soldiers_step(w, cmd, events);
    shots_step(w, events);
    goo_step(w, events);
    let tick = w.tick;
    let due: Vec<u32> = st(w).map_or(Vec::new(), |s| {
        s.barriers
            .iter()
            .filter(|b| tick >= b.blast_at)
            .map(|b| b.id)
            .collect()
    });
    for b in due {
        shockwave(w, b, events);
    }
}

/// After the step's moves and shots: deaths, downs and dives end the owners' constructs; shots reset the
/// out-of-combat clock; the barriers follow their owners; the snowball riders stay in their balls.
pub(crate) fn after_step(w: &mut World, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let _ = cmd;
    if st(w).is_none_or(|s| {
        s.barriers.is_empty()
            && s.soldiers.is_empty()
            && s.snowballs.is_empty()
            && s.calm.is_empty()
    }) {
        return;
    }
    let mut ended: Vec<EntityId> = Vec::new();
    let mut fired: Vec<(EntityId, u8)> = Vec::new();
    let mut round_over = false;
    for e in events.iter() {
        match e {
            // `PlayerDied` / `PlayerDowned` / `DiveStateChanged(true)`.
            SimEvent::Killed { victim, .. } | SimEvent::Downed { victim, .. } => {
                ended.push(*victim)
            }
            SimEvent::DiveChanged { player, dive } if *dive != crate::player::Dive::None => {
                ended.push(*player)
            }
            SimEvent::ShotFired { player, slot, .. } => fired.push((*player, *slot)),
            SimEvent::RoundEnded { .. } => round_over = true,
            _ => {}
        }
    }
    for p in ended {
        let (balls, men) = owned(w, p);
        for b in balls {
            crash(w, b, events);
        }
        for s in men {
            soldier_dies(w, s, events);
        }
    }
    // `ClashModeManager.RoundOver`: every soldier falls.
    if round_over && w.clash.is_some() {
        let men: Vec<u32> = st(w).map_or(Vec::new(), |s| s.soldiers.iter().map(|s| s.id).collect());
        for s in men {
            soldier_dies(w, s, events);
        }
    }
    // `FireWeaponRemote`: `TimeSinceAttacked = 0`, not for consumables or restorative weapons.
    for (p, slot) in fired {
        let attack = w
            .avatars
            .get(p as usize)
            .and_then(|a| a.weapons.get(slot as usize))
            .is_some_and(|wp| {
                let d = &w.cfg.kit[wp.def];
                !d.is_consumable && !crate::combat::level(d).damage.is_restorative
            });
        if attack {
            if let Some(c) = st_mut(w).and_then(|s| s.calm.get_mut(&p)) {
                *c = 0.0;
            }
        }
    }
    // `HandleBarrierMovement` (each frame).
    let ids: Vec<(u32, EntityId)> = st(w).map_or(Vec::new(), |s| {
        s.barriers.iter().map(|b| (b.id, b.owner)).collect()
    });
    for (b, owner) in ids {
        let place = barrier_place(w, owner, b);
        if let Some(x) = st_mut(w).and_then(|s| s.barriers.iter_mut().find(|x| x.id == b)) {
            (x.pos, x.dir) = place;
        }
    }
    let balls: Vec<(Vec3, EntityId)> = st(w).map_or(Vec::new(), |s| {
        s.snowballs.iter().map(|b| (b.pos, b.owner)).collect()
    });
    for (pos, owner) in balls {
        glue(w, owner, pos);
    }
}

/// The player's movement changes this step: a snowball's rider does not move himself
/// (`OverridePlayerMovement`, no gravity); the ball carries him.
pub(crate) fn mods(w: &World, id: EntityId, m: &mut Mods) {
    if st(w).is_some_and(|s| s.snowballs.iter().any(|b| b.owner == id)) {
        m.velocity = Some(Vec3::ZERO);
    }
}

/// `IDamageModifier` bonus: none in this family.
pub(crate) fn damage_bonus(
    _w: &World,
    _attacker: EntityId,
    _victim: EntityId,
    _point: Vec3,
    _d: f32,
) -> f32 {
    0.0
}

/// `victim` took `lost` from `attacker`: `TimeSinceDamaged = 0` (a player's damage) and Protective Armor's linger
/// (`ProtectiveArmorStatus.OnDamageTaken`); Frosty Recovery throws an ice chunk (`FrostyRecoveryBehaviour.OnDamageTaken`).
pub(crate) fn on_damaged(
    w: &mut World,
    victim: EntityId,
    attacker: Option<EntityId>,
    _cause: DamageCause,
    _lost: i32,
    events: &mut Vec<SimEvent>,
) {
    // `damageData.DamagerId.HasValue` and a known player.
    let Some(a) = attacker.filter(|&a| (a as usize) < w.avatars.len()) else {
        return;
    };
    let Some(kit) = super::kit(w, victim) else {
        return;
    };
    let level = kit.level;
    let Some(p) = kit.passive else { return };
    match super::class_of(w, p) {
        Some(Class::ProtectiveArmor) => {
            if let Some(c) = st_mut(w).and_then(|s| s.calm.get_mut(&victim)) {
                *c = 0.0;
            }
            let linger = val(w, p, level, "StatusData.LingerDuration");
            if let Some(s) = super::kit_mut(w, victim).and_then(|k| {
                k.statuses
                    .iter_mut()
                    .find(|s| s.kind == StatusKind::Defence && s.ability == p)
            }) {
                // `_isDisappearing`: one linger, then `RemoveStatusEffect`.
                if s.remaining.is_none() {
                    s.remaining = Some(linger);
                }
            }
        }
        Some(Class::FrostyRecovery) if super::passive(w, victim).is_some() => {
            // `_currentCooldown > 0` or the damage was one's own (`value.IsMine()`): nothing.
            let ready = st(w).is_none_or(|s| s.recovery.get(&victim).is_none_or(|&c| c <= 0.0));
            if a == victim || !ready || !alive(w, victim) {
                return;
            }
            let cd = val(w, p, level, "Cooldown");
            if let Some(s) = st_mut(w) {
                s.recovery.insert(victim, cd);
            }
            throw_ice(w, victim, p, level, events);
        }
        _ => {}
    }
}

/// The player respawned or died. A respawn is a new controller: nothing of this family stays. A death disables
/// the controller (`OnPlayerDisabled`): the barrier goes without a blast and the goo despawns; the snowball and the
/// soldiers end in [`after_step`] (`OnPlayerDied`), which has the events their endings need.
pub(crate) fn forget(w: &mut World, id: EntityId) {
    let respawn = alive(w, id);
    let Some(s) = st_mut(w) else { return };
    s.barriers.retain(|b| b.owner != id);
    s.goo.retain(|g| g.owner != id);
    if respawn {
        s.snowballs.retain(|b| b.owner != id);
        s.soldiers.retain(|x| x.owner != id);
        s.calm.remove(&id);
        s.recovery.remove(&id);
    }
}

// ---------------------------------------------------------------- constructs as targets

/// See `abilities::construct_solids`.
pub(crate) fn construct_solids(w: &World, shooter: Option<EntityId>) -> Vec<(u32, Solid)> {
    let Some(st) = st(w) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for b in &st.barriers {
        // `HasHitBarrier`: the owner ignores it, his teammates have it on `PlayerNoCollision`.
        if shooter.is_some_and(|s| !enemy(w, s, b.owner)) {
            continue;
        }
        out.extend(barrier_boxes(b).map(|o| (b.id, Solid::Box(o))));
    }
    let living = st.soldiers.iter().filter(|s| s.dead_until.is_none());
    out.extend(living.map(|s| s.id).zip(body_solids(w)));
    for b in &st.snowballs {
        out.push((
            b.id,
            Solid::Capsule {
                a: b.pos,
                b: b.pos,
                r: BALL_RADIUS * b.scale,
            },
        ));
    }
    out
}

/// The living soldiers' capsules, which block every player's movement, the owner's too: `RoyalDecree.prefab` is a
/// non-kinematic `Rigidbody` (mass 999, `m_Constraints` 122: x, z and every rotation frozen) with a solid
/// `CapsuleCollider` (r 0.5, h 2) on layer 8 `Player`, which the physics matrix (`DynamicsManager.asset`
/// `m_LayerCollisionMatrix`) makes collide with `OurPlayer` (the local player, `PlayerController.cs:431`) and
/// `BotPlayer` (`:426`); `DestroyRoyalDecreeRPC` turns the collider off (`RoyalDecreeSoldier.cs:300`). Another
/// client's player (layer `Player`) passes through on that client, but each body is moved by its own client.
pub(crate) fn body_solids(w: &World) -> Vec<Solid> {
    let Some(st) = st(w) else {
        return Vec::new();
    };
    st.soldiers
        .iter()
        .filter(|s| s.dead_until.is_none())
        .map(|s| Solid::Capsule {
            a: s.pos + Vec3::Y * SOLDIER_RADIUS,
            b: s.pos + Vec3::Y * (SOLDIER_HEIGHT - SOLDIER_RADIUS),
            r: SOLDIER_RADIUS,
        })
        .collect()
}

/// A construct's `CenterPosition`.
pub(crate) fn construct_centre(w: &World, id: u32) -> Option<Vec3> {
    let s = st(w)?;
    s.barriers
        .iter()
        .find(|b| b.id == id)
        .map(|b| b.pos)
        .or_else(|| {
            s.soldiers
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.pos + Vec3::Y * SOLDIER_HEIGHT * 0.5)
        })
        .or_else(|| s.snowballs.iter().find(|b| b.id == id).map(|b| b.pos))
}

/// The constructs' `TakeDamage` RPCs: only an enemy player's damage counts (`!player.IsOnMyTeam(_owner)`).
pub(crate) fn hit_construct(
    w: &mut World,
    attacker: Option<EntityId>,
    id: u32,
    damage: i32,
    point: Vec3,
    events: &mut Vec<SimEvent>,
) {
    let Some(st) = st(w) else { return };
    let owner = st
        .barriers
        .iter()
        .find(|b| b.id == id)
        .map(|b| b.owner)
        .or_else(|| st.soldiers.iter().find(|s| s.id == id).map(|s| s.owner))
        .or_else(|| st.snowballs.iter().find(|b| b.id == id).map(|b| b.owner));
    let Some(owner) = owner else { return };
    if !attacker.is_some_and(|a| (a as usize) < w.avatars.len() && enemy(w, a, owner)) {
        return;
    }
    let st = st_mut(w).expect("checked above");
    if let Some(b) = st.barriers.iter_mut().find(|b| b.id == id) {
        // `BarrierShockwaveHitRPC`.
        b.hits += 1;
        b.soaked += damage;
        let hits = b.hits;
        ev(
            events,
            owner,
            Event::Absorbed {
                id,
                point,
                damage,
                hits,
            },
        );
    } else if let Some(s) = st.soldiers.iter_mut().find(|s| s.id == id) {
        // `RoyalDecreeTakeHitRPC`: dies below 0 (not at 0).
        if s.dead_until.is_some() {
            return;
        }
        s.hp -= damage as f32;
        let dead = s.hp < 0.0;
        ev(events, owner, Event::SoldierHit { id, damage });
        if dead {
            soldier_dies(w, id, events);
        }
    } else if let Some(b) = st.snowballs.iter_mut().find(|b| b.id == id) {
        // `SnowballTakeHitRPC`.
        b.hp -= damage as f32;
        let burst = b.hp < 0.0;
        ev(events, owner, Event::SnowballHit { id, damage });
        if burst {
            crash(w, id, events);
        }
    }
}

/// See `abilities::blast_blocked`: an up barrier between them, unless the blast's source is a teammate of its
/// owner (`PlayerNoCollision` on his client).
pub(crate) fn blast_blocked(w: &World, source: Option<EntityId>, from: Vec3, to: Vec3) -> bool {
    let Some(st) = st(w) else { return false };
    let d = to - from;
    let len = d.length();
    if len < 1e-4 {
        return false;
    }
    st.barriers
        .iter()
        .filter(|b| !source.is_some_and(|s| super::teammates(w, s, b.owner)))
        .any(|b| {
            barrier_boxes(b)
                .iter()
                .any(|o| o.ray(from, d / len, len).is_some())
        })
}

// ---------------------------------------------------------------- Barrier Shockwave + Protective Armor

/// The barrier's colliders where it stands.
fn barrier_boxes(b: &Barrier) -> [Obb; 2] {
    let rot = look_rotation(b.dir);
    BARRIER_BOXES.map(|(size, c)| Obb::new(b.pos + rot * c, size * 0.5, rot))
}

/// `HandleBarrierMovement`: `BarrierDistance` towards the aim from the owner's centre, `BarrierHeightOffset` up,
/// facing the aim.
fn barrier_place(w: &World, owner: EntityId, barrier: u32) -> (Vec3, Vec3) {
    let ability = st(w)
        .and_then(|s| s.barriers.iter().find(|b| b.id == barrier))
        .map(|b| b.ability);
    let (dist, up) = ability.map_or((0.0, 0.0), |a| {
        (
            konst(w, a, "BarrierDistance"),
            konst(w, a, "BarrierHeightOffset"),
        )
    });
    let c = centre(w, owner);
    let look = w.avatars[owner as usize].look_dir();
    let dir = w.camera(owner).map_or(look, |cam| {
        (cam.position + cam.forward * AIM_DISTANCE - c).normalize_or(look)
    });
    (c + dir * dist + Vec3::Y * up, dir)
}

/// `BarrierShockwaveAbility.Perform` → `BarrierShockwaveBehaviour.PerformAbility`: a `ChannelDuration` channel
/// without the `PowerUp` animation, the barrier up for `Duration`.
fn barrier_up(w: &mut World, id: EntityId, ability: u16, level: u8, events: &mut Vec<SimEvent>) {
    super::channel(w, id, konst(w, ability, "ChannelDuration"), false);
    let blast_at = w.tick + ticks(val(w, ability, level, "Duration"), w.cfg.dt) as u64;
    let st = st_mut(w).expect("a champion has ability state");
    let bid = st.take_id();
    st.barriers.push(Barrier {
        id: bid,
        owner: id,
        ability,
        level,
        pos: Vec3::ZERO,
        dir: Vec3::NEG_Z,
        soaked: 0,
        hits: 0,
        blast_at,
    });
    let (pos, dir) = barrier_place(w, id, bid);
    if let Some(b) = st_mut(w).and_then(|s| s.barriers.last_mut()) {
        (b.pos, b.dir) = (pos, dir);
    }
    camera(w, id, ability, Some("ZoomSettings"));
    ev(events, id, Event::BarrierUp { id: bid });
}

/// The barrier drops (`ToggleBarrier(false)`) and `CalculateHits`: an `OverlapBox` of `ShockwaveWidth` x
/// `ShockwaveHeight` x `ShockwaveRange` ahead of the owner's centre, turned like the barrier; every enemy player
/// in it takes `round(soaked * DamageSoakedMultiplier)` + the ability damage of `BaseDamagePercent` % and is
/// knocked `forward * KnockbackForce + up * KnockbackUpForce`.
fn shockwave(w: &mut World, bid: u32, events: &mut Vec<SimEvent>) {
    let Some(idx) = st(w).and_then(|s| s.barriers.iter().position(|b| b.id == bid)) else {
        return;
    };
    let b = st_mut(w).expect("found above").barriers.remove(idx);
    let (a, level, owner) = (b.ability, b.level, b.owner);
    let range = val(w, a, level, "ShockwaveRange");
    let size = Vec3::new(
        val(w, a, level, "ShockwaveWidth"),
        val(w, a, level, "ShockwaveHeight"),
        range,
    );
    let rot = look_rotation(b.dir);
    let forward = rot * Vec3::Z;
    let area = Obb::new(centre(w, owner) + forward * (range / 2.0), size * 0.5, rot);
    camera(w, owner, a, None);
    ev(
        events,
        owner,
        Event::Shockwave {
            id: bid,
            pos: b.pos,
            dir: forward,
        },
    );
    if !alive(w, owner) {
        return;
    }
    // `hitInfo.Damage = Mathf.RoundToInt(_damageSoaked * DamageSoakedMultiplier)` (banker's rounding).
    let flat = (b.soaked as f32 * val(w, a, level, "DamageSoakedMultiplier")).round_ties_even();
    let mult = val(w, a, level, "BaseDamagePercent") * 0.01;
    let force = forward * konst(w, a, "KnockbackForce") + Vec3::Y * konst(w, a, "KnockbackUpForce");
    let victims: Vec<EntityId> = w
        .avatars
        .iter()
        .filter(|v| {
            v.alive && v.kind == AvatarKind::Human && enemy(w, v.id, owner) && {
                let ((hc, hr), (ba, bb, br)) = v.hitboxes(&w.cfg);
                area.closest_point(hc).distance(hc) <= hr || box_touches_capsule(&area, ba, bb, br)
            }
        })
        .map(|v| v.id)
        .collect();
    for v in victims {
        super::hit_player(w, owner, v, a, mult, flat, events);
        if alive(w, v) {
            crate::projectile::knockback(w, v, force);
        }
    }
}

/// Does the capsule `a`-`b` of radius `r` reach into the box? (The distance along the segment is convex.)
fn box_touches_capsule(o: &Obb, a: Vec3, b: Vec3, r: f32) -> bool {
    let dist = |t: f32| {
        let p = a.lerp(b, t);
        p.distance(o.closest_point(p))
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if dist(m1) < dist(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    dist((lo + hi) / 2.0).min(dist(0.0)).min(dist(1.0)) <= r
}

/// The passives' clocks (`Update`): Protective Armor comes on after `TimeOutOfCombatUntilTrigger` s out of combat
/// (`ProtectiveArmorBehaviour.Update`), goes when it may not trigger (`CanBeTriggered = false`); Frosty Recovery's
/// cooldown runs down.
fn passives(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let kits: Vec<(EntityId, Option<u16>, u8)> = w.abilities.as_ref().map_or(Vec::new(), |s| {
        s.kits
            .iter()
            .map(|(&id, k)| (id, k.passive, k.level))
            .collect()
    });
    for (id, p, level) in kits {
        let Some(p) = p else { continue };
        if !alive(w, id) {
            continue;
        }
        let on = super::passive(w, id).is_some();
        match super::class_of(w, p) {
            Some(Class::ProtectiveArmor) => {
                let calm = st_mut(w).map_or(0.0, |s| {
                    let c = s.calm.entry(id).or_insert(0.0);
                    *c += dt;
                    *c
                });
                let has = super::kit(w, id).is_some_and(|k| {
                    k.statuses
                        .iter()
                        .any(|s| s.kind == StatusKind::Defence && s.ability == p)
                });
                if !on {
                    if has {
                        super::remove_status(w, id, StatusKind::Defence, p, events);
                    }
                } else if !has && calm > val(w, p, level, "TimeOutOfCombatUntilTrigger") {
                    let pct = val(w, p, level, "StatusData.DamageReductionPercentage");
                    let status = Status {
                        kind: StatusKind::Defence,
                        ability: p,
                        source: Some(id),
                        remaining: None,
                        stacks: 1,
                        amount: 1.0 - pct * 0.01,
                        timer: 0.0,
                    };
                    super::add_status(w, id, status, Reapply::CancelApplication, events);
                    super::push(events, id, AbilityEvent::Passive { player: id });
                }
            }
            Some(Class::FrostyRecovery) => {
                if let Some(c) = st_mut(w).and_then(|s| s.recovery.get_mut(&id)) {
                    if *c > 0.0 {
                        *c -= dt;
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- Royal Decree + City Of Gold

/// City Of Gold: `PlayerBuildingManager.HPMultiplier` = `1 + BonusHPPercentage / 100` for the owner's builds
/// (`CityOfGoldPassive.Initialize`; `SetCanBeTriggered` does nothing, so it holds with the ball too). 1 otherwise.
pub(crate) fn build_hp_mult(w: &World, id: EntityId) -> f32 {
    let Some(k) = super::kit(w, id) else {
        return 1.0;
    };
    match k.passive {
        Some(p) if super::class_of(w, p) == Some(Class::CityOfGold) => {
            1.0 + val(w, p, k.level, "BonusHPPercentage") * 0.01
        }
        _ => 1.0,
    }
}

/// `RoyalDecreeBehaviour.Perform`: a `ChannelTime` channel; the soldier `SpawnDistance` ahead of the feet, or
/// where a ray from the centre that way meets the ground layers, facing back at the owner. Its rigidbody falls:
/// here it stands on what is under that point (inferred).
fn summon(w: &mut World, id: EntityId, ability: u16, level: u8, events: &mut Vec<SimEvent>) {
    super::channel(w, id, konst(w, ability, "ChannelTime"), false);
    let a = &w.avatars[id as usize];
    let (fwd, _) = a.basis();
    let (feet, yaw, max_health) = (a.pos, a.view().0, a.max_health);
    let reach = konst(w, ability, "SpawnDistance");
    let c = centre(w, id);
    let mut pos = feet + fwd * reach;
    if let Some(t) = w.solid_ray(c, fwd, reach) {
        pos = c + fwd * t;
    }
    let from = pos + Vec3::Y * (SOLDIER_HEIGHT * 0.5);
    if let Some(t) = w.solid_ray(from, Vec3::NEG_Y, 200.0) {
        pos.y = from.y - t;
    }
    let max_hp = max_health as f32 * val(w, ability, level, "HPMult");
    let tick = w.tick;
    let cap = val(w, ability, level, "MaxCapacity") as usize;
    let st = st_mut(w).expect("a champion has ability state");
    let sid = st.take_id();
    st.soldiers.push(Soldier {
        id: sid,
        owner: id,
        ability,
        level,
        pos,
        yaw: yaw + std::f32::consts::PI,
        hp: 0.0,
        max_hp,
        progress: 0.0,
        up_at: None,
        target: None,
        reload_until: 0,
        throw_at: None,
        emote_until: 0,
        dead_until: None,
        born: tick,
    });
    ev(events, id, Event::Summoned { id: sid, pos });
    // `ExistingSoldiers.Count > MaxCapacity`: the oldest goes.
    let mine: Vec<u32> = st
        .soldiers
        .iter()
        .filter(|s| s.owner == id && s.dead_until.is_none())
        .map(|s| s.id)
        .collect();
    if mine.len() > cap {
        soldier_dies(w, mine[0], events);
    }
}

/// `DestroyRoyalDecreeRPC`: the soldier stops (collider off) and dissolves over `DeathAnimationTime`.
fn soldier_dies(w: &mut World, sid: u32, events: &mut Vec<SimEvent>) {
    let (tick, dt) = (w.tick, w.cfg.dt);
    let Some(st) = st(w) else { return };
    let Some(s) = st.soldiers.iter().find(|s| s.id == sid) else {
        return;
    };
    if s.dead_until.is_some() {
        return;
    }
    let until = tick + ticks(konst(w, s.ability, "DeathAnimationTime"), dt) as u64;
    let owner = s.owner;
    let s = st_mut(w)
        .and_then(|st| st.soldiers.iter_mut().find(|s| s.id == sid))
        .expect("found above");
    s.dead_until = Some(until);
    s.target = None;
    ev(events, owner, Event::SoldierDied { id: sid });
}

/// Every soldier's `Update` (and its pending waits): construction, getting up, emoting, finding and following a
/// target, throwing.
fn soldiers_step(w: &mut World, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let (tick, dt) = (w.tick, w.cfg.dt);
    let ids: Vec<u32> = st(w).map_or(Vec::new(), |s| s.soldiers.iter().map(|s| s.id).collect());
    for sid in ids {
        let Some(mut s) = st(w).and_then(|st| st.soldiers.iter().find(|s| s.id == sid).cloned())
        else {
            continue;
        };
        let (a, level) = (s.ability, s.level);
        if s.born == tick {
            continue;
        }
        if let Some(until) = s.dead_until {
            if tick >= until {
                if let Some(st) = st_mut(w) {
                    st.soldiers.retain(|x| x.id != sid);
                }
            }
            continue;
        }
        let c = s.pos + Vec3::Y * SOLDIER_HEIGHT * 0.5;
        let radius = val(w, a, level, "DetectionRadius");
        let in_range = |w: &World, p: EntityId| centre(w, p).distance_squared(c) <= radius * radius;
        let targetable = |w: &World, p: EntityId| {
            alive(w, p) && is_controller(w, p) && !super::has_status(w, p, StatusKind::Invisible)
        };
        // `OnFireAnimationEvent`: the javelin leaves towards the target's centre.
        if s.throw_at.is_some_and(|t| tick >= t) {
            s.throw_at = None;
            if let Some(t) = s.target.filter(|&t| targetable(w, t)) {
                let fwd = crate::camera::axes(s.yaw, 0.0).0;
                let from = c + fwd * JAVELIN_FROM.0 + Vec3::Y * JAVELIN_FROM.1;
                let dir = (centre(w, t) - from).normalize_or(fwd);
                let speed = konst(w, a, "JavelinProjectileData.Speed");
                let gravity = konst(w, a, "JavelinProjectileData.GravityScale");
                let st = st_mut(w).expect("listed above");
                let shot = st.take_id();
                st.shots.push(Shot {
                    id: shot,
                    kind: ShotKind::Javelin,
                    owner: s.owner,
                    ability: a,
                    level,
                    start: from,
                    vel: dir * speed,
                    gravity,
                    pos: from,
                    age: 0,
                });
                ev(events, s.owner, Event::Javelin { id: sid, shot });
            }
        }
        // `OnEmotePressed` → `CanSoldierEmote`.
        let pressed = cmd
            .get(s.owner as usize)
            .copied()
            .flatten()
            .is_some_and(|i| i.emote.is_some());
        let emoting = tick < s.emote_until;
        if pressed
            && !emoting
            && s.progress >= 1.0
            && s.target.is_none()
            && alive(w, s.owner)
            && centre(w, s.owner).distance_squared(c) <= konst(w, a, "EmoteRange").powi(2)
        {
            s.emote_until = tick + ticks(konst(w, a, "EmoteTime"), dt) as u64;
            ev(events, s.owner, Event::Emote { id: sid });
        }
        let turn = |s: &mut Soldier, to: Vec3, rate: f32| {
            let d = Vec3::new(to.x - s.pos.x, 0.0, to.z - s.pos.z);
            if d != Vec3::ZERO {
                let want = crate::camera::angles(d).0;
                let mut diff = (want - s.yaw) % std::f32::consts::TAU;
                if diff > std::f32::consts::PI {
                    diff -= std::f32::consts::TAU;
                } else if diff < -std::f32::consts::PI {
                    diff += std::f32::consts::TAU;
                }
                // `Quaternion.Lerp(rotation, target, deltaTime * RotationSpeed)` (clamped at 1).
                s.yaw += diff * rate.min(1.0);
            }
        };
        let rate = dt * konst(w, a, "RotationSpeed");
        if s.progress < 1.0 {
            // `HandleConstruction`: progress and health grow by `dt / TimeToConstruct`.
            let step = dt / val(w, a, level, "TimeToConstruct");
            s.progress += step;
            s.hp = (s.hp + s.max_hp * step).min(s.max_hp);
            if s.progress >= 1.0 {
                s.up_at = Some(tick + ticks(konst(w, a, "ConstructionCompleteDelay"), dt) as u64);
                ev(events, s.owner, Event::Built { id: sid });
            }
        } else if s.up_at.is_some_and(|t| tick < t) || tick < s.emote_until {
            // `_isGettingUp` / `_isEmoting`: the emote turns it to its owner.
            if tick < s.emote_until && alive(w, s.owner) {
                let to = w.avatars[s.owner as usize].pos;
                turn(&mut s, to, rate);
            }
        } else if s.target.is_none() {
            // `FindTarget`: every enemy in range in sight, the last one wins.
            for v in 0..w.avatars.len() as EntityId {
                if targetable(w, v) && enemy(w, v, s.owner) && in_range(w, v) {
                    let to = centre(w, v) - c;
                    let len = to.length();
                    if len < 1e-4 || w.solid_ray(c, to / len, len).is_none() {
                        s.target = Some(v);
                    }
                }
            }
        } else if s
            .target
            .is_some_and(|t| !targetable(w, t) || !in_range(w, t))
        {
            // `ShouldStopFollowingTarget`.
            s.target = None;
        } else if let Some(t) = s.target {
            let to = w.avatars[t as usize].pos;
            turn(&mut s, to, rate);
            // `CanFireAtTarget`: off cooldown and in the field of view (`BotUtils.IsPlayerInFieldOfView`).
            let tc = centre(w, t);
            let flat = Vec3::new(tc.x, c.y, tc.z) - c;
            let fwd = crate::camera::axes(s.yaw, 0.0).0;
            let seen = w.avatars[t as usize].pos.distance(s.pos) <= radius
                && angle_deg(flat, fwd) <= konst(w, a, "HorizontalAngleToFireAtTarget") / 2.0
                && angle_deg(flat, tc - c) <= konst(w, a, "VerticalAngleToFireAtTarget") / 2.0;
            if tick >= s.reload_until && seen {
                // `FireAtTarget`: the `Fire` trigger, `_isFireOnCooldown` for `1 / FirePerSecond`.
                let fps = val(w, a, level, "FirePerSecond");
                let speed = (FIRE_CLIP * fps / 2.0).max(1.0);
                s.reload_until = tick + ticks(1.0 / fps, dt) as u64;
                s.throw_at = Some(tick + ticks(THROW_EVENT / speed, dt) as u64);
                ev(events, s.owner, Event::Fire { id: sid });
            }
        }
        if let Some(x) = st_mut(w).and_then(|st| st.soldiers.iter_mut().find(|x| x.id == sid)) {
            *x = s;
        }
    }
}

// ---------------------------------------------------------------- Snowball

/// `SnowballAbility.Perform`: movement overridden, gravity off, `IsChannellingAbility` until the ball bursts; the
/// ball at the player's centre with `InitializeSize`, `SnowballHPMult x MaxHealth` health.
fn roll(
    w: &mut World,
    id: EntityId,
    slot: usize,
    ability: u16,
    level: u8,
    events: &mut Vec<SimEvent>,
) {
    let c = centre(w, id);
    let hp = w.avatars[id as usize].max_health as f32 * val(w, ability, level, "SnowballHPMult");
    let scale = val(w, ability, level, "InitializeSize");
    let armed_at = w.tick + ticks(BALL_GRACE, w.cfg.dt) as u64;
    if let Some(k) = super::kit_mut(w, id) {
        k.channel_held = true;
    }
    // `ResetValues`: aiming stops (`SetWeaponZoom(isManual: true)`); `InitializeCamera`.
    let cam = w.cfg.player.camera.clone();
    w.avatars[id as usize].aim.stop(&cam, cam.zoom_out_duration);
    camera(w, id, ability, Some("CameraSettings"));
    let st = st_mut(w).expect("a champion has ability state");
    let bid = st.take_id();
    st.snowballs.push(Snowball {
        id: bid,
        owner: id,
        ability,
        level,
        slot: slot as u8,
        pos: c,
        vel: Vec3::ZERO,
        prev: c,
        scale,
        hp,
        armed_at,
    });
    ev(events, id, Event::Rolling { id: bid });
}

/// The rider's feet follow the ball's centre (`LateUpdate`).
fn glue(w: &mut World, owner: EntityId, pos: Vec3) {
    if !alive(w, owner) {
        return;
    }
    let half = w.cfg.player.body.capsule.height * 0.5;
    let a = &mut w.avatars[owner as usize];
    a.pos = pos - Vec3::Y * half;
    a.vel = Vec3::ZERO;
}

/// One `FixedUpdate` of a ball: Ability1 again bursts it (`HandleInputs`); `MoveRigidbody` (the velocity lerps
/// towards the input times `MovementForce` by `fixedDeltaTime`), `GrowInSize`, then the rigidbody's step: gravity,
/// the move, the push out of what it hits. An impulse of `ForceForCrash` or more, or touching another player,
/// bursts it (`OnCollisionEnter`).
fn roll_step(w: &mut World, bid: u32, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let Some(mut b) = st(w).and_then(|s| s.snowballs.iter().find(|b| b.id == bid).cloned()) else {
        return;
    };
    if !alive(w, b.owner) {
        return;
    }
    let input = cmd.get(b.owner as usize).copied().flatten();
    if input.is_some_and(|i| i.ability == Some(0)) && crash(w, bid, events) {
        return;
    }
    let (a, level, dt) = (b.ability, b.level, w.cfg.dt);
    let (fwd, right) = w.avatars[b.owner as usize].basis();
    let mut inp = input.map_or(Vec2::ZERO, |i| Vec2::new(i.move_x, i.move_y));
    if inp.length() > 1.0 {
        inp = inp.normalize();
    }
    let target = (right * inp.x + fwd * inp.y) * val(w, a, level, "MovementForce");
    b.vel = b.vel.lerp(target, dt);
    let max = val(w, a, level, "MaxSize");
    if b.scale < max && b.vel.length_squared() >= konst(w, a, "SpeedToGrowThreshold") {
        let d = Vec3::new(b.pos.x - b.prev.x, 0.0, b.pos.z - b.prev.z).length_squared();
        if d != 0.0 {
            let k = val(w, a, level, "SizeIncreasePerDistance");
            b.scale = (b.scale + d * k * k).min(max);
        }
    }
    b.prev = b.pos;
    b.vel.y -= crate::items::GRAVITY * dt;
    b.pos += b.vel * dt;
    let r = BALL_RADIUS * b.scale;
    let crash_force = konst(w, a, "ForceForCrash");
    let mut burst = false;
    for _ in 0..4 {
        let contacts = terrain_contacts(w, b.pos, r, true);
        if contacts.is_empty() {
            break;
        }
        for (n, depth) in contacts {
            b.pos += n * depth;
            let vn = b.vel.dot(n);
            if vn < 0.0 {
                burst |= -vn * BALL_MASS >= crash_force;
                b.vel -= n * vn;
            }
        }
    }
    // `IsCollisionWithOtherPlayer`: another player's body (tagged `Player`: enemies, their soldiers and balls).
    let touches = w.avatars.iter().any(|v| {
        let (_, (ba, bb, br)) = v.hitboxes(&w.cfg);
        v.alive
            && v.kind == AvatarKind::Human
            && enemy(w, v.id, b.owner)
            && crate::collide::Solid::Capsule {
                a: ba,
                b: bb,
                r: br,
            }
            .sphere_contact(b.pos, r)
            .is_some()
    }) || construct_solids(w, None).iter().any(|(id, s)| {
        *id != bid
            && construct_owner(w, *id).is_some_and(|o| enemy(w, o, b.owner))
            && !st(w).is_some_and(|st| st.barriers.iter().any(|x| x.id == *id))
            && s.sphere_contact(b.pos, r).is_some()
    });
    // `TrySnapToPlayerPosition`.
    let oc = centre(w, b.owner);
    if b.pos.distance_squared(oc) >= konst(w, a, "SnapPositionDistance").powi(2) {
        b.pos = oc;
    }
    if let Some(x) = st_mut(w).and_then(|s| s.snowballs.iter_mut().find(|x| x.id == bid)) {
        *x = b.clone();
    }
    glue(w, b.owner, b.pos);
    if burst || touches {
        crash(w, bid, events);
    }
}

fn construct_owner(w: &World, id: u32) -> Option<EntityId> {
    let s = st(w)?;
    s.barriers
        .iter()
        .find(|b| b.id == id)
        .map(|b| b.owner)
        .or_else(|| s.soldiers.iter().find(|x| x.id == id).map(|x| x.owner))
        .or_else(|| s.snowballs.iter().find(|b| b.id == id).map(|b| b.owner))
}

/// `CollideSnowballRPC` (not before `_canExplode`): the rider is himself again, the blast (radius `scale x
/// ExplosionRadiusMult`, the ability damage multiplier lerped from `ExplosionMinDamageMult` to
/// `ExplosionMaxDamageMult` by the size, `ExplosionDamageToBuildings`), the rider thrown up by `ExplosionUpForce`,
/// then the ball goes (`OnDisable`: `ApplyCooldown` + `DeactivateAbility`). Returns whether it burst.
fn crash(w: &mut World, bid: u32, events: &mut Vec<SimEvent>) -> bool {
    let Some(idx) = st(w).and_then(|s| s.snowballs.iter().position(|b| b.id == bid)) else {
        return false;
    };
    if w.tick < st(w).expect("found above").snowballs[idx].armed_at {
        return false;
    }
    let b = st_mut(w).expect("found above").snowballs.remove(idx);
    let (a, level, owner) = (b.ability, b.level, b.owner);
    if let Some(k) = super::kit_mut(w, owner) {
        k.channel_held = false;
    }
    let (lo, hi) = (
        val(w, a, level, "InitializeSize"),
        val(w, a, level, "MaxSize"),
    );
    let t = if hi != lo {
        ((b.scale - lo) / (hi - lo)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (min, max) = (
        val(w, a, level, "ExplosionMinDamageMult"),
        val(w, a, level, "ExplosionMaxDamageMult"),
    );
    let data = ExplosionData {
        radius: b.scale * val(w, a, level, "ExplosionRadiusMult"),
        force: val(w, a, level, "ExplosionForce"),
        up_force: val(w, a, level, "ExplosionUpForce"),
        damage_to_players: min + (max - min) * t,
        damage_to_buildings: val(w, a, level, "ExplosionDamageToBuildings"),
        damage_fall_off: 0.0,
        is_percentage_damage: false,
        is_source_immune_to_force: false,
        vfx_type: ExplosionVfxType::Snowball,
    };
    camera(w, owner, a, None);
    ev(
        events,
        owner,
        Event::Crashed {
            id: bid,
            pos: b.pos,
            radius: data.radius,
        },
    );
    super::explode(w, owner, a, b.pos, &data, events);
    if alive(w, owner) {
        crate::projectile::knockback(w, owner, Vec3::Y * data.up_force);
    }
    super::finish(w, owner, b.slot as usize, events);
    true
}

// ---------------------------------------------------------------- Frosty Recovery and the shots

/// `FrostyRecoveryBehaviour.OnDamageTaken`: an ice chunk from the centre with `Random.insideUnitSphere` made level,
/// normalised and scaled by `SidewaysForce`, plus `UpForce` up (the world's generator draws the direction).
fn throw_ice(w: &mut World, id: EntityId, p: u16, level: u8, events: &mut Vec<SimEvent>) {
    let (s, c) = crate::math::sin_cos(w.rng.next_f32() * std::f32::consts::TAU);
    let vel =
        Vec3::new(c, 0.0, s) * konst(w, p, "SidewaysForce") + Vec3::Y * konst(w, p, "UpForce");
    let from = centre(w, id);
    let gravity = konst(w, p, "ProjectileData.GravityScale");
    let st = st_mut(w).expect("a champion has ability state");
    let shot = st.take_id();
    st.shots.push(Shot {
        id: shot,
        kind: ShotKind::Ice,
        owner: id,
        ability: p,
        level,
        start: from,
        vel,
        gravity,
        pos: from,
        age: 0,
    });
    ev(events, id, Event::Ice { shot });
}

/// `Projectile.GetPositionByTime` (speed and acceleration are in `vel`; `GravityScale` pulls down).
fn shot_at(s: &Shot, t: f32) -> Vec3 {
    s.start + s.vel * t + Vec3::NEG_Y * (0.5 * s.gravity * t * t)
}

/// The shots fly (`Projectile.Update`): past `Lifetime` they go; a javelin hits what `projectile::sweep` finds
/// (`DamagingProjectile`: the ability damage of `DamageMultiplier`); an ice chunk stops on map geometry or a build
/// (its `_collisionLayers`) and leaves Frosty Goo there (`FrostyRecoveryProjectile.HandleCollisionEnter`).
fn shots_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let ids: Vec<u32> = st(w).map_or(Vec::new(), |s| s.shots.iter().map(|s| s.id).collect());
    for id in ids {
        let Some(mut s) = st(w).and_then(|st| st.shots.iter().find(|x| x.id == id).cloned()) else {
            continue;
        };
        s.age += 1;
        let t = s.age as f32 * dt;
        let key = match s.kind {
            ShotKind::Javelin => "JavelinProjectileData.Lifetime",
            ShotKind::Ice => "ProjectileData.Lifetime",
        };
        let gone = |w: &mut World| {
            if let Some(st) = st_mut(w) {
                st.shots.retain(|x| x.id != id);
            }
        };
        if t > konst(w, s.ability, key) {
            gone(w);
            ev(
                events,
                s.owner,
                Event::ShotGone {
                    shot: id,
                    pos: None,
                },
            );
            continue;
        }
        let to = shot_at(&s, t);
        match s.kind {
            ShotKind::Javelin => {
                if let Some(hit) = crate::projectile::sweep(w, s.owner, s.pos, to, SHOT_SIZE, true)
                {
                    gone(w);
                    ev(
                        events,
                        s.owner,
                        Event::ShotGone {
                            shot: id,
                            pos: Some(hit.point),
                        },
                    );
                    javelin_hit(w, &s, hit.target, hit.point, events);
                    continue;
                }
            }
            ShotKind::Ice => {
                let land = first_touch(s.pos, to, SHOT_SIZE, |c| {
                    terrain_contacts(w, c, SHOT_SIZE, false)
                        .first()
                        .map(|&(n, depth)| c - n * (SHOT_SIZE - depth))
                });
                if let Some(point) = land {
                    gone(w);
                    ev(
                        events,
                        s.owner,
                        Event::ShotGone {
                            shot: id,
                            pos: Some(point),
                        },
                    );
                    drop_goo(w, &s, point, events);
                    continue;
                }
            }
        }
        s.pos = to;
        if let Some(x) = st_mut(w).and_then(|st| st.shots.iter_mut().find(|x| x.id == id)) {
            *x = s;
        }
    }
}

/// `DamagingProjectile.HandleCollisionEnter` with an ability: `ProcessHitDamage(ability, DamageMultiplier)`.
fn javelin_hit(w: &mut World, s: &Shot, target: Target, point: Vec3, events: &mut Vec<SimEvent>) {
    let mult = val(w, s.ability, s.level, "DamageMultiplier");
    let flat = || {
        let d = super::ability_damage(w, s.owner, mult) * super::offence_mult(w, s.owner);
        d as i32
    };
    match target {
        Target::Avatar(v) => {
            super::hit_player(w, s.owner, v, s.ability, mult, 0.0, events);
        }
        Target::Piece(pid) => {
            let d = flat();
            super::hit_piece(w, s.owner, pid, d, events);
        }
        Target::Construct(c) => {
            let d = flat();
            hit_construct(w, Some(s.owner), c, d, point, events);
        }
        // A Shadow Clone decoy: any hit dissipates it (`HitShadowCloneRPC`).
        Target::Decoy(d) => super::mobility::dissipate(w, d, events),
        // Map geometry; props are not on the javelin's layers (it stops there, inferred).
        Target::World | Target::Prop(_) => {}
    }
}

/// `PickupableManager.CreateFrostyPickup` at the landing point; its physics body comes to rest on what is under it
/// (inferred, like `items.rs`).
fn drop_goo(w: &mut World, s: &Shot, point: Vec3, events: &mut Vec<SimEvent>) {
    let mut pos = point;
    if let Some(t) = w.solid_ray(point + Vec3::Y * 0.05, Vec3::NEG_Y, 200.0) {
        pos.y = point.y + 0.05 - t;
    }
    let (tick, dt) = (w.tick, w.cfg.dt);
    let ready_at = tick + ticks(GOO_DELAY, dt) as u64;
    let until = tick + ticks(val(w, s.ability, s.level, "Duration"), dt) as u64;
    let st = st_mut(w).expect("a champion has ability state");
    let id = st.take_id();
    st.goo.push(Goo {
        id,
        owner: s.owner,
        ability: s.ability,
        level: s.level,
        pos,
        ready_at,
        until,
    });
    ev(events, s.owner, Event::Goo { id, pos });
}

/// Frosty Goo: gone after `Duration` (`OnTimeout`); touched after `_pickupDelay` by a living player who is not
/// downed: its dropper heals `ceil(MaxHealth * HealPercentage / 100)` (health, then armour; `HealPlayer`), an enemy
/// takes it for nothing, the dropper's teammates cannot (`CanPickUp`).
fn goo_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let tick = w.tick;
    let ids: Vec<u32> = st(w).map_or(Vec::new(), |s| s.goo.iter().map(|g| g.id).collect());
    for id in ids {
        let Some(g) = st(w).and_then(|s| s.goo.iter().find(|g| g.id == id).cloned()) else {
            continue;
        };
        if tick >= g.until {
            st_mut(w).expect("listed").goo.retain(|x| x.id != id);
            ev(events, g.owner, Event::GooGone { id });
            continue;
        }
        if tick < g.ready_at {
            continue;
        }
        let at = g.pos + Vec3::Y * GOO_CENTRE;
        let by = w.avatars.iter().find(|v| {
            let (_, (ba, bb, br)) = v.hitboxes(&w.cfg);
            v.alive
                && v.kind == AvatarKind::Human
                && v.downed.is_none()
                && (v.id == g.owner || enemy(w, v.id, g.owner))
                && Solid::Capsule {
                    a: ba,
                    b: bb,
                    r: br,
                }
                .sphere_contact(at, GOO_RADIUS)
                .is_some()
        });
        let Some(by) = by.map(|v| v.id) else { continue };
        st_mut(w).expect("listed").goo.retain(|x| x.id != id);
        let mut heal = 0;
        if by == g.owner {
            let pct = val(w, g.ability, g.level, "HealPercentage") * 0.01;
            let a = &mut w.avatars[by as usize];
            heal = (a.max_health as f32 * pct).ceil() as i32;
            let (h0, a0) = (a.health, a.armor);
            a.heal(heal);
            let (health, armor) = (a.health - h0, a.armor - a0);
            events.push(SimEvent::Healed {
                player: by,
                health,
                armor,
            });
        }
        ev(events, g.owner, Event::GooTaken { id, by, heal });
    }
}

/// The snowballs and soldiers of `p`.
fn owned(w: &World, p: EntityId) -> (Vec<u32>, Vec<u32>) {
    st(w).map_or((Vec::new(), Vec::new()), |s| {
        (
            s.snowballs
                .iter()
                .filter(|b| b.owner == p)
                .map(|b| b.id)
                .collect(),
            s.soldiers
                .iter()
                .filter(|x| x.owner == p)
                .map(|x| x.id)
                .collect(),
        )
    })
}
