//! The world a step runs against: config from the data pack, avatars (players and dummies),
//! the fixed-step loop and the state hash used by the determinism test.
use glam::{Quat, Vec3};
use rusty1v1_data::map::MapLayout;
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_data::player::PlayerFile;
use rusty1v1_data::DataPack;

use crate::collide::Obb;
use crate::event::SimEvent;
use crate::input::PlayerInput;
use crate::player::{self, Avatar, AvatarKind};
use crate::rng::Rng;

/// Avatar id: index into the avatar list (players and dummies share it).
pub type EntityId = u32;
/// Build piece id: increasing, never reused.
pub type PieceId = u32;

#[derive(Debug, Clone, PartialEq)]
pub enum SimError {
    /// The mode name is not in `modes.ron`.
    UnknownMode(String),
    /// The map has no single spawn points.
    NoSpawn,
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownMode(m) => write!(f, "mode {m:?} is not in modes.ron"),
            Self::NoSpawn => write!(f, "map has no single spawn points"),
        }
    }
}

impl std::error::Error for SimError {}

/// Everything the rules read, copied out of the [`DataPack`] once.
#[derive(Debug, Clone)]
pub struct Config {
    /// Fixed step, seconds: Unity `Fixed Timestep` 0.05 (`docs/map/player.md` §2, §14).
    pub dt: f32,
    pub player: PlayerFile,
    pub mode: ModeInfo,
    /// `PlayersManager._minimumRespawnTime` (`modes.ron`).
    pub min_respawn_time: f32,
    pub map: MapLayout,
    /// Static solid map colliders: the ground box and every non-trigger map box.
    pub static_solids: Vec<Obb>,
}

/// Seconds to whole ticks (timers run on tick counts so they never drift).
pub fn ticks(seconds: f32, dt: f32) -> u32 {
    (seconds / dt).round().max(0.0) as u32
}

#[derive(Debug, Clone)]
pub struct World {
    pub cfg: Config,
    pub tick: u64,
    pub rng: Rng,
    pub avatars: Vec<Avatar>,
}

impl World {
    /// A fresh match of `mode` on the Practice layout, with the map's dummies in place and no
    /// players yet ([`World::add_player`]).
    pub fn new(data: &DataPack, mode: &str, seed: u64) -> Result<Self, SimError> {
        let m = data.modes.mode(mode).ok_or_else(|| SimError::UnknownMode(mode.to_owned()))?;
        if data.practice_map.spawns.single.is_empty() {
            return Err(SimError::NoSpawn);
        }
        let cfg = Config {
            dt: data.player.time.fixed_delta_time,
            player: data.player.clone(),
            mode: m.clone(),
            min_respawn_time: data.modes.min_respawn_time,
            map: data.practice_map.clone(),
            static_solids: std::iter::once(&data.practice_map.ground.collider)
                .chain(&data.practice_map.colliders)
                .filter(|b| !b.is_trigger)
                .map(|b| Obb::new(b.center, b.half_extents, b.rotation))
                .collect(),
        };
        let mut w = Self { cfg, tick: 0, rng: Rng::new(seed), avatars: Vec::new() };
        for d in w.cfg.map.dummies.clone() {
            let kind = AvatarKind::Dummy { respawn_delay: d.respawn_delay, die_in_one_hit: d.die_in_one_hit };
            let id = w.avatars.len() as EntityId;
            w.avatars.push(Avatar::new(id, kind, d.position, 0.0));
        }
        Ok(w)
    }

    /// Adds a human player at the next single spawn point (`SpawnPointsType::Single`, ordered by
    /// join order like `PlayersManager.GetPlayerSpawnPoint` at match start, `player.md` §6.2).
    pub fn add_player(&mut self, events: &mut Vec<SimEvent>) -> EntityId {
        let humans = self.avatars.iter().filter(|a| a.kind == AvatarKind::Human).count();
        let sp = &self.cfg.map.spawns.single[humans % self.cfg.map.spawns.single.len()];
        let id = self.avatars.len() as EntityId;
        let (pos, yaw) = (sp.position, yaw_of(sp.rotation));
        self.avatars.push(Avatar::new(id, AvatarKind::Human, pos, yaw));
        events.push(SimEvent::Spawned { player: id, pos });
        id
    }

    pub fn avatar(&self, id: EntityId) -> Option<&Avatar> {
        self.avatars.get(id as usize)
    }

    /// Advances one fixed step (`cfg.dt`). `inputs` holds at most one command per player; a later
    /// duplicate replaces an earlier one, and inputs for dummies or unknown ids are ignored.
    pub fn step(&mut self, inputs: &[PlayerInput]) -> Vec<SimEvent> {
        let mut events = Vec::new();
        let mut cmd: Vec<Option<PlayerInput>> = vec![None; self.avatars.len()];
        for i in inputs {
            if let Some(slot) = cmd.get_mut(i.player as usize) {
                if self.avatars[i.player as usize].kind == AvatarKind::Human {
                    *slot = Some(*i);
                }
            }
        }
        for id in 0..self.avatars.len() {
            let input = cmd[id].unwrap_or(PlayerInput { player: id as EntityId, ..self.idle_input(id) });
            let solids = self.solids();
            let a = &mut self.avatars[id];
            a.yaw = input.yaw;
            a.pitch = input.pitch;
            if a.kind == AvatarKind::Human {
                player::move_avatar(a, &input, &self.cfg, &solids, &mut events);
            }
        }
        self.tick += 1;
        events
    }

    /// Everything a body collides with this tick.
    pub fn solids(&self) -> Vec<Obb> {
        self.cfg.static_solids.clone()
    }

    /// The input of a player who sent nothing: no buttons, same look direction.
    fn idle_input(&self, id: usize) -> PlayerInput {
        let a = &self.avatars[id];
        PlayerInput { yaw: a.yaw, pitch: a.pitch, ..PlayerInput::default() }
    }

    /// FNV-1a over every piece of mutable state (tick, RNG, avatars). Equal hashes after equal
    /// inputs is the determinism check.
    pub fn state_hash(&self) -> u64 {
        let mut h = Hasher::default();
        h.u64(self.tick);
        h.u64(self.rng.state());
        for a in &self.avatars {
            a.hash_into(&mut h);
        }
        h.0
    }
}

/// Yaw (Bevy convention, see [`PlayerInput::yaw`]) of a rotation's forward (-Z).
pub fn yaw_of(q: Quat) -> f32 {
    let f = q * Vec3::NEG_Z;
    (-f.x).atan2(-f.z)
}

/// FNV-1a, 64-bit.
#[derive(Debug, Clone, Copy)]
pub struct Hasher(pub u64);

impl Default for Hasher {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher {
    pub fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    pub fn f32(&mut self, v: f32) {
        self.u64(v.to_bits() as u64);
    }
    pub fn vec3(&mut self, v: Vec3) {
        self.f32(v.x);
        self.f32(v.y);
        self.f32(v.z);
    }
    pub fn bool(&mut self, v: bool) {
        self.u64(v as u64);
    }
}
