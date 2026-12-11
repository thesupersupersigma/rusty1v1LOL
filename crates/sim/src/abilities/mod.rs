//! Champions and their abilities (Task 16, `docs/port/abilities.md`): the core every ability builds on.
//!
//! The original (`DEC/Justplay/Gameplay/Abilities/`): every human player has a champion (`PlayerChampion`,
//! default `GameProperties.DefaultChampion` = Quick; bots have none), whose `PlayerAbilities.SetupAbilities` fills
//! two active slots (`MAX_ACTIVE_ABILITIES`) with the active ability (level >= 0) and the ultimate (none is assigned),
//! and adds the passive from champion level 3. A slot (`PlayerAbilitySlot`) has stocks, a cooldown that refills one
//! stock at a time, a reuse delay between stocks, and is "activated" while its ability runs. Pressing `Ability1` (52,
//! Q) or `Ability2` (54, T) performs the slot's ability when it can be (`CanPerformActiveAbility`), and then, unless
//! the ability is `IPersistentAbility`, the cooldown starts and the slot deactivates after the ability's duration
//! (`IDurationAbility`; at once without one). Status effects (`PlayerStatusEffects`) carry the timed changes
//! (speed, damage taken, burns); `DefenceMultiplier` / `OffenceMultiplier` scale every hit.
//!
//! Here: [`State`] holds a [`Kit`] per player with a champion, the statuses and the three families' own state
//! ([`mobility`], [`offence`], [`defence`], one file each). Timers count in seconds of `cfg.dt` like the original's
//! `Time.deltaTime` (durations that end a phase use ticks). The server decides the champion
//! ([`World::set_champion`]); a client never sends a level. Everything is deterministic and in the state hash.
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use rusty1v1_data::combat::AbilityDef;
use rusty1v1_data::combat::ExplosionData;

use crate::event::{DamageCause, SimEvent, Target};
use crate::input::PlayerInput;
use crate::player::{AvatarKind, Mods};
use crate::world::{ticks, EntityId, Hasher, World};

pub mod defence;
pub mod mobility;
pub mod offence;

/// `PlayerAbilities.MAX_ACTIVE_ABILITIES`.
pub const MAX_ACTIVE_ABILITIES: usize = 2;
/// The champion level everyone plays at (Super's decision 2026-12-10: as the original, `abilities.md` §2): a champion
/// starts at level 0 (`UserChampions.AddChampion`; the unowned default champion is 0 too, `GetChampionLevel`) and
/// only upgrades bought with shards raised it, which this port has no earned way to give yet.
pub const DEFAULT_LEVEL: u8 = 0;
/// `PlayerAbilities.SetupAbilities`: the passive from this champion level.
pub const PASSIVE_LEVEL: u8 = 3;

/// The C# class of an ability, which decides its rules (`abilities.ron` `class`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class {
    // Mobility (`mobility.rs`).
    Dash,
    OnTheRun,
    Leap,
    DeathFromAbove,
    BatSwarm,
    TheThirst,
    ShadowClone,
    Ambush,
    Sprint,
    Slice,
    // Offence (`offence.rs`).
    Combust,
    InescapableHeat,
    ElectroOrb,
    Conductivity,
    DragonsGrasp,
    SpiritualPresence,
    AquaCannon,
    OceansFury,
    Electrostorm,
    SmokeCloud,
    // Defence and constructs (`defence.rs`).
    BarrierShockwave,
    ProtectiveArmor,
    RoyalDecree,
    CityOfGold,
    Snowball,
    FrostyRecovery,
}

/// Which file implements a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Mobility,
    Offence,
    Defence,
}

impl Class {
    pub fn of(class: &str) -> Option<Self> {
        use Class::*;
        Some(match class {
            "DashAbility" => Dash,
            "OnTheRunPassive" => OnTheRun,
            "LeapAbility" => Leap,
            "DeathFromAbovePassive" => DeathFromAbove,
            "BatSwarmAbility" => BatSwarm,
            "TheThirstPassive" => TheThirst,
            "ShadowCloneAbility" => ShadowClone,
            "AmbushPassive" => Ambush,
            "SprintAbility" => Sprint,
            "SliceAbility" => Slice,
            "CombustAbility" => Combust,
            "InescapableHeatPassive" => InescapableHeat,
            "ElectroOrbAbility" => ElectroOrb,
            "ConductivityPassive" => Conductivity,
            "DragonsGraspAbility" => DragonsGrasp,
            "SpiritualPresencePassive" => SpiritualPresence,
            "AquaCannonAbility" => AquaCannon,
            "OceansFuryPassive" => OceansFury,
            "ElectrostormAbility" => Electrostorm,
            "SmokeCloudAbility" => SmokeCloud,
            "BarrierShockwaveAbility" => BarrierShockwave,
            "ProtectiveArmorPassive" => ProtectiveArmor,
            "RoyalDecreeAbility" => RoyalDecree,
            "CityOfGoldPassive" => CityOfGold,
            "SnowballAbility" => Snowball,
            "FrostyRecoveryPassive" => FrostyRecovery,
            _ => return None,
        })
    }

    pub fn family(self) -> Family {
        use Class::*;
        match self {
            Dash | OnTheRun | Leap | DeathFromAbove | BatSwarm | TheThirst | ShadowClone
            | Ambush | Sprint | Slice => Family::Mobility,
            Combust | InescapableHeat | ElectroOrb | Conductivity | DragonsGrasp
            | SpiritualPresence | AquaCannon | OceansFury | Electrostorm | SmokeCloud => {
                Family::Offence
            }
            BarrierShockwave | ProtectiveArmor | RoyalDecree | CityOfGold | Snowball
            | FrostyRecovery => Family::Defence,
        }
    }

