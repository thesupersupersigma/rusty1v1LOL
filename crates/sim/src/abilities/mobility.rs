//! Mobility family of abilities (Task 16, `docs/port/abilities.md` "Mobility (B1)"): Dash (Quick) + On The Run,
//! Leap (Violet) + Death From Above, Bat Swarm (Fang) + The Thirst, Shadow Clone (Shadow) + Ambush, and the unused
//! Sprint and Slice. `DEC/` = `ignored/decompiled/1v1/`, the abilities in `DEC/Justplay/Gameplay/Abilities/`.
//!
//! The core (`abilities/mod.rs`) calls these hooks; everything this family keeps lives in [`State`] (hashed,
//! snapshotted): per player a [`Player`] (a dash or slice in progress, a flight, the slow fall, the timers of On The
//! Run...) and the Shadow Clone decoys. A press whose direction comes from this tick's input (Dash, Leap, Slice) is
//! performed by the core before the inputs reach this file, so it waits in [`Player::pending`] until [`before`]
//! reads the input, in the same step.
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use rusty1v1_data::building::BuildingType;
use rusty1v1_data::combat::{AbilityDef, ExplosionData};

use super::{Class, Reapply, Status, StatusKind};
use crate::collide::Solid;
use crate::event::{DamageCause, SimEvent};
use crate::input::PlayerInput;
use crate::player::{Avatar, AvatarKind, Mods};
use crate::world::{ticks, EntityId, Hasher, World};

/// This family's state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// Per player, made when first needed and dropped on death and respawn (a new `PlayerController`).
    pub players: BTreeMap<EntityId, Player>,
    /// Shadow Clone decoys (`ShadowCloneController`), in the order they appeared.
    pub decoys: Vec<Decoy>,
    pub next_decoy: u32,
}

/// What one player's mobility abilities and passives are doing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Player {
    /// A press performed this step that needs this tick's input: (class, slot).
    pub pending: Option<(Class, u8)>,
    /// A dash or a slice: the body is driven at a fixed velocity.
    pub rush: Option<Rush>,
    /// `SliceBehaviour._sliceDuration` of the last slice (read by the next one's channel before it is set).
    pub slice_duration: f32,
    /// `OverrideAirControl`: (power, until this tick); ends on the ground too.
    pub air: Option<(f32, u64)>,
    /// `ResetLastYPosition`: this fall does no fall damage.
    pub no_fall: bool,
    /// Death From Above: `_isSlowDownActive`, `_isSlowDownAvailable`, `_slowDownTimer`.
    pub slow: bool,
    pub slow_ready: bool,
    pub slow_timer: f32,
    /// The grounded and aiming states last seen (`GroundedStateChanged`, `AimStateChanged`).
    pub grounded: bool,
    pub aiming: bool,
    /// Bat Swarm.
    pub flight: Option<Flight>,
    /// Shadow Clone: invisible (and faster) until this tick.
    pub hidden_until: Option<u64>,
    /// Sprint: faster until this tick.
    pub sprint_until: Option<u64>,
    /// On The Run: `WeaponsController.TimeSinceAttacked`, `PlayerHealth.TimeSinceDamaged` (seconds, from 0 at spawn),
    /// and `_isTriggered`.
    pub since_attacked: f32,
    pub since_damaged: f32,
    pub boosted: bool,
    /// `Physics.IgnoreCollision` with every other player after a dash or slice ended: until this tick (its
    /// `PostDashDelay` / `PostDashActionDelay`, `DashBehaviour.cs:80-103`, `SliceBehaviour.cs:116-137`).
    pub through_until: Option<u64>,
}

/// A dash (`DashBehaviour`) or a slice (`SliceBehaviour`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rush {
    pub slice: bool,
    pub ability: u16,
    pub dir: Vec3,
    pub speed: f32,
    /// `_currentDuration` and `_dashDuration` / `_sliceDuration` (`Distance / Speed`).
    pub elapsed: f32,
    pub duration: f32,
    /// Dash: `_previousVelocity`, the body's velocity when it ends. Slice: `_previousPosition`, where its casts start.
    pub keep: Vec3,
    /// Slice: `_playersHit`.
    pub hit: Vec<EntityId>,
}

/// Bat Swarm's flight (`BatSwarmBehaviour`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flight {
    pub slot: u8,
    pub ability: u16,
    pub started: u64,
    pub ends: u64,
    /// `LerpFlySpeed`'s `time`, seconds.
    pub t: f32,
    /// This tick's velocity (`ControlFlyBehaviour`).
    pub vel: Vec3,
}

/// A Shadow Clone decoy: a body like the player's that keeps the player's velocity and stops like a player without
/// input (`vThirdPersonDummy.UpdateMotor`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decoy {
    pub id: u32,
    pub owner: EntityId,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub grounded: bool,
    pub crouched: bool,
    pub air_time: f32,
    /// `_decoyDuration` runs out at this tick.
    pub ends: u64,
    /// `currentKnockbackDuration` (s): a blast's knockback (`IKnockbackable`, Task 20).
    pub knockback: f32,
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        for (id, p) in &self.players {
            h.u64(*id as u64);
            p.hash_into(h);
        }
        for d in &self.decoys {
            h.u64(d.id as u64);
            h.u64(d.owner as u64);
            h.vec3(d.pos);
            h.vec3(d.vel);
            h.f32(d.yaw);
            h.bool(d.grounded);
            h.bool(d.crouched);
            h.f32(d.air_time);
            h.u64(d.ends);
            // Hashed only while it runs (the hashes of matches without a knocked decoy stay).
            if d.knockback > 0.0 {
                h.f32(d.knockback);
            }
        }
        h.u64(self.next_decoy as u64);
    }
}

impl Player {
    fn hash_into(&self, h: &mut Hasher) {
        let opt = |h: &mut Hasher, t: Option<u64>| h.u64(t.unwrap_or(u64::MAX));
        match self.pending {
            Some((c, s)) => {
                h.u64(c as u64);
                h.u64(s as u64);
            }
            None => h.u64(u64::MAX),
        }
        if let Some(r) = &self.rush {
            h.bool(r.slice);
            h.u64(r.ability as u64);
            h.vec3(r.dir);
            h.f32(r.speed);
            h.f32(r.elapsed);
            h.f32(r.duration);
            h.vec3(r.keep);
            for v in &r.hit {
                h.u64(*v as u64);
            }
        }
        h.f32(self.slice_duration);
        if let Some((p, t)) = self.air {
            h.f32(p);
            h.u64(t);
        }
        h.bool(self.no_fall);
        h.bool(self.slow);
        h.bool(self.slow_ready);
        h.f32(self.slow_timer);
        h.bool(self.grounded);
        h.bool(self.aiming);
        if let Some(f) = &self.flight {
            h.u64(f.slot as u64);
            h.u64(f.ability as u64);
            h.u64(f.started);
            h.u64(f.ends);
            h.f32(f.t);
            h.vec3(f.vel);
        }
        opt(h, self.hidden_until);
        opt(h, self.sprint_until);
        h.f32(self.since_attacked);
        h.f32(self.since_damaged);
        h.bool(self.boosted);
    }
}

