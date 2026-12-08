//! Zone family rules beyond the shared match flow and zone (`docs/port/modes-plan.md` §1): owned by the
//! Zone family. Called at the end of every [`World::step`].
use crate::world::World;
use crate::SimEvent;

pub fn after_step(_w: &mut World, _events: &mut Vec<SimEvent>) {}
