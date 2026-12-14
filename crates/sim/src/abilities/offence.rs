//! Offence family of abilities (Task 16, `docs/port/abilities.md` "Offence (B2)"): Combust (Pyro) + Inescapable
//! Heat, Electro Orb (Electro) + Conductivity, Dragon's Grasp (Jade Dragon) + Spiritual Presence, Aqua Cannon
//! (Poseidon) + Ocean's Fury, and the unused Electrostorm and Smoke Cloud. `DEC` = `ignored/decompiled/1v1`,
//! `AB` = `DEC/Justplay/Gameplay/Abilities`.
//!
//! * Combust (`AB/CombustBehaviour.cs`): a 1.25 s channel, a heat wave around the user (`HeatWaveRange`, a trigger
//!   sphere 1 m above the feet, `CombustAura.prefab`) that burns enemies entering it and re-burns those inside
//!   every `BurnReapplyInterval`, then after `HeatWaveDuration` a blast at the user's centre with
//!   `DamageToPlayers * 0.01` as the ability multiplier (`CombustBehaviour.cs:163-165`).
//! * `BurnStatus` (`DEC/Justplay/Gameplay/Data/Burn/BurnStatus.cs`): `(int)(dps * TickTime * defence * offence)`
//!   every `TickTime`; a reapplication only refreshes the duration. Its `OnApply` raises the static
//!   `OnBurnApplied`, which gives **every** Inescapable Heat holder its speed (`InescapableHeatBehaviour.cs`).
//! * Electro Orb (`AB/ElectroOrbAbility.cs`, `ElectroOrbProjectile.cs`, `ElectroOrbZone.cs`,
//!   `DamagingAreaBehaviour.cs`): a 0.5 s channel, the orb 0.19 s later from the camera towards the aim point;
//!   whatever it touches spawns the plasma zone: every `ZoneTickInterval` per player inside, ability damage of
//!   `ZoneDamageMultiplier * ZoneTickInterval` and, when it hurt, the slow. Conductivity heals the zone's owner
//!   `ceil(MaxArmor * HealPercentagePerSecond / ZoneDuration * 0.01)` armour per tick inside his own zone.
//! * Dragon's Grasp (`AB/DragonsGraspBehaviour.cs`): the chain flies from the camera; the first enemy hit is
//!   interrupted, immobilised `ImmobilizeDuration`, takes `DamagePercent` and is then pulled in front of the user;
//!   a miss refunds `RefundOnMiss` of the cooldown. Spiritual Presence: damage reduction after the grasp hurts.
//! * Aqua Cannon (`AB/AquaCannonBehaviour.cs`): the user roots himself for `ChargeTime + Duration`, then a beam
//!   hits every enemy along it every `FireRate` (`DpsPercentage * FireRate`) and the build it stops on
//!   (`BuildingsFlatDamage`). Ocean's Fury: below `HealthPercentTreshold` of health, defence and offence
//!   multipliers, re-checked on every damage, heal and down (`OceansFuryBehaviour.cs`).
//! * Electrostorm (`DEC/ElectrostormBehaviour.cs`): a zone following the user that never damages (its ability is
//!   not an `IDamagingAbility`, so `DamagingAreaBehaviour.ApplyDamage` throws on the null cast). Smoke Cloud
//!   (`AB/SmokeCloudBehaviour.cs`): a cloud with no rule but its looks.
use glam::Vec3;
use serde::{Deserialize, Serialize};

use rusty1v1_data::combat::AbilityDef;

use super::{
    ability_damage, add_status, channel, class_of, damage_mult, explode, explosion_data,
    hit_player, kit, kit_mut, push, reduce_cooldown, remove_status, teammates, AbilityEvent, Class,
    Reapply, Status, StatusKind,
};
use crate::event::{DamageCause, SimEvent, Target};
use crate::input::PlayerInput;
use crate::player::{AvatarKind, Dive, Mods};
use crate::world::{ticks, EntityId, Hasher, World};

/// Float slack for clocks the original compares in network-time doubles (inferred: a 0.05 s step summed in f32
/// drifts by ~1e-7).
const EPS: f32 = 1e-4;
/// `CombustAura.prefab`: the trigger sphere's centre above the user's feet.
const AURA_HEIGHT: f32 = 1.0;
/// `ElectroField.prefab` `_colliderMarginSize` (0: the zone's trigger is `ZoneSize`).
const ORB_ZONE_MARGIN: f32 = 0.0;
/// `ElectrostormBehaviour._colliderMarginSize` (the class default; its prefab is not in the export: inferred).
const STORM_MARGIN: f32 = 0.5;
/// `ElectroOrbProjectile.prefab` `_projectileSize`.
const ORB_SIZE: f32 = 0.2;
/// `DragonsGraspProjectile.prefab`: `_projectileSize` against players, `_terrainColliderSize` against terrain.
const GRASP_SIZE: f32 = 1.5;
const GRASP_TERRAIN_SIZE: f32 = 0.1;
/// `PlayerIK.Update`: a human's `AimPosition` is 100 m along the camera.
const AIM_DISTANCE: f32 = 100.0;

/// This family's state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    pub next: u32,
    pub burns: Vec<Burn>,
    pub auras: Vec<Aura>,
    pub pending: Vec<Pending>,
    pub orbs: Vec<Shot>,
    pub zones: Vec<Zone>,
    pub grasps: Vec<Shot>,
    pub pulls: Vec<Pull>,
    pub cannons: Vec<Cannon>,
    /// `AquaCannonBehaviour._timeFromLastDamage` per player: kept between uses (`None` = its initial infinity).
    pub cannon_clock: Vec<(EntityId, f32)>,
    pub clouds: Vec<Cloud>,
    /// Ocean's Fury `_isActive`.
    pub fury: Vec<EntityId>,
}

/// A `BurnStatus` on `victim` (its `Status` in the kit has no duration; the clock and the duration are here, so
/// the damage tick comes before the duration runs out as in `PlayerStatusEffects.Update`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Burn {
    pub victim: EntityId,
    pub source: EntityId,
    pub ability: u16,
    /// `BurnStatusData.DamagePerSecond` (an int: `CalculateAbilityDamage`).
    pub dps: i32,
    pub tick: f32,
    pub remaining: f32,
    /// Seconds since the last damage (`PhotonNetwork.Time - _lastDamageTime`).
    pub clock: f32,
}

/// Combust's heat wave (`CombustBehaviour`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aura {
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub radius: f32,
    pub start: u64,
    /// The tick of the blast (`HeatWaveDuration`).
    pub ends: u64,
    /// Seconds since `Perform`, and of the last reapplication (`_lastBurnApplyTime`).
    pub age: f32,
    pub last_apply: f32,
    /// Players whose collider is in the trigger, and `_playersInRange` (those that were burnable on entering).
    pub inside: Vec<EntityId>,
    pub in_range: Vec<EntityId>,
    /// The `BurnStatusData` of this use.
    pub burn_dps: i32,
}

/// Something that happens after `Perform` (`AsyncHelper.WaitForSeconds` / `WaitAndExecute`), after the step's
/// moves so a shot aims with this step's look (the press is read before the look is applied).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub at: u64,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub slot: u8,
    pub what: Spawn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spawn {
    Orb,
    Storm,
    Grasp,
}