/// This family's moments for the client (effects, sounds, animations): `AbilityEvent::Mobility`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// A dash started / ended (`DashBehaviour.PerformDash` / `DisableDash`: sound `Dash`, `DashEffect`, tint).
    Dash { on: bool },
    /// A slice started / ended (`SliceBehaviour`).
    Slice { on: bool },
    /// The slice cut `target` (`ApplyHit`: `EnemyHitEffect`).
    SliceHit { target: EntityId },
    /// A leap (`LeapAbility.Perform`: `LeapSFX`, `SpawnVFX`).
    Leap,
    /// Death From Above's slow fall started / ended (`DeathFromAboveSFX`, HUD effect 4).
    SlowFall { on: bool },
    /// Bat Swarm's flight started / ended (`AppearVFX` + `BatSwarmActivationSFX` both times).
    Swarm { on: bool },
    /// Shadow Clone: the player left decoy `decoy` at `from` and appeared at `to` (`ShadowCloneDisappear`).
    Teleport { from: Vec3, to: Vec3, decoy: u32 },
    /// The invisibility ended (`ShadowCloneReappear`, `ReappearEffect`, a 0.5 s dissolve back).
    Reappear,
    /// Decoy `decoy` dissipated at `at` (hit or timed out: `_dissipationEffect`).
    Dissipate { decoy: u32, at: Vec3 },
    /// On The Run's boost started / ended (`OnTheRunSFX`, speed lines, the camera's zoom, `RunSpeedMultiplier`).
    Boost { on: bool },
    /// Sprint started / ended (`SprintStartSound` / `SprintEndSound`, speed lines).
    Sprint { on: bool },
    /// The Thirst healed the player `amount`.
    Siphon { amount: i32 },
}

fn push(events: &mut Vec<SimEvent>, id: EntityId, e: Event) {
    super::push(events, id, super::AbilityEvent::Mobility(e));
}

fn st(w: &World) -> Option<&State> {
    w.abilities.as_ref().map(|s| &s.mobility)
}

fn player(w: &World, id: EntityId) -> Option<&Player> {
    st(w)?.players.get(&id)
}

/// The player's entry, made when missing (only for players with a champion).
fn player_mut(w: &mut World, id: EntityId) -> Option<&mut Player> {
    w.abilities.as_ref()?.kits.get(&id)?;
    let s = w.abilities.as_mut()?;
    Some(s.mobility.players.entry(id).or_default())
}

/// The player's passive of class `class` (whether or not `CanBeTriggered`), its definition and the level.
fn passive_of(w: &World, id: EntityId, class: Class) -> Option<(u16, &AbilityDef, u8)> {
    let k = super::kit(w, id)?;
    let p = k.passive?;
    let def = w.cfg.abilities.abilities.get(p as usize)?;
    (Class::of(&def.class) == Some(class)).then_some((p, def, k.level))
}

fn def(w: &World, ability: u16) -> &AbilityDef {
    &w.cfg.abilities.abilities[ability as usize]
}

fn status(kind: StatusKind, ability: u16, amount: f32) -> Status {
    Status {
        kind,
        ability,
        source: None,
        remaining: None,
        stacks: 1,
        amount,
        timer: 0.0,
    }
}

/// Body yaw forward and right (the transform; the camera's recoil left out).
fn axes(yaw: f32) -> (Vec3, Vec3) {
    let (s, c) = crate::math::sin_cos(yaw);
    (Vec3::new(-s, 0.0, -c), Vec3::new(c, 0.0, -s))
}

fn input_of(w: &World, cmd: &[Option<PlayerInput>], id: EntityId) -> PlayerInput {
    cmd.get(id as usize).copied().flatten().unwrap_or_else(|| {
        let a = &w.avatars[id as usize];
        PlayerInput {
            player: id,
            yaw: a.yaw,
            pitch: a.pitch,
            ..PlayerInput::default()
        }
    })
}

/// `PlayerController.CanAct`: the match lets players act, alive, not diving or gliding, not downed.
fn can_act(w: &World, id: EntityId) -> bool {
    let a = &w.avatars[id as usize];
    w.game.as_ref().is_none_or(|g| g.can_act(&w.cfg.mode))
        && !crate::clash::frozen(w, id)
        && a.alive
        && a.dive == crate::player::Dive::None
        && a.downed.is_none()
}

// ---------------------------------------------------------------- what the rest of the sim asks

/// Bat Swarm's flight turns the player's colliders off (`SetState`: `nonTriggerCollider.enabled = false`): shots,
/// projectiles and blasts pass through.
/// A dash or slice and its post delay ignore every other player's colliders (`ToggleDashState`/`ToggleSliceState`).
pub fn passes_players(w: &World, id: EntityId) -> bool {
    player(w, id).is_some_and(|p| p.rush.is_some() || p.through_until.is_some_and(|t| w.tick < t))
}

pub fn intangible(w: &World, id: EntityId) -> bool {
    player(w, id).is_some_and(|p| p.flight.is_some())
}

/// `PlayerController.IsTargettable`: off in Bat Swarm and while invisible (`SetTargettableState`); bots pass over
/// such a player (`BotUtils.TryGetClosestViablePlayer`, `BotAttacking.CheckStateChange`).
pub fn targettable(w: &World, id: EntityId) -> bool {
    !intangible(w, id) && !super::has_status(w, id, StatusKind::Invisible)
}

/// `vThirdPersonMotor.KnockbackMultiplier` from Death From Above (`PlayerKnockbackMultiplier` while slowed), else 1.
pub fn knockback_multiplier(w: &World, id: EntityId) -> f32 {
    if !player(w, id).is_some_and(|p| p.slow) {
        return 1.0;
    }
    passive_of(w, id, Class::DeathFromAbove)
        .map_or(1.0, |(_, d, l)| d.value(l, "PlayerKnockbackMultiplier"))
}

/// A decoy's collider (`_mainCollider`, a capsule like the player's): (bottom, top, radius).
fn decoy_capsule(w: &World, d: &Decoy) -> (Vec3, Vec3, f32) {
    let (s, r) = crate::player::body_spheres(&w.cfg, d.crouched);
    (d.pos + s[0], d.pos + s[2], r)
}

/// `ShadowCloneController.CenterPosition`.
fn decoy_center(w: &World, d: &Decoy) -> Vec3 {
    d.pos + Vec3::Y * w.cfg.player.body.capsule.height * 0.5
}

/// Only enemies can hit a decoy: for its owner and teammates it is on `PlayerNoCollision`, untagged
/// (`InitializeShadowClone`).
fn hittable_by(w: &World, d: &Decoy, by: EntityId) -> bool {
    by != d.owner && !super::teammates(w, d.owner, by)
}

