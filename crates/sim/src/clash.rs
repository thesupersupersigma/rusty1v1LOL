//! Clash rounds (`ClashModeManager`, `docs/map/modes.md` §3.4) and the Box family's rules: owned by the Box
//! family. [`World::clash`] holds the state (in `WorldState` and the hash); [`after_step`] runs at the end
//! of every [`World::step`].
use serde::{Deserialize, Serialize};

use crate::world::{Hasher, World};
use crate::SimEvent;

/// The Clash round state (`GameModeType::Clash` modes only).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Clash {}

impl Clash {
    pub fn hash_into(&self, _h: &mut Hasher) {}
}

pub fn after_step(_w: &mut World, _events: &mut Vec<SimEvent>) {}