/// A flying ability projectile (`Projectile` with closed-form motion, as `projectile.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub slot: u8,
    pub start: Vec3,
    pub dir: Vec3,
    pub age: u32,
    /// `LastFramePosition`.
    pub pos: Vec3,
}

/// A `DamagingAreaBehaviour`: the Electro Orb's plasma zone or the Electrostorm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: u32,
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub pos: Vec3,
    /// The look radius (`ZoneSize` / `Radius`) and the trigger's (plus `_colliderMarginSize`).
    pub radius: f32,
    pub trigger: f32,
    pub start: u64,
    pub ends: u64,
    /// The Electrostorm follows its user (`FollowPos`).
    pub storm: bool,
    /// The owner died: `SourcePlayer == null`, no more damage (inferred: the dead controller is destroyed).
    pub orphan: bool,
    /// `playersInContact`, `_damageCooldowns`.
    pub contacts: Vec<EntityId>,
    pub cooldowns: Vec<(EntityId, f32)>,
}

/// A grasped player: immobilised until the status goes, then pulled (`DragonsGraspHitRPC`, `FixedUpdate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    pub victim: EntityId,
    pub grasper: EntityId,
    pub ability: u16,
    /// The hit's time (seconds of the world clock) and `ImmobilizeDuration + PullDuration`.
    pub hit_time: f32,
    pub total: f32,
    /// `None` while immobilised; then the pull's end, speed (m/s), duration and elapsed time.
    pub to: Option<Vec3>,
    pub speed: f32,
    pub duration: f32,
    pub elapsed: f32,
    /// This step's pull velocity (for the movement step).
    pub vel: Vec3,
}

/// A running Aqua Cannon (`AquaCannonBehaviour` while enabled).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cannon {
    pub owner: EntityId,
    pub ability: u16,
    pub level: u8,
    pub start: u64,
    /// The tick the charge ends and the beam starts, and the tick it all ends (`ChargeTime + Duration`).
    pub fire_at: u64,
    pub ends: u64,
    pub firing: bool,
    /// `_cts.Cancel()` was called: it ends at the next update.
    pub stopping: bool,
    /// The beam as drawn (`HandleCannonMovement`): from the nozzle to where it stops.
    pub from: Vec3,
    pub to: Vec3,
}

/// A Smoke Cloud (`SmokeCloudBehaviour`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cloud {
    pub owner: EntityId,
    pub pos: Vec3,
    pub radius: f32,
    pub start: u64,
    pub ends: u64,
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.next as u64);
        for b in &self.burns {
            h.u64(b.victim as u64);
            h.u64(b.source as u64);
            h.u64(b.dps as u64);
            h.f32(b.remaining);
            h.f32(b.clock);
        }
        for a in &self.auras {
            h.u64(a.owner as u64);
            h.u64(a.ends);
            h.f32(a.age);
            h.f32(a.last_apply);
            for &p in a.inside.iter().chain(&a.in_range) {
                h.u64(p as u64);
            }
        }
        for p in &self.pending {
            h.u64(p.at);
            h.u64(p.owner as u64);
            h.u64(p.what as u64);
        }
        for s in self.orbs.iter().chain(&self.grasps) {
            h.u64(s.id as u64);
            h.u64(s.owner as u64);
            h.vec3(s.start);
            h.vec3(s.dir);
            h.u64(s.age as u64);
            h.vec3(s.pos);
        }
        for z in &self.zones {
            h.u64(z.id as u64);
            h.vec3(z.pos);
            h.u64(z.ends);
            h.bool(z.orphan);
            for &p in &z.contacts {
                h.u64(p as u64);
            }
            for &(p, c) in &z.cooldowns {
                h.u64(p as u64);
                h.f32(c);
            }
        }
        for p in &self.pulls {
            h.u64(p.victim as u64);
            h.u64(p.grasper as u64);
            h.f32(p.hit_time);
            h.vec3(p.to.unwrap_or(Vec3::NAN));
            h.f32(p.elapsed);
        }
        for c in &self.cannons {
            h.u64(c.owner as u64);
            h.u64(c.start);
            h.bool(c.firing);
            h.bool(c.stopping);
            h.vec3(c.to);
        }
        for &(p, c) in &self.cannon_clock {
            h.u64(p as u64);
            h.f32(c);
        }
        for c in &self.clouds {
            h.vec3(c.pos);
            h.u64(c.ends);
        }
        for &p in &self.fury {
            h.u64(p as u64);
        }
    }
}

/// This family's moments for the client (effects, sounds, animations): `AbilityEvent::Offence`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// Combust's heat wave appeared on `player` (`AppearSound`, `LoopSound`, `AppearAnimationID`).
    Combust {
        player: EntityId,
    },
    /// The heat wave blew up (`SpawnExplosion`; the blast itself is `SimEvent::Exploded`).
    CombustBlast {
        player: EntityId,
        pos: Vec3,
    },
    /// The Electro Orb left the hand (`FireProjectileVFX`).
    OrbFired {
        player: EntityId,
        pos: Vec3,
    },
    /// A plasma zone (or an Electrostorm) appeared (`_fxSpawnSound`).
    Zone {
        player: EntityId,
        pos: Vec3,
        radius: f32,
        storm: bool,
    },
    /// Conductivity healed `player` (`HealSound`).
    Conductivity {
        player: EntityId,
        armor: i32,
    },
    /// Dragon's Grasp: the chain flew (`ShootSound`), caught `victim` (`HitSound`, `ChainSnapVFX`), missed
    /// (`ReturnDragonVFX`), or the pull started (`PullSound`, `PullVFX`).
    GraspFired {
        player: EntityId,
    },
    Grasped {
        player: EntityId,
        victim: EntityId,
    },
    GraspMissed {
        player: EntityId,
        pos: Vec3,
    },
    Pulled {
        player: EntityId,
        victim: EntityId,
    },
    /// Aqua Cannon: the charge began (`CannonWindUpSound`), the beam (`CannonBlastSound`), the end.
    CannonCharge {
        player: EntityId,
    },
    CannonFire {
        player: EntityId,
    },
    CannonEnd {
        player: EntityId,
    },
    /// Ocean's Fury turned on (`StartSound`, VFX) or off.
    Fury {
        player: EntityId,
        on: bool,
    },
    /// A Smoke Cloud appeared (`CloudSpawnSound`).
    Cloud {
        player: EntityId,
        pos: Vec3,
        radius: f32,
    },
}

fn st(w: &mut World) -> &mut State {
    &mut w.abilities.as_mut().expect("abilities exist").offence
}

fn ev(events: &mut Vec<SimEvent>, player: EntityId, e: Event) {
    push(events, player, AbilityEvent::Offence(e));
}

fn def(w: &World, ability: u16) -> &AbilityDef {
    &w.cfg.abilities.abilities[ability as usize]
}

fn index(w: &World, class: Class) -> Option<u16> {
    w.cfg
        .abilities
        .abilities
        .iter()
        .position(|a| Class::of(&a.class) == Some(class))
        .map(|i| i as u16)
}

fn alive(w: &World, id: EntityId) -> bool {
    w.avatars.get(id as usize).is_some_and(|a| a.alive)
}

/// `PlayerController.CenterPosition`.
fn center(w: &World, id: EntityId) -> Vec3 {
    crate::ball::center(w, id)
}

fn closest(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-12 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
}

