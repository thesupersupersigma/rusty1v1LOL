//! Avatars: human players and static dummies share the `PolyPlayer` rules
//! (`docs/map/player.md`).
use glam::Vec3;

use crate::world::{EntityId, Hasher};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AvatarKind {
    Human,
    /// AimTrainer `BotController` with `_isStaticBot` (`docs/map/modes.md` §8.2): never moves or
    /// attacks; `respawn_delay` = `_shouldRespawn` delay; `die_in_one_hit` = `IsTargetMode`.
    Dummy { respawn_delay: Option<f32>, die_in_one_hit: bool },
}

#[derive(Debug, Clone)]
pub struct Avatar {
    pub id: EntityId,
    pub kind: AvatarKind,
    /// Feet position (the Unity transform position), Bevy space.
    pub pos: Vec3,
    pub vel: Vec3,
    /// Look/body yaw and look pitch, radians (`PlayerInput` convention).
    pub yaw: f32,
    pub pitch: f32,
}

impl Avatar {
    pub fn new(id: EntityId, kind: AvatarKind, pos: Vec3, yaw: f32) -> Self {
        Self { id, kind, pos, vel: Vec3::ZERO, yaw, pitch: 0.0 }
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.id as u64);
        h.vec3(self.pos);
        h.vec3(self.vel);
        h.f32(self.yaw);
        h.f32(self.pitch);
    }
}
