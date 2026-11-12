//! Authoritative game rules for rusty1v1LOL: no Bevy, no I/O.
//! Client and server both run this; offline modes run it behind an in-process loopback.
//! Filled in by Task 03 (`docs/map/README.md` §5).
#![forbid(unsafe_code)]

pub use rusty1v1_data as data;

/// Movement, health/armor, fall damage, down/revive (`docs/map/player.md`).
pub mod player {}
/// Weapon fire resolution, damage, falloff, headshots (`docs/map/combat.md`).
pub mod combat {}
/// Building lattice, snap, validation, damage, edit (`docs/map/building.md`).
pub mod building {}
/// Match state machine, win conditions, respawn (`docs/map/modes.md`).
pub mod modes {}
/// The world a step runs against: map collision, entities (`docs/map/modes.md` §8.1).
pub mod world {}