/// The player's body collider touches the sphere (`OnTriggerEnter` / `OnTriggerStay` of a trigger sphere).
fn touches(w: &World, v: EntityId, c: Vec3, r: f32) -> bool {
    let a = &w.avatars[v as usize];
    let (_, (ba, bb, br)) = a.hitboxes(&w.cfg);
    a.alive && c.distance(closest(c, ba, bb)) <= r + br
}

/// The champion's passive class, whatever `PassiveAbility.SetCanBeTriggered` says: this family's passives ignore
/// it (their `SetCanBeTriggered` are empty).
fn passive_class(w: &World, id: EntityId) -> Option<(u16, Class)> {
    let p = kit(w, id)?.passive?;
    Some((p, class_of(w, p)?))
}

/// `ImmobilizeStatus` (id `"ImmobilizeStatus"` whatever applies it, `RefreshDuration`): a second one only refreshes
/// the first one's duration.
fn immobilize(
    w: &mut World,
    victim: EntityId,
    source: EntityId,
    ability: u16,
    secs: f32,
    events: &mut Vec<SimEvent>,
) {
    if let Some(k) = kit_mut(w, victim) {
        if let Some(s) = k
            .statuses
            .iter_mut()
            .find(|s| s.kind == StatusKind::Immobilize)
        {
            s.remaining = Some(secs);
            return;
        }
    }
    add_status(
        w,
        victim,
        status(StatusKind::Immobilize, ability, source, Some(secs), 0.0),
        Reapply::AddAsNew,
        events,
    );
}

fn status(
    kind: StatusKind,
    ability: u16,
    source: EntityId,
    secs: Option<f32>,
    amount: f32,
) -> Status {
    Status {
        kind,
        ability,
        source: Some(source),
        remaining: secs,
        stacks: 0,
        amount,
        timer: 0.0,
    }
}

// ---------------------------------------------------------------- the core's hooks

/// `ActiveAbility.CanBePerformed` of this family's classes: none overrides it.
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
    let Some(ability) = index(w, class) else {
        return;
    };
    let tick = w.tick;
    let dt = w.cfg.dt;
    let v = |k: &str| def.value(level, k);
    match class {
        Class::Combust => {
            // `CombustBehaviour.Perform`: the burn's numbers, the aura, the channel (no `PowerUp`).
            let burn_dps = ability_damage(w, id, v("BurnDamagePercentPerSecond") * 0.01) as i32;
            st(w).auras.push(Aura {
                owner: id,
                ability,
                level,
                radius: v("HeatWaveRange"),
                start: tick,
                ends: tick + ticks(v("HeatWaveDuration"), dt) as u64,
                age: 0.0,
                last_apply: 0.0,
                inside: Vec::new(),
                in_range: Vec::new(),
                burn_dps,
            });
            channel(w, id, def.constant("ChannelDuration"), false);
            ev(events, id, Event::Combust { player: id });
        }
        Class::ElectroOrb => {
            // `PlayFireFX`: the channel, then the orb after `AnimationDelay`.
            channel(w, id, def.constant("ChannelTime"), false);
            let at = tick + ticks(def.constant("AnimationDelay"), dt) as u64;
            st(w).pending.push(Pending {
                at,
                owner: id,
                ability,
                level,
                slot: slot as u8,
                what: Spawn::Orb,
            });
        }
        Class::Electrostorm => {
            // `ChannelAbility(_abilityChannelTime)` (with `PowerUp`), the storm `_abilityDelayTime` later.
            channel(w, id, def.constant("_abilityChannelTime"), true);
            let at = tick + ticks(def.constant("_abilityDelayTime"), dt) as u64;
            st(w).pending.push(Pending {
                at,
                owner: id,
                ability,
                level,
                slot: slot as u8,
                what: Spawn::Storm,
            });
        }
        Class::DragonsGrasp => {
            // `DragonsGraspBehaviour.Perform`: the chain from the camera's shot ray (this step's look).
            st(w).pending.push(Pending {
                at: tick,
                owner: id,
                ability,
                level,
                slot: slot as u8,
                what: Spawn::Grasp,
            });
            channel(w, id, def.constant("AnimationLockDelay"), false);
            ev(events, id, Event::GraspFired { player: id });
        }
        Class::AquaCannon => {
            // `AquaCannonBehaviour.Perform`: immobilised and channelling for the charge and the beam.
            let charge = v("ChargeTime");
            let full = v("Duration") + charge;
            st(w).cannons.retain(|c| c.owner != id);
            st(w).cannons.push(Cannon {
                owner: id,
                ability,
                level,
                start: tick,
                fire_at: tick + ticks(charge, dt) as u64,
                ends: tick + ticks(full, dt) as u64,
                firing: false,
                stopping: false,
                from: Vec3::ZERO,
                to: Vec3::ZERO,
            });
            immobilize(w, id, id, ability, full, events);
            channel(w, id, full, false);
            ev(events, id, Event::CannonCharge { player: id });
        }
        Class::SmokeCloud => {
            // `SmokeCloudAbility.Perform`: the cloud at the feet, scaled to `CloudRadius`, for `CloudDuration`.
            let pos = w.avatars[id as usize].pos;
            let radius = v("CloudRadius");
            st(w).clouds.push(Cloud {
                owner: id,
                pos,
                radius,
                start: tick,
                ends: tick + ticks(v("CloudDuration"), dt) as u64,
            });
            ev(
                events,
                id,
                Event::Cloud {
                    player: id,
                    pos,
                    radius,
                },
            );
        }
        _ => {}
    }
}

/// `ICancelableAbility.Cancel` after `CancelActiveAbilityRPC`. The slot's token was cancelled, and the original's
/// awaits suppress the cancellation (`AsyncHelper.WaitForSeconds` → `SuppressCancellationThrow`), so the pending
/// `ApplyCooldown` and `DeactivateAbility` run at once; then the cannon stops.
pub(crate) fn cancel(
    w: &mut World,
    id: EntityId,
    _slot: usize,
    class: Class,
    _events: &mut Vec<SimEvent>,
) {
    // The core already started the cooldown (the slot's pending duration returns at once on a cancel).
    if class == Class::AquaCannon {
        stop_cannon(w, id);
    }
}

/// `IInterruptibleAbility.Interrupt` of every slot (`PlayerAbilities.InterruptAbilities`): only the Aqua Cannon
/// is interruptible, and it only stops its behaviour (the slot's cooldown waits for its duration as usual).
pub fn interrupt(w: &mut World, id: EntityId) {
    stop_cannon(w, id);
}

/// `AquaCannonBehaviour.Cancel`: `_cts.TryCancel()`.
fn stop_cannon(w: &mut World, id: EntityId) {
    if let Some(c) = w
        .abilities
        .as_mut()
        .and_then(|s| s.offence.cannons.iter_mut().find(|c| c.owner == id))
    {
        c.stopping = true;
    }
}

