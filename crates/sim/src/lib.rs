//! Authoritative game rules for rusty1v1LOL: no Bevy, no I/O, no threads, no wall clock, no
//! global state. Randomness only from the seeded [`rng::Rng`] inside the [`World`], so the same
//! data, mode, seed and inputs always give the same events and state (`docs/port/sim.md`).
//! Client and server both run this; offline modes run it behind an in-process loopback.
#![forbid(unsafe_code)]

pub use rusty1v1_data as data;

pub mod abilities;
pub mod animator;
pub mod arena;
pub mod ball;
pub mod bot;
pub mod br;
pub mod brbots;
pub mod broadphase;
pub mod building;
pub mod camera;
pub mod clash;
pub mod collide;
pub mod combat;
pub mod emote;
pub mod event;
pub mod game;
pub mod hooks;
pub mod ik;
pub mod input;
pub mod items;
pub mod math;
pub mod player;
pub mod projectile;
pub mod rig;
pub mod rng;
pub mod script;
pub mod setup;
pub mod training;
pub mod world;
pub mod zombies;
pub mod zone;
pub mod zonewars;

pub use event::SimEvent;
pub use input::PlayerInput;
pub use setup::{GroupId, WorldSetup};
pub use world::{EntityId, SimError, World};