    /// `IDurationAbility.GetDuration`: the level-data key of the time the slot stays activated before its
    /// cooldown starts.
    pub fn duration_key(self) -> Option<&'static str> {
        use Class::*;
        match self {
            BatSwarm | AquaCannon | BarrierShockwave | Electrostorm => Some("Duration"),
            Combust => Some("HeatWaveDuration"),
            SmokeCloud => Some("CloudDuration"),
            Sprint => Some("SpeedDuration"),
            _ => None,
        }
    }

    /// `IPersistentAbility`: the ability starts its cooldown itself ([`finish`]).
    pub fn persistent(self) -> bool {
        self == Class::Snowball
    }

    /// `IStockAbility`: (max stock, reuse delay) at `level`.
    pub fn stock(self, def: &AbilityDef, level: u8) -> Option<(u8, f32)> {
        use Class::*;
        match self {
            Dash => Some((
                def.value(level, "MaxStock") as u8,
                def.value(level, "ReuseDelayTime"),
            )),
            Leap => Some((
                def.value(level, "MaxStocks") as u8,
                def.constant("_reuseDelayTime"),
            )),
            RoyalDecree => Some((def.constant("MaxStock") as u8, def.constant("ReuseDelay"))),
            _ => None,
        }
    }
}

/// Everything abilities keep: per player and per family. In the state hash and the snapshots.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    pub kits: BTreeMap<EntityId, Kit>,
    pub mobility: mobility::State,
    pub offence: offence::State,
    pub defence: defence::State,
}

/// A player's champion (`PlayerChampion` + `PlayerAbilities` + `PlayerStatusEffects`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kit {
    /// Index into `abilities.ron` `champions`.
    pub champion: u16,
    /// `ChampionLevel` 0..10.
    pub level: u8,
    pub slots: [Slot; MAX_ACTIVE_ABILITIES],
    /// The passive (an index into `abilities`), from [`PASSIVE_LEVEL`].
    pub passive: Option<u16>,
    /// `PassiveAbility.SetCanBeTriggered` (LOL Ball turns it off while holding the ball).
    pub passive_on: bool,
    /// `PlayerAbilities.CanUseAbilities` (LOL Ball).
    pub can_use: bool,
    /// `ChannelAbility`: seconds left of `IsChannellingAbility` (no shooting, aiming, reloading or building; weapons
    /// hidden, IK off).
    pub channel: f32,
    /// The channel plays the animator's `PowerUp` bool.
    pub power_up: bool,
    /// An ability that sets `IsChannellingAbility` itself until it ends (the Snowball).
    pub channel_held: bool,
    /// `PlayerStatusEffects._activeEffects`, in the order they were added.
    pub statuses: Vec<Status>,
    /// Ticks of the last time this player dealt / took damage (`TimeSinceAttacked`, `TimeSinceDamaged`).
    pub last_attacked: Option<u64>,
    pub last_damaged: Option<u64>,
}

/// `PlayerAbilitySlot`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Slot {
    /// Index into `abilities.ron` `abilities`; `None`: an empty slot.
    pub ability: Option<u16>,
    /// `CurrentCooldown`, seconds.
    pub cooldown: f32,
    /// `CurrentReuseDelay`, seconds.
    pub reuse: f32,
    pub stock: u8,
    pub max_stock: u8,
    /// `IsActivated`.
    pub activated: bool,
    /// The tick at which a duration ability's cooldown starts and the slot deactivates (`ApplyCooldown` /
    /// `DeactivateAbility` awaiting the duration); `None` when nothing is pending.
    pub ends: Option<u64>,
}

impl Slot {
    /// `IsOnCooldown`.
    pub fn on_cooldown(&self) -> bool {
        self.stock == 0
    }
}

/// What a status effect does (`StatusEffect` subclasses and the ability behaviours that change the same numbers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusKind {
    /// `MovementSpeedStatus`: speed x `1 + amount / 100`.
    Speed,
    /// Damage taken x `amount` (`ProtectiveArmorStatus`, `SpiritualPresenceStatus`, Ocean's Fury).
    Defence,
    /// Damage dealt x `amount` (Ocean's Fury).
    Offence,
    /// `PlayerHealth.SetPlayerImmunity`: takes no damage (Bat Swarm).
    Immune,
    /// Unseen by others (Shadow Clone); bots do not target the player.
    Invisible,
    /// `ImmobilizeStatus`: no walking or jumping.
    Immobilize,
    /// `BurnStatus`: damage every `BurnTickInSeconds` (offence family).
    Burn,
    /// Gravity x `amount` (Death From Above).
    Gravity,
    /// A family's own effect; `amount` and `timer` are theirs.
    Custom,
}

/// `StatusEffectReapplicationBehaviour`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reapply {
    AddAsNew,
    RefreshDuration,
    CancelApplication,
    Stackable,
}

/// One `StatusEffect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub kind: StatusKind,
    /// The ability whose effect this is (with `kind`, the effect's `ID`).
    pub ability: u16,
    pub source: Option<EntityId>,
    /// `RemainingDuration`, seconds; `None`: `HasDuration` false (removed by its ability).
    pub remaining: Option<f32>,
    pub stacks: u8,
    pub amount: f32,
    /// A family's own clock (e.g. the next burn tick).
    pub timer: f32,
}

