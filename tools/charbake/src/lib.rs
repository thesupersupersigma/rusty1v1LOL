//! The Unity character bake (`docs/port/character.md`): reading it and writing it as glTF. A library so that
//! `datagen` reads the same bake the same way (`hit_poses.ron`).
#![forbid(unsafe_code)]

pub mod bake;
pub mod glb;
pub mod skin;