/// The decoys `shooter` can hit, with their capsules (projectiles' sphere casts).
pub fn decoy_capsules(w: &World, shooter: EntityId) -> Vec<(u32, (Vec3, Vec3, f32))> {
    st(w).map_or(Vec::new(), |s| {
        s.decoys
            .iter()
            .filter(|d| hittable_by(w, d, shooter))
            .map(|d| (d.id, decoy_capsule(w, d)))
            .collect()
    })
}

/// The nearest decoy `shooter`'s ray hits: (distance, decoy).
pub fn decoy_ray(
    w: &World,
    shooter: EntityId,
    o: Vec3,
    dir: Vec3,
    range: f32,
) -> Option<(f32, u32)> {
    decoy_capsules(w, shooter)
        .into_iter()
        .filter_map(|(id, (a, b, r))| {
            Some((crate::collide::ray_capsule(o, dir, a, b, r, range)?, id))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
}

/// `HitShadowCloneRPC` → `Dissipate`: the decoy goes.
pub fn dissipate(w: &mut World, decoy: u32, events: &mut Vec<SimEvent>) {
    let Some(s) = w.abilities.as_mut().map(|s| &mut s.mobility) else {
        return;
    };
    let Some(i) = s.decoys.iter().position(|d| d.id == decoy) else {
        return;
    };
    let d = s.decoys.remove(i);
    let at = decoy_center(w, &d);
    push(events, d.owner, Event::Dissipate { decoy, at });
}

/// `ShadowClone.prefab`: the decoy's `Rigidbody.m_Mass` (the player's is 40) and its motor's `KnockbackMultiplier`.
const DECOY_MASS: f32 = 1.0;
const DECOY_KNOCKBACK_MULTIPLIER: f32 = 1.0;

/// A blast at `pos` (`ExplosionProcessor.ProcessColliderHit` on a decoy, an `IDamageable` and `IKnockbackable`).
/// Damage is any `TakeDamage`, which dissipates it: a prop's blast (`ShouldProcessDamage` is true for what is
/// no weapon or ability) and an enemy's weapon or ability blast. The owner's and teammates' blasts do not
/// damage it (on their clients it is on `PlayerNoCollision`, outside `ExplosionHitLayers`) but knock it back:
/// `ApplyForce` runs on the master client for what is not a player, whoever shot. **(inferred)**: the sim plays
/// a master client that is not on the owner's team, where the decoy is on the `Player` layer
/// (`InitializeShadowClone`); on the owner's own client nothing of this would happen.
pub fn blast(
    w: &mut World,
    source: Option<EntityId>,
    prop: bool,
    pos: Vec3,
    data: &ExplosionData,
    events: &mut Vec<SimEvent>,
) {
    let hit: Vec<(u32, bool)> = st(w).map_or(Vec::new(), |s| {
        s.decoys
            .iter()
            .filter(|d| {
                let (a, b, br) = decoy_capsule(w, d);
                let ab = b - a;
                let t = ((pos - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                pos.distance(a + ab * t) <= data.radius + br
            })
            .map(|d| (d.id, prop || source.is_some_and(|s| hittable_by(w, d, s))))
            .collect()
    });
    let k = w.cfg.player.knockback.clone();
    for (id, damaged) in hit {
        if damaged {
            dissipate(w, id, events);
            continue;
        }
        let Some(d) = w
            .abilities
            .as_mut()
            .and_then(|s| s.mobility.decoys.iter_mut().find(|d| d.id == id))
        else {
            continue;
        };
        // `GetExplosionKnockbackVector` from the decoy's root, then `vThirdPersonMotor.ApplyKnockback`
        // (`vThirdPersonDummy` is the player's motor): velocity x0.2 on the ground (x0.8 in the air), the
        // impulse on its mass, `|force| * 0.0005` s without control.
        let force = crate::projectile::knockback_vector(d.pos, d.grounded, pos, data)
            * DECOY_KNOCKBACK_MULTIPLIER;
        d.vel *= if d.grounded {
            k.ground_velocity_keep
        } else {
            k.air_velocity_keep
        };
        d.vel += force / DECOY_MASS;
        d.knockback = force.length() * k.loss_of_control_mult;
        // The rigidbody leaves the ground with an upward push (as `projectile::knockback`).
        if d.vel.y > 0.0 {
            d.grounded = false;
        }
    }
}

// ---------------------------------------------------------------- the core's hooks

/// `ActiveAbility.CanBePerformed`: none of this family's classes adds a condition (`ActiveAbility.cs:14-17`).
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
    def: &AbilityDef,
    level: u8,
    events: &mut Vec<SimEvent>,
) {
    let Some(ability) = super::kit(w, id).and_then(|k| k.slots[slot].ability) else {
        return;
    };
    match class {
        Class::Dash | Class::Leap | Class::Slice => {
            if let Some(p) = player_mut(w, id) {
                p.pending = Some((class, slot as u8));
            }
        }
        Class::BatSwarm => start_flight(w, id, slot, ability, def, level, events),
        Class::ShadowClone => shadow_clone(w, id, ability, def, level, events),
        Class::Sprint => {
            // `SprintAbility.Perform`: `ApplySpeedMultiplier(SpeedBonusPercentage)` until `SpeedDuration` ends.
            let until = w.tick + ticks(def.value(level, "SpeedDuration"), w.cfg.dt) as u64;
            let pct = def.value(level, "SpeedBonusPercentage");
            super::add_status(
                w,
                id,
                status(StatusKind::Speed, ability, pct),
                Reapply::AddAsNew,
                events,
            );
            if let Some(p) = player_mut(w, id) {
                p.sprint_until = Some(until);
            }
            push(events, id, Event::Sprint { on: true });
        }
        _ => {}
    }
}

/// `ICancelableAbility.Cancel` (Bat Swarm): the flight ends now. The slot's pending cooldown and deactivation run at
/// once too: `AsyncHelper.WaitForSeconds` suppresses the cancellation (`SuppressCancellationThrow`, `AsyncHelper.cs:
/// 56-59`), so `PlayerAbilities.ApplyCooldown` / `DeactivateAbility` go on right away. A core that already does that
/// in `abilities::cancel` leaves the slot deactivated, and then it is not done twice.
pub(crate) fn cancel(
    w: &mut World,
    id: EntityId,
    slot: usize,
    class: Class,
    events: &mut Vec<SimEvent>,
) {
    if class == Class::BatSwarm {
        end_flight(w, id, events);
        if super::kit(w, id).is_some_and(|k| k.slots[slot].activated) {
            super::finish(w, id, slot, events);
        }
    }
}

/// Before anyone moves (after the core's presses and timers): the presses waiting for their input, the flight's
/// velocity and its cancel key, the timers of the slow fall, the invisibility, Sprint and On The Run, and the
/// slice's casts.
pub(crate) fn before(w: &mut World, cmd: &mut [Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    // Every living player whose champion has an ability or passive of this family has an entry from its first step
    // (Death From Above must see the first landing).
    let ids: Vec<EntityId> = w.abilities.as_ref().map_or(Vec::new(), |s| {
        s.kits
            .iter()
            .filter(|(_, k)| {
                k.slots
                    .iter()
                    .filter_map(|s| s.ability)
                    .chain(k.passive)
                    .any(|a| {
                        Class::of(&def(w, a).class)
                            .is_some_and(|c| c.family() == super::Family::Mobility)
                    })
            })
            .map(|(id, _)| *id)
            .collect()
    });
    for id in ids {
        if !w.avatars.get(id as usize).is_some_and(|a| a.alive) {
            continue;
        }
        let input = input_of(w, cmd, id);
        if let Some((class, slot)) = player_mut(w, id).and_then(|p| p.pending.take()) {
            match class {
                Class::Dash => start_dash(w, id, slot, &input, events),
                Class::Leap => leap(w, id, slot, &input, events),
                Class::Slice => start_slice(w, id, slot, &input, events),
                _ => {}
            }
        }
        // `OverridePlayerMovement` / a disabled controller: no jump or crouch during a dash or slice.
        if player(w, id).is_some_and(|p| p.rush.is_some()) {
            if let Some(i) = cmd.get_mut(id as usize).and_then(Option::as_mut) {
                (i.jump, i.crouch) = (false, false);
            }
        }
        fly(w, id, &input, events);
        slice_casts(w, id, events);
        timers(w, id, events);
        on_the_run(w, id, events);
    }
}

/// After the step's moves and shots: dashes and slices end, the air control override and the fall damage reset end
/// on the ground, Death From Above follows the grounded and aiming states, On The Run sees the shots, Bat Swarm
/// stops on a dive or the match's start, and the decoys move and time out.
pub(crate) fn after_step(w: &mut World, _cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let Some(s) = st(w) else { return };
    let ids: Vec<EntityId> = s.players.keys().copied().collect();
    let started = events
        .iter()
        .any(|e| matches!(e, SimEvent::RoundStarted { .. }));
    let dt = w.cfg.dt;
    for id in ids {
        if !w.avatars.get(id as usize).is_some_and(|a| a.alive) {
            continue;
        }
        // `FireWeaponRemote`: `TimeSinceAttacked = 0` on a shot of a weapon that is neither consumable nor restorative.
        let shot = events.iter().any(|e| match e {
            SimEvent::ShotFired { player, slot, .. } if *player == id => w.avatars[id as usize]
                .weapons
                .get(*slot as usize)
                .is_some_and(|s| {
                    let d = &w.cfg.kit[s.def];
                    !d.is_consumable && !crate::combat::level(d).damage.is_restorative
                }),
            _ => false,
        });
        // `OnDiveStateChanged(true)` / `OnGameStarted`: the flight's own token is cancelled.
        let dived = events.iter().any(|e| {
            matches!(e, SimEvent::DiveChanged { player, dive } if *player == id && *dive != crate::player::Dive::None)
        });
        if (dived || started) && intangible(w, id) {
            end_flight(w, id, events);
        }
        let tick = w.tick;
        let (grounded, aiming) = {
            let a = &w.avatars[id as usize];
            (a.grounded, a.aim.aiming)
        };
        let Some(p) = player_mut(w, id) else { continue };
        if shot {
            p.since_attacked = 0.0;
        }
        // `UpdateDuration`.
        let done = p.rush.as_mut().is_some_and(|r| {
            r.elapsed += dt;
            r.elapsed >= r.duration
        });
        if done {
            end_rush(w, id, events);
        }
        let Some(p) = player_mut(w, id) else { continue };
        if p.air.is_some_and(|(_, until)| grounded || tick >= until) {
            p.air = None;
        }
        if p.no_fall {
            if grounded {
                p.no_fall = false;
            } else {
                // `_lastGroundedYPosition = null` with `_isFirstFallingFrame` kept: the landing takes no fall damage.
                w.avatars[id as usize].fall_start_y = None;
            }
        }
        death_from_above(w, id, grounded, aiming, events);
    }
    move_decoys(w, events);
}

/// The player's movement changes this step.
pub(crate) fn mods(w: &World, id: EntityId, m: &mut Mods) {
    let Some(p) = player(w, id) else { return };
    if let Some(r) = &p.rush {
        // `UpdateVelocity`: `rigidbody.velocity = direction * Speed`, gravity off.
        m.velocity = Some(r.dir * r.speed);
    }
    if let Some(f) = &p.flight {
        // `SetGodMode(true)`: `ControlFlyBehaviour` sets the velocity; the colliders are off.
        m.velocity = Some(f.vel);
        m.collide = false;
    }
    if let Some((power, _)) = p.air {
        m.air_control = Some(power);
    }
    if p.slow {
        // `extraGravity *= GravityMultiplier`, `useGravity = false`.
        if let Some((_, d, l)) = passive_of(w, id, Class::DeathFromAbove) {
            m.gravity *= d.value(l, "GravityMultiplier");
            m.use_gravity = false;
        }
    }
}

/// `AmbushDamageModifier.GetBonusDamage`: a weapon hit within `BackAttackAngle` of the victim's back (the angle between
/// the victim's forward and the shot, from where it was fired to where it hit) adds `BonusDamageMultiplier` of the
/// damage, `ceil` below 1, else rounded.
pub(crate) fn damage_bonus(
    w: &World,
    attacker: EntityId,
    victim: EntityId,
    point: Vec3,
    d: f32,
) -> f32 {
    if attacker == victim {
        return 0.0;
    }
    let Some((_, def, level)) = passive_of(w, attacker, Class::Ambush) else {
        return 0.0;
    };
    let (Some(a), Some(v)) = (w.avatar(attacker), w.avatar(victim)) else {
        return 0.0;
    };
    // `HitInfo.DamagerPos`: the shot's origin (`PlayerController.GetHitInfo(.., originPos ..)`); (inferred) the
    // shooter's camera pivot, which the shot ray starts from.
    let to = point - a.eye(&w.cfg);
    let fwd = axes(v.yaw).0;
    let len = to.length();
    // `Vector3.Angle` is 0 for a zero vector.
    let inside = len < 1e-7
        || fwd.dot(to) / len >= crate::math::cos(def.constant("BackAttackAngle").to_radians());
    if !inside {
        return 0.0;
    }
    crate::combat::round_damage(d * def.value(level, "BonusDamageMultiplier")) as f32
}

/// `victim` took a hit of `lost` from `attacker`: On The Run's `TimeSinceDamaged` (a hit with a damager,
/// `PlayerHealth.cs:476-479`) and The Thirst (`TheThirstBehaviour.OnDealtDamage`).
pub(crate) fn on_damaged(
    w: &mut World,
    victim: EntityId,
    attacker: Option<EntityId>,
    _cause: DamageCause,
    lost: i32,
    events: &mut Vec<SimEvent>,
) {
    let Some(k) = attacker else { return };
    if passive_of(w, victim, Class::OnTheRun).is_some() {
        if let Some(p) = player_mut(w, victim) {
            p.since_damaged = 0.0;
        }
    }
    if k == victim {
        return;
    }
    let Some((_, def, level)) = passive_of(w, k, Class::TheThirst) else {
        return;
    };
    // `Max(RoundToInt(Damage * DamageSiphonPercent * 0.01), 1)` as health (`HealPlayer(.., Health)`: up to the max).
    let heal = ((lost as f32 * def.value(level, "DamageSiphonPercent") * 0.01).round_ties_even()
        as i32)
        .max(1);
    let a = &mut w.avatars[k as usize];
    // (inferred) not on a dead body: `HealPlayer` has no such check, but a respawn resets the health anyway.
    if !a.alive {
        return;
    }
    let before = a.health;
    a.health = (a.health + heal).clamp(0, a.max_health);
    let amount = a.health - before;
    super::push(events, k, super::AbilityEvent::Passive { player: k });
    push(events, k, Event::Siphon { amount });
}

/// The player respawned or died: what this family keeps for them goes (the decoys stay: they are objects of their
/// own).
pub(crate) fn forget(w: &mut World, id: EntityId) {
    if let Some(s) = w.abilities.as_mut() {
        s.mobility.players.remove(&id);
    }
}

// ---------------------------------------------------------------- Dash and Slice

/// `DashBehaviour.PerformDash`: an earlier dash ends first; the direction is the move input turned by the body
/// (`TransformDirection(input.x, 0, input.y)`, also the velocity the dash ends with), else the forward when the input
/// is shorter than `sqrt(0.05)`; the body moves at `Speed` for `Distance / Speed` seconds.
fn start_dash(
    w: &mut World,
    id: EntityId,
    slot: u8,
    input: &PlayerInput,
    events: &mut Vec<SimEvent>,
) {
    if player(w, id).is_some_and(|p| p.rush.is_some()) {
        end_rush(w, id, events);
    }
    let Some(ability) = super::kit(w, id).and_then(|k| k.slots[slot as usize].ability) else {
        return;
    };
    let level = super::level(w, id);
    let (distance, speed) = {
        let d = def(w, ability);
        (d.value(level, "Distance"), d.value(level, "Speed"))
    };
    let (fwd, right) = axes(input.yaw);
    // Bots keep their rigidbody's velocity (`IsBot`); bots have no champion, the branch is kept.
    let prev = if super::is_player(w, id) {
        right * input.move_x + fwd * input.move_y
    } else {
        w.avatars[id as usize].vel
    };
    let mut dir = Vec3::new(prev.x, 0.0, prev.z);
    if dir.length_squared() < 0.05 {
        dir = fwd;
    }
    let rush = Rush {
        slice: false,
        ability,
        dir: dir.normalize(),
        speed,
        elapsed: 0.0,
        duration: distance / speed,
        keep: prev,
        hit: Vec::new(),
    };
    if let Some(p) = player_mut(w, id) {
        p.rush = Some(rush);
    }
    push(events, id, Event::Dash { on: true });
}

/// `SliceBehaviour.PerformSlice`: an earlier slice ends first; `ToggleSliceState(true)` channels for the *last*
/// slice's duration + `PostDashActionDelay` (it runs before `_sliceDuration` is set); the direction is the camera's
/// forward; the casts start one fixed step ahead.
fn start_slice(
    w: &mut World,
    id: EntityId,
    slot: u8,
    input: &PlayerInput,
    events: &mut Vec<SimEvent>,
) {
    if player(w, id).is_some_and(|p| p.rush.is_some()) {
        end_rush(w, id, events);
    }
    let Some(ability) = super::kit(w, id).and_then(|k| k.slots[slot as usize].ability) else {
        return;
    };
    let level = super::level(w, id);
    let (distance, speed, delay) = {
        let d = def(w, ability);
        (
            d.value(level, "Distance"),
            d.value(level, "Speed"),
            d.constant("PostDashActionDelay"),
        )
    };
    let last = player(w, id).map_or(0.0, |p| p.slice_duration);
    super::channel(w, id, last + delay, false);
    let dir = crate::camera::axes(input.yaw, input.pitch).0;
    let from = w.avatars[id as usize].pos + dir * speed * w.cfg.dt;
    if let Some(p) = player_mut(w, id) {
        p.slice_duration = distance / speed;
        p.rush = Some(Rush {
            slice: true,
            ability,
            dir,
            speed,
            elapsed: 0.0,
            duration: distance / speed,
            keep: from,
            hit: Vec::new(),
        });
    }
    push(events, id, Event::Slice { on: true });
}

/// `SliceBehaviour.FixedUpdate`'s cast: a sphere of `SliceHitboxSize` from `_previousPosition` along the slice for the
/// distance to where the body is; every living player of another team it touches, once, takes `PercentageDamage` as
/// ability damage (`ProcessHitDamage`).
fn slice_casts(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some(r) = player(w, id)
        .and_then(|p| p.rush.clone())
        .filter(|r| r.slice)
    else {
        return;
    };
    let size = def(w, r.ability).constant("SliceHitboxSize");
    let len = r.keep.distance(w.avatars[id as usize].pos);
    if len <= 0.0 {
        return;
    }
    let end = r.keep + r.dir * len;
    let mut hits: Vec<EntityId> = w
        .avatars
        .iter()
        .filter(|v| {
            v.alive && v.id != id && !r.hit.contains(&v.id) && !super::teammates(w, id, v.id)
        })
        .filter(|v| !intangible(w, v.id))
        .filter(|v| {
            let ((hc, hr), (ba, bb, br)) = v.hitboxes(&w.cfg);
            let n = ((len / (size * 0.5)).ceil() as usize).max(1);
            (0..=n).any(|k| {
                let c = r.keep.lerp(end, k as f32 / n as f32);
                let ab = bb - ba;
                let t = ((c - ba).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                c.distance(ba + ab * t) < br + size || c.distance(hc) < hr + size
            })
        })
        .map(|v| v.id)
        .collect();
    hits.sort_unstable();
    for v in hits {
        if let Some(rr) = player_mut(w, id).and_then(|p| p.rush.as_mut()) {
            rr.hit.push(v);
        }
        // `ApplyHit`: the hit effect spawns, then `ProcessHitDamage(_player, _ability as IDamagingAbility, ...)` reads
        // `ability.CanHitAllies` on a null (`SliceAbility` is no `IDamagingAbility`) and throws: no damage
        // (`DEC/Justplay/Gameplay/Abilities/SliceBehaviour.cs:141-153`), like Electrostorm's.
        push(events, id, Event::SliceHit { target: v });
    }
}

/// `DisableDash` (the velocity back to `_previousVelocity`) / `DisableSlice` (stopped).
fn end_rush(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some(r) = player_mut(w, id).and_then(|p| p.rush.take()) else {
        return;
    };
    w.avatars[id as usize].vel = if r.slice { Vec3::ZERO } else { r.keep };
    let delay = def(w, r.ability).constant(if r.slice {
        "PostDashActionDelay"
    } else {
        "PostDashDelay"
    });
    let until = w.tick + ticks(delay, w.cfg.dt) as u64;
    if let Some(p) = player_mut(w, id) {
        p.through_until = Some(until);
    }
    push(
        events,
        id,
        if r.slice {
            Event::Slice { on: false }
        } else {
            Event::Dash { on: false }
        },
    );
}

// ---------------------------------------------------------------- Leap and Death From Above

/// `LeapAbility.Perform` → `PerformLeap` + `CustomJump`: the velocity becomes `LeapDistance` along the move input
/// turned by the body (else the forward) and `LeapHeight` up; the air control is `0` for `_airControlOverrideDuration`
/// (or until the ground); the fall does no fall damage (`ResetLastYPosition`); an aim stops (`SetWeaponZoom(true)`);
/// every magazine refills `ReloadPercentage` (`ForceReloadAllWeapons`).
fn leap(w: &mut World, id: EntityId, slot: u8, input: &PlayerInput, events: &mut Vec<SimEvent>) {
    let Some(ability) = super::kit(w, id).and_then(|k| k.slots[slot as usize].ability) else {
        return;
    };
    let level = super::level(w, id);
    let (height, distance, pct, hold) = {
        let d = def(w, ability);
        (
            d.value(level, "LeapHeight"),
            d.value(level, "LeapDistance"),
            d.value(level, "ReloadPercentage"),
            d.constant("_airControlOverrideDuration"),
        )
    };
    let (fwd, right) = axes(input.yaw);
    let mut dir = right * input.move_x + fwd * input.move_y;
    if dir.length_squared() < 0.05 {
        dir = fwd;
    }
    let mut v = dir.normalize() * distance;
    v.y = height;
    let until = w.tick + ticks(hold, w.cfg.dt) as u64;
    let (unlimited, consumes) = (
        w.cfg.mode.is_weapon_ammo_unlimited,
        crate::br::consumes_ammo(w),
    );
    let (cfg, a) = (&w.cfg, &mut w.avatars[id as usize]);
    (a.vel, a.grounded, a.jump_ticks) = (v, false, 0);
    a.aim
        .stop(&cfg.player.camera, cfg.player.camera.zoom_out_duration);
    // `WeaponModel.ForceReload` → `PerformReload(isFullReload: true, percentage)`.
    for s in a.weapons.iter_mut() {
        let (d, lv) = (&cfg.kit[s.def], crate::combat::level(&cfg.kit[s.def]));
        if !d.uses_ammo {
            continue;
        }
        s.reload_ticks = None;
        let size = lv.ammo.magazine_size;
        let want = (size - s.magazine).min((size as f32 * pct * 0.01).floor() as i32);
        let add = if unlimited { want } else { want.min(s.reserve) }.max(0);
        let old = s.magazine;
        s.magazine = (s.magazine + add).clamp(0, size);
        if !unlimited && consumes {
            s.reserve -= s.magazine - old;
        }
    }
    if let Some(p) = player_mut(w, id) {
        (p.air, p.no_fall) = (Some((0.0, until)), true);
    }
    push(events, id, Event::Leap);
}

/// `DeathFromAboveBehaviour`: the grounded state changing ends the slow fall (landing makes it available again);
/// starting to aim in the air starts it, stopping ends it; it lasts `SlowDownDuration` at most.
fn death_from_above(
    w: &mut World,
    id: EntityId,
    grounded: bool,
    aiming: bool,
    events: &mut Vec<SimEvent>,
) {
    if passive_of(w, id, Class::DeathFromAbove).is_none() {
        return;
    }
    let on = super::kit(w, id).is_some_and(|k| k.passive_on);
    let Some(p) = player(w, id).cloned() else {
        return;
    };
    if p.slow && !on {
        set_slow(w, id, false, events);
    }
    if grounded != p.grounded {
        set_slow(w, id, false, events);
        if let Some(p) = player_mut(w, id) {
            p.grounded = grounded;
            if grounded {
                (p.slow_ready, p.slow_timer) = (true, 0.0);
            }
        }
    }
    if aiming != p.aiming {
        if let Some(p) = player_mut(w, id) {
            p.aiming = aiming;
        }
        let slow = player(w, id).is_some_and(|p| p.slow);
        if !grounded && on {
            if aiming && !slow {
                set_slow(w, id, true, events);
            } else if !aiming && slow {
                set_slow(w, id, false, events);
            }
        }
    }
}

/// `SetSlowDownState`.
fn set_slow(w: &mut World, id: EntityId, on: bool, events: &mut Vec<SimEvent>) {
    let Some(p) = player(w, id) else { return };
    if p.slow == on || (!p.slow_ready && on) {
        return;
    }
    let Some((_, d, l)) = passive_of(w, id, Class::DeathFromAbove) else {
        return;
    };
    let (speed, duration) = (
        d.value(l, "SpeedMultiplier"),
        d.value(l, "SlowDownDuration"),
    );
    let until = w.tick + ticks(duration, w.cfg.dt) as u64;
    if on {
        let a = &mut w.avatars[id as usize];
        // `jumpCounter = 0`, `isJumping = false`, `velocity *= SpeedMultiplier`.
        a.jump_ticks = 0;
        a.vel *= speed;
    }
    let Some(p) = player_mut(w, id) else { return };
    p.slow = on;
    if on {
        // `OverrideAirControl(0, Time.time, SlowDownDuration)`.
        (p.air, p.slow_ready, p.slow_timer) = (Some((0.0, until)), false, duration);
    } else {
        // `ResetAirControl` (it also ends a leap's override).
        p.air = None;
    }
    push(events, id, Event::SlowFall { on });
}

// ---------------------------------------------------------------- Bat Swarm

/// `BatSwarmBehaviour.Perform`: god mode (flying, gravity off, colliders off), immune, not targettable, the fly speed
/// lerps from the burst down to `(1 + FlySpeedBonusPercent / 100) * strafeSprintSpeed` over
/// `InitialSpeedBurstDuration`, an aim stops, the body leaves the ground, and the weapons are put away for the
/// duration (`ChannelAbility(duration, playAnimation: true)`).
#[allow(clippy::too_many_arguments)]
fn start_flight(
    w: &mut World,
    id: EntityId,
    slot: usize,
    ability: u16,
    def: &AbilityDef,
    level: u8,
    events: &mut Vec<SimEvent>,
) {
    let duration = def.value(level, "Duration");
    let flight = Flight {
        slot: slot as u8,
        ability,
        started: w.tick,
        ends: w.tick + ticks(duration, w.cfg.dt) as u64,
        t: 0.0,
        vel: Vec3::ZERO,
    };
    if let Some(p) = player_mut(w, id) {
        p.flight = Some(flight);
    }
    super::add_status(
        w,
        id,
        status(StatusKind::Immune, ability, 0.0),
        Reapply::AddAsNew,
        events,
    );
    super::channel(w, id, duration, true);
    let (cfg, a) = (&w.cfg, &mut w.avatars[id as usize]);
    a.aim
        .stop(&cfg.player.camera, cfg.player.camera.zoom_out_duration);
    a.grounded = false;
    push(events, id, Event::Swarm { on: true });
}

/// The flight this tick: it ends at its duration; `Ability1` pressed again cancels it (`BatSwarmBehaviour.Update`;
/// (inferred) not on the press that started it, which the original's `async` start lets through); else
/// `ControlFlyBehaviour`: `flySpeed * (camera forward * input.y + camera right * input.x)`, straight down while
/// crouching, up while jumping (`FlyInput`: the held buttons; here the press of the tick, the input has no held
/// jump or crouch).
fn fly(w: &mut World, id: EntityId, input: &PlayerInput, events: &mut Vec<SimEvent>) {
    let Some(f) = player(w, id).and_then(|p| p.flight.clone()) else {
        return;
    };
    if w.tick >= f.ends {
        end_flight(w, id, events);
        return;
    }
    if input.ability == Some(0) && w.tick > f.started {
        super::cancel(w, id, f.slot as usize, events);
        return;
    }
    let level = super::level(w, id);
    let d = def(w, f.ability);
    let sprint = w.cfg.player.movement.strafe_sprint_speed;
    let target = (1.0 + d.value(level, "FlySpeedBonusPercent") * 0.01) * sprint;
    let burst = d.value(level, "InitialSpeedBurstDuration");
    let start = target + d.value(level, "InitialSpeedBurstPercent") * 0.01 * sprint;
    // `Mathf.Lerp(startSpeed, targetSpeed, time)` while `time < InitialSpeedBurstDuration`.
    let speed = if f.t < burst {
        start + (target - start) * f.t.clamp(0.0, 1.0)
    } else {
        target
    };
    let (fwd, right, _) = crate::camera::axes(input.yaw, input.pitch);
    let mut v = (fwd * input.move_y + right * input.move_x) * speed;
    if input.crouch {
        v.y = -speed;
    } else if input.jump {
        v.y = speed;
    }
    let dt = w.cfg.dt;
    if let Some(f) = player_mut(w, id).and_then(|p| p.flight.as_mut()) {
        f.vel = v;
        f.t += dt;
    }
}

/// The flight ends (its duration, a cancel, a dive, the match's start): `AppearVFX` and the sound again,
/// `ResetLastYPosition`, the fly speed back, `SetState(false)`, the channel over.
fn end_flight(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some(f) = player_mut(w, id).and_then(|p| p.flight.take()) else {
        return;
    };
    if let Some(p) = player_mut(w, id) {
        p.no_fall = true;
    }
    super::remove_status(w, id, StatusKind::Immune, f.ability, events);
    if let Some(k) = super::kit_mut(w, id) {
        (k.channel, k.power_up) = (0.0, false);
    }
    push(events, id, Event::Swarm { on: false });
}

// ---------------------------------------------------------------- Shadow Clone

/// `ShadowCloneBehaviour.Perform`: a decoy where the player stands (`SpawnShadowClone`), then the teleport
/// (`PerformTeleport`); the decoy's start makes the player invisible (`PerformInvisibility`): not targettable,
/// `SpeedMultiplier` faster and the weapons put away for `InvisibilityDuration` + `ReappearDuration`.
fn shadow_clone(
    w: &mut World,
    id: EntityId,
    ability: u16,
    def: &AbilityDef,
    level: u8,
    events: &mut Vec<SimEvent>,
) {
    let dt = w.cfg.dt;
    let a = w.avatars[id as usize].clone();
    let decoy_id = st(w).map_or(0, |s| s.next_decoy);
    let decoy = Decoy {
        id: decoy_id,
        owner: id,
        pos: a.pos,
        vel: a.vel,
        yaw: a.yaw,
        grounded: a.grounded,
        crouched: a.crouched,
        air_time: a.air_time,
        ends: w.tick + ticks(def.value(level, "DecoyDuration"), dt) as u64,
        knockback: 0.0,
    };
    if let Some(s) = w.abilities.as_mut() {
        s.mobility.decoys.push(decoy);
        s.mobility.next_decoy += 1;
    }
    // `GetTeleportDirection`: the horizontal velocity, else the forward.
    let mut dir = Vec3::new(a.vel.x, 0.0, a.vel.z);
    if dir.length_squared() < 0.05 {
        dir = axes(a.yaw).0;
    }
    let dir = dir.normalize();
    let center = crate::ball::center(w, id);
    let dist = teleport_distance(w, center, dir, def, level);
    let to = a.pos + dir * dist;
    w.avatars[id as usize].pos = to;
    // `PerformInvisibility`.
    let hide = def.value(level, "InvisibilityDuration");
    super::add_status(
        w,
        id,
        status(StatusKind::Invisible, ability, 0.0),
        Reapply::AddAsNew,
        events,
    );
    super::add_status(
        w,
        id,
        status(
            StatusKind::Speed,
            ability,
            def.value(level, "SpeedMultiplier"),
        ),
        Reapply::AddAsNew,
        events,
    );
    super::channel(w, id, hide + def.constant("ReappearDuration"), false);
    let until = w.tick + ticks(hide, dt) as u64;
    if let Some(p) = player_mut(w, id) {
        p.hidden_until = Some(until);
    }
    push(
        events,
        id,
        Event::Teleport {
            from: a.pos,
            to,
            decoy: decoy_id,
        },
    );
}

/// `GetTeleportDistance`: a sphere of `TeleportSphereCastRadius` cast from the body's centre over `TeleportDistance`
/// against `TeleportColliderMask` (layers Default, 7, Wall, Ramp, Roof, Ground, InvisibleWall: the map's solids and
/// every piece but floors; props and players are not in it); a hit stops `TeleportCollisionDistanceBuffer` short.
/// Sampled every half radius and refined by bisection; a solid the sphere starts in does not count, as in Unity.
fn teleport_distance(w: &World, from: Vec3, dir: Vec3, def: &AbilityDef, level: u8) -> f32 {
    let max = def.value(level, "TeleportDistance");
    let r = def.constant("TeleportSphereCastRadius");
    let buffer = def.constant("TeleportCollisionDistanceBuffer");
    let (end, pad) = (from + dir * max, Vec3::splat(r));
    let (lo, hi) = (from.min(end) - pad, from.max(end) + pad);
    let near = |(slo, shi): (Vec3, Vec3)| lo.cmple(shi).all() && hi.cmpge(slo).all();
    let mut solids: Vec<&Solid> = w
        .cfg
        .static_solids
        .iter()
        .filter(|s| near(s.aabb()) && w.solid_target(s) == crate::event::Target::World)
        .collect();
    for (pid, s) in w.piece_shapes() {
        if near(s.aabb)
            && w.pieces
                .get(pid)
                .is_some_and(|p| p.kind != BuildingType::Floor)
        {
            solids.extend(s.solids.iter().filter(|s| s.blocks_shots).map(|s| &s.solid));
        }
    }
    solids.retain(|s| s.sphere_contact(from, r).is_none());
    let touches = |t: f32| {
        solids
            .iter()
            .any(|s| s.sphere_contact(from + dir * t, r).is_some())
    };
    let n = ((max / (r * 0.5)).ceil() as usize).max(1);
    let mut prev = 0.0;
    for k in 1..=n {
        let t = max * k as f32 / n as f32;
        if touches(t) {
            let (mut l, mut h) = (prev, t);
            for _ in 0..12 {
                let m = (l + h) / 2.0;
                if touches(m) {
                    h = m;
                } else {
                    l = m;
                }
            }
            return (h - buffer).max(0.0);
        }
        prev = t;
    }
    max
}

/// The decoys move like a body without input and dissipate when `_decoyDuration` runs out.
fn move_decoys(w: &mut World, events: &mut Vec<SimEvent>) {
    let Some(s) = w.abilities.as_mut() else {
        return;
    };
    let mut decoys = std::mem::take(&mut s.mobility.decoys);
    let tick = w.tick;
    let (due, mut live): (Vec<Decoy>, Vec<Decoy>) = decoys.drain(..).partition(|d| tick >= d.ends);
    for d in &mut live {
        let mut body = Avatar::new(d.owner, AvatarKind::Human, d.pos, d.yaw);
        (body.vel, body.grounded, body.crouched, body.air_time) =
            (d.vel, d.grounded, d.crouched, d.air_time);
        body.knockback = d.knockback;
        let reach = 3.0 + d.vel.length() * w.cfg.dt;
        let (lo, hi) = (d.pos - reach, d.pos + reach);
        let near = |(blo, bhi): (Vec3, Vec3)| lo.cmple(bhi).all() && hi.cmpge(blo).all();
        let solids: Vec<&Solid> = w
            .cfg
            .static_solids
            .iter()
            .chain(
                w.piece_shapes()
                    .filter(|(_, s)| near(s.aabb))
                    .flat_map(|(_, s)| s.solids.iter().map(|s| &s.solid)),
            )
            .filter(|s| near(s.aabb()))
            .collect();
        let input = PlayerInput {
            player: d.owner,
            yaw: d.yaw,
            ..PlayerInput::default()
        };
        crate::player::move_avatar(
            &mut body,
            &input,
            &w.cfg,
            &solids,
            &[],
            &Mods::default(),
            &mut Vec::new(),
        );
        (d.pos, d.vel, d.grounded, d.crouched, d.air_time) = (
            body.pos,
            body.vel,
            body.grounded,
            body.crouched,
            body.air_time,
        );
        d.knockback = body.knockback;
    }
    if let Some(s) = w.abilities.as_mut() {
        s.mobility.decoys = live;
    }
    for d in due {
        let at = decoy_center(w, &d);
        push(events, d.owner, Event::Dissipate { decoy: d.id, at });
    }
}

// ---------------------------------------------------------------- timers and On The Run

/// Death From Above's `_slowDownTimer`, the end of the invisibility (`ShadowCloneReappear`; targettable and the speed
/// back) and of Sprint (`RemoveSpeedMultiplier`).
fn timers(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let (tick, dt) = (w.tick, w.cfg.dt);
    let Some(p) = player(w, id).cloned() else {
        return;
    };
    if p.slow && p.slow_timer > 0.0 {
        let t = p.slow_timer - dt;
        if let Some(q) = player_mut(w, id) {
            q.slow_timer = t;
        }
        if t <= 0.0 {
            set_slow(w, id, false, events);
        }
    }
    let ability_of = |w: &World, class: Class| {
        super::kit(w, id).and_then(|k| {
            k.slots
                .iter()
                .filter_map(|s| s.ability)
                .find(|&a| Class::of(&def(w, a).class) == Some(class))
        })
    };
    if p.hidden_until.is_some_and(|t| tick >= t) {
        if let Some(q) = player_mut(w, id) {
            q.hidden_until = None;
        }
        if let Some(a) = ability_of(w, Class::ShadowClone) {
            super::remove_status(w, id, StatusKind::Invisible, a, events);
            super::remove_status(w, id, StatusKind::Speed, a, events);
        }
        push(events, id, Event::Reappear);
    }
    if p.sprint_until.is_some_and(|t| tick >= t) {
        if let Some(q) = player_mut(w, id) {
            q.sprint_until = None;
        }
        if let Some(a) = ability_of(w, Class::Sprint) {
            super::remove_status(w, id, StatusKind::Speed, a, events);
        }
        push(events, id, Event::Sprint { on: false });
    }
}

/// `OnTheRunBehaviour.Update`: with `CanAct`, the match not over and the passive on, `TimeSinceInCombat` (the smaller
/// of the time since the player last fired and since a damager last hit them) reaching `TimeUntilTrigger` applies
/// `SpeedMultiplier` %, dropping below removes it. `TimeSinceDamaged` counts always, `TimeSinceAttacked` only while
/// the player can act (`PlayerHealth.Update`, `WeaponsController.Update`); both start at 0 with the controller.
fn on_the_run(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some((ability, def, level)) = passive_of(w, id, Class::OnTheRun) else {
        return;
    };
    let (wait, pct) = (
        def.value(level, "TimeUntilTrigger"),
        def.value(level, "SpeedMultiplier"),
    );
    let (dt, act) = (w.cfg.dt, can_act(w, id));
    let ended = w.game.as_ref().is_some_and(|g| g.decided());
    let on = super::kit(w, id).is_some_and(|k| k.passive_on);
    let Some(p) = player_mut(w, id) else { return };
    p.since_damaged += dt;
    if act {
        p.since_attacked += dt;
    }
    // `CanBeTriggered = false` while boosted removes the boost.
    let combat = p.since_attacked.min(p.since_damaged);
    let boosted = p.boosted;
    let want = if !on {
        false
    } else if act && !ended {
        combat >= wait
    } else {
        boosted
    };
    if want == boosted {
        return;
    }
    p.boosted = want;
    if want {
        super::add_status(
            w,
            id,
            status(StatusKind::Speed, ability, pct),
            Reapply::AddAsNew,
            events,
        );
    } else {
        super::remove_status(w, id, StatusKind::Speed, ability, events);
    }
    super::push(events, id, super::AbilityEvent::Passive { player: id });
    push(events, id, Event::Boost { on: want });
}