/// What abilities did, for the client's effects, sounds and animations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AbilityEvent {
    /// `PerformActiveAbilityRPC`: the slot's ability was performed (`ActiveAbilityUsed`).
    Used {
        slot: u8,
    },
    /// `ActiveAbilityFailed`: pressed when it could not be performed.
    Failed {
        slot: u8,
    },
    /// The slot's cooldown started (`ActiveAbilityOnCooldown`).
    Cooldown {
        slot: u8,
    },
    /// The slot deactivated (its ability ended).
    Ended {
        slot: u8,
    },
    /// `CancelActiveAbilityRPC`.
    Cancelled {
        slot: u8,
    },
    /// An ability's hit on an avatar (`TakeHit` with an ability source): for hit markers and numbers.
    Hit {
        target: EntityId,
        damage: i32,
    },
    /// A status effect was added to / removed from `player` (its VFX).
    Status {
        player: EntityId,
        kind: StatusKind,
        added: bool,
    },
    /// A passive triggered (`PassiveAbility` UX).
    Passive {
        player: EntityId,
    },
    Mobility(mobility::Event),
    Offence(offence::Event),
    Defence(defence::Event),
}

// ---------------------------------------------------------------- setup

impl World {
    /// Gives player `id` champion `champion` (an id of `abilities.ron`; unknown or empty: the default champion) at
    /// `level` (clamped to 0..10): `PlayerChampion.SetupChampion` → `PlayerAbilities.SetupAbilities`. Bots have no
    /// champion (`PlayerChampion.Awake`: `!_player.IsBot`), so this is for human players only.
    pub fn set_champion(&mut self, id: EntityId, champion: &str, level: u8) {
        let data = self.cfg.abilities.clone();
        let (ci, c) = data
            .champion(champion)
            .or_else(|| data.champion(&data.default_champion))
            .expect("validated: the default champion exists");
        let level = level.min(10);
        let index = |id: &Option<String>| {
            id.as_deref()
                .and_then(|i| data.by_id(i))
                .filter(|(_, a)| Class::of(&a.class).is_some())
                .map(|(i, _)| i as u16)
        };
        let mut kit = Kit {
            champion: ci as u16,
            level,
            slots: Default::default(),
            passive: None,
            passive_on: true,
            can_use: true,
            channel: 0.0,
            power_up: false,
            channel_held: false,
            statuses: Vec::new(),
            last_attacked: None,
            last_damaged: None,
        };
        let mut fill = |a: Option<u16>| {
            if let (Some(a), Some(s)) = (a, kit.slots.iter_mut().find(|s| s.ability.is_none())) {
                s.ability = Some(a);
            }
        };
        fill(index(&c.active));
        if level >= PASSIVE_LEVEL {
            kit.passive = index(&c.passive);
        }
        fill(index(&c.ultimate));
        let st = self.abilities.get_or_insert_with(State::default);
        st.kits.insert(id, kit);
        reset_slots(self, id);
    }
}

/// `PlayerAbilitySlot.InitializeSlot` for each slot: full stocks, no cooldown, not activated.
fn reset_slots(w: &mut World, id: EntityId) {
    let data = w.cfg.abilities.clone();
    let Some(kit) = w.abilities.as_mut().and_then(|s| s.kits.get_mut(&id)) else {
        return;
    };
    let level = kit.level;
    for s in &mut kit.slots {
        let Some(a) = s.ability else { continue };
        let def = &data.abilities[a as usize];
        let max = Class::of(&def.class)
            .and_then(|c| c.stock(def, level))
            .map_or(1, |(m, _)| m.max(1));
        *s = Slot {
            ability: Some(a),
            stock: max,
            max_stock: max,
            ..Slot::default()
        };
    }
}

/// Every (re)spawn: a new controller, so fresh slots, no statuses, no channel, and the families forget the player.
pub(crate) fn on_spawn(w: &mut World, id: EntityId) {
    let Some(st) = w.abilities.as_mut() else {
        return;
    };
    let Some(kit) = st.kits.get_mut(&id) else {
        return;
    };
    kit.statuses.clear();
    (kit.channel, kit.power_up, kit.channel_held) = (0.0, false, false);
    (kit.last_attacked, kit.last_damaged) = (None, None);
    reset_slots(w, id);
    mobility::forget(w, id);
    offence::forget(w, id);
    defence::forget(w, id);
}

/// The player died: statuses go (`PlayerStatusEffects.OnPlayerDied`), the families end what the player was doing.
pub(crate) fn on_death(w: &mut World, id: EntityId, events: &mut Vec<SimEvent>) {
    let Some(kit) = w.abilities.as_mut().and_then(|s| s.kits.get_mut(&id)) else {
        return;
    };
    let gone: Vec<StatusKind> = kit.statuses.drain(..).map(|s| s.kind).collect();
    (kit.channel, kit.power_up, kit.channel_held) = (0.0, false, false);
    for kind in gone {
        push(
            events,
            id,
            AbilityEvent::Status {
                player: id,
                kind,
                added: false,
            },
        );
    }
    mobility::forget(w, id);
    offence::forget(w, id);
    defence::forget(w, id);
}

// ---------------------------------------------------------------- the step

