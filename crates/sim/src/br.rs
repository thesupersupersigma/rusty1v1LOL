//! Battle Royale (Showdown, Grand BR, Mini BR, the bot and FTUE modes): waiting platform, dive and glide, the 4-phase zone, loot rules, the BR bots' brain (`Justplay.Bots`).
//!
//! Task 12: a stub from the shared core (Part B); its family fills it in. Its state rides in [`World`] (hashed and
//! sent only when `Some`), [`on_start`] runs when a match starts, [`after_step`] at the end of every step.
use serde::{Deserialize, Serialize};

use crate::event::SimEvent;
use crate::world::{Hasher, World};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {}

impl State {
    pub fn hash_into(&self, _h: &mut Hasher) {}
}

/// This family's state for a new world; `None` when the mode is not one of its own.
pub fn init(_w: &World) -> Option<State> {
    None
}

/// A match starts (a fresh arena: `GameManager.StartGame`).
pub fn on_start(_w: &mut World, _events: &mut Vec<SimEvent>) {}

pub fn after_step(_w: &mut World, _events: &mut Vec<SimEvent>) {}

/// The brain of the bot with this index.
pub fn brain(_index: u32, _seed: u64) -> Box<dyn crate::bot::Brain> {
    Box::new(crate::bot::Idle)
}