/// Before anyone moves (after the core's presses and timers): burns tick, delayed spawns, projectiles fly, the
/// cannon's own cancel key, the pulls.
pub(crate) fn before(w: &mut World, cmd: &mut [Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    if w.abilities.is_none() {
        return;
    }
    burns(w, events);
    auras_end(w, events);
    orbs(w, events);
    grasps(w, events);
    // `AquaCannonBehaviour.Update`: `Ability1` (52) pressed again while it runs cancels the slot (not on the
    // press that started it, inferred: the behaviour is enabled by that press's RPC).
    let tick = w.tick;
    let pressing: Vec<EntityId> = st(w)
        .cannons
        .iter()
        .filter(|c| !c.stopping && c.start != tick)
        .map(|c| c.owner)
        .filter(|&o| {
            cmd.get(o as usize)
                .copied()
                .flatten()
                .is_some_and(|i| i.ability == Some(0))
        })
        .collect();
    for o in pressing {
        super::cancel(w, o, 0, events);
    }
    pulls(w, cmd, events);
}

/// After the step's moves and shots: auras, zones and the cannon (their `Update`s), Ocean's Fury on heals and
/// downs.
pub(crate) fn after_step(w: &mut World, _cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    if w.abilities.is_none() {
        return;
    }
    pull_land(w);
    spawn_pending(w, events);
    auras(w, events);
    zones(w, events);
    cannons(w, events);
    clouds(w);
    // `OnHealOccurred`, `PlayerDowned` → `SetStatus`.
    let touched: Vec<EntityId> = events
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Healed { player, .. } => Some(player),
            SimEvent::Downed { victim, .. } => Some(victim),
            _ => None,
        })
        .collect();
    for p in touched {
        fury(w, p, events);
    }
}

