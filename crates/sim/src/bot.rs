//! Bots (Task 12, Part B): players whose commands come from a [`Brain`] instead of a client. The original
//! runs them on the Photon master client (`Justplay.Bots`, `BotController`, `docs/map/modes.md` §9,
//! `RE/modes/bots.md`); here the authoritative room does (the dedicated server, or the in-process room of
//! offline play), and a brain acts **only through [`PlayerInput`]**, like a human: it reads the world,
//! answers a command, and the step applies it with the same rules.
//!
//! The world keeps which avatars are bots and of what kind ([`World::bots`], part of the state, so every
//! client knows), so a mode can add bots in the middle of a match (zombie waves) and the room gives each a
//! brain ([`brain`]). Brains are the families' (`br.rs`, `zombies.rs`, `training.rs`); this module has what
//! they share: perception ([`line_of_sight`], [`enemies`], [`in_view`]), navigation over the map's waypoint
//! graph ([`Nav`], Dijkstra like `JustPlay.Bots.Graph`), steering ([`steer`]) and the difficulty tables
//! (`bots.ron`).
use glam::Vec3;
use rusty1v1_data::bots::BotDifficulty;
use rusty1v1_data::map::BotGraph;
use serde::{Deserialize, Serialize};

use crate::input::PlayerInput;
use crate::world::{EntityId, Hasher, World};

/// What drives a bot; the families add their kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotKind {
    /// A Battle Royale bot (`BattleRoyaleBot`, `Justplay.Bots`), its index in the scene's `BotsManager`.
    Br { index: u32 },
    /// A zombie (`BotController` on `BasicZombie` / `FastZombie`).
    Zombie { fast: bool },
    /// A tutorial bot (`TutorialBot` / `LargeTutorialBot`), by its place in the scene.
    Tutorial { index: u32 },
}

/// A bot of the world: its avatar, kind and name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: EntityId,
    pub kind: BotKind,
    pub name: String,
}

impl Bot {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.id as u64);
        match &self.kind {
            BotKind::Br { index } => h.u64(100 + *index as u64),
            BotKind::Zombie { fast } => h.u64(200 + u64::from(*fast)),
            BotKind::Tutorial { index } => h.u64(300 + *index as u64),
        }
    }
}

/// A bot's mind: one command per step, from what the world shows (and its own memory).
pub trait Brain: Send + Sync {
    fn think(&mut self, w: &World, me: EntityId) -> PlayerInput;

    /// What the last step reported (`PlayersManager.PlayerDamaged` and the like), before the next think.
    /// Task 12 (Bots): the BR bots shoot back from it; the room passes every step's events.
    fn hear(&mut self, _w: &World, _me: EntityId, _events: &[crate::event::SimEvent]) {}
}

/// Stands still and looks where it looks: the brain of a kind no family drives yet.
pub struct Idle;

impl Brain for Idle {
    fn think(&mut self, w: &World, me: EntityId) -> PlayerInput {
        let a = w.avatar(me);
        PlayerInput {
            player: me,
            yaw: a.map_or(0.0, |a| a.yaw),
            pitch: a.map_or(0.0, |a| a.pitch),
            ..PlayerInput::default()
        }
    }
}

/// The brain for a bot of `kind`; `seed` makes its own random draws (aim rolls, wander picks) repeatable.
pub fn brain(kind: &BotKind, seed: u64) -> Box<dyn Brain> {
    match kind {
        BotKind::Br { index } => crate::brbots::brain(*index, seed),
        BotKind::Zombie { fast } => crate::zombies::brain(*fast, seed),
        BotKind::Tutorial { index } => crate::training::brain(*index, seed),
    }
}

/// Bots a room of `mode` gets when it starts with `humans` players (`PhotonUtils.GetNumberOfBotsInMatch`,
/// `BotsManager.UpdateNumberOfBots`): in `IsBRBotsMode` modes 15 offline, else `MaxPlayers` minus the
/// players; none in other modes.
pub fn fill_count(mode: &rusty1v1_data::modes::ModeInfo, humans: usize) -> usize {
    if !mode.is_br_bots_mode {
        0
    } else if mode.is_offline {
        OFFLINE_BR_BOTS
    } else {
        (mode.max_players as usize).saturating_sub(humans)
    }
}

/// `PhotonUtils.GetNumberOfBotsInMatch` offline.
pub const OFFLINE_BR_BOTS: usize = 15;

/// The difficulty a mode's bots use: the scene's `_defaultBotsDifficulty` offline (Easy, 1; Hard, 3 in
/// BR_City_Christmas and BR_Dragons_Island), else Easy **(inferred: online the matchmaking picks it by
/// rating from remote config, `ModeInfoOverrideByRating`)**.
pub fn difficulty<'a>(w: &World, data: &'a [BotDifficulty]) -> Option<&'a BotDifficulty> {
    let hard = w.cfg.map.scene.ends_with("BR_Dragons_Island")
        || w.cfg.map.scene.ends_with("BR_City_Christmas");
    let want = if hard && w.cfg.mode.is_offline { 3 } else { 1 };
    data.iter().find(|d| d.level == want).or(data.first())
}

// --- Perception ---------------------------------------------------------------------------------

/// Nothing solid (map colliders, builds) between `from` and `to` (`Physics.Linecast` on the bots'
/// obstacle mask).
pub fn line_of_sight(w: &World, from: Vec3, to: Vec3) -> bool {
    let d = to - from;
    let len = d.length();
    len < 1e-4 || w.solid_ray(from, d / len, len).is_none()
}

