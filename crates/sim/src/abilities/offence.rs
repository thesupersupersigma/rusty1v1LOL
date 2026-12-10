//! Offence family of abilities (Task 16, `docs/port/abilities.md`): Combust (Pyro) + Inescapable Heat, Electro Orb (Electro) + Conductivity, Dragon's Grasp (Jade Dragon) + Spiritual Presence, Aqua Cannon (Poseidon) + Ocean's Fury, and the unused Electrostorm and Smoke Cloud.
//!
//! The core (`abilities/mod.rs`) calls these hooks; everything this family keeps lives in [`State`] (hashed,
//! snapshotted). Not yet ported: every hook below does nothing, so a champion of this family has slots and
//! cooldowns but its abilities have no effect.
use glam::Vec3;
use serde::{Deserialize, Serialize};

use rusty1v1_data::combat::AbilityDef;

use super::Class;
use crate::event::{DamageCause, SimEvent};
use crate::input::PlayerInput;
use crate::player::Mods;
use crate::world::{EntityId, Hasher, World};

/// This family's state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {}

impl State {
    pub fn hash_into(&self, _h: &mut Hasher) {}
}

/// This family's moments for the client (effects, sounds, animations): `AbilityEvent::Offence`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {}

/// `ActiveAbility.CanBePerformed` of this family's classes.
pub(crate) fn can_perform(_w: &World, _id: EntityId, _class: Class) -> bool {
    true
}

/// `ActiveAbility.Perform`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn perform(
    _w: &mut World,
    _id: EntityId,
    _slot: usize,
    _class: Class,
    _def: &AbilityDef,
    _level: u8,
    _events: &mut Vec<SimEvent>,
) {
}

/// `ICancelableAbility.Cancel`.
pub(crate) fn cancel(
    _w: &mut World,
    _id: EntityId,
    _slot: usize,
    _class: Class,
    _events: &mut Vec<SimEvent>,
) {
}

/// Before anyone moves (after the core's presses and timers).
pub(crate) fn before(
    _w: &mut World,
    _cmd: &mut [Option<PlayerInput>],
    _events: &mut Vec<SimEvent>,
) {
}

/// After the step's moves and shots.
pub(crate) fn after_step(
    _w: &mut World,
    _cmd: &[Option<PlayerInput>],
    _events: &mut Vec<SimEvent>,
) {
}

/// The player's movement changes this step.
pub(crate) fn mods(_w: &World, _id: EntityId, _m: &mut Mods) {}

/// `IDamageModifier` bonus on a weapon hit of `attacker` on `victim` at `point` (base `d`).
pub(crate) fn damage_bonus(
    _w: &World,
    _attacker: EntityId,
    _victim: EntityId,
    _point: Vec3,
    _d: f32,
) -> f32 {
    0.0
}

/// `victim` took `lost` from `attacker`.
pub(crate) fn on_damaged(
    _w: &mut World,
    _victim: EntityId,
    _attacker: Option<EntityId>,
    _cause: DamageCause,
    _lost: i32,
    _events: &mut Vec<SimEvent>,
) {
}

/// The player respawned or died: drop what this family keeps for them.
pub(crate) fn forget(_w: &mut World, _id: EntityId) {}