/// Before anyone moves: the channel blocks weapons and building; presses perform; slots count down
/// (`PlayerAbilities.Update`: `HandleInputs`, then `UpdateAbilitySlots`); statuses tick (`PlayerStatusEffects.Update`).
pub(crate) fn before(w: &mut World, cmd: &mut [Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let ids: Vec<EntityId> = st.kits.keys().copied().collect();
    let dt = w.cfg.dt;
    for id in ids {
        let alive = w.avatars.get(id as usize).is_some_and(|a| a.alive);
        if !alive {
            continue;
        }
        let input = cmd.get_mut(id as usize).and_then(Option::as_mut);
        // `IsChannellingAbility`: no fire, aim, reload (`WeaponsController.cs:392, 1050`) or building
        // (`PlayerBuildingManager.cs:264`).
        if channeling(w, id) {
            if let Some(i) = input {
                (i.fire, i.aim, i.reload, i.place, i.build, i.edit, i.rotate) =
                    (false, false, false, false, None, None, false);
            }
        }
        let press = cmd
            .get(id as usize)
            .copied()
            .flatten()
            .and_then(|i| i.ability);
        if let Some(slot) = press {
            press_slot(w, id, slot as usize, events);
        }
        update_slots(w, id, dt, events);
        tick_statuses(w, id, dt, events);
        let kit = kit_mut(w, id).expect("listed above");
        if !kit.channel_held && kit.channel > 0.0 {
            kit.channel = (kit.channel - dt).max(0.0);
            if kit.channel == 0.0 {
                kit.power_up = false;
            }
        }
    }
    mobility::before(w, cmd, events);
    offence::before(w, cmd, events);
    defence::before(w, cmd, events);
}

/// After the step's moves and shots: the families' constructs, zones and projectiles; a dive resets every
/// cooldown (`PlayerAbilities.OnDiveStateChanged`).
pub(crate) fn after_step(
    w: &mut World,
    cmd: &[Option<PlayerInput>],
    first_event: usize,
    events: &mut Vec<SimEvent>,
) {
    if w.abilities.is_none() {
        return;
    }
    let dived: Vec<EntityId> = events[first_event..]
        .iter()
        .filter_map(|e| match e {
            SimEvent::DiveChanged { player, dive } if *dive != crate::player::Dive::None => {
                Some(*player)
            }
            _ => None,
        })
        .collect();
    for id in dived {
        if let Some(kit) = kit_mut(w, id) {
            for s in kit.slots.iter_mut().filter(|s| s.ability.is_some()) {
                (s.cooldown, s.stock) = (0.0, s.max_stock);
            }
        }
    }
    mobility::after_step(w, cmd, events);
    offence::after_step(w, cmd, events);
    defence::after_step(w, cmd, events);
}

/// `PlayerAbilities.HandleInputs` → `PerformActiveAbility`: performs when it can, else `ActiveAbilityFailed`.
fn press_slot(w: &mut World, id: EntityId, slot: usize, events: &mut Vec<SimEvent>) {
    let Some(kit) = kit(w, id) else { return };
    // `CanUseAbilities` (and an empty slot) ignore the press.
    let Some(ability) = kit.slots.get(slot).and_then(|s| s.ability) else {
        return;
    };
    if !kit.can_use {
        return;
    }
    if can_perform(w, id, slot) {
        perform(w, id, slot, ability, events);
    } else {
        push(events, id, AbilityEvent::Failed { slot: slot as u8 });
    }
}

/// `CanPerformActiveAbility`: `CanAct && !IsFrozen` (the step already dropped the presses of players who cannot act)
/// and `PlayerAbilitySlot.CanBePerformed` (a stock, no reuse delay, not activated) and the ability's own
/// `CanBePerformed`.
pub fn can_perform(w: &World, id: EntityId, slot: usize) -> bool {
    let Some(kit) = kit(w, id) else { return false };
    let Some(s) = kit.slots.get(slot) else {
        return false;
    };
    let Some(a) = s.ability else { return false };
    if s.on_cooldown() || s.reuse > 0.0 || s.activated {
        return false;
    }
    let Some(class) = class_of(w, a) else {
        return false;
    };
    match class.family() {
        Family::Mobility => mobility::can_perform(w, id, class),
        Family::Offence => offence::can_perform(w, id, class),
        Family::Defence => defence::can_perform(w, id, class),
    }
}

/// `PerformActiveAbilityRPC`: the ability's `Perform`, `ActivateAbility`, then (not persistent) the cooldown and the
/// deactivation, after the duration if it has one.
fn perform(w: &mut World, id: EntityId, slot: usize, ability: u16, events: &mut Vec<SimEvent>) {
    let class = class_of(w, ability).expect("checked by can_perform");
    let def = w.cfg.abilities.abilities[ability as usize].clone();
    let level = kit(w, id).map_or(0, |k| k.level);
    push(events, id, AbilityEvent::Used { slot: slot as u8 });
    match class.family() {
        Family::Mobility => mobility::perform(w, id, slot, class, &def, level, events),
        Family::Offence => offence::perform(w, id, slot, class, &def, level, events),
        Family::Defence => defence::perform(w, id, slot, class, &def, level, events),
    }
    let tick = w.tick;
    let dt = w.cfg.dt;
    let Some(s) = kit_mut(w, id).and_then(|k| k.slots.get_mut(slot)) else {
        return;
    };
    // `ActivateAbility`.
    s.activated = true;
    if s.max_stock > 1 {
        if let Some((_, reuse)) = class.stock(&def, level) {
            s.reuse = reuse;
        }
    }
    if class.persistent() {
        return;
    }
    match class.duration_key() {
        Some(k) => s.ends = Some(tick + ticks(def.value(level, k), dt) as u64),
        None => finish(w, id, slot, events),
    }
}

/// `ApplyCooldown` + `DeactivateAbility` (what a persistent ability calls when it ends, and a duration's end).
pub fn finish(w: &mut World, id: EntityId, slot: usize, events: &mut Vec<SimEvent>) {
    apply_cooldown(w, id, slot, events);
    if let Some(s) = kit_mut(w, id).and_then(|k| k.slots.get_mut(slot)) {
        s.activated = false;
        s.ends = None;
        push(events, id, AbilityEvent::Ended { slot: slot as u8 });
    }
}

/// `PlayerAbilitySlot.ApplyCooldown`: a full slot starts its cooldown; a stock goes.
pub fn apply_cooldown(w: &mut World, id: EntityId, slot: usize, events: &mut Vec<SimEvent>) {
    let full = full_cooldown(w, id, slot);
    if let Some(s) = kit_mut(w, id).and_then(|k| k.slots.get_mut(slot)) {
        if s.stock >= s.max_stock {
            s.cooldown = full;
        }
        s.stock = s.stock.saturating_sub(1);
        push(events, id, AbilityEvent::Cooldown { slot: slot as u8 });
    }
}

/// `PlayerAbilitySlot.ReduceCooldown` (Dragon's Grasp's refund on a miss): a stock back when it runs out.
pub fn reduce_cooldown(w: &mut World, id: EntityId, slot: usize, amount: f32) {
    let full = full_cooldown(w, id, slot);
    if let Some(s) = kit_mut(w, id).and_then(|k| k.slots.get_mut(slot)) {
        s.cooldown -= amount;
        if s.cooldown <= 0.0 {
            s.stock += 1;
            s.cooldown = full;
        }
    }
}

/// `CancelActiveAbilityRPC`: `PlayerAbilitySlot.CancelAbility` cancels the slot's token, and the awaits of a duration
/// ability's `ApplyCooldown` / `DeactivateAbility` return at once (`AsyncHelper.WaitForSeconds` uses
/// `SuppressCancellationThrow`), so the cooldown starts and the slot deactivates now; then the ability's
/// `ICancelableAbility.Cancel`. A persistent ability has nothing pending: its `Cancel` ends it.
pub fn cancel(w: &mut World, id: EntityId, slot: usize, events: &mut Vec<SimEvent>) {
    let Some(s) = kit_mut(w, id).and_then(|k| k.slots.get_mut(slot)) else {
        return;
    };
    if s.ability.is_none() || !s.activated {
        return;
    }
    let pending = s.ends.is_some();
    let a = s.ability.expect("checked");
    push(events, id, AbilityEvent::Cancelled { slot: slot as u8 });
    if pending {
        finish(w, id, slot, events);
    }
    if let Some(class) = class_of(w, a) {
        match class.family() {
            Family::Mobility => mobility::cancel(w, id, slot, class, events),
            Family::Offence => offence::cancel(w, id, slot, class, events),
            Family::Defence => defence::cancel(w, id, slot, class, events),
        }
    }
}

/// `GetCooldown(level) * ModeInfo.AbilityCooldownMultiplier`.
fn full_cooldown(w: &World, id: EntityId, slot: usize) -> f32 {
    let Some(kit) = kit(w, id) else { return 0.0 };
    let Some(a) = kit.slots.get(slot).and_then(|s| s.ability) else {
        return 0.0;
    };
    w.cfg.abilities.abilities[a as usize].value(kit.level, "Cooldown")
        * w.cfg.mode.ability_cooldown_multiplier
}

/// `PlayerAbilitySlot.Update`: a pending duration ends; the cooldown counts while a stock is missing; the reuse
/// delay counts down.
fn update_slots(w: &mut World, id: EntityId, dt: f32, events: &mut Vec<SimEvent>) {
    for slot in 0..MAX_ACTIVE_ABILITIES {
        let tick = w.tick;
        let due = kit(w, id)
            .and_then(|k| k.slots[slot].ends)
            .is_some_and(|t| tick >= t);
        if due {
            finish(w, id, slot, events);
        }
        let full = full_cooldown(w, id, slot);
        let Some(s) = kit_mut(w, id).map(|k| &mut k.slots[slot]) else {
            return;
        };
        if s.ability.is_none() {
            continue;
        }
        if s.stock >= s.max_stock {
            s.cooldown = 0.0;
        } else {
            s.cooldown -= dt;
            if s.cooldown <= 0.0 {
                s.stock += 1;
                s.cooldown = full;
            }
        }
        if s.reuse > 0.0 {
            s.reuse -= dt;
        }
    }
}

// ---------------------------------------------------------------- statuses

/// `PlayerStatusEffects.AddStatusEffect`.
pub fn add_status(
    w: &mut World,
    player: EntityId,
    s: Status,
    how: Reapply,
    events: &mut Vec<SimEvent>,
) {
    let Some(kit) = status_kit(w, player) else {
        return;
    };
    if how != Reapply::AddAsNew {
        if let Some(found) = kit
            .statuses
            .iter_mut()
            .find(|f| f.kind == s.kind && f.ability == s.ability)
        {
            match how {
                Reapply::RefreshDuration => found.remaining = s.remaining,
                Reapply::Stackable => {
                    found.remaining = s.remaining;
                    found.stacks = found.stacks.saturating_add(1);
                }
                _ => {}
            }
            return;
        }
    }
    let kind = s.kind;
    kit.statuses.push(s);
    push(
        events,
        player,
        AbilityEvent::Status {
            player,
            kind,
            added: true,
        },
    );
}

/// `champion` of a kit made only to hold statuses ([`status_kit`]).
pub const NO_CHAMPION: u16 = u16::MAX;

/// Every `PlayerController` has `PlayerStatusEffects`, bots and players without a champion too: a status on such
/// an avatar gets a kit with no champion and empty slots to hold it (Task 16, offence family: burns, slows,
/// immobilisation on anyone).
fn status_kit(w: &mut World, player: EntityId) -> Option<&mut Kit> {
    if kit(w, player).is_none() && w.avatars.get(player as usize).is_some() {
        let kit = Kit {
            champion: NO_CHAMPION,
            level: 0,
            slots: Default::default(),
            passive: None,
            passive_on: false,
            can_use: false,
            channel: 0.0,
            power_up: false,
            channel_held: false,
            statuses: Vec::new(),
            last_attacked: None,
            last_damaged: None,
        };
        w.abilities
            .get_or_insert_with(State::default)
            .kits
            .insert(player, kit);
    }
    kit_mut(w, player)
}

/// `PlayerStatusEffects.RemoveStatusEffect(id)`: every effect of `kind` from `ability`.
pub fn remove_status(
    w: &mut World,
    player: EntityId,
    kind: StatusKind,
    ability: u16,
    events: &mut Vec<SimEvent>,
) {
    let Some(kit) = kit_mut(w, player) else {
        return;
    };
    let before = kit.statuses.len();
    kit.statuses
        .retain(|s| !(s.kind == kind && s.ability == ability));
    if kit.statuses.len() != before {
        push(
            events,
            player,
            AbilityEvent::Status {
                player,
                kind,
                added: false,
            },
        );
    }
}

/// Is `player` afflicted by `kind` (from any ability)?
pub fn has_status(w: &World, player: EntityId, kind: StatusKind) -> bool {
    kit(w, player).is_some_and(|k| k.statuses.iter().any(|s| s.kind == kind))
}

/// Durations run out (`RemainingDuration -= deltaTime`, removed at <= 0).
fn tick_statuses(w: &mut World, id: EntityId, dt: f32, events: &mut Vec<SimEvent>) {
    let Some(kit) = kit_mut(w, id) else { return };
    let mut gone = Vec::new();
    kit.statuses.retain_mut(|s| {
        if let Some(r) = &mut s.remaining {
            *r -= dt;
            if *r <= 0.0 {
                gone.push(s.kind);
                return false;
            }
        }
        true
    });
    for kind in gone {
        push(
            events,
            id,
            AbilityEvent::Status {
                player: id,
                kind,
                added: false,
            },
        );
    }
}

// ---------------------------------------------------------------- what the rest of the sim asks

/// The movement step's changes for `id`: statuses, then the families (a dash's velocity, a flight).
pub(crate) fn mods(w: &World, id: EntityId) -> Mods {
    let mut m = Mods::default();
    let Some(kit) = kit(w, id) else { return m };
    for s in &kit.statuses {
        match s.kind {
            StatusKind::Speed => m.speed *= 1.0 + s.amount * 0.01,
            StatusKind::Gravity => m.gravity *= s.amount,
            StatusKind::Immobilize => m.rooted = true,
            _ => {}
        }
    }
    mobility::mods(w, id, &mut m);
    offence::mods(w, id, &mut m);
    defence::mods(w, id, &mut m);
    m
}

/// `DefenceMultiplier` of `victim` times `OffenceMultiplier` of `attacker` (not on oneself): 1 without abilities.
pub fn damage_mult(w: &World, attacker: Option<EntityId>, victim: EntityId) -> f32 {
    if w.abilities.is_none() {
        return 1.0;
    }
    let product = |p: EntityId, kind: StatusKind| {
        kit(w, p).map_or(1.0, |k| {
            k.statuses
                .iter()
                .filter(|s| s.kind == kind)
                .fold(1.0, |m, s| m * s.amount)
        })
    };
    let mut m = product(victim, StatusKind::Defence);
    if let Some(a) = attacker.filter(|&a| a != victim) {
        m *= product(a, StatusKind::Offence);
    }
    m
}

/// `CalculateHitResult`: the damage modifiers' bonus (`GetBonusFromDamageModifiers` of the shooter and the victim,
/// e.g. Ambush) added to the rounded damage `d` of a weapon hit at `point`, rounded again.
pub fn damage_bonus(w: &World, attacker: EntityId, victim: EntityId, point: Vec3, d: i32) -> i32 {
    if w.abilities.is_none() {
        return d;
    }
    let bonus = mobility::damage_bonus(w, attacker, victim, point, d as f32)
        + offence::damage_bonus(w, attacker, victim, point, d as f32)
        + defence::damage_bonus(w, attacker, victim, point, d as f32);
    if bonus == 0.0 {
        return d;
    }
    crate::combat::round_damage(d as f32 + bonus)
}

/// `PlayerHealth.IsImmune` from an ability.
pub fn immune(w: &World, victim: EntityId) -> bool {
    has_status(w, victim, StatusKind::Immune)
}

/// After `victim` took a hit of `lost` (`DamageData.Damage`: the hit, not clamped to what was left): the combat clocks, then the families' passives (The Thirst,
/// Frosty Recovery, Protective Armor...).
pub(crate) fn on_damaged(
    w: &mut World,
    victim: EntityId,
    attacker: Option<EntityId>,
    cause: DamageCause,
    lost: i32,
    events: &mut Vec<SimEvent>,
) {
    if w.abilities.is_none() {
        return;
    }
    let tick = w.tick;
    if let Some(k) = kit_mut(w, victim) {
        k.last_damaged = Some(tick);
    }
    if let Some(k) = attacker
        .filter(|&a| a != victim)
        .and_then(|a| kit_mut(w, a))
    {
        k.last_attacked = Some(tick);
    }
    mobility::on_damaged(w, victim, attacker, cause, lost, events);
    offence::on_damaged(w, victim, attacker, cause, lost, events);
    defence::on_damaged(w, victim, attacker, cause, lost, events);
}

/// `CombatHelper.CalculateAbilityDamage`: `ceil((PowerScore * psm + base) * multiplier)`. The power score is the
/// champion's (0 for every champion; equipment power does not exist here).
pub fn ability_damage(w: &World, attacker: EntityId, multiplier: f32) -> f32 {
    let data = &w.cfg.abilities;
    let ps = kit(w, attacker)
        .and_then(|k| Some((data.champions.get(k.champion as usize)?, k.level)))
        .map_or(0, |(c, level)| {
            c.base_power_score + c.power_score_increase_per_level * level as i32
        });
    ((ps as f32 * data.base_ability_power_score_multiplier + data.base_ability_damage_modifier)
        * multiplier)
        .ceil()
}

/// `CombatHelper.ProcessHitDamage(attacker, ability, hitInfo, multiplier)` on an avatar: `flat` plus the ability
/// damage of `multiplier`, times the victim's `DefenceMultiplier` and (not on oneself) the attacker's
/// `OffenceMultiplier`, sent as `(int)` (`PlayerController.TakeDamage`). Teammates are spared and the attacker
/// spares himself (`ShouldProcessHit` with the ability's `CanHitAllies` / `CanDamageSelf`, false for every
/// ability). Returns the damage dealt (0 when spared or immune).
pub fn hit_player(
    w: &mut World,
    attacker: EntityId,
    victim: EntityId,
    ability: u16,
    multiplier: f32,
    flat: f32,
    events: &mut Vec<SimEvent>,
) -> i32 {
    if victim == attacker || teammates(w, attacker, victim) {
        return 0;
    }
    if !w.avatars.get(victim as usize).is_some_and(|a| a.alive) || immune(w, victim) {
        return 0;
    }
    let mut d = flat + ability_damage(w, attacker, multiplier);
    if d > 0.0 {
        d *= damage_mult(w, Some(attacker), victim);
    }
    let d = d as i32;
    push(
        events,
        attacker,
        AbilityEvent::Hit {
            target: victim,
            damage: d,
        },
    );
    w.damage(
        victim,
        Some(attacker),
        DamageCause::Ability { ability },
        d,
        false,
        false,
        events,
    );
    d
}

/// An ability's flat damage on a build (`ProcessHitWithFlatDamage` / `DamageToBuildings`).
pub fn hit_piece(
    w: &mut World,
    attacker: EntityId,
    piece: crate::world::PieceId,
    damage: i32,
    events: &mut Vec<SimEvent>,
) {
    w.damage_piece(piece, attacker, damage, false, events);
}

/// An ability's blast (`ExplosionSpawner.SpawnLocally(source, ability.ID, ...)`): the shared explosion rules with
/// the ability's damage ([`crate::projectile::Blast::Ability`]).
pub fn explode(
    w: &mut World,
    source: EntityId,
    ability: u16,
    pos: Vec3,
    data: &ExplosionData,
    events: &mut Vec<SimEvent>,
) {
    crate::projectile::explode(
        w,
        Some(source),
        crate::projectile::Blast::Ability(ability),
        pos,
        data,
        events,
    );
}

/// The `ExplosionData` an ability's level data holds under `prefix` (e.g. `"ExplosionData"`).
pub fn explosion_data(def: &AbilityDef, level: u8, prefix: &str) -> ExplosionData {
    let v = |k: &str| def.value(level, &format!("{prefix}.{k}"));
    ExplosionData {
        radius: v("Radius"),
        force: v("Force"),
        up_force: v("UpForce"),
        damage_to_players: v("DamageToPlayers"),
        damage_to_buildings: v("DamageToBuildings"),
        damage_fall_off: v("DamageFallOff"),
        is_percentage_damage: v("IsPercentageDamage") != 0.0,
        is_source_immune_to_force: v("IsSourceImmuneToForce") != 0.0,
        vfx_type: match v("VFXType") as i32 {
            0 => rusty1v1_data::combat::ExplosionVfxType::Invisible,
            2 => rusty1v1_data::combat::ExplosionVfxType::Snowball,
            _ => rusty1v1_data::combat::ExplosionVfxType::Standard,
        },
    }
}

/// `ChannelAbility(duration, playAnimation)`: `IsChannellingAbility` for `duration` seconds.
pub fn channel(w: &mut World, id: EntityId, duration: f32, power_up: bool) {
    if let Some(k) = kit_mut(w, id) {
        (k.channel, k.power_up) = (duration, power_up);
    }
}

/// `IsChannellingAbility`.
pub fn channeling(w: &World, id: EntityId) -> bool {
    kit(w, id).is_some_and(|k| k.channel > 0.0 || k.channel_held)
}

/// Two players of one team in a team mode (`IsOnMyTeam`).
pub fn teammates(w: &World, a: EntityId, b: EntityId) -> bool {
    let team = |p| w.game.as_ref().and_then(|g| g.team_of(p));
    a != b && w.cfg.mode.is_teams && team(a).is_some() && team(a) == team(b)
}

/// The champion's level (0 without a champion).
pub fn level(w: &World, id: EntityId) -> u8 {
    kit(w, id).map_or(0, |k| k.level)
}

/// `id`'s champion (`abilities.ron` entry), if any.
pub fn champion(w: &World, id: EntityId) -> Option<&rusty1v1_data::combat::ChampionDef> {
    kit(w, id).and_then(|k| w.cfg.abilities.champions.get(k.champion as usize))
}

/// `id`'s passive (index and class), if it has one and it may trigger.
pub fn passive(w: &World, id: EntityId) -> Option<(u16, Class)> {
    let k = kit(w, id)?;
    let p = k.passive.filter(|_| k.passive_on)?;
    Some((p, class_of(w, p)?))
}

pub fn kit(w: &World, id: EntityId) -> Option<&Kit> {
    w.abilities.as_ref()?.kits.get(&id)
}

pub fn kit_mut(w: &mut World, id: EntityId) -> Option<&mut Kit> {
    w.abilities.as_mut()?.kits.get_mut(&id)
}

pub fn class_of(w: &World, ability: u16) -> Option<Class> {
    Class::of(&w.cfg.abilities.abilities.get(ability as usize)?.class)
}

/// An ability event by `player`.
pub fn push(events: &mut Vec<SimEvent>, player: EntityId, what: AbilityEvent) {
    events.push(SimEvent::Ability { player, what });
}

/// Human players only (bots have no champion; dummies are targets).
pub fn is_player(w: &World, id: EntityId) -> bool {
    w.avatars
        .get(id as usize)
        .is_some_and(|a| a.kind == AvatarKind::Human)
        && !w.bots.iter().any(|b| b.id == id)
}

/// The avatar a target names, if it is one.
pub fn avatar_target(t: Target) -> Option<EntityId> {
    match t {
        Target::Avatar(v) => Some(v),
        _ => None,
    }
}

// ---------------------------------------------------------------- constructs

// A construct is an ability's `IDamageable` that is no player, build or prop (the original's `HitType.Barrier` /
// `Friend` targets): Sentinel's barrier, Caesar's soldier, Frosty's snowball (`defence.rs`). Weapons see them
// through these hooks: `World::cast` (hitscan and melee) and `projectile::sweep` take the colliders of
// [`construct_solids`] as `Target::Construct(id)`; `World::apply_hit` and the projectile impact route the damage to
// [`hit_construct`]; `projectile::explode` hurts [`construct_targets`] and lets [`blast_blocked`] shield players.
// Another family's construct (e.g. Shadow Clone's decoy) adds its colliders to `construct_solids` and its damage to
// `hit_construct` under its own ids. Without champions every hook returns at once (no state, same hashes).

/// The colliders that `shooter`'s shots and blasts meet: (construct id, collider). A shooter's own barrier and his
/// teammates' are left out (`CombatHelper.HasHitBarrier`); soldiers and snowballs stop everyone's shots (an ally's
/// are a `Friend` hit that deals nothing).
pub(crate) fn construct_solids(
    w: &World,
    shooter: Option<EntityId>,
) -> Vec<(u32, crate::collide::Solid)> {
    if w.abilities.is_none() {
        return Vec::new();
    }
    defence::construct_solids(w, shooter)
}

/// `id` passes through other players (a dash or slice, `mobility::passes_players`).
pub(crate) fn passes_players(w: &World, id: EntityId) -> bool {
    w.abilities.is_some() && mobility::passes_players(w, id)
}

/// The constructs that block players' movement: Royal Decree's living soldiers (`defence::body_solids`).
pub(crate) fn body_solids(w: &World) -> Vec<crate::collide::Solid> {
    if w.abilities.is_none() {
        return Vec::new();
    }
    defence::body_solids(w)
}

/// The constructs a blast of `source` at `pos` with radius `r` reaches, once each, with the point its damage is
/// measured from (`ExplosionProcessor.ProcessColliderHit`).
pub(crate) fn construct_targets(
    w: &World,
    source: Option<EntityId>,
    pos: Vec3,
    r: f32,
) -> Vec<(u32, Vec3)> {
    let mut out: Vec<(u32, Vec3)> = Vec::new();
    for (id, s) in construct_solids(w, source) {
        if !out.iter().any(|o| o.0 == id) && s.sphere_contact(pos, r).is_some() {
            out.push((id, defence::construct_centre(w, id).unwrap_or(pos)));
        }
    }
    out
}

/// `IDamageable.TakeDamage` of a construct: `damage` from `attacker` at `point`.
pub(crate) fn hit_construct(
    w: &mut World,
    attacker: Option<EntityId>,
    id: u32,
    damage: i32,
    point: Vec3,
    events: &mut Vec<SimEvent>,
) {
    if w.abilities.is_some() {
        defence::hit_construct(w, attacker, id, damage, point, events);
    }
}

/// `ExplosionProcessor.IsTargetObscured`: a construct on the obstruction layers between a player's centre `from`
/// and a blast of `source` at `to`.
pub(crate) fn blast_blocked(w: &World, source: Option<EntityId>, from: Vec3, to: Vec3) -> bool {
    w.abilities.is_some() && defence::blast_blocked(w, source, from, to)
}

/// `OffenceMultiplier` of `attacker` (1 without abilities).
pub fn offence_mult(w: &World, attacker: EntityId) -> f32 {
    kit(w, attacker).map_or(1.0, |k| {
        k.statuses
            .iter()
            .filter(|s| s.kind == StatusKind::Offence)
            .fold(1.0, |m, s| m * s.amount)
    })
}

// ---------------------------------------------------------------- hashing

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        for (id, k) in &self.kits {
            h.u64(*id as u64);
            k.hash_into(h);
        }
        self.mobility.hash_into(h);
        self.offence.hash_into(h);
        self.defence.hash_into(h);
    }
}

impl Kit {
    fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.champion as u64);
        h.u64(self.level as u64);
        for s in &self.slots {
            h.u64(s.ability.map_or(u64::MAX, |a| a as u64));
            h.f32(s.cooldown);
            h.f32(s.reuse);
            h.u64(s.stock as u64);
            h.u64(s.max_stock as u64);
            h.bool(s.activated);
            h.u64(s.ends.unwrap_or(u64::MAX));
        }
        h.u64(self.passive.map_or(u64::MAX, |a| a as u64));
        h.bool(self.passive_on);
        h.bool(self.can_use);
        h.f32(self.channel);
        h.bool(self.power_up);
        h.bool(self.channel_held);
        for s in &self.statuses {
            h.u64(s.kind as u64);
            h.u64(s.ability as u64);
            h.u64(s.source.map_or(u64::MAX, |p| p as u64));
            h.f32(s.remaining.unwrap_or(-1.0));
            h.u64(s.stacks as u64);
            h.f32(s.amount);
            h.f32(s.timer);
        }
        h.u64(self.last_attacked.unwrap_or(u64::MAX));
        h.u64(self.last_damaged.unwrap_or(u64::MAX));
    }
}