/// Living players `me` fights: everyone else outside its team (teams by the match).
pub fn enemies(w: &World, me: EntityId) -> impl Iterator<Item = EntityId> + '_ {
    let team = |p: EntityId| w.game.as_ref().and_then(|g| g.team_of(p));
    let mine = team(me);
    w.avatars
        .iter()
        .filter(move |a| a.id != me && a.alive && a.kind == crate::player::AvatarKind::Human)
        .filter(move |a| mine.is_none() || team(a.id) != mine)
        .map(|a| a.id)
}

/// `BotViewProperties`: `target` within `max_distance` and inside the horizontal and vertical view
/// angles (full angles, degrees) around `me`'s look, with a clear line of sight eye to chest.
pub fn in_view(
    w: &World,
    me: EntityId,
    target: EntityId,
    max_distance: f32,
    h_deg: f32,
    v_deg: f32,
) -> bool {
    let (Some(a), Some(t)) = (w.avatar(me), w.avatar(target)) else {
        return false;
    };
    let eye = a.pos + Vec3::Y * EYE;
    let chest = t.pos + Vec3::Y * CHEST;
    let to = chest - eye;
    let dist = to.length();
    if dist > max_distance || dist < 1e-4 {
        return dist < 1e-4;
    }
    let flat = Vec3::new(to.x, 0.0, to.z);
    let (s, c) = crate::math::sin_cos(a.yaw);
    let fwd = Vec3::new(-s, 0.0, -c);
    let h = crate::math::atan2(fwd.cross(flat).y, fwd.dot(flat))
        .abs()
        .to_degrees();
    let v = crate::math::atan2(to.y, flat.length()).abs().to_degrees();
    h <= h_deg / 2.0 && v <= v_deg / 2.0 && line_of_sight(w, eye, chest)
}

/// Heights a bot looks from and aims at, above the feet (inferred: the player's eye and chest).
pub const EYE: f32 = 1.6;
pub const CHEST: f32 = 1.2;

// --- Navigation --------------------------------------------------------------------------------

/// The map's waypoint graph (`JustPlay.Bots.Graph`): shortest paths by distance.
pub struct Nav<'a> {
    pub graph: &'a BotGraph,
}

impl<'a> Nav<'a> {
    pub fn of(w: &'a World) -> Option<Self> {
        w.cfg.map.bot_graph.as_ref().map(|graph| Self { graph })
    }

    pub fn pos(&self, node: u32) -> Vec3 {
        self.graph.nodes[node as usize].position
    }

    /// The node nearest to `p` (`Graph.GetClosestNode`).
    pub fn nearest(&self, p: Vec3) -> Option<u32> {
        self.graph
            .nodes
            .iter()
            .enumerate()
            .min_by(|a, b| {
                a.1.position
                    .distance(p)
                    .total_cmp(&b.1.position.distance(p))
            })
            .map(|(i, _)| i as u32)
    }

    /// Dijkstra from `from` to `to` over the links (`Graph.GetShortestPath`): the nodes in order,
    /// both ends included; `None` if unreachable.
    pub fn path(&self, from: u32, to: u32) -> Option<Vec<u32>> {
        let n = self.graph.nodes.len();
        let (mut dist, mut prev, mut done) =
            (vec![f32::INFINITY; n], vec![u32::MAX; n], vec![false; n]);
        dist[from as usize] = 0.0;
        while let Some(u) = (0..n)
            .filter(|&i| !done[i] && dist[i].is_finite())
            .min_by(|&a, &b| dist[a].total_cmp(&dist[b]))
        {
            if u == to as usize {
                break;
            }
            done[u] = true;
            for &v in &self.graph.nodes[u].links {
                let d = dist[u] + self.pos(u as u32).distance(self.pos(v));
                if d < dist[v as usize] {
                    (dist[v as usize], prev[v as usize]) = (d, u as u32);
                }
            }
        }
        if !dist[to as usize].is_finite() {
            return None;
        }
        let mut out = vec![to];
        while *out.last().expect("not empty") != from {
            out.push(prev[*out.last().expect("not empty") as usize]);
        }
        out.reverse();
        Some(out)
    }
}

/// A command that walks `me` toward `target` (`BotMovement`: the bot turns to its next point and pushes
/// forward, `vThirdPersonController.input`), at `speed` (0..1 of a full stick), jumping when something
/// solid stands in the way at knee height (`BotObstacleHandler`, inferred probe: 1 m ahead).
pub fn steer(w: &World, me: EntityId, target: Vec3, speed: f32) -> PlayerInput {
    let Some(a) = w.avatar(me) else {
        return PlayerInput::default();
    };
    let to = target - a.pos;
    let flat = Vec3::new(to.x, 0.0, to.z);
    let yaw = if flat.length_squared() > 1e-6 {
        crate::math::atan2(-flat.x, -flat.z)
    } else {
        a.yaw
    };
    let ahead = flat.normalize_or_zero();
    let knee = a.pos + Vec3::Y * 0.5;
    let blocked = ahead != Vec3::ZERO && w.solid_ray(knee, ahead, 1.0).is_some();
    PlayerInput {
        player: me,
        yaw,
        pitch: 0.0,
        move_y: speed.clamp(0.0, 1.0) * f32::from(u8::from(flat.length() > 0.3)),
        jump: blocked && a.grounded,
        ..PlayerInput::default()
    }
}

/// Yaw and pitch that look from `me`'s eye at `point` ([`World::look_to`] from the camera).
pub fn aim_at(w: &World, me: EntityId, point: Vec3) -> Option<(f32, f32)> {
    w.look_to(me, point)
}
