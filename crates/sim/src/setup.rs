//! A world without a 1v1.LOL map (`docs/port/external-modes.md`): an external game mode supplies its own
//! solids, spawn points and weapons, and borrows every rule from a `modes.ron` row.
use glam::Vec3;

use crate::collide::Solid;

/// A set of solids switched on and off together ([`crate::player::PlayerHook::SolidGroup`]).
pub type GroupId = u32;

/// What [`crate::World::with_setup`] builds a world from.
#[derive(Debug, Clone, Default)]
pub struct WorldSetup {
    /// Static solids, each in a group; every group starts switched on.
    pub solids: Vec<(GroupId, Solid)>,
    /// Spawn points: feet position (metres) and yaw (degrees), used in join order.
    pub spawns: Vec<(Vec3, f32)>,
    /// Weapon ids of `weapons.ron`, one per hotbar slot; empty: no weapons.
    pub kit: Vec<String>,
    /// The highest ledge (metres) the body steps up onto while walking; `None`: no stepping, as 1v1.LOL.
    pub step_height: Option<f32>,
    /// [`crate::hooks::Locomotion::Swim`]'s speed and easing.
    pub swim: crate::hooks::Swim,
}