/// The player's movement this step: an `ImmobilizeStatus` zeroes the velocity and turns gravity off
/// (`SetImmobilizeState`, `OnUpdate`); a pull moves the body (`Rigidbody.MovePosition`).
pub(crate) fn mods(w: &World, id: EntityId, m: &mut Mods) {
    let Some(s) = w.abilities.as_ref() else {
        return;
    };
    if let Some(p) = s
        .offence
        .pulls
        .iter()
        .find(|p| p.victim == id && p.to.is_some())
    {
        m.velocity = Some(p.vel);
    } else if super::has_status(w, id, StatusKind::Immobilize) {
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

/// `victim` took `lost` from `attacker`: Spiritual Presence (`OnDealtDamage` of the grasp), Ocean's Fury
/// (`OnDamageTaken`).
pub(crate) fn on_damaged(
    w: &mut World,
    victim: EntityId,
    attacker: Option<EntityId>,
    cause: DamageCause,
    _lost: i32,
    events: &mut Vec<SimEvent>,
) {
    if let (Some(a), DamageCause::Ability { ability }) = (attacker, cause) {
        if let Some((p, Class::SpiritualPresence)) = passive_class(w, a) {
            let d = def(w, p);
            let trigger = d.trigger_ability.as_deref();
            if trigger.is_some_and(|t| def(w, ability).id == t) {
                let level = kit(w, a).map_or(0, |k| k.level);
                let secs = d.value(level, "StatusData.Duration");
                let mult = 1.0 - d.value(level, "StatusData.DamageReductionPercentage") * 0.01;
                add_status(
                    w,
                    a,
                    status(StatusKind::Defence, p, a, Some(secs), mult),
                    Reapply::RefreshDuration,
                    events,
                );
            }
        }
    }
    fury(w, victim, events);
}

/// The player respawned or died: drop what this family keeps for them.
pub(crate) fn forget(w: &mut World, id: EntityId) {
    let Some(s) = w.abilities.as_mut().map(|s| &mut s.offence) else {
        return;
    };
    s.burns.retain(|b| b.victim != id);
    // `OnPlayerDisabled`: the heat wave goes without its blast.
    s.auras.retain(|a| a.owner != id);
    for a in &mut s.auras {
        a.inside.retain(|&p| p != id);
        a.in_range.retain(|&p| p != id);
    }
    // (inferred) a dead player's pending orb, orbs and chains go with his controller.
    s.pending.retain(|p| p.owner != id);
    s.orbs.retain(|o| o.owner != id);
    s.grasps.retain(|g| g.owner != id);
    s.pulls.retain(|p| p.victim != id && p.grasper != id);
    s.cannons.retain(|c| c.owner != id);
    s.cannon_clock.retain(|c| c.0 != id);
    s.fury.retain(|&p| p != id);
    // The storm despawns with its user (`OnPlayerDisabled`); a plasma zone stays but its `SourcePlayer` is gone.
    s.zones.retain(|z| !(z.storm && z.owner == id));
    for z in &mut s.zones {
        if z.owner == id {
            z.orphan = true;
        }
        z.contacts.retain(|&p| p != id);
    }
}

// ---------------------------------------------------------------- Combust + Inescapable Heat

/// `new BurnStatus(...)` + `AddStatusEffect`: a burning player only gets the duration refreshed.
fn add_burn(
    w: &mut World,
    victim: EntityId,
    source: EntityId,
    ability: u16,
    level: u8,
    dps: i32,
    events: &mut Vec<SimEvent>,
) {
    let d = def(w, ability);
    let (dur, tick) = (
        d.value(level, "BurnDuration"),
        d.value(level, "BurnTickInSeconds"),
    );
    if let Some(b) = st(w).burns.iter_mut().find(|b| b.victim == victim) {
        b.remaining = dur;
        return;
    }
    st(w).burns.push(Burn {
        victim,
        source,
        ability,
        dps,
        tick,
        remaining: dur,
        clock: 0.0,
    });
    add_status(
        w,
        victim,
        status(StatusKind::Burn, ability, source, None, dps as f32),
        Reapply::AddAsNew,
        events,
    );
    // `OnApply` → `BurnStatus.OnBurnApplied` (static): every living Inescapable Heat holder speeds up.
    let holders: Vec<(EntityId, u16, u8)> = w
        .abilities
        .as_ref()
        .map(|s| {
            s.kits
                .iter()
                .filter_map(|(&p, k)| Some((p, k.passive?, k.level)))
                .collect()
        })
        .unwrap_or_default();
    for (p, passive, level) in holders {
        if class_of(w, passive) != Some(Class::InescapableHeat) || !alive(w, p) {
            continue;
        }
        let d = def(w, passive);
        let (pct, secs) = (
            d.value(level, "StatusData.PercentageAmount"),
            d.value(level, "StatusData.Duration"),
        );
        add_status(
            w,
            p,
            status(StatusKind::Speed, passive, p, Some(secs), pct),
            Reapply::RefreshDuration,
            events,
        );
        push(events, p, AbilityEvent::Passive { player: p });
    }
}

/// `PlayerStatusEffects.Update` for burns: `OnUpdate` (the damage tick), then the duration.
fn burns(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let list: Vec<EntityId> = st(w).burns.iter().map(|b| b.victim).collect();
    for victim in list {
        let Some(b) = st(w).burns.iter_mut().find(|b| b.victim == victim) else {
            continue;
        };
        b.clock += dt;
        let due = b.clock >= b.tick - EPS;
        if due {
            b.clock -= b.tick;
        }
        let b = b.clone();
        if due && alive(w, victim) {
            // `(float)DamagePerSecond * TickTime * DefenceMultiplier * Source.OffenceMultiplier`, `(int)`.
            let d = (b.dps as f32 * b.tick * damage_mult(w, Some(b.source), victim)) as i32;
            push(
                events,
                b.source,
                AbilityEvent::Hit {
                    target: victim,
                    damage: d,
                },
            );
            w.damage(
                victim,
                Some(b.source),
                DamageCause::Ability { ability: b.ability },
                d,
                false,
                false,
                events,
            );
        }
        // The damage may have killed (and so forgotten) the victim.
        let Some(b) = w
            .abilities
            .as_mut()
            .and_then(|s| s.offence.burns.iter_mut().find(|b| b.victim == victim))
        else {
            continue;
        };
        b.remaining -= dt;
        if b.remaining <= 0.0 {
            let ability = b.ability;
            st(w).burns.retain(|b| b.victim != victim);
            remove_status(w, victim, StatusKind::Burn, ability, events);
        }
    }
}

/// The heat wave's end (`WaitForSeconds(HeatWaveDuration)` → `SpawnExplosion`, before the aura's own `Update`).
fn auras_end(w: &mut World, events: &mut Vec<SimEvent>) {
    let tick = w.tick;
    let done: Vec<Aura> = st(w)
        .auras
        .iter()
        .filter(|a| tick >= a.ends)
        .cloned()
        .collect();
    st(w).auras.retain(|a| tick < a.ends);
    for a in done {
        if !alive(w, a.owner) {
            continue;
        }
        let d = def(w, a.ability).clone();
        let mut data = explosion_data(&d, a.level, "ExplosionData");
        // `CombustBehaviour.SpawnExplosion`: `explosionData.DamageToPlayers *= 0.01f`.
        data.damage_to_players *= 0.01;
        let pos = center(w, a.owner);
        ev(
            events,
            a.owner,
            Event::CombustBlast {
                player: a.owner,
                pos,
            },
        );
        explode(w, a.owner, a.ability, pos, &data, events);
    }
}

/// The aura's triggers and `Update`: enemies entering are burnt and remembered, those remembered are re-burnt every
/// `BurnReapplyInterval`.
fn auras(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let owners: Vec<EntityId> = st(w).auras.iter().map(|a| a.owner).collect();
    for owner in owners {
        let Some(a) = st(w).auras.iter().find(|a| a.owner == owner).cloned() else {
            continue;
        };
        let c = w.avatars[owner as usize].pos + Vec3::Y * AURA_HEIGHT;
        let now: Vec<EntityId> = (0..w.avatars.len() as EntityId)
            .filter(|&v| touches(w, v, c, a.radius))
            .collect();
        let entered: Vec<EntityId> = now
            .iter()
            .copied()
            .filter(|v| !a.inside.contains(v))
            .collect();
        let mut in_range: Vec<EntityId> = a
            .in_range
            .iter()
            .copied()
            .filter(|v| now.contains(v))
            .collect();
        for v in entered {
            // `OnTriggerEnter`: not the user, not immune, not a teammate.
            if v == owner || super::immune(w, v) || teammates(w, owner, v) {
                continue;
            }
            in_range.push(v);
            add_burn(w, v, owner, a.ability, a.level, a.burn_dps, events);
        }
        // `PhotonNetwork.Time - timestamp` of the perform.
        let age = (w.tick - a.start) as f32 * dt;
        let interval = def(w, a.ability).value(a.level, "BurnReapplyInterval");
        let mut last = a.last_apply;
        if age - last >= interval - EPS {
            for &v in &in_range {
                add_burn(w, v, owner, a.ability, a.level, a.burn_dps, events);
            }
            last += interval;
        }
        if let Some(a) = st(w).auras.iter_mut().find(|a| a.owner == owner) {
            (a.inside, a.in_range, a.age, a.last_apply) = (now, in_range, age, last);
        }
    }
}

// ---------------------------------------------------------------- Electro Orb + Conductivity, Electrostorm

fn spawn_pending(w: &mut World, events: &mut Vec<SimEvent>) {
    let tick = w.tick;
    let due: Vec<Pending> = st(w)
        .pending
        .iter()
        .filter(|p| tick >= p.at)
        .cloned()
        .collect();
    st(w).pending.retain(|p| tick < p.at);
    for p in due {
        if !alive(w, p.owner) {
            continue;
        }
        if p.what == Spawn::Storm {
            // `ElectrostormBehaviour.Initialize`: follows the user, `Radius + _colliderMarginSize`, `Duration`.
            let d = def(w, p.ability);
            let (radius, dur) = (d.value(p.level, "Radius"), d.value(p.level, "Duration"));
            let pos = w.avatars[p.owner as usize].pos;
            new_zone(
                w,
                p.owner,
                p.ability,
                p.level,
                pos,
                radius,
                STORM_MARGIN,
                dur,
                true,
                events,
            );
            continue;
        }
        let (Some((from, ray)), Some(cam)) = (w.shot_ray(p.owner), w.camera(p.owner)) else {
            continue;
        };
        // The orb: from the shot ray's origin towards `AimPosition` (`ElectroOrbAbility.Perform`); the chain: along
        // the shot ray (`DragonsGraspBehaviour.Perform`).
        let dir = match p.what {
            Spawn::Orb => (cam.position + cam.forward * AIM_DISTANCE - from).normalize_or_zero(),
            _ => ray.normalize_or_zero(),
        };
        let s = st(w);
        s.next += 1;
        let shot = Shot {
            id: s.next,
            owner: p.owner,
            ability: p.ability,
            level: p.level,
            slot: p.slot,
            start: from,
            dir,
            age: 0,
            pos: from,
        };
        if p.what == Spawn::Orb {
            s.orbs.push(shot);
            ev(
                events,
                p.owner,
                Event::OrbFired {
                    player: p.owner,
                    pos: from,
                },
            );
        } else {
            s.grasps.push(shot);
        }
    }
}

/// `Projectile.GetPositionByTime` of an ability's `ProjectileData` (no gravity in this family).
pub fn shot_position(w: &World, s: &Shot, t: f32) -> Vec3 {
    let (speed, accel) = projectile_data(w, s);
    let mut tv = t;
    if accel != 0.0 {
        let stop = -speed / accel;
        if stop > 0.0 {
            tv = t.min(stop);
        }
    }
    s.start + s.dir * (speed * tv + accel * tv * tv * 0.5)
}

/// (speed, acceleration): the Electro Orb's class-level `ProjectileData`, the grasp's per level.
fn projectile_data(w: &World, s: &Shot) -> (f32, f32) {
    let d = def(w, s.ability);
    let v = |k: &str| {
        d.constants
            .get(&format!("ProjectileData.{k}"))
            .copied()
            .unwrap_or_else(|| d.value(s.level, &format!("ProjectileData.{k}")))
    };
    (v("Speed"), v("Acceleration"))
}

fn lifetime(w: &World, s: &Shot) -> f32 {
    let d = def(w, s.ability);
    d.constants
        .get("ProjectileData.Lifetime")
        .copied()
        .unwrap_or_else(|| d.value(s.level, "ProjectileData.Lifetime"))
}

/// The orbs fly (`Projectile.Update` / `FixedUpdate`); whatever they touch makes the zone
/// (`ElectroOrbProjectile.HandleCollisionEnter`), and they despawn (`DespawnsOnCollision`).
fn orbs(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let list: Vec<Shot> = st(w).orbs.clone();
    for s in list {
        let age = s.age + 1;
        let t = age as f32 * dt;
        if t > lifetime(w, &s) {
            st(w).orbs.retain(|o| o.id != s.id);
            continue;
        }
        let to = shot_position(w, &s, t);
        match crate::projectile::sweep(w, s.owner, s.pos, to, ORB_SIZE, false) {
            Some(hit) => {
                st(w).orbs.retain(|o| o.id != s.id);
                let d = def(w, s.ability);
                let (radius, dur) = (
                    d.value(s.level, "ZoneSize"),
                    d.value(s.level, "ZoneDuration"),
                );
                new_zone(
                    w,
                    s.owner,
                    s.ability,
                    s.level,
                    hit.point,
                    radius,
                    ORB_ZONE_MARGIN,
                    dur,
                    false,
                    events,
                );
            }
            None => {
                if let Some(o) = st(w).orbs.iter_mut().find(|o| o.id == s.id) {
                    (o.age, o.pos) = (age, to);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn new_zone(
    w: &mut World,
    owner: EntityId,
    ability: u16,
    level: u8,
    pos: Vec3,
    radius: f32,
    margin: f32,
    duration: f32,
    storm: bool,
    events: &mut Vec<SimEvent>,
) {
    let (tick, dt) = (w.tick, w.cfg.dt);
    let s = st(w);
    s.next += 1;
    let zone = Zone {
        id: s.next,
        owner,
        ability,
        level,
        pos,
        radius,
        trigger: radius + margin,
        start: tick,
        ends: tick + ticks(duration, dt) as u64,
        storm,
        orphan: false,
        contacts: Vec::new(),
        cooldowns: Vec::new(),
    };
    s.zones.push(zone);
    ev(
        events,
        owner,
        Event::Zone {
            player: owner,
            pos,
            radius,
            storm,
        },
    );
}

/// The zones' triggers and `DamagingAreaBehaviour.Update`.
fn zones(w: &mut World, events: &mut Vec<SimEvent>) {
    let (dt, tick) = (w.cfg.dt, w.tick);
    // `PoolObjectDespawner.Despawn(duration)`.
    st(w).zones.retain(|z| tick < z.ends);
    let ids: Vec<u32> = st(w).zones.iter().map(|z| z.id).collect();
    for id in ids {
        let Some(mut z) = st(w).zones.iter().find(|z| z.id == id).cloned() else {
            continue;
        };
        if z.storm {
            z.pos = w.avatars[z.owner as usize].pos;
        }
        // `OnTriggerEnter` / `Exit`: every player body (`OurPlayer`, `Player`, `BotPlayer`), the owner included.
        let now: Vec<EntityId> = (0..w.avatars.len() as EntityId)
            .filter(|&v| touches(w, v, z.pos, z.trigger))
            .collect();
        for &v in &now {
            if !z.contacts.contains(&v) && !z.cooldowns.iter().any(|c| c.0 == v) {
                z.cooldowns.push((v, 0.0));
            }
        }
        z.contacts = now;
        // The Electrostorm's ability is no `IDamagingAbility`: `ApplyDamage` throws on the first player, so its
        // `Update` never gets further (`DamagingAreaBehaviour.cs:116`, `CombatHelper.ProcessHitDamage`).
        if !z.storm {
            let d = def(w, z.ability).clone();
            let v = |k: &str| d.value(z.level, k);
            let interval = v("ZoneTickInterval");
            let pct = v("ZoneDamageMultiplier") * interval;
            for p in z.contacts.clone() {
                // `CanApplyDamageTick`: a missing cooldown is added as 0; > 0 or dead: no tick.
                let cd = match z.cooldowns.iter().find(|c| c.0 == p) {
                    Some(c) => c.1,
                    None => {
                        z.cooldowns.push((p, 0.0));
                        0.0
                    }
                };
                if cd > 0.0 || !alive(w, p) {
                    continue;
                }
                if !z.orphan {
                    zone_hit(w, &z, p, pct, &d, events);
                }
                match z.cooldowns.iter_mut().find(|c| c.0 == p) {
                    Some(c) => c.1 = interval,
                    None => z.cooldowns.push((p, interval)),
                }
            }
            for c in &mut z.cooldowns {
                c.1 -= dt;
            }
            z.cooldowns.retain(|c| c.1 >= 0.0);
        }
        if let Some(slot) = st(w).zones.iter_mut().find(|x| x.id == id) {
            *slot = z;
        }
    }
}

/// `DamagingAreaBehaviour.ApplyDamage` → `ElectroOrbZone.OnPlayerHit` → `ConductivityBehaviour.OnPlayerHit`.
fn zone_hit(
    w: &mut World,
    z: &Zone,
    p: EntityId,
    pct: f32,
    d: &AbilityDef,
    events: &mut Vec<SimEvent>,
) {
    let dealt = hit_player(w, z.owner, p, z.ability, pct, 0.0, events);
    if dealt > 0 {
        let (amount, secs) = (
            d.value(z.level, "ZoneSlowData.PercentageAmount"),
            d.value(z.level, "ZoneSlowData.Duration"),
        );
        add_status(
            w,
            p,
            status(StatusKind::Speed, z.ability, z.owner, Some(secs), amount),
            Reapply::RefreshDuration,
            events,
        );
    }
    // Conductivity: only the zone's owner, in his own zone, not immune, armour not full.
    if p != z.owner || !alive(w, p) || super::immune(w, p) {
        return;
    }
    let Some((passive, Class::Conductivity)) = passive_class(w, p) else {
        return;
    };
    let level = kit(w, p).map_or(0, |k| k.level);
    let a = &w.avatars[p as usize];
    if a.armor >= a.max_armor {
        return;
    }
    let zone_duration = d.value(z.level, "ZoneDuration");
    let num = def(w, passive).value(level, "HealPercentagePerSecond") / zone_duration;
    let heal = (a.max_armor as f32 * (num * 0.01)).ceil() as i32;
    if heal <= 0 {
        return;
    }
    let a = &mut w.avatars[p as usize];
    let before = a.armor;
    a.armor = (a.armor + heal).min(a.max_armor);
    let armor = a.armor - before;
    events.push(SimEvent::Healed {
        player: p,
        health: 0,
        armor,
    });
    ev(events, p, Event::Conductivity { player: p, armor });
    push(events, p, AbilityEvent::Passive { player: p });
}

// ---------------------------------------------------------------- Dragon's Grasp + Spiritual Presence

/// The chain flies: players first with the big sphere, then terrain with the small one (`HandleCollisions` with
/// `_seperateTerrainCollision`); its lifetime ends it as a miss.
fn grasps(w: &mut World, events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let list: Vec<Shot> = st(w).grasps.clone();
    for s in list {
        let age = s.age + 1;
        let t = age as f32 * dt;
        if t > lifetime(w, &s) {
            // `OnProjectileDespawned` with no `TargetHit`: the refund.
            st(w).grasps.retain(|g| g.id != s.id);
            miss(w, &s, s.pos, events);
            continue;
        }
        let to = shot_position(w, &s, t);
        let hit = body_sweep(w, s.owner, s.pos, to, GRASP_SIZE).or_else(|| {
            crate::projectile::sweep(w, s.owner, s.pos, to, GRASP_TERRAIN_SIZE, false)
                .map(|c| (c.target, c.point))
        });
        let Some((target, point)) = hit else {
            if let Some(g) = st(w).grasps.iter_mut().find(|g| g.id == s.id) {
                (g.age, g.pos) = (age, to);
            }
            continue;
        };
        st(w).grasps.retain(|g| g.id != s.id);
        grasp_hit(w, &s, target, point, events);
    }
}

/// `Physics.SphereCast` against player bodies and heads only.
fn body_sweep(w: &World, owner: EntityId, a: Vec3, b: Vec3, r: f32) -> Option<(Target, Vec3)> {
    let len = a.distance(b);
    let n = ((len / (r * 0.5)).ceil() as usize).clamp(1, 4096);
    for k in 1..=n {
        let c = a.lerp(b, k as f32 / n as f32);
        for v in w.avatars.iter().filter(|v| v.alive && v.id != owner) {
            let ((ha, hb, hr), (ba, bb, br)) = v.hitboxes(&w.cfg);
            if c.distance(closest(c, ha, hb)) < hr + r || c.distance(closest(c, ba, bb)) < br + r {
                return Some((Target::Avatar(v.id), c));
            }
        }
    }
    None
}

/// `OnProjectileHit` → `DragonsGraspHitRPC`, then `DamagingProjectile.HandleCollisionEnter`'s damage.
fn grasp_hit(w: &mut World, s: &Shot, target: Target, point: Vec3, events: &mut Vec<SimEvent>) {
    let owner = s.owner;
    let d = def(w, s.ability).clone();
    let v = |k: &str| d.value(s.level, k);
    match target {
        Target::Avatar(victim) => {
            // A teammate (or oneself) stops the chain without anything happening, and no refund (`TargetHit` set).
            if teammates(w, owner, victim) {
                return;
            }
            if !alive(w, victim) {
                reduce_cooldown(w, owner, s.slot as usize, v("RefundOnMiss"));
                return;
            }
            interrupt(w, victim);
            immobilize(w, victim, owner, s.ability, v("ImmobilizeDuration"), events);
            ev(
                events,
                owner,
                Event::Grasped {
                    player: owner,
                    victim,
                },
            );
            let hit_time = w.tick as f32 * w.cfg.dt;
            let total = v("ImmobilizeDuration") + v("PullDuration");
            let s_ = st(w);
            s_.pulls.retain(|p| p.victim != victim);
            s_.pulls.push(Pull {
                victim,
                grasper: owner,
                ability: s.ability,
                hit_time,
                total,
                to: None,
                speed: 0.0,
                duration: 0.0,
                elapsed: 0.0,
                vel: Vec3::ZERO,
            });
            // `GetDamageMultiplier` = `DamagePercent * 0.01`.
            hit_player(
                w,
                owner,
                victim,
                s.ability,
                v("DamagePercent") * 0.01,
                0.0,
                events,
            );
        }
        Target::Piece(pid) => {
            // A build: `DragonsGraspHitRPC(-1)` refunds; the chain still deals its ability damage to it
            // (`ProcessHitDamage`: 0 + ability damage, times the offence multiplier).
            reduce_cooldown(w, owner, s.slot as usize, v("RefundOnMiss"));
            let dmg = ability_damage(w, owner, v("DamagePercent") * 0.01) * offence_mult(w, owner);
            super::hit_piece(w, owner, pid, dmg as i32, events);
            ev(
                events,
                owner,
                Event::GraspMissed {
                    player: owner,
                    pos: point,
                },
            );
        }
        // Map geometry and props (inferred for props: no damage): no `TargetHit`, the despawn refunds.
        _ => miss(w, s, point, events),
    }
}

fn miss(w: &mut World, s: &Shot, pos: Vec3, events: &mut Vec<SimEvent>) {
    let refund = def(w, s.ability).value(s.level, "RefundOnMiss");
    reduce_cooldown(w, s.owner, s.slot as usize, refund);
    ev(
        events,
        s.owner,
        Event::GraspMissed {
            player: s.owner,
            pos,
        },
    );
}

/// The grasped: turned towards the grasper and without input while immobilised (`RotatePlayerToPosition`,
/// `ThirdPersonInput.enabled = false`), then pulled in front of him (`DragonsGraspBehaviour.FixedUpdate`).
fn pulls(w: &mut World, cmd: &mut [Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let dt = w.cfg.dt;
    let now = w.tick as f32 * dt;
    let list: Vec<Pull> = st(w).pulls.clone();
    for mut p in list {
        let (victim, grasper) = (p.victim, p.grasper);
        if !alive(w, victim) || !alive(w, grasper) {
            st(w).pulls.retain(|x| x.victim != victim);
            continue;
        }
        if p.to.is_none() {
            if super::has_status(w, victim, StatusKind::Immobilize) {
                let rate = def(w, p.ability)
                    .constant("PlayerRotationSpeed")
                    .to_radians()
                    * dt;
                let a = &w.avatars[victim as usize];
                let to = center(w, grasper) - center(w, victim);
                // Bevy yaw: 0 faces -Z, positive turns left.
                let want = (-to.x).atan2(-to.z);
                let mut diff = (want - a.yaw).rem_euclid(std::f32::consts::TAU);
                if diff > std::f32::consts::PI {
                    diff -= std::f32::consts::TAU;
                }
                let yaw = a.yaw + diff.clamp(-rate, rate);
                if let Some(i) = cmd.get_mut(victim as usize).and_then(Option::as_mut) {
                    (i.yaw, i.pitch, i.move_x, i.move_y, i.jump) = (yaw, a.pitch, 0.0, 0.0, false);
                }
                continue;
            }
            // The status is gone: the pull to `grasper + forward * PullPositionZOffset + right * XOffset` over
            // what is left of `ImmobilizeDuration + PullDuration` since the hit.
            let d = def(w, p.ability);
            let (zo, xo) = (
                d.constant("PullPositionZOffset"),
                d.constant("PullPositionXOffset"),
            );
            let g = &w.avatars[grasper as usize];
            let (fwd, right) = g.basis();
            let end = g.pos + fwd * zo + right * xo;
            let from = w.avatars[victim as usize].pos;
            p.duration = p.hit_time + p.total - now;
            p.speed = from.distance(end) / p.duration.max(dt);
            p.to = Some(end);
            ev(
                events,
                grasper,
                Event::Pulled {
                    player: grasper,
                    victim,
                },
            );
        }
        if p.elapsed >= p.duration - EPS {
            st(w).pulls.retain(|x| x.victim != victim);
            continue;
        }
        // `Vector3.MoveTowards(position, end, distance / duration * fixedDeltaTime)`.
        let end = p.to.expect("set above");
        let pos = w.avatars[victim as usize].pos;
        let gap = end - pos;
        let step = gap.clamp_length_max(p.speed * dt);
        p.vel = step / dt;
        p.elapsed += dt;
        if matches!(w.avatars[victim as usize].kind, AvatarKind::Dummy { .. }) {
            // Dummies do not run the movement step (inferred: their body is moved directly).
            w.avatars[victim as usize].pos += step;
        }
        // After the last step the body lands on the ground under the head (`pull_land`).
        if let Some(x) = st(w).pulls.iter_mut().find(|x| x.victim == victim) {
            *x = p;
        }
    }
}

// ---------------------------------------------------------------- Aqua Cannon + Ocean's Fury

/// `AquaCannonBehaviour.Update` and the end of `Perform`.
fn cannons(w: &mut World, events: &mut Vec<SimEvent>) {
    let (tick, dt) = (w.tick, w.cfg.dt);
    let owners: Vec<EntityId> = st(w).cannons.iter().map(|c| c.owner).collect();
    for owner in owners {
        let Some(mut c) = st(w).cannons.iter().find(|c| c.owner == owner).cloned() else {
            continue;
        };
        // `OnDiveStateChanged(true)`, `PlayerDowned` → `Cancel`.
        let a = &w.avatars[owner as usize];
        if a.dive != Dive::None || a.downed.is_some() {
            c.stopping = true;
        }
        if c.stopping || tick >= c.ends {
            // The rest of `Perform`: the immobilisation and the channel go, the beam stops.
            st(w).cannons.retain(|x| x.owner != owner);
            remove_status(w, owner, StatusKind::Immobilize, c.ability, events);
            if c.stopping {
                if let Some(k) = kit_mut(w, owner) {
                    (k.channel, k.power_up) = (0.0, false);
                }
            }
            ev(events, owner, Event::CannonEnd { player: owner });
            continue;
        }
        if tick < c.fire_at {
            continue;
        }
        if !c.firing {
            c.firing = true;
            ev(events, owner, Event::CannonFire { player: owner });
        }
        let d = def(w, c.ability).clone();
        let v = |k: &str| d.value(c.level, k);
        let (max, dist_from) = (v("MaxDistance"), d.constant("CannonDistanceFromPlayer"));
        // `UpdateAiming`: the crosshair's point beyond `MinDistanceToUseCrosshairsAimPoint`, else `MaxDistance`
        // along the shot ray; the lerp's `deltaTime * MovementSmoothFactor` is 1 at 20 Hz.
        let Some((ro, rd)) = w.shot_ray(owner) else {
            continue;
        };
        let aim = match w.aim_point(owner, max) {
            Some(p)
                if p.distance(ro) < max - EPS
                    && p.distance(ro) > d.constant("MinDistanceToUseCrosshairsAimPoint") =>
            {
                p
            }
            _ => ro + rd * max,
        };
        let origin = center(w, owner) + Vec3::Y * d.constant("CannonHeightOffset");
        let dir = (aim - origin).normalize_or_zero();
        // `PopulateAquaCannonContactPoints`: what stops the beam (builds and map, a ray here for the 0.15 sphere,
        // inferred), then every enemy body within `PlayerHitRadius` of it.
        let mut stop: Option<(f32, Option<u32>)> = w.solid_ray(origin, dir, max).map(|t| (t, None));
        if let Some((t, pid)) = w
            .piece_hits(origin, dir, stop.map_or(max, |s| s.0 + EPS))
            .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            if stop.is_none_or(|s| t <= s.0 + EPS) {
                stop = Some((t, Some(pid)));
            }
        }
        let reach = stop.map_or(max + dist_from, |s| s.0);
        let r = v("PlayerHitRadius");
        let end = origin + dir * reach;
        let victims: Vec<EntityId> = w
            .avatars
            .iter()
            .filter(|t| t.alive && t.id != owner && !teammates(w, owner, t.id))
            .filter(|t| {
                let (_, (ba, bb, br)) = t.hitboxes(&w.cfg);
                let n = ((reach / (r * 0.5)).ceil() as usize).clamp(1, 4096);
                (0..=n).any(|k| {
                    let p = origin.lerp(end, k as f32 / n as f32);
                    p.distance(closest(p, ba, bb)) <= br + r
                })
            })
            .map(|t| t.id)
            .collect();
        // `HandleCannonMovement`: the drawn beam.
        c.from = center(w, owner) + dir * dist_from + Vec3::Y * d.constant("CannonHeightOffset");
        c.to = match stop {
            Some((t, _)) => c.from + dir * (t - dist_from),
            None => c.from + dir * max,
        };
        if let Some(x) = st(w).cannons.iter_mut().find(|x| x.owner == owner) {
            *x = c.clone();
        }
        // `_timeFromLastDamage += deltaTime`; at `FireRate` the hits.
        let s = st(w);
        let clock = match s.cannon_clock.iter_mut().find(|x| x.0 == owner) {
            Some(x) => {
                x.1 += dt;
                x.1
            }
            None => {
                s.cannon_clock.push((owner, f32::MAX));
                f32::MAX
            }
        };
        if clock < v("FireRate") {
            continue;
        }
        if let Some(x) = st(w).cannon_clock.iter_mut().find(|x| x.0 == owner) {
            x.1 = 0.0;
        }
        // `PlayerPercentageDamage` = `DpsPercentage * FireRate`.
        let pct = v("DpsPercentage") * v("FireRate");
        for t in victims {
            hit_player(w, owner, t, c.ability, pct, 0.0, events);
        }
        // `ProcessHitWithFlatDamage`: the build the beam stopped on takes `BuildingsFlatDamage`.
        if let Some((_, Some(pid))) = stop {
            super::hit_piece(w, owner, pid, v("BuildingsFlatDamage") as i32, events);
        }
    }
}

/// `OffenceMultiplier` alone (a hit on a build: no defence).
fn offence_mult(w: &World, id: EntityId) -> f32 {
    kit(w, id).map_or(1.0, |k| {
        k.statuses
            .iter()
            .filter(|s| s.kind == StatusKind::Offence)
            .fold(1.0, |m, s| m * s.amount)
    })
}

/// The pulls' last step (`Physics.Raycast(HeadPosition, down, colliderHeight, GroundLayer)` → `MovePosition`):
/// onto the ground under the head.
fn pull_land(w: &mut World) {
    let done: Vec<EntityId> = st(w)
        .pulls
        .iter()
        .filter(|p| p.to.is_some() && p.elapsed >= p.duration - EPS)
        .map(|p| p.victim)
        .collect();
    for v in done {
        st(w).pulls.retain(|p| p.victim != v);
        let a = &w.avatars[v as usize];
        let h = w.cfg.player.body.capsule.height;
        let head = a.pos + Vec3::Y * h;
        if let Some(t) = w.solid_ray(head, Vec3::NEG_Y, h) {
            w.avatars[v as usize].pos.y = head.y - t;
        }
    }
}

/// `OceansFuryBehaviour.SetStatus`.
fn fury(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some((p, Class::OceansFury)) = passive_class(w, id) else {
        return;
    };
    let level = kit(w, id).map_or(0, |k| k.level);
    let d = def(w, p);
    let (th, inc, out) = (
        d.value(level, "HealthPercentTreshold"),
        d.value(level, "IncomingDamageReductionPercentage"),
        d.value(level, "OutgoingDamageIncreasePercentage"),
    );
    let a = &w.avatars[id as usize];
    let ratio = a.health as f32 / a.max_health as f32;
    let out_of_play = a.downed.is_some() || !a.alive;
    let active = st(w).fury.contains(&id);
    if active {
        if out_of_play || ratio > th {
            st(w).fury.retain(|&x| x != id);
            remove_status(w, id, StatusKind::Defence, p, events);
            remove_status(w, id, StatusKind::Offence, p, events);
            ev(
                events,
                id,
                Event::Fury {
                    player: id,
                    on: false,
                },
            );
        }
    } else if ratio <= th {
        st(w).fury.push(id);
        add_status(
            w,
            id,
            status(StatusKind::Defence, p, id, None, 1.0 - inc),
            Reapply::AddAsNew,
            events,
        );
        add_status(
            w,
            id,
            status(StatusKind::Offence, p, id, None, 1.0 + out),
            Reapply::AddAsNew,
            events,
        );
        ev(
            events,
            id,
            Event::Fury {
                player: id,
                on: true,
            },
        );
        push(events, id, AbilityEvent::Passive { player: id });
    }
}

// ---------------------------------------------------------------- Smoke Cloud

fn clouds(w: &mut World) {
    let tick = w.tick;
    st(w).clouds.retain(|c| tick < c.ends);
}
