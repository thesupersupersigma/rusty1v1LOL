//! The world a step runs against: config from the data pack, avatars (players and dummies),
//! the fixed-step loop and the state hash used by the determinism test.
use glam::{Quat, Vec2, Vec3};
use rusty1v1_data::building::{BuildPieceDef, BuildingFile, BuildingType};
use rusty1v1_data::combat::WeaponDef;
use rusty1v1_data::map::MapLayout;
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_data::player::PlayerFile;
use rusty1v1_data::DataPack;
use std::collections::BTreeMap;

use crate::building::{self as bld, Piece, Shape};
use crate::camera::{self, Aim, Camera, Eye};
use crate::collide::{self, Obb, Solid};
use crate::combat::{self, WeaponState};
use crate::event::{BuildReject, DamageCause, EditReject, PieceEnd, SimEvent, Target};
use crate::game::{Change, Match, Phase};
use crate::input::PlayerInput;
use crate::player::{self, Avatar, AvatarKind};
use crate::rig;
use crate::rng::Rng;
use crate::zone::Zone;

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
    /// A starting weapon id is not in `weapons.ron`.
    UnknownWeapon(String),
    /// The mode's scene is not in the data pack (not ported yet).
    NoMap(String),
    /// `animator.ron` and `hit_poses.ron` do not fit together.
    Animator(String),
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownMode(m) => write!(f, "mode {m:?} is not in modes.ron"),
            Self::NoSpawn => write!(f, "map has no single spawn points"),
            Self::UnknownWeapon(id) => write!(f, "weapon {id:?} is not in weapons.ron"),
            Self::NoMap(s) => write!(f, "scene {s:?} is not in the data pack"),
            Self::Animator(why) => write!(f, "{why}"),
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
    /// `GameManager._gameStartDelay` and `ResultScreenManager._transitionDurationInSeconds` of the
    /// scene (`modes.ron`), for the match flow.
    pub game_start_delay: f32,
    pub result_transition_duration: f32,
    pub map: MapLayout,
    /// Static solid map colliders: the ground box and every non-trigger map box or mesh on a layer
    /// that collides with the player (`OurPlayer` in the layer matrix). Queried through a grid
    /// (`broadphase.rs`).
    pub static_solids: crate::broadphase::Solids,
    /// The starting weapons, one per hotbar slot (slot 0 = pickaxe), then every other weapon the map's
    /// loot can give (`items::loot_weapons`, Task 12): `WeaponState::def` indexes this list.
    pub kit: Vec<WeaponDef>,
    /// How many of `kit` are the starting weapons (every player's hotbar at a (re)spawn).
    pub starting: usize,
    /// `ModeInfo.UsesLoadout`: the mode's flag and the remote `AreLoadoutsEnabled` (off, brainstorm.md
    /// §1.16).
    pub uses_loadout: bool,
    pub building: BuildingFile,
    /// The map's scene builds ([`bld::scene_pieces`]), by piece id (= index in `map.scene_builds`).
    pub scene: Vec<bld::ScenePiece>,
    /// `locker.ron`'s emotes and stickers (Task 13, `emote.rs`): `PlayerInput::emote` indexes it.
    pub emotes: Vec<rusty1v1_data::locker::Emote>,
    /// `abilities.ron`: champions and their abilities (Task 16, `abilities.rs`); shared, it is read-only.
    pub abilities: std::sync::Arc<rusty1v1_data::combat::AbilitiesFile>,
    /// The Animator and the bones the hit colliders stand on (`rig.rs`); shared, it is read-only.
    pub rig: std::sync::Arc<rig::Def>,
    /// A [`crate::WorldSetup`]'s solids by group: `static_solids` is those of the groups switched on
    /// ([`World::solid_groups_off`]). Empty on 1v1.LOL maps.
    pub groups: std::sync::Arc<Vec<(crate::GroupId, Solid)>>,
    /// [`crate::WorldSetup::step_height`]: `None` on 1v1.LOL maps.
    pub step_height: Option<f32>,
    /// [`crate::WorldSetup::swim`].
    pub swim: crate::hooks::Swim,
}

impl Config {
    pub fn piece(&self, kind: BuildingType) -> Option<&BuildPieceDef> {
        self.building
            .pieces
            .iter()
            .find(|p| p.building_type == kind)
    }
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
    /// Placed pieces by id (id order = creation order).
    pub pieces: BTreeMap<PieceId, Piece>,
    pub next_piece: PieceId,
    /// The match flow of online last-player-standing modes ([`Match::applies`]); `None` otherwise.
    pub game: Option<Match>,
    /// The storm of maps that have one, in modes with a match flow (`zone.rs`).
    pub zone: Option<Zone>,
    /// Clash rounds (`clash.rs`), `GameModeType::Clash` modes only.
    pub clash: Option<crate::clash::Clash>,
    /// Pickups and crates (`items.rs`), in matches that have them (Task 12).
    pub items: Option<crate::items::Items>,
    /// Which avatars are bots, and of what kind (`bot.rs`).
    pub bots: Vec<crate::bot::Bot>,
    /// The wave-2 families' own state (`br.rs`, `ball.rs`, `zombies.rs`, `training.rs`).
    pub br: Option<crate::br::State>,
    pub ball: Option<crate::ball::State>,
    pub zombies: Option<crate::zombies::State>,
    pub training: Option<crate::training::State>,
    /// Projectiles, explosive props, platform riders and lock-ons (Task 13, `projectile.rs`).
    pub projectiles: Option<crate::projectile::State>,
    /// Champions and their abilities (Task 16, `abilities`): `None` until a player has a champion.
    pub abilities: Option<crate::abilities::State>,
    /// Every avatar's animated pose (`rig.rs`; not sent and not hashed).
    pub(crate) rigs: rig::Rigs,
    /// Colliders of every piece, rebuilt when it is placed, edited or its door moves (derived
    /// from `pieces`, so not hashed).
    shapes: BTreeMap<PieceId, Shape>,
    /// The props' and platforms' colliders (derived from the map, so not hashed).
    pub(crate) prop_cache: crate::projectile::Cache,
    /// [`Config::groups`] switched off ([`crate::player::PlayerHook::SolidGroup`]); offline only, so not in
    /// [`WorldState`], and hashed only when not empty.
    pub solid_groups_off: std::collections::BTreeSet<crate::GroupId>,
}

/// Every piece of mutable state (what [`World::state_hash`] covers): what a server sends and a
/// client restores. Piece colliders are derived, so not part of it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorldState {
    pub tick: u64,
    pub rng: Rng,
    pub avatars: Vec<Avatar>,
    pub pieces: BTreeMap<PieceId, Piece>,
    pub next_piece: PieceId,
    pub game: Option<Match>,
    #[serde(default)]
    pub zone: Option<Zone>,
    #[serde(default)]
    pub clash: Option<crate::clash::Clash>,
    #[serde(default)]
    pub items: Option<crate::items::Items>,
    #[serde(default)]
    pub bots: Vec<crate::bot::Bot>,
    #[serde(default)]
    pub br: Option<crate::br::State>,
    #[serde(default)]
    pub ball: Option<crate::ball::State>,
    #[serde(default)]
    pub zombies: Option<crate::zombies::State>,
    #[serde(default)]
    pub training: Option<crate::training::State>,
    #[serde(default)]
    pub projectiles: Option<crate::projectile::State>,
    #[serde(default)]
    pub abilities: Option<crate::abilities::State>,
}

/// Where a placement would go right now ([`World::placement`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Grid slot (piece pivot) and yaw the new piece would get.
    pub pos: Vec3,
    pub yaw_deg: f32,
    /// Why the sim would refuse it, if it would.
    pub reject: Option<BuildReject>,
}

/// One accumulated hit of a shot on one target (pellets combined, first pellet's distance and
/// point kept, `CombatHelper.CombineHits`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShotHit {
    pub(crate) target: Target,
    pub(crate) point: Vec3,
    pub(crate) distance: f32,
    pub(crate) shots: u32,
    pub(crate) headshots: u32,
}

impl World {
    /// A fresh match of `mode` on the Practice layout, with the map's dummies in place and no
    /// players yet ([`World::add_player`]).
    pub fn new(data: &DataPack, mode: &str, seed: u64) -> Result<Self, SimError> {
        let m = data
            .modes
            .mode(mode)
            .ok_or_else(|| SimError::UnknownMode(mode.to_owned()))?;
        // `ModesProperties.PickRandomSceneFromPool`: a weighted pick, drawn from its own generator
        // so the world's stays as it was (one-scene pools draw nothing).
        let scene = pick_scene(m, seed);
        let map = data
            .map(&scene)
            .ok_or_else(|| SimError::NoMap(scene.clone()))?;
        if map.spawns.single.is_empty() && map.spawns.ffa.is_empty() {
            return Err(SimError::NoSpawn);
        }
        let mut map = map.clone();
        crate::items::stock(&mut map);
        let map = &map;
        // Starting weapons (`WeaponsController.GetStartingWeapons`): the classic kit with
        // `loadouts_enabled = false` (brainstorm.md §1.16), at most `MaxWeaponSlots`.
        let kit = data
            .modes
            .starting_weapons(m)
            .into_iter()
            .take(m.max_weapon_slots.max(0) as usize)
            .map(|id| {
                data.weapons
                    .by_id(id)
                    .cloned()
                    .ok_or_else(|| SimError::UnknownWeapon(id.to_owned()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // The map's loot weapons after the starting ones, so the starting indices stay as they were.
        let starting = kit.len();
        let mut kit = kit;
        // The tutorials' spawned weapons (`training.ron`, `Effect::SpawnWeapon`).
        let spawned = data
            .training
            .scene(&scene)
            .and_then(|s| s.tutorial.as_ref())
            .into_iter()
            .flat_map(|t| &t.instructions)
            .flat_map(|i| &i.on_activate)
            .filter_map(|e| match e {
                rusty1v1_data::training::Effect::SpawnWeapon(id) => {
                    Some(id.trim_start_matches("lol.1v1.weapons.").to_owned())
                }
                _ => None,
            });
        for id in crate::items::loot_weapons(map).into_iter().chain(spawned) {
            let full = format!("lol.1v1.weapons.{id}");
            if kit.iter().any(|d| d.id == full) {
                continue;
            }
            let def = data
                .weapons
                .by_id(&full)
                .or_else(|| data.weapons.by_id(&id))
                .cloned()
                .ok_or_else(|| SimError::UnknownWeapon(id.clone()))?;
            kit.push(def);
        }
        Self::assemble(data, m, map, kit, starting, seed)
    }

    /// A fresh match of `mode`'s rules in the world `setup` describes instead of a 1v1.LOL map (an external
    /// game mode, `docs/port/external-modes.md`): its solids, spawn points and weapons; no dummies, props,
    /// items or storm. Offline only (`Room::local`).
    pub fn with_setup(
        data: &DataPack,
        mode: &str,
        seed: u64,
        setup: &crate::WorldSetup,
    ) -> Result<Self, SimError> {
        let m = data
            .modes
            .mode(mode)
            .ok_or_else(|| SimError::UnknownMode(mode.to_owned()))?;
        if setup.spawns.is_empty() {
            return Err(SimError::NoSpawn);
        }
        let map = MapLayout {
            spawns: rusty1v1_data::map::SpawnSets {
                single: (setup.spawns.iter())
                    .map(|&(position, yaw)| rusty1v1_data::map::SpawnPoint {
                        position,
                        rotation: Quat::from_rotation_y(yaw.to_radians()),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            // `PlayerBoundaries` never sends anyone back: the setup's world has no edge.
            bounds: rusty1v1_data::map::Bounds {
                min: Vec3::splat(-1e7),
                max: Vec3::splat(1e7),
            },
            ..Default::default()
        };
        let kit = (setup.kit.iter())
            .map(|id| {
                (data.weapons.by_id(id).cloned()).ok_or_else(|| SimError::UnknownWeapon(id.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let starting = kit.len();
        let mut w = Self::assemble(data, m, &map, kit, starting, seed)?;
        w.cfg.groups = std::sync::Arc::new(setup.solids.clone());
        w.cfg.step_height = setup.step_height;
        w.cfg.swim = setup.swim;
        w.cfg.static_solids = setup
            .solids
            .iter()
            .map(|(_, s)| s.clone())
            .collect::<Vec<_>>()
            .into();
        Ok(w)
    }

    /// The rest of [`World::new`]: everything after the map and the kit are known.
    fn assemble(
        data: &DataPack,
        m: &ModeInfo,
        map: &MapLayout,
        kit: Vec<WeaponDef>,
        starting: usize,
        seed: u64,
    ) -> Result<Self, SimError> {
        let cfg = Config {
            dt: data.player.time.fixed_delta_time,
            player: data.player.clone(),
            mode: m.clone(),
            min_respawn_time: data.modes.min_respawn_time,
            game_start_delay: map.game_start_delay.unwrap_or(data.modes.game_start_delay),
            result_transition_duration: data.modes.result_transition_duration,
            map: map.clone(),
            static_solids: static_solids(map).into(),
            kit,
            starting,
            uses_loadout: m.uses_loadout && data.modes.loadout.loadouts_enabled,
            building: data.building.clone(),
            scene: bld::scene_pieces(map).1,
            emotes: data.locker.emotes.clone(),
            abilities: std::sync::Arc::new(data.abilities.clone()),
            rig: std::sync::Arc::new(rig::Def::new(data).map_err(SimError::Animator)?),
            groups: Default::default(),
            step_height: None,
            swim: Default::default(),
        };
        let mut w = Self {
            cfg,
            tick: 0,
            rng: Rng::new(seed),
            avatars: Vec::new(),
            pieces: BTreeMap::new(),
            next_piece: 0,
            game: Match::applies(m).then(Match::new),
            zone: map
                .zone
                .as_ref()
                .filter(|_| Match::applies(m))
                .map(Zone::new),
            clash: (Match::applies(m)
                && m.game_mode_type == rusty1v1_data::modes::GameModeType::Clash)
                .then(crate::clash::Clash::default),
            items: None,
            bots: Vec::new(),
            br: None,
            ball: None,
            zombies: None,
            training: None,
            projectiles: None,
            abilities: None,
            rigs: Default::default(),
            shapes: BTreeMap::new(),
            prop_cache: Default::default(),
            solid_groups_off: Default::default(),
        };
        w.add_scene_pieces();
        // A scene build the sim's support test finds unheld as the scene loads (a few on the BR maps: the
        // school's door frames, satellite dishes) stands as placed: the original checks support only around a
        // building that died (`DestroyBuildingRemote`), with probe points the sim's bounds stand in for
        // (inferred).
        w.check_support();
        for p in w.pieces.values_mut() {
            if p.collapse_ticks.take().is_some() {
                w.cfg.scene[p.id as usize].grounded = true;
            }
        }
        w.br = crate::br::init(&w);
        w.ball = crate::ball::init(&w);
        w.zombies = crate::zombies::init(&w);
        w.training = crate::training::init(&w);
        // Offline modes without a match flow start at once: their items too.
        if w.game.is_none() {
            crate::items::on_start(&mut w);
        }
        // The dummies are AimTrainer targets borrowed for offline practice (brainstorm.md §1.9).
        let dummies = if w.cfg.mode.is_offline {
            w.cfg.map.dummies.clone()
        } else {
            Vec::new()
        };
        for d in dummies {
            let kind = AvatarKind::Dummy {
                respawn_delay: d.respawn_delay,
                die_in_one_hit: d.die_in_one_hit,
            };
            let id = w.avatars.len() as EntityId;
            w.avatars.push(Avatar::new(id, kind, d.position, 0.0));
            w.reset_avatar(id, d.position, 0.0, false);
        }
        // The BR bots' weapons in the kit, the same indices everywhere (`brbots.rs`).
        crate::brbots::extend_kit(&mut w, data);
        // The zombies' weapons (`BasicZombie` / `FastZombie` prefabs: `melee.zombiepickaxe`).
        if w.cfg.mode.is_zombies_mode {
            for z in &crate::zombies::table().zombie_types {
                for id in &z.weapons {
                    if !w.cfg.kit.iter().any(|d| &d.id == id) {
                        if let Some(def) = data.weapons.by_id(id) {
                            w.cfg.kit.push(def.clone());
                        }
                    }
                }
            }
        }
        // The scene's explosive props and moving platforms, projectiles (Task 13).
        crate::projectile::init(&mut w);
        Ok(w)
    }

    /// Adds a human player at the next single spawn point (`SpawnPointsType::Single`, ordered by
    /// join order like `PlayersManager.GetPlayerSpawnPoint` at match start, `player.md` §6.2).
    pub fn add_player(&mut self, events: &mut Vec<SimEvent>) -> EntityId {
        let humans = self
            .avatars
            .iter()
            .filter(|a| a.kind == AvatarKind::Human)
            .count();
        let points = self.spawn_list();
        let sp = &points[humans % points.len()];
        let id = self.avatars.len() as EntityId;
        let (pos, yaw) = (sp.position, yaw_of(sp.rotation));
        self.avatars
            .push(Avatar::new(id, AvatarKind::Human, pos, yaw));
        self.reset_avatar(id, pos, yaw, false);
        events.push(SimEvent::Spawned { player: id, pos });
        if let Some(g) = &mut self.game {
            match g.join(id, &self.cfg.mode) {
                Some(change) => self.apply_match(change, events),
                None if g.phase == Phase::Waiting => events.push(SimEvent::WaitingForPlayers),
                None => {}
            }
        }
        id
    }

    /// Players in the match who are in play (`IsInPlay`), and those alive (`PlayerControllers`).
    fn in_play(&self) -> (Vec<EntityId>, Vec<EntityId>) {
        let Some(g) = &self.game else {
            return (Vec::new(), Vec::new());
        };
        let alive = |p: EntityId| self.avatars[p as usize].alive;
        let in_play = g
            .players
            .iter()
            .copied()
            .filter(|&p| g.in_play(p, alive(p), &self.cfg.mode))
            .collect();
        (
            in_play,
            g.players.iter().copied().filter(|&p| alive(p)).collect(),
        )
    }

    /// `Map.SpawnPoints`: the map's spawn group of the mode's `SpawnPointsType` (`Map.InitSpawnPoints`).
    /// Teams: one point per team group (its first, inferred: the group's own transform is not
    /// extracted); maps without groups fall back to the FFA points, and those without FFA points to the
    /// single ones.
    fn spawn_list(&self) -> Vec<rusty1v1_data::map::SpawnPoint> {
        use rusty1v1_data::modes::SpawnPointsType;
        let s = &self.cfg.map.spawns;
        let list = match self.cfg.mode.spawn_points_type {
            SpawnPointsType::Single => s.single.clone(),
            SpawnPointsType::FFA => s.ffa.clone(),
            SpawnPointsType::Teams => s
                .teams
                .iter()
                .filter_map(|t| t.points.first().cloned())
                .collect(),
            SpawnPointsType::Unknown(_) => Vec::new(),
        };
        if !list.is_empty() {
            list
        } else if !s.ffa.is_empty() {
            s.ffa.clone()
        } else {
            s.single.clone()
        }
    }

    /// `PlayersManager.GetPlayerSpawnPoint(isRespawn)`: inside the zone for zone modes that respawn
    /// during a match; the player's team group and its place in it (team modes of up to 4 teams with
    /// `Teams` points); its place in the room (a first spawn, or a respawn in score modes while alive);
    /// else a random point.
    fn spawn_point(&mut self, id: EntityId, respawn: bool) -> (Vec3, f32) {
        use rusty1v1_data::modes::{RespawnGameType, SpawnPointsType};
        let m = self.cfg.mode.clone();
        let in_progress = self
            .game
            .as_ref()
            .is_some_and(|g| matches!(g.phase, Phase::InProgress { .. }));
        if m.is_zone_mode
            && m.respawn_on_death
            && m.respawn_type != RespawnGameType::Custom
            && in_progress
        {
            if let Some(p) = self.zone_spawn() {
                return p;
            }
        }
        let teams = &self.cfg.map.spawns.teams;
        let team = self.game.as_ref().and_then(|g| g.team_of(id));
        if let (true, true, Some(t), false) = (
            m.is_teams && m.number_of_teams <= 4,
            m.spawn_points_type == SpawnPointsType::Teams,
            team,
            teams.is_empty(),
        ) {
            let g = self.game.as_ref().expect("a team needs a match");
            let group = &teams[t as usize % teams.len().min(m.number_of_teams.max(1) as usize)];
            let mut mates: Vec<EntityId> = g
                .players
                .iter()
                .copied()
                .filter(|&p| g.team_of(p) == Some(t))
                .collect();
            mates.sort_unstable();
            let i = mates.iter().position(|&p| p == id).unwrap_or(0);
            let sp = &group.points[i % group.points.len()];
            return (sp.position, yaw_of(sp.rotation));
        }
        let points = self.spawn_list();
        let alive = self.avatars[id as usize].alive;
        let waiting = self.game.as_ref().is_some_and(|g| {
            g.phase == Phase::Waiting || matches!(g.phase, Phase::Starting { .. })
        });
        let sp = if (m.should_raise_score_on_death || !respawn) && (alive || waiting) {
            let mut order: Vec<EntityId> = self
                .game
                .as_ref()
                .map_or_else(Vec::new, |g| g.players.clone());
            order.sort_unstable();
            let i = order.iter().position(|&p| p == id).unwrap_or(0);
            &points[i % points.len()]
        } else {
            &points[self.rng.index(points.len())]
        };
        (sp.position, yaw_of(sp.rotation))
    }

    /// `ZoneCircle.GetRandomSpawnPoint(Map.SpawnHeight)`.
    fn zone_spawn(&mut self) -> Option<(Vec3, f32)> {
        let z = self.zone.as_ref()?;
        let (b, inset) = (self.cfg.map.bounds, self.cfg.map.spawn_edge_offset);
        let edge = Vec3::new(inset, 0.0, inset);
        let (p, look) = z.random_spawn(
            &mut self.rng,
            b.min + edge,
            b.max - edge,
            self.cfg.map.spawn_height,
        );
        Some((p, crate::math::atan2(-look.x, -look.z)))
    }

    /// Carries out what the match flow decided ([`crate::game::Change`]).
    fn apply_match(&mut self, change: Change, events: &mut Vec<SimEvent>) {
        let Some(g) = &mut self.game else { return };
        match change {
            Change::Start => {
                // A fresh arena: builds gone, every player at its spawn point in join order with
                // the starting state (`modes.md` §3.4: a new match is a new scene in the original).
                let players = g.players.clone();
                g.assign_teams(&self.cfg.mode, &mut self.rng);
                g.scores = players.iter().map(|&p| (p, 0)).collect();
                self.pieces.clear();
                self.shapes.clear();
                self.add_scene_pieces();
                for &p in &players {
                    let (pos, yaw) = self.spawn_point(p, false);
                    self.reset_avatar(p, pos, yaw, false);
                    events.push(SimEvent::Respawned { player: p, pos });
                }
                // `InitZone` (a new match is a new scene).
                if let Some(def) = &self.cfg.map.zone {
                    self.zone = Some(Zone::new(def));
                }
                crate::items::on_start(self);
                crate::br::on_start(self, events);
                crate::ball::on_start(self, events);
                crate::zombies::on_start(self, events);
                crate::training::on_start(self, events);
                let g = self.game.as_mut().expect("checked above");
                g.start(&self.cfg.mode, self.cfg.game_start_delay, self.cfg.dt);
                if let Phase::Starting { ticks } = g.phase {
                    events.push(SimEvent::RoundCountdown {
                        round: g.round,
                        ticks,
                    });
                }
            }
            Change::Started => {
                events.push(SimEvent::RoundStarted { round: g.round });
                // `GameStarted` → `StartZoneLifecycle` (settings from `StartGame`).
                if let (Some(z), Some(def)) = (&mut self.zone, &self.cfg.map.zone) {
                    // `Map.MaxGroundSize.x * 0.5` = `_mapMaxX / 2` (x keeps its sign in Bevy space).
                    let half = self.cfg.map.bounds.max.x / 2.0;
                    z.start(def, &self.cfg.mode, half, &mut self.rng);
                }
            }
            Change::Ended(o) => {
                // Clash shows no win/defeat transition (`ResultScreenManager.cs:491`).
                let clash =
                    self.cfg.mode.game_mode_type == rusty1v1_data::modes::GameModeType::Clash;
                let transition = if clash {
                    0.0
                } else {
                    self.cfg.result_transition_duration
                };
                g.end(&self.cfg.mode, transition, self.cfg.dt);
                events.push(SimEvent::RoundEnded {
                    round: g.round,
                    winners: o.winners,
                    tie: o.tie,
                    timed_out: o.timed_out,
                });
            }
            Change::ResultScreen => events.push(SimEvent::ResultScreen { round: g.round }),
        }
    }

    /// `GameManager.HasGameStarted`: past `Starting`. Offline modes have no match flow and count as started.
    pub fn game_started(&self) -> bool {
        self.game
            .as_ref()
            .is_none_or(|g| !matches!(g.phase, Phase::Waiting | Phase::Starting { .. }))
    }

    /// God mode (`vThirdPersonMotor.isGodMode`: flying, no gravity, no ground check) from the spawn until
    /// `GameStarted` in the modes whose players start in the dive state (`PlayerController.cs:396-402`;
    /// `DoPlayersStartInDiveState` is off in all 85 modes of the build).
    pub fn god_mode(&self) -> bool {
        self.cfg.mode.do_players_start_in_dive_state && !self.game_started()
    }

    /// Puts an avatar in its spawn state. Humans: `StartingHealth`/`StartingArmor` (respawn:
    /// full health, `RespawnStartingArmor`) in percent of max, fresh weapons (a respawn is a new
    /// `PolyPlayer`, `player.md` §6.2), `ImmunityTime`. Dummies: `StartingBotHealth`/`StartingBotArmor`,
    /// no immunity (inferred).
    pub(crate) fn reset_avatar(&mut self, id: EntityId, pos: Vec3, yaw: f32, respawn: bool) {
        let started = self.game_started();
        let (cfg, a) = (&self.cfg, &mut self.avatars[id as usize]);
        let (m, h) = (&cfg.mode, &cfg.player.health);
        *a = Avatar::new(id, a.kind, pos, yaw);
        a.max_health = h.max_health;
        a.max_armor = h.max_armor;
        let bot = self.bots.iter().any(|b| b.id == id);
        let (hp, ar) = match (a.kind, respawn) {
            // Bots: `StartingBotHealth` / `StartingBotArmor` (`BattleRoyaleBotController.InitializeBot`).
            (AvatarKind::Human, _) if bot => (m.starting_bot_health, m.starting_bot_armor),
            (AvatarKind::Human, false) => (m.starting_health, m.starting_armor),
            (AvatarKind::Human, true) => (100, m.respawn_starting_armor),
            (AvatarKind::Dummy { .. }, _) => (m.starting_bot_health, m.starting_bot_armor),
        };
        a.aim = Aim::new(&cfg.player.camera);
        a.health = a.max_health * hp / 100;
        a.armor = a.max_armor * ar / 100;
        if a.kind == AvatarKind::Human {
            a.materials = m.starting_building_material_amount;
            a.immune_ticks = ticks(m.immunity_time, cfg.dt);
            if m.do_players_start_in_dive_state {
                // `vThirdPersonController.Start`: `SetDiveState(true)` (`vThirdPersonController.cs:85-89`);
                // `ShouldStartWithInvincibility` is false: immune only when spawned after the start
                // (`PlayerHealth.cs:149`, `ModeInfo.cs:517`).
                a.dive = player::Dive::Diving { strength: 0.0 };
                if !started {
                    a.immune_ticks = 0;
                }
            }
            a.weapons = cfg.kit[..cfg.starting]
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    WeaponState::new(
                        i,
                        d,
                        m.is_weapon_ammo_unlimited,
                        m.starting_weapon_ammo_percentage,
                    )
                })
                .collect();
        }
        // Bots get no spawn immunity (`PlayerHealth.cs:149`, `!IsBot`).
        let zombie = self.bots.iter().find(|b| b.id == id).map(|b| match b.kind {
            crate::bot::BotKind::Zombie { fast } => Some(fast),
            _ => None,
        });
        if let Some(zombie) = zombie {
            let a = &mut self.avatars[id as usize];
            a.immune_ticks = 0;
            // A zombie holds its prefab's weapons only.
            if let Some(fast) = zombie {
                let want = &crate::zombies::zombie_type(fast).weapons;
                let cfg = &self.cfg;
                a.weapons = (cfg.starting..cfg.kit.len())
                    .filter(|&i| want.contains(&cfg.kit[i].id))
                    .map(|i| WeaponState::new(i, &cfg.kit[i], true, 100.0))
                    .collect();
                a.slot = 0;
            }
        }
        // A BR bot's place and weapons (`BotsManager.CreateBot`, `InitializeBot`).
        crate::brbots::init_bot(self, id);
        // A (re)spawned player is a new `PlayerController`: fresh ability slots and no statuses.
        crate::abilities::on_spawn(self, id);
    }

    /// Adds a bot player of `kind` (`BotsManager.CreateBot`, a zombie of a wave...): a player like any other
    /// ([`World::add_player`]), whose commands the room's brain for it gives ([`crate::bot::brain`]).
    pub fn add_bot(
        &mut self,
        kind: crate::bot::BotKind,
        name: &str,
        events: &mut Vec<SimEvent>,
    ) -> EntityId {
        // Registered first, so its first reset already takes the bots' health and armor.
        let id = self.avatars.len() as EntityId;
        self.bots.push(crate::bot::Bot {
            id,
            kind,
            name: name.to_owned(),
        });
        let got = self.add_player(events);
        debug_assert_eq!(got, id);
        id
    }

    /// The first solid map collider or build piece along the ray `o + t d` (`d` unit, `t <= max`).
    pub fn solid_ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for s in self.cfg.static_solids.along(o, d, max) {
            let (lo, hi) = s.aabb();
            if !collide::ray_near(o, d, max, (lo, hi)) {
                continue;
            }
            if let Some(t) = s.ray(o, d, best.unwrap_or(max)) {
                best = Some(t);
            }
        }
        for (t, _) in self.piece_hits(o, d, best.unwrap_or(max)) {
            if best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        }
        best
    }

    /// A player left: the body goes away for good (dead, no respawn); its id is not reused.
    pub fn remove_player(&mut self, id: EntityId) {
        self.remove_player_with(id, &mut Vec::new());
    }

    /// [`World::remove_player`], reporting what the match flow did about it.
    pub fn remove_player_with(&mut self, id: EntityId, events: &mut Vec<SimEvent>) {
        if let Some(a) = self.avatars.get_mut(id as usize) {
            (a.alive, a.respawn_ticks, a.health) = (false, None, 0);
        }
        let (in_play, alive) = self.in_play();
        let in_play: Vec<EntityId> = in_play.into_iter().filter(|&p| p != id).collect();
        let alive: Vec<EntityId> = alive.into_iter().filter(|&p| p != id).collect();
        if let Some(g) = &mut self.game {
            let was = g.phase;
            let roll = crate::game::Roll { alive: &alive };
            match g.leave(id, &self.cfg.mode, &in_play, &roll) {
                Some(change) => self.apply_match(change, events),
                None if g.phase == Phase::Waiting && was != Phase::Waiting => {
                    events.push(SimEvent::WaitingForPlayers)
                }
                None => {}
            }
        }
    }

    pub fn state(&self) -> WorldState {
        WorldState {
            tick: self.tick,
            rng: self.rng.clone(),
            avatars: self.avatars.clone(),
            pieces: self.pieces.clone(),
            next_piece: self.next_piece,
            game: self.game.clone(),
            zone: self.zone.clone(),
            clash: self.clash.clone(),
            items: self.items.clone(),
            bots: self.bots.clone(),
            br: self.br.clone(),
            ball: self.ball.clone(),
            zombies: self.zombies.clone(),
            training: self.training.clone(),
            projectiles: self.projectiles.clone(),
            abilities: self.abilities.clone(),
        }
    }

    /// Replaces the mutable state (a snapshot from the server) and rebuilds the colliders of
    /// pieces that changed. The world must come from the same data and mode.
    pub fn set_state(&mut self, s: WorldState) {
        let old = std::mem::replace(&mut self.pieces, s.pieces);
        let changed: Vec<PieceId> = self
            .pieces
            .iter()
            .filter(|(id, p)| old.get(id) != Some(p))
            .map(|(id, _)| *id)
            .collect();
        self.shapes.retain(|id, _| self.pieces.contains_key(id));
        for id in changed {
            self.reshape(id);
        }
        (
            self.tick,
            self.rng,
            self.avatars,
            self.next_piece,
            self.game,
            self.zone,
            self.clash,
        ) = (
            s.tick,
            s.rng,
            s.avatars,
            s.next_piece,
            s.game,
            s.zone,
            s.clash,
        );
        (self.items, self.bots) = (s.items, s.bots);
        (self.br, self.ball, self.zombies, self.training) = (s.br, s.ball, s.zombies, s.training);
        (self.projectiles, self.abilities) = (s.projectiles, s.abilities);
        crate::projectile::sync(self);
    }

    pub fn avatar(&self, id: EntityId) -> Option<&Avatar> {
        self.avatars.get(id as usize)
    }

    /// Every collider of `a` a shot can hit, in world space, where the animation had its bones at the end of the
    /// last tick (`rig.rs`), turned with the body's yaw (the body follows the camera).
    pub fn hit_colliders(&self, a: &Avatar) -> Vec<player::HitCapsule> {
        let (pos, rot) = (a.pos, Quat::from_rotation_y(a.view().0));
        match self.rigs.get(a.id) {
            Some(r) => (r.colliders(&self.cfg.rig, self, a).iter())
                .map(|c| c.placed(pos, rot))
                .collect(),
            None => a.hit_colliders(&self.cfg).collect(),
        }
    }

    /// The two volumes the casts that are not shots use (projectiles, abilities), as capsules (a, b, radius):
    /// the head (`HeadCollider`, layer PlayerHead) and the body, the solid capsule (the root's standing, the
    /// legs' crouched; layer Player).
    pub fn hitboxes(&self, a: &Avatar) -> ((Vec3, Vec3, f32), (Vec3, Vec3, f32)) {
        let (s, r) = player::body_spheres(&self.cfg, a.crouched);
        let body = (a.pos + s[0], a.pos + s[2], r);
        let head = self.hit_colliders(a).into_iter().find(|c| c.head);
        (head.map_or(body, |h| (h.a, h.b, h.r)), body)
    }

    /// Advances one fixed step (`cfg.dt`). `inputs` holds at most one command per player; a later
    /// duplicate replaces an earlier one, and inputs for dummies or unknown ids are ignored.
    /// Avatars act in id order: look, hotbar, movement (+ fall damage), weapons.
    pub fn step(&mut self, inputs: &[PlayerInput]) -> Vec<SimEvent> {
        let mut events = Vec::new();
        // Collapse timers started last tick run first, so a timer of n ticks ends n steps later.
        self.tick_collapse(&mut events);
        // Platforms, primed props and flying projectiles (Task 13), before anyone acts.
        crate::projectile::step(self, &mut events);
        let mut cmd: Vec<Option<PlayerInput>> = vec![None; self.avatars.len()];
        for i in inputs {
            if let Some(slot) = cmd.get_mut(i.player as usize) {
                if self.avatars[i.player as usize].kind == AvatarKind::Human {
                    *slot = Some(*i);
                }
            }
        }
        // `CanPlayersAct`: outside a running match only the look goes through; so for a player frozen
        // between Clash rounds (`PlayerController.SetFrozen`, `clash::frozen`).
        let all = self
            .game
            .as_ref()
            .is_some_and(|g| !g.can_act(&self.cfg.mode));
        for i in cmd.iter_mut().flatten() {
            if all || crate::clash::frozen(self, i.player) {
                *i = PlayerInput {
                    player: i.player,
                    yaw: i.yaw,
                    pitch: i.pitch,
                    // The emote wheel works while waiting (`ChoiceWheelManager.CanShowWheel`, Task 13).
                    emote: i.emote,
                    stop_emote: i.stop_emote,
                    ..PlayerInput::default()
                };
            }
            crate::br::downed_input(self, i);
        }
        // Ability presses, slot timers and statuses (Task 16), before anyone moves.
        let abilities = events.len();
        crate::abilities::before(self, &mut cmd, &mut events);
        for i in abilities..events.len() {
            // `OnAbilityUsed` stops a channel.
            if let SimEvent::Ability {
                player,
                what: crate::abilities::AbilityEvent::Used { .. },
            } = events[i]
            {
                self.stop_channel(player, true, &mut events);
            }
        }
        // `PartyIngameSettings`: the button shows for `ActorNumber` 1 (the first to join; inferred: our
        // first player) in `IsSpecialPartyMode`; the host is the master client, so `Building.DieOnlyMe` →
        // `KillBuilding` kills every build for everyone (`PartyIngameSettings.cs`, `Building.cs:317-325`).
        let host = self.game.as_ref().and_then(|g| g.players.first().copied());
        if self.cfg.mode.is_special_party_mode
            && cmd
                .iter()
                .flatten()
                .any(|i| i.clear_builds && Some(i.player) == host)
        {
            self.kill_all_pieces(&mut events);
        }
        let first_event = events.len();
        let aiming = crate::emote::before(self);
        for id in 0..self.avatars.len() {
            let eid = id as EntityId;
            if !self.avatars[id].alive {
                self.tick_respawn(eid, &mut events);
                continue;
            }
            let a = &mut self.avatars[id];
            if a.immune_ticks > 0 {
                a.immune_ticks -= 1;
                if a.immune_ticks == 0 {
                    events.push(SimEvent::ImmunityEnded { player: eid });
                }
            }
            if a.kind != AvatarKind::Human {
                continue;
            }
            let input = cmd[id].unwrap_or(PlayerInput {
                player: eid,
                ..self.idle_input(id)
            });
            self.act(eid, &input, &mut events);
        }
        // `PlayerBoundaries.Update`, for every living player and bot.
        for id in 0..self.avatars.len() as EntityId {
            self.boundaries(id, &mut events);
        }
        self.storm(&mut events);
        if self.game.is_some() {
            // `PlayerDied` (and `PlayerScoreChanged`) → `CheckForGameOver`, then the timers.
            let died = events[first_event..]
                .iter()
                .any(|e| matches!(e, SimEvent::Killed { .. }));
            let (in_play, alive) = self.in_play();
            let roll = crate::game::Roll { alive: &alive };
            let (g, m) = (self.game.as_mut().expect("checked above"), &self.cfg.mode);
            let change = if died {
                g.check(m, &in_play, &roll, false)
            } else {
                None
            };
            let change = change.or_else(|| g.tick(m, self.cfg.dt, &in_play, &roll));
            if let Some(change) = change {
                self.apply_match(change, &mut events);
            }
        }
        crate::items::step(self, &cmd, &mut events);
        // The families' own rules (`docs/port/modes-plan.md` §2, "Hooks").
        crate::arena::after_step(self, &mut events);
        crate::clash::after_step(self, &mut events);
        crate::zonewars::after_step(self, &mut events);
        crate::br::after_step(self, &cmd, &mut events);
        crate::brbots::after_step(self);
        crate::ball::after_step(self, &mut events);
        crate::zombies::after_step(self, &mut events);
        crate::training::after_step(self, &mut events);
        crate::abilities::after_step(self, &cmd, first_event, &mut events);
        crate::emote::after_step(self, &cmd, &aiming, &events[first_event..]);
        rig::step(self, &events);
        self.tick += 1;
        events
    }

    /// Every player build dies; the scene builds stay (`BuildingNetworkController.KillAllBuildings(false)`,
    /// `BuildingNetworkController.cs:204-215`).
    pub(crate) fn kill_all_pieces(&mut self, events: &mut Vec<SimEvent>) {
        if self.pieces.values().all(Piece::is_scene) {
            return;
        }
        // `set_state` drops the colliders of removed pieces with them.
        let mut s = self.state();
        let gone: Vec<_> = s
            .pieces
            .extract_if(.., |_, p| !p.is_scene())
            .map(|(id, _)| id)
            .collect();
        self.set_state(s);
        events.extend(gone.into_iter().map(|piece| SimEvent::PieceRemoved {
            piece,
            why: PieceEnd::Destroyed,
        }));
    }

    /// The zone's step: damage ticks on players outside it (not once the match is decided,
    /// `PlayerHealth.TakeHit`), then its lifecycle; and the final showdown.
    fn storm(&mut self, events: &mut Vec<SimEvent>) {
        let (Some(z), Some(def)) = (&mut self.zone, &self.cfg.map.zone) else {
            return;
        };
        let radius = self.cfg.player.body.capsule.radius * self.cfg.player.body.root_scale;
        let bodies: Vec<_> = self
            .avatars
            .iter()
            .filter(|a| a.alive && a.kind == AvatarKind::Human)
            .map(|a| (a.id, a.pos, radius, a.max_health))
            .collect();
        let tick = z.step(def, self.cfg.dt, &bodies);
        if self.game.as_ref().is_some_and(Match::decided) {
            return;
        }
        for (id, dmg) in tick.hits {
            self.damage(id, None, DamageCause::Storm, dmg, true, false, events);
        }
        if self.cfg.mode.has_final_showdown {
            let (in_play, _) = self.in_play();
            let g = self.game.as_ref();
            let mut sides: Vec<Option<u32>> = in_play
                .iter()
                .map(|&p| {
                    if self.cfg.mode.is_teams {
                        g.and_then(|g| g.team_of(p)).map(u32::from)
                    } else {
                        Some(p)
                    }
                })
                .collect();
            sides.sort_unstable();
            sides.dedup();
            if let Some(z) = &mut self.zone {
                z.final_showdown(sides.len());
            }
        }
    }

    /// `PlayerBoundaries.GameBoundaries`: below or above the map box a body jumps back to where
    /// it appeared, or, in team modes without score on death, to a random spawn point. Velocity and
    /// the fall-damage start height are kept and nothing is damaged. Box modes' sideways clamp is
    /// in `player::move_avatar`; parkour checkpoints are not ported.
    fn boundaries(&mut self, id: EntityId, events: &mut Vec<SimEvent>) {
        let (b, m) = (self.cfg.map.bounds, &self.cfg.mode);
        let a = &self.avatars[id as usize];
        if !a.alive || (b.min.y..=b.max.y).contains(&a.pos.y) {
            return;
        }
        let to = if m.is_teams && !m.should_raise_score_on_death {
            let points = self.spawn_list();
            points[self.rng.index(points.len())].position
        } else {
            a.spawn
        };
        self.avatars[id as usize].pos = to;
        events.push(SimEvent::LeftBoundaries { player: id, to });
    }

    /// The other living players' capsules, which block `id`: the physics matrix (`DynamicsManager.asset`
    /// `m_LayerCollisionMatrix`) makes `OurPlayer` (the local player, `PlayerController.cs:431`) and `BotPlayer`
    /// (`:426`) collide with `Player` and `BotPlayer`, so every body is stopped by every other, teammates too. Race
    /// modes put the others on `PlayerNoCollision` (`PlayerController.cs:412-415`), and a body whose colliders are
    /// off (Bat Swarm's flight, [`player::Mods::collide`]) blocks nobody; a dash or slice and its post delay ignore
    /// every other player both ways (`Physics.IgnoreCollision`, `DashBehaviour.cs:91-103`).
    fn player_bodies(&self, id: EntityId) -> Vec<Solid> {
        let race = self.cfg.mode.win_condition_type == rusty1v1_data::modes::WinConditionType::Race;
        if race || crate::abilities::passes_players(self, id) {
            return Vec::new();
        }
        self.avatars
            .iter()
            .filter(|o| o.id != id && o.alive)
            .filter(|o| !crate::abilities::passes_players(self, o.id))
            .filter(|o| crate::abilities::mods(self, o.id).collide)
            .map(|o| {
                let (s, r) = player::body_spheres(&self.cfg, o.crouched);
                Solid::Capsule {
                    a: o.pos + s[0],
                    b: o.pos + s[2],
                    r,
                }
            })
            .collect()
    }

    fn act(&mut self, id: EntityId, input: &PlayerInput, events: &mut Vec<SimEvent>) {
        // Task 26's hooks: locked inputs out, their changes to the movement in.
        let input = &self.avatars[id as usize].hooks.mask(input);
        let mut mods = crate::abilities::mods(self, id);
        self.avatars[id as usize].hooks.fold(&mut mods);
        let god = self.god_mode();
        // Only solids within reach of this tick's motion matter to the controller: 3 m covers the
        // capsule (1.43 m) and the ground probe (0.5 m) with margin.
        let a = &self.avatars[id as usize];
        let reach = 3.0 + a.vel.length() * self.cfg.dt;
        let (lo, hi) = (a.pos - reach, a.pos + reach);
        let near = |(blo, bhi): (Vec3, Vec3)| lo.cmple(bhi).all() && hi.cmpge(blo).all();
        let pieces = self
            .shapes
            .values()
            .filter(|s| near(s.aabb))
            .flat_map(|s| s.solids.iter().map(|s| &s.solid));
        let solids: Vec<&Solid> = self
            .cfg
            .static_solids
            .near(lo, hi)
            .chain(pieces)
            .filter(|s| near(s.aabb()))
            .collect();
        let bodies: Vec<Solid> = crate::abilities::body_solids(self)
            .into_iter()
            .chain(self.player_bodies(id))
            .filter(|s| near(s.aabb()))
            .collect();
        let (cfg, a) = (&self.cfg, &mut self.avatars[id as usize]);
        a.yaw = input.yaw;
        a.pitch = input.pitch;
        let cam = &cfg.player.camera;
        a.aim.advance(cfg.dt);
        a.kick.advance(cfg.dt, &mut self.rng);
        // States (`PlayerBuildingManager`, `building.md` §2): a build hotkey enters BUILDING with
        // that piece; a hotbar key goes back to combat.
        if let Some(kind) = input.build.filter(|_| !cfg.mode.builds_disabled) {
            if a.building != Some(kind) && cfg.piece(kind).is_some() {
                a.building = Some(kind);
                // `OnPlayerStateChanged` stops a consumable's channel.
                if let Some((slot, _)) = a.channel.take() {
                    events.push(SimEvent::ChannelEnded {
                        player: id,
                        slot,
                        used: false,
                    });
                }
                a.aim.stop(cam, cam.zoom_out_duration);
                events.push(SimEvent::BuildModeChanged {
                    player: id,
                    piece: Some(kind),
                });
            }
        } else if input.slot.is_some() && a.building.is_some() {
            a.building = None;
            events.push(SimEvent::BuildModeChanged {
                player: id,
                piece: None,
            });
        }
        if input.rotate && a.building == Some(BuildingType::Ramp) {
            a.ramp_turns = (a.ramp_turns + 1) % 4;
        }
        if let Some(s) = input.slot {
            // `AllowSniper` off: a sniper's slot cannot be picked (`WeaponsController.cs:1558`).
            let allowed = |w: &WeaponState| {
                cfg.mode.allow_sniper
                    || cfg.kit[w.def].weapon_type != rusty1v1_data::combat::WeaponType::SniperRifle
            };
            if a.weapons.get(s as usize).is_some_and(allowed) && s != a.slot {
                // Switching cancels a reload and waits the new weapon's `EquipDelay`. It also
                // stops aiming, zooming out as fast as the old weapon zoomed in.
                let old = &cfg.kit[a.weapons[a.slot as usize].def];
                a.aim.stop(cam, old.zoom.zoom_duration);
                a.weapons[a.slot as usize].reload_ticks = None;
                // `OnEquippedWeaponChanged` stops a consumable's channel.
                if let Some((slot, _)) = a.channel.take() {
                    events.push(SimEvent::ChannelEnded {
                        player: id,
                        slot,
                        used: false,
                    });
                }
                a.slot = s;
                a.weapons[s as usize].cooldown = cfg.kit[a.weapons[s as usize].def].equip_delay;
                events.push(SimEvent::WeaponSwitched {
                    player: id,
                    slot: s,
                });
                // `WeaponModel.Equip`: an empty magazine reloads at once (`WeaponModel.cs:251-260`).
                let w = &mut a.weapons[s as usize];
                let def = &cfg.kit[w.def];
                if w.magazine <= 0 && can_reload(def, w, cfg.mode.is_weapon_ammo_unlimited) {
                    // + 1: this tick's weapon step, which comes after, already counts one down.
                    w.reload_ticks = Some(combat::reload_ticks(def, cfg.dt) + 1);
                    events.push(SimEvent::ReloadStarted {
                        player: id,
                        slot: s,
                    });
                }
            }
        }
        // `IsHoldingWeapon` is false while building: no weapon speed bonus.
        let held = a
            .weapons
            .get(a.slot as usize)
            .filter(|_| a.building.is_none());
        a.speed_mult = 1.0 + held.map_or(0.0, |w| cfg.kit[w.def].bonus_move_speed_multiplier);
        // `StartChannelling(..., ChannelMoveSpeedMultiplier)` replaces it while a consumable channels.
        if let Some((slot, _)) = a.channel {
            if let Some(w) = a.weapons.get(slot as usize) {
                a.speed_mult = cfg.kit[w.def].channel_move_speed_multiplier;
            }
        }
        a.speed_mult *= mods.speed;
        crate::hooks::before_move(a, input, (cfg, cfg.dt), &mut mods, events);
        if god || a.hooks.locomotion == crate::hooks::Locomotion::Fly {
            // `ControlFlyBehaviour` (`vThirdPersonMotor.cs:568-583`): `flySpeed * (camera forward * input.y +
            // camera right * input.x)`, straight down while crouching, up while jumping (`FlyInput`: the held
            // buttons; here the press of the tick, as Bat Swarm's flight); gravity off (`SetGodMode`).
            // `flySpeed` carries the speed multipliers (`UpdateSpeedMultipliers`).
            let speed = cfg.player.movement.fly_speed * a.speed_mult;
            let (fwd, right, _) = camera::axes(input.yaw, input.pitch);
            let mut v = (fwd * input.move_y + right * input.move_x) * speed;
            if input.crouch {
                v.y = -speed;
            } else if input.jump {
                v.y = speed;
            }
            (mods.velocity, mods.god) = (Some(v), true);
        }
        let velocity = a.vel;
        let landed = player::move_avatar(a, input, cfg, &solids, &bodies, &mods, events);
        self.auto_open_doors(id, velocity, events);
        if let Some(drop) = landed {
            self.fall_damage(id, drop, events);
            crate::hooks::landed(&mut self.avatars[id as usize], self.cfg.dt);
        }
        if !self.avatars[id as usize].alive {
            return;
        }
        if input.interact {
            self.interact(id, events);
        }
        if let Some(mask) = input.edit {
            self.edit(id, mask, events);
        }
        // `OnJump` stops a potion, not the railgun's charge (`PlayerChannellingController.cs:56-59`).
        if events
            .iter()
            .any(|e| matches!(e, SimEvent::Jumped { player } if *player == id))
        {
            self.stop_channel(id, false, events);
        }
        // `MeleeSwingHit` (`MeleeWeaponModel.OnWeaponAnimationEvent`): the swing started `melee_hit_time` ago
        // casts now, if a melee weapon is still in hand (`WeaponsController.OnWeaponAnimationEvent`:
        // `IsHoldingWeapon`, and the event goes to the current weapon; a gun ignores it).
        let a = &mut self.avatars[id as usize];
        match a.swing {
            Some(t) if t > 1 => a.swing = Some(t - 1),
            Some(_) => {
                a.swing = None;
                self.swing_hit(id, events);
            }
            None => {}
        }
        let a = &mut self.avatars[id as usize];
        a.build_cooldown = (a.build_cooldown - self.cfg.dt).max(0.0);
        match a.building {
            Some(kind) => {
                a.aim
                    .update(input.aim, None, &self.cfg.player.camera, self.cfg.dt);
                a.fire_held = input.fire;
                if input.place && a.build_cooldown <= 0.0 {
                    self.place(id, kind, events);
                }
            }
            None => self.weapons(id, input, events),
        }
    }

    /// Where a `kind` piece placed by `id` right now would go, and whether it would be refused
    /// (`BuildingManager.StartPlaceBuilding` + `IsOk`, `building.md` §4), validated here because the
    /// sim is the authority: mode, materials, range (and walls not behind the player), free slot,
    /// no-build volumes, ground or neighbour support. Changes nothing; clients draw their preview
    /// from it. `None` for an unknown player or piece type.
    pub fn placement(&self, id: EntityId, kind: BuildingType) -> Option<Placement> {
        let (cfg, a) = (&self.cfg, self.avatar(id)?);
        let c = &cfg.building.constants;
        let def = cfg.piece(kind)?;
        let (fwd, _) = a.basis();
        let (d, yaw) = bld::facing(fwd);
        let yaw = if kind == BuildingType::Ramp {
            (yaw - 90.0 * a.ramp_turns as f32).rem_euclid(360.0) + 0.0
        } else {
            yaw
        };
        let range = def.place_max_dist_factor * c.size_xy;
        let in_range = |pos: Vec3| {
            let dist = pos.distance(a.pos);
            let ok = if kind == BuildingType::Ramp {
                dist <= range
            } else {
                dist < range
            };
            let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
            ok && (kind != BuildingType::Wall || flat(pos - a.pos).dot(fwd) >= 0.0)
        };
        let (origin, look) = self.view_ray(id)?;
        let centre_y = a.pos.y + cfg.player.body.capsule.center.y * cfg.player.body.root_scale;
        let primary = bld::aim_point(
            c,
            kind,
            a.pos,
            centre_y,
            origin,
            look,
            d,
            c.ray_cast_max_distance,
        )
        .map(|h| bld::snap(c, def, h, d));
        let pos = match primary.filter(|&p| in_range(p)) {
            Some(p) => p,
            None => bld::snap(c, def, bld::fallback_point(c, kind, a.pos, d), d),
        };
        let non_buildable = || {
            let mut nb = cfg
                .map
                .non_buildable
                .iter()
                .map(|b| Obb::new(b.center, b.half_extents, b.rotation));
            nb.any(|b| {
                b.sphere_contact(pos, c.non_buildable_overlap_radius)
                    .is_some()
            })
        };
        let supported = || {
            let bounds = bld::bounds(def, kind, pos, yaw);
            self.on_ground(pos) || self.pieces.values().any(|p| self.piece_touches(p, bounds))
        };
        let reject = if cfg.mode.builds_disabled {
            Some(BuildReject::Disabled)
        } else if !cfg.mode.is_building_ammo_unlimited && a.materials < def.cost {
            Some(BuildReject::NoMaterials)
        } else if !in_range(pos) {
            Some(BuildReject::OutOfRange)
        } else if self
            .pieces
            .values()
            .any(|p| bld::conflicts(c, (kind, pos), (p.kind, p.pos)))
        {
            Some(BuildReject::Occupied)
        } else if non_buildable() {
            Some(BuildReject::NonBuildable)
        } else if !supported() {
            Some(BuildReject::Unsupported)
        } else {
            None
        };
        Some(Placement {
            pos,
            yaw_deg: yaw,
            reject,
        })
    }

    /// Places a piece where [`World::placement`] says. One piece per tick at most; the
    /// `timeBetweenBuilds` (0.01 s, (inferred) serialized value) is shorter than a tick.
    fn place(&mut self, id: EntityId, kind: BuildingType, events: &mut Vec<SimEvent>) {
        let Some(Placement {
            pos,
            yaw_deg: yaw,
            reject,
        }) = self.placement(id, kind)
        else {
            return;
        };
        if let Some(reason) = reject {
            return events.push(SimEvent::BuildRejected {
                player: id,
                kind,
                reason,
            });
        }
        let c = &self.cfg.building.constants;
        let Some(def) = self.cfg.piece(kind) else {
            return;
        };
        let pid = self.next_piece;
        // `Building.SetBuildingMaterial`: times the creator's `HPMultiplier` (City Of Gold, Task 16).
        let hp_mult = crate::abilities::defence::build_hp_mult(self, id);
        let max_health =
            ((def.health_default as f32 * c.hp_multiplier * hp_mult).round() as i32).max(1);
        let health = ((max_health as f32 * c.initial_health_fraction).round() as i32).max(1);
        let (cost, cooldown, mask) = (def.cost, c.time_between_builds(), bld::full_mask(def));
        self.next_piece += 1;
        let piece = Piece {
            id: pid,
            kind,
            pos,
            yaw_deg: yaw,
            creator: id,
            health,
            max_health,
            mask,
            option: 0,
            created: self.tick,
            collapse_ticks: None,
            door_deg: 0.0,
        };
        self.pieces.insert(pid, piece);
        let a = &mut self.avatars[id as usize];
        if !self.cfg.mode.is_building_ammo_unlimited {
            a.materials -= cost;
        }
        a.build_cooldown = cooldown;
        events.push(SimEvent::PieceBuilt {
            piece: pid,
            kind,
            pos,
            yaw_deg: yaw,
            creator: id,
        });
        self.reshape(pid);
        self.reposition(pid);
    }

    /// The scene builds as the scene loads them (`InitializeSceneBuildings`): a new world, a new match (a new
    /// scene in the original). Their ids are their indices; player pieces' ids come after them.
    pub(crate) fn add_scene_pieces(&mut self) {
        let (pieces, _) = bld::scene_pieces(&self.cfg.map);
        self.next_piece = self.next_piece.max(pieces.len() as PieceId);
        for p in pieces {
            let id = p.id;
            self.pieces.insert(id, p);
            self.reshape(id);
        }
    }

    /// The bounds of a piece for support and neighbours: a scene build's own colliders, a player piece's
    /// full shape ([`bld::bounds`]).
    fn piece_bounds(&self, p: &Piece) -> (Vec3, Vec3) {
        if p.is_scene() {
            return self
                .cfg
                .scene
                .get(p.id as usize)
                .map_or((p.pos, p.pos), |s| s.shape.aabb);
        }
        self.cfg
            .piece(p.kind)
            .map_or((p.pos, p.pos), |d| bld::bounds(d, p.kind, p.pos, p.yaw_deg))
    }

    /// The colliders of piece `pid` as they are now (`None` once it is gone).
    pub fn piece_shape(&self, pid: PieceId) -> Option<&Shape> {
        self.shapes.get(&pid)
    }

    /// The builds' shapes whose box comes within `r` of `c` ([`collide::box_near`]), by id: what a sphere
    /// there or a ray from there no longer than `r` can touch.
    pub(crate) fn shapes_near(&self, c: Vec3, r: f32) -> impl Iterator<Item = (PieceId, &Shape)> {
        (self.shapes.iter())
            .filter(move |(_, s)| collide::box_near(s.aabb, c, r))
            .map(|(&pid, s)| (pid, s))
    }

    fn reshape(&mut self, pid: PieceId) {
        let shape = self.pieces.get(&pid).and_then(|p| match p.is_scene() {
            true => Some(self.cfg.scene.get(pid as usize)?.shape.clone()),
            false => Some(bld::shape(self.cfg.piece(p.kind)?, p)),
        });
        match shape {
            Some(s) => self.shapes.insert(pid, s),
            None => self.shapes.remove(&pid),
        };
    }

    /// `BuildingPart`: a new or edited shape that overlaps a player's legs moves the player out of
    /// the builds (`RepositionPlayer`): up in steps for floors, ramps and roofs (`CheckDistanceUp`),
    /// back from walls, at most 8 steps.
    fn reposition(&mut self, pid: PieceId) {
        let (Some(piece), Some(shape)) = (self.pieces.get(&pid), self.shapes.get(&pid)) else {
            return;
        };
        let Some(def) = self.cfg.piece(piece.kind) else {
            return;
        };
        let back = Quat::from_rotation_y(piece.yaw_deg.to_radians()) * Vec3::NEG_Z;
        let body = &self.cfg.player.body;
        let (legs, legs_r) = player::body_spheres(&self.cfg, true);
        // `mainCollider.bounds.extents - 0.1` of the standing capsule.
        let scale = body.root_scale;
        let centre = body.capsule.center * scale;
        let half = Vec3::new(
            body.capsule.radius,
            body.capsule.height / 2.0,
            body.capsule.radius,
        ) * scale
            - 0.1;
        let builds = || {
            self.shapes
                .values()
                .flat_map(|s| s.solids.iter())
                .filter(|s| s.blocks_shots)
        };
        for a in self.avatars.iter_mut() {
            let touches = a.kind == AvatarKind::Human
                && a.alive
                && shape.solids.iter().any(|s| {
                    legs.iter()
                        .any(|c| s.solid.sphere_contact(a.pos + *c, legs_r).is_some())
                });
            if !touches {
                continue;
            }
            for step in 0..8 {
                if !builds().any(|s| s.solid.overlaps_aabb(a.pos + centre, half)) {
                    break;
                }
                if def.reposition_up {
                    // `CheckDistanceToStandOn`: first step by the surface found below the head.
                    let rise = if step == 0 {
                        let height = body.capsule.height;
                        let from = a.pos + Vec3::Y * height;
                        let t = shape
                            .solids
                            .iter()
                            .filter(|s| s.blocks_shots)
                            .filter_map(|s| s.solid.ray(from, Vec3::NEG_Y, height + 2.0))
                            .min_by(f32::total_cmp);
                        let d = t.map_or(0.2, |t| height - t);
                        (d * 100.0).round() / 100.0
                    } else {
                        half.y
                    };
                    a.pos.y += rise / 4.0;
                } else {
                    a.pos -= back * 0.3;
                }
            }
        }
    }

    /// `DoorOption.Interact`: close an open door, or swing a closed one 90 degrees away from
    /// `player` (`GetRotationAngle`).
    fn toggle_door(&mut self, pid: PieceId, player: EntityId, events: &mut Vec<SimEvent>) {
        let Some(feet) = self.avatar(player).map(|a| a.pos) else {
            return;
        };
        let Some(p) = self.pieces.get_mut(&pid).filter(|p| !p.is_scene()) else {
            return;
        };
        let Some(def) = self.cfg.piece(p.kind) else {
            return;
        };
        let Some(node) = bld::OptionNode::of(def, p) else {
            return;
        };
        let Some(door) = def.options.get(node.option).and_then(|o| o.door) else {
            return;
        };
        p.door_deg = if p.door_deg != 0.0 {
            0.0
        } else if (node.rot.inverse() * (feet - node.origin())).z > 0.0 {
            door.swing_deg
        } else {
            -door.swing_deg
        };
        let angle_deg = p.door_deg;
        events.push(SimEvent::DoorToggled {
            piece: pid,
            player,
            angle_deg,
        });
        self.reshape(pid);
    }

    /// `Interact` on the looked-at door, within the edit range; anyone may (`EditingManager.
    /// HandleEditRay`).
    fn interact(&mut self, id: EntityId, events: &mut Vec<SimEvent>) {
        if let Some(pid) = self.looked_at(id).filter(|&p| self.in_edit_range(id, p)) {
            self.toggle_door(pid, id, events);
        }
    }

    /// Walking into a closed door opens it (`Door.OnCollisionEnter` with the `AutoOpenDoors`
    /// setting, on by default) and keeps the velocity (`ResetToPreviousVelocity`).
    fn auto_open_doors(&mut self, id: EntityId, velocity: Vec3, events: &mut Vec<SimEvent>) {
        let a = &self.avatars[id as usize];
        let (spheres, r) = player::body_spheres(&self.cfg, a.crouched);
        // Unity's default contact offset 0.01 (`DynamicsManager`).
        // One sphere round the body's spheres (on a vertical segment) skips the builds out of reach.
        let (mid, half) = (
            (spheres[0] + spheres[2]) / 2.0,
            (spheres[2] - spheres[0]).length() / 2.0,
        );
        let reach = |s: &&Shape| collide::box_near(s.aabb, a.pos + mid, half + r + 0.01);
        let touched = self
            .shapes
            .iter()
            .filter(|s| reach(&s.1))
            .find_map(|(&pid, shape)| {
                let hit = shape.solids.iter().filter(|s| s.door).any(|s| {
                    spheres
                        .iter()
                        .any(|c| s.solid.sphere_contact(a.pos + *c, r + 0.01).is_some())
                });
                hit.then_some(pid)
            });
        let entered = touched.filter(|&p| a.door_touch != Some(p));
        self.avatars[id as usize].door_touch = touched;
        if let Some(pid) = entered.filter(|p| self.pieces[p].door_deg == 0.0) {
            self.toggle_door(pid, id, events);
            let a = &mut self.avatars[id as usize];
            (a.vel.x, a.vel.z) = (velocity.x, velocity.z);
        }
    }

    /// `IsTouchingGround`-style test: map ground within `sizeXY/2` of the slot (`building.md` §4:
    /// `OverlapSphere(position, sizeXY/2)` finds a collider tagged `Ground`).
    fn on_ground(&self, pos: Vec3) -> bool {
        self.ground_test()(pos)
    }

    /// [`World::on_ground`] for many slots: the map's boxes are worked out once and skip the solids out of reach.
    fn ground_test(&self) -> impl Fn(Vec3) -> bool + '_ {
        let r = self.cfg.building.constants.size_xy / 2.0;
        // `box_near`'s reach past `r` is 1 mm and 1e-5 r here; the grid files solids with more to spare.
        let reach = Vec3::splat(r + 0.01);
        move |pos| {
            (self.cfg.static_solids.near(pos - reach, pos + reach))
                .any(|s| collide::box_near(s.aabb(), pos, r) && s.sphere_contact(pos, r).is_some())
        }
    }

    fn piece_touches(&self, p: &Piece, bounds: (Vec3, Vec3)) -> bool {
        if !p.is_scene() && self.cfg.piece(p.kind).is_none() {
            return false;
        }
        let c = &self.cfg.building.constants;
        bld::touching(self.piece_bounds(p), bounds, 0.05, c.size_x / 4.0)
    }

    /// Is `pid` close enough for `id` to edit (`IsCloseToBuilding`, from the player's centre)?
    pub fn in_edit_range(&self, id: EntityId, pid: PieceId) -> bool {
        let cfg = &self.cfg;
        let (Some(a), Some(p)) = (self.avatar(id), self.pieces.get(&pid)) else {
            return false;
        };
        let centre = a.pos + cfg.player.body.capsule.center * cfg.player.body.root_scale;
        cfg.piece(p.kind).is_some_and(|def| {
            centre.distance(p.pos) <= def.edit_max_dist_factor * cfg.building.constants.size_xy
        })
    }

    /// The piece under `id`'s crosshair (`EditingManager.CheckInitiated`): the view ray against
    /// the building layers only (the ground does not block it); if that misses, against the layer
    /// `BuildingEdit` (the whole-wall and floor boxes cover openings).
    fn looked_at(&self, id: EntityId) -> Option<PieceId> {
        let max = self.cfg.building.constants.ray_cast_max_distance;
        let (origin, look) = self.view_ray(id)?;
        let first = |edit_layer: bool| {
            self.shapes
                .iter()
                .filter_map(|(&pid, s)| {
                    let solid = s
                        .solids
                        .iter()
                        .filter(|s| s.blocks_shots != edit_layer)
                        .filter_map(|s| s.solid.ray(origin, look, max));
                    let boxed = s
                        .edit_box
                        .filter(|_| edit_layer)
                        .and_then(|b| b.ray(origin, look, max));
                    Some((solid.chain(boxed).min_by(f32::total_cmp)?, pid))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map(|h| h.1)
        };
        first(false).or_else(|| first(true))
    }

    /// The piece an edit confirmed by `id` right now would change: the one under the crosshair,
    /// if it is within the edit range and built by this player.
    pub fn edit_target(&self, id: EntityId) -> Result<PieceId, EditReject> {
        let pid = self
            .looked_at(id)
            .filter(|&p| self.in_edit_range(id, p))
            .ok_or(EditReject::NoTarget)?;
        if self.pieces[&pid].creator != id {
            return Err(EditReject::NotOwner);
        }
        Ok(pid)
    }

    /// The piece an edit confirm of `id` changes: the [`World::edit_target`], or else the nearest
    /// of its own pieces in edit range with an edit tile under the crosshair. While editing, the
    /// original's ray sees only the edited piece's tiles (`ToggleableBuilding`,
    /// `EditingManager.cs:149-157`) and `Building.ConfirmEdit` changes that piece wherever the
    /// crosshair is; a ramp's tiles lie under its slope, often behind no front face.
    pub fn edit_confirm_target(&self, id: EntityId) -> Result<PieceId, EditReject> {
        let target = self.edit_target(id);
        let Some((origin, look)) = self.view_ray(id).filter(|_| target.is_err()) else {
            return target;
        };
        let c = &self.cfg.building.constants;
        self.pieces
            .values()
            .filter(|p| p.creator == id && self.in_edit_range(id, p.id))
            .filter_map(|p| {
                let tiles = bld::tiles(c, self.cfg.piece(p.kind)?, p);
                let hits = tiles
                    .iter()
                    .filter_map(|t| t.ray(origin, look, c.ray_cast_max_distance));
                Some((hits.min_by(f32::total_cmp)?, p.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(target, |h| Ok(h.1))
    }

    /// Edit confirm (`BuildingShapeChangedRemote`, `building.md` §6): the
    /// [`World::edit_confirm_target`] and a mask from its edit table.
    fn edit(&mut self, id: EntityId, mask: u32, events: &mut Vec<SimEvent>) {
        let pid = match self.edit_confirm_target(id) {
            Ok(pid) => pid,
            Err(reason) => return events.push(SimEvent::EditRejected { player: id, reason }),
        };
        let p = &self.pieces[&pid];
        let Some(pat) = self
            .cfg
            .piece(p.kind)
            .and_then(|d| d.edit_patterns.iter().find(|e| e.mask == mask))
        else {
            return events.push(SimEvent::EditRejected {
                player: id,
                reason: EditReject::InvalidMask,
            });
        };
        let (option, mirrored) = (pat.option, pat.scale.x < 0.0);
        let old = self.cfg.piece(p.kind).and_then(|d| {
            let n = bld::OptionNode::of(d, p)?;
            Some((n.option, n.scale.x < 0.0))
        });
        let p = self.pieces.get_mut(&pid).expect("piece exists");
        p.mask = mask;
        p.option = option;
        // Another shape resets the door (`SetShapeState`: `ActiveOption.Reset()`); the same one
        // mirrored takes its open panel with it.
        p.door_deg = match old {
            Some((o, m)) if o == usize::from(option) => {
                if m == mirrored {
                    p.door_deg
                } else {
                    0.0 - p.door_deg
                }
            }
            _ => 0.0,
        };
        events.push(SimEvent::PieceEdited {
            piece: pid,
            mask,
            option,
        });
        self.reshape(pid);
        self.check_support();
        self.reposition(pid);
    }

    /// Weapon damage on a piece (`Building.TakeHit`); 0 health removes it and re-checks support.
    /// Melee hits refund `ceil(budget * hpLost / maxHp)` materials in limited-material modes.
    pub(crate) fn damage_piece(
        &mut self,
        pid: PieceId,
        attacker: EntityId,
        dmg: i32,
        melee: bool,
        events: &mut Vec<SimEvent>,
    ) {
        let Some(p) = self.pieces.get_mut(&pid) else {
            return;
        };
        let lost = dmg.min(p.health);
        p.health -= lost;
        let (health, max) = (p.health, p.max_health);
        // A scene build's own `AmountOfMaterialInBuilding` (0: the mode's) and `DropsBuildingMaterialsOnHit`;
        // its death does not check its neighbours when it `IsProp` (`DestroyBuildingRemote`).
        let scene = p
            .is_scene()
            .then(|| self.cfg.map.scene_builds.get(pid as usize))
            .flatten()
            .map(|b| (b.material, b.drops_materials, b.is_prop));
        events.push(SimEvent::PieceDamaged {
            piece: pid,
            attacker,
            damage: dmg,
            health,
        });
        if melee && !self.cfg.mode.is_building_ammo_unlimited && scene.is_none_or(|b| b.1) {
            let budget = match scene.map_or(0, |b| b.0) {
                0 => self.cfg.mode.default_building_materials_per_building,
                own => own,
            };
            self.avatars[attacker as usize].materials +=
                (budget as f32 * lost as f32 / max as f32).ceil() as i32;
        }
        if health <= 0 {
            self.pieces.remove(&pid);
            self.shapes.remove(&pid);
            events.push(SimEvent::PieceRemoved {
                piece: pid,
                why: PieceEnd::Destroyed,
            });
            if scene.is_none_or(|b| !b.2) {
                self.check_support();
            }
        }
    }

    /// Chain collapse (`building.md` §5.1): pieces not connected through touching pieces to one
    /// that stands on the ground get a `neighborsTimeToDie` timer; reconnected ones lose it.
    fn check_support(&mut self) {
        let c = self.cfg.building.constants.clone();
        let ids: Vec<PieceId> = self.pieces.keys().copied().collect();
        let bounds: Vec<(Vec3, Vec3)> = ids
            .iter()
            .map(|i| self.piece_bounds(&self.pieces[i]))
            .collect();
        let grounded = |p: &Piece| {
            p.is_scene()
                && self
                    .cfg
                    .scene
                    .get(p.id as usize)
                    .is_some_and(|s| s.grounded)
        };
        let on_ground = self.ground_test();
        let mut supported: Vec<bool> = ids
            .iter()
            .map(|i| grounded(&self.pieces[i]) || on_ground(self.pieces[i].pos))
            .collect();
        drop(on_ground);
        let mut stack: Vec<usize> = (0..ids.len()).filter(|&i| supported[i]).collect();
        // Only pieces whose low x lies within the widest piece (and a metre of slack) of this one's box can touch
        // it: sorted by low x, a pop tests that run instead of every piece (the same closure; was ~25 ms per
        // destroyed build on the Battle Royale map's ~960 scene pieces).
        let mut by_x: Vec<usize> = (0..ids.len()).collect();
        by_x.sort_by(|&i, &j| bounds[i].0.x.total_cmp(&bounds[j].0.x));
        let lows: Vec<f32> = by_x.iter().map(|&i| bounds[i].0.x).collect();
        let wide = bounds.iter().fold(0.0f32, |w, b| w.max(b.1.x - b.0.x));
        while let Some(i) = stack.pop() {
            let (from, to) = (bounds[i].0.x - wide - 1.0, bounds[i].1.x + 1.0);
            let first = lows.partition_point(|&x| x < from);
            let run = by_x[first..].iter().take_while(|&&j| bounds[j].0.x <= to);
            for &j in run {
                if !supported[j] && bld::touching(bounds[i], bounds[j], 0.05, c.size_x / 4.0) {
                    supported[j] = true;
                    stack.push(j);
                }
            }
        }
        let delay = ticks(c.collapse_delay, self.cfg.dt).max(1);
        for (i, pid) in ids.iter().enumerate() {
            let p = self.pieces.get_mut(pid).expect("piece exists");
            p.collapse_ticks = if supported[i] {
                None
            } else {
                Some(p.collapse_ticks.unwrap_or(delay))
            };
        }
    }

    fn tick_collapse(&mut self, events: &mut Vec<SimEvent>) {
        let mut fell = false;
        let due: Vec<PieceId> = self
            .pieces
            .values_mut()
            .filter_map(|p| {
                let t = p.collapse_ticks.as_mut()?;
                *t -= 1;
                (*t == 0).then_some(p.id)
            })
            .collect();
        for pid in due {
            self.pieces.remove(&pid);
            self.shapes.remove(&pid);
            events.push(SimEvent::PieceRemoved {
                piece: pid,
                why: PieceEnd::Collapsed,
            });
            fell = true;
        }
        if fell {
            self.check_support();
        }
    }

    /// `HandleFallDamage` (`player.md` §3.4): only in `IsFallDamageEnabled` modes; with
    /// `x = drop - _fallDamageDistance >= 0`, damage = `(int)(curve(x / (death - damage)) * _maxHealth)`,
    /// piercing armor.
    fn fall_damage(&mut self, id: EntityId, drop: f32, events: &mut Vec<SimEvent>) {
        let f = &self.cfg.player.fall_damage;
        let x = drop - f.damage_distance;
        if !self.cfg.mode.is_fall_damage_enabled || x < 0.0 {
            return;
        }
        let dmg = (f.curve.evaluate(x / (f.death_distance - f.damage_distance))
            * self.cfg.player.health.max_health as f32) as i32;
        self.damage(id, None, DamageCause::Fall, dmg, true, false, events);
    }

    /// Reload progress, fire-rate cooldown, trigger, reload key (`WeaponModel`, `combat.md` §2, §3.2).
    fn weapons(&mut self, id: EntityId, input: &PlayerInput, events: &mut Vec<SimEvent>) {
        let dt = self.cfg.dt;
        let unlimited = self.cfg.mode.is_weapon_ammo_unlimited;
        // `DelayUntilAmmoIsConsumed` (and nothing before `GameStarted`), Battle Royale only (`br.rs`).
        let consumes = crate::br::consumes_ammo(self);
        let a = &mut self.avatars[id as usize];
        let pressed_edge = input.fire && !a.fire_held;
        a.fire_held = input.fire;
        let slot = a.slot;
        let Some(w) = a.weapons.get_mut(slot as usize) else {
            return;
        };
        let def = &self.cfg.kit[w.def];
        let lv = combat::level(def);
        let ammo = &lv.ammo;
        let melee = combat::is_melee(def);
        if def.attack_type == rusty1v1_data::combat::AttackType::SelfUse && def.has_channel_time {
            self.consumable(id, input.fire, events);
            return;
        }

        if let Some(t) = w.reload_ticks {
            if t > 1 {
                w.reload_ticks = Some(t - 1);
            } else {
                // `PerformReload`: gradual weapons add `BulletsPerReload` per cycle.
                let want = if ammo.is_reload_gradual {
                    ammo.bullets_per_reload
                } else {
                    ammo.magazine_size - w.magazine
                };
                let add = if unlimited { want } else { want.min(w.reserve) };
                w.magazine = (w.magazine + add).min(ammo.magazine_size);
                if !unlimited && consumes {
                    w.reserve -= add;
                }
                w.reload_ticks = (ammo.is_reload_gradual
                    && w.magazine < ammo.magazine_size
                    && (unlimited || w.reserve > 0))
                    .then(|| combat::reload_ticks(def, dt));
                events.push(SimEvent::Reloaded {
                    player: id,
                    slot,
                    magazine: w.magazine,
                });
            }
        }

        // Aim state after the reload progress, before the trigger (`Update`: `UpdateZoomState`,
        // then fire), so a shot right after a reload is aimed if the button is held.
        let zoomable = Some(def).filter(|d| d.can_zoom && w.reload_ticks.is_none());
        a.aim
            .update(input.aim, zoomable, &self.cfg.player.camera, dt);
        // A hybrid fires with its zoomed stats while aiming.
        let def = &combat::firing(def, a.aim.aiming);
        let ammo = &combat::level(def).ammo;

        let pressed = input.fire && (def.can_hold_to_fire || pressed_edge);
        // `CanWeaponFire`: any round left fires (`CurrentMagazine != 0`, `WeaponModel.cs:233-249`).
        let loaded = !def.uses_ammo || w.magazine > 0;
        let reload_blocks = w.reload_ticks.is_some() && !(ammo.is_reload_gradual && w.magazine > 0);
        // 1e-4 s: f32 accumulation slack (60 / 46.153847 RPM is 1.3000001 s, not 1.3).
        let mut fire = pressed && w.cooldown <= 1e-4 && loaded && !reload_blocks;
        // A weapon with a channel (the railgun): the trigger starts it, and the shot goes off by itself when it is
        // over (`WeaponsController.cs:1077-1085`, `PlayerChannellingController.ChannelCoroutine`).
        if def.has_channel_time {
            let start = fire && a.channel.is_none();
            fire = false;
            match a.channel {
                Some((s, t)) if s == slot && t > 1 => a.channel = Some((s, t - 1)),
                Some((s, _)) if s == slot => {
                    (a.channel, fire) = (None, true);
                    events.push(SimEvent::ChannelEnded {
                        player: id,
                        slot,
                        used: true,
                    });
                }
                _ if start => {
                    a.channel = Some((slot, ticks(def.channel_time, dt).max(1)));
                    events.push(SimEvent::ChannelStarted { player: id, slot });
                }
                _ => {}
            }
        }
        if fire {
            w.reload_ticks = None; // firing cancels a gradual reload
            if def.uses_ammo && consumes {
                // `ExecuteAttack`: `Clamp(CurrentMagazine - AmmoPerShot, 0, MagazineSize)`.
                w.magazine = (w.magazine - ammo.ammo_per_shot).max(0);
            }
            w.cooldown += combat::fire_interval(def);
        } else if w.cooldown < 0.0 {
            w.cooldown = 0.0;
        }
        // Time passes after the decision: a shot at tick t allows the next one at the first tick
        // where t + k*dt >= interval, and only a positive cooldown can carry a remainder.
        if w.cooldown > 0.0 {
            w.cooldown -= dt;
        }
        // An empty magazine reloads by itself: after the shot that emptied it (`WeaponModel.Fire`,
        // `WeaponModel.cs:287-291`) and on a trigger pull that cannot fire (`TryFireWeapon`,
        // `WeaponsController.cs:1059-1075`); the reload key any time (`Reload`: not full, ammo left).
        let empty = def.uses_ammo && w.magazine <= 0;
        let start = (input.reload || (empty && (fire || pressed))) && can_reload(def, w, unlimited);
        // `PlayEmptyClipEffects`: a first click on an empty magazine with no ammo left to reload
        // (`WeaponsController.cs:1066-1071`). The equip delay, which also swallows the click there, is
        // this port's cooldown and cannot be told from the fire interval **(inferred)**: no check.
        if pressed_edge && empty && !fire && !melee && !unlimited && w.reserve <= 0 {
            events.push(SimEvent::DryFire { player: id, slot });
        }
        if start {
            w.reload_ticks = Some(combat::reload_ticks(def, dt));
            events.push(SimEvent::ReloadStarted { player: id, slot });
        }
        if fire {
            self.fire(id, slot, events);
        }
        if start {
            let cam = &self.cfg.player.camera;
            self.avatars[id as usize]
                .aim
                .stop(cam, cam.zoom_out_duration);
        }
    }

    /// A held consumable (`SelfUseWeaponModel` with `HasChannelTime`, `healingitemmed` / `armoritemmed`):
    /// the trigger starts its channel when it would do something (`CanWeaponFire`: health or armor below
    /// max); after `ChannelTime` it is used (`FireWeapon`: one less, after `DelayUntilAmmoIsConsumed`) and
    /// heals `HealthToPlayers` / `ArmorToPlayers` percent of the max (`CombatHelper.CalculateHealResult`,
    /// `PlayerHealth.TakeRestorativeHit`); an empty one leaves the hotbar (`RemoveWeaponRemote`).
    fn consumable(&mut self, id: EntityId, fire: bool, events: &mut Vec<SimEvent>) {
        let (dt, consumes) = (self.cfg.dt, crate::br::consumes_ammo(self));
        let (cfg, a) = (&self.cfg, &mut self.avatars[id as usize]);
        let slot = a.slot;
        let w = &mut a.weapons[slot as usize];
        let def = &cfg.kit[w.def];
        let lv = combat::level(def);
        if w.cooldown > 0.0 {
            w.cooldown = (w.cooldown - dt).max(0.0);
        }
        match a.channel {
            Some((s, t)) if s == slot && t > 1 => a.channel = Some((s, t - 1)),
            Some((s, _)) if s == slot => {
                a.channel = None;
                if consumes {
                    w.magazine = (w.magazine - lv.ammo.ammo_per_shot).max(0);
                }
                w.cooldown = combat::fire_interval(def);
                let pct = |max: i32, p: f32| combat::round_damage(max as f32 * p / 100.0);
                let (hp, ar) = (
                    pct(a.max_health, lv.damage.health_to_players),
                    pct(a.max_armor, lv.damage.armor_to_players),
                );
                let (h0, a0) = (a.health, a.armor);
                if hp > 0 {
                    a.health = (a.health + hp).clamp(0, a.max_health);
                }
                if ar > 0 {
                    a.armor = (a.armor + ar).clamp(0, a.max_armor);
                }
                events.push(SimEvent::ChannelEnded {
                    player: id,
                    slot,
                    used: true,
                });
                events.push(SimEvent::Healed {
                    player: id,
                    health: a.health - h0,
                    armor: a.armor - a0,
                });
                if def.is_consumable && w.magazine <= 0 {
                    a.weapons.remove(slot as usize);
                    a.slot = a.slot.min(a.weapons.len().saturating_sub(1) as u8);
                }
            }
            Some(_) => a.channel = None,
            None => {
                let useful = (lv.damage.health_to_players > 0.0 && a.health < a.max_health)
                    || (lv.damage.armor_to_players > 0.0 && a.armor < a.max_armor);
                let loaded = !def.uses_ammo || w.magazine >= lv.ammo.ammo_per_shot;
                if fire && useful && loaded && w.cooldown <= 1e-4 {
                    a.channel = Some((slot, ticks(def.channel_time, dt).max(1)));
                    events.push(SimEvent::ChannelStarted { player: id, slot });
                }
            }
        }
    }

    /// The camera of avatar `id` as it is now.
    pub fn camera(&self, id: EntityId) -> Option<Camera> {
        let eye = self.avatar(id)?.camera_eye(&self.cfg);
        Some(self.camera_at(id, &eye))
    }

    /// The camera of `id` for an [`Eye`] that need not be the sim's current one (renderers move
    /// between ticks): the rig around the pivot with the recoil, pulled in by whatever is behind
    /// it, then shaken.
    pub fn camera_at(&self, id: EntityId, eye: &Eye) -> Camera {
        let (yaw, pitch) = camera::kicked(eye.yaw, eye.pitch, eye.recoil);
        let mut cam = camera::rig(eye.pivot, yaw, pitch, eye.zoom);
        // Every collision ray starts at the pivot and is at most the zoom's distance long, so only what comes that
        // close can stop one: picked once for the four rays (a speed-up only, the same hits).
        let reach = eye.zoom.distance;
        let near = |b| collide::box_near(b, eye.pivot, reach);
        let around = Vec3::splat(reach + 0.01);
        let statics: Vec<&Solid> = (self
            .cfg
            .static_solids
            .near(eye.pivot - around, eye.pivot + around))
        .filter(|s| near(s.aabb()))
        .collect();
        let shapes: Vec<&Shape> = self.shapes.values().filter(|s| near(s.aabb)).collect();
        camera::collide(
            &mut cam,
            eye.pivot,
            eye.zoom,
            &self.cfg.player.camera,
            |o, d, max| {
                debug_assert!(o == eye.pivot && max <= reach);
                self.camera_obstacle(id, o, d, max, (&statics, &shapes))
            },
        );
        cam.position += cam.right * eye.shake.x + cam.up * eye.shake.y;
        cam
    }

    /// The first thing on a camera collision ray (`vThirdPersonCamera.cullingLayer`: map, builds
    /// and other players; not the own player and not bots), among the map's and the builds' `near` solids.
    fn camera_obstacle(
        &self,
        own: EntityId,
        o: Vec3,
        d: Vec3,
        max: f32,
        (statics, shapes): (&[&Solid], &[&Shape]),
    ) -> Option<f32> {
        let others = self
            .avatars
            .iter()
            .filter(|v| v.id != own && v.alive && v.kind == AvatarKind::Human)
            .filter_map(|v| {
                let (_, (a, b, r)) = self.hitboxes(v);
                collide::ray_capsule(o, d, a, b, r, max)
            });
        let map = statics.iter().filter_map(|b| b.ray(o, d, max));
        let pieces = shapes
            .iter()
            .filter(|s| collide::ray_near(o, d, max, s.aabb))
            .flat_map(|s| s.solids.iter().filter(|s| s.blocks_shots))
            .filter_map(|s| s.solid.ray(o, d, max));
        others.chain(map).chain(pieces).min_by(f32::total_cmp)
    }

    /// Origin and direction of a shot without spread: the screen centre, starting in front of
    /// the camera (`CameraManager.CreateShootRayFromCamera`; closer while aiming).
    pub fn shot_ray(&self, id: EntityId) -> Option<(Vec3, Vec3)> {
        let (a, c) = (self.avatar(id)?, &self.cfg.player.camera);
        let offset = if a.aim.aiming {
            c.aimed_shot_ray_offset
        } else {
            c.shot_ray_offset
        };
        let cam = self.camera(id)?;
        Some((cam.on_axis(offset), cam.forward))
    }

    /// Origin and direction of the ray for building, editing and doors
    /// (`CameraManager.CreateRayFromCamera`).
    pub fn view_ray(&self, id: EntityId) -> Option<(Vec3, Vec3)> {
        let cam = self.camera(id)?;
        Some((
            cam.on_axis(self.cfg.player.camera.build_ray_offset),
            cam.forward,
        ))
    }

    /// Where a shot of `id` without spread would end: the first thing on the shot ray, or the
    /// point at `range` (`WeaponsController.UpdateAimPoint`). Always the screen centre.
    pub fn aim_point(&self, id: EntityId, range: f32) -> Option<Vec3> {
        let (origin, dir) = self.shot_ray(id)?;
        Some(origin + dir * self.cast(id, origin, dir, range).map_or(range, |h| h.1))
    }

    /// The look (yaw, pitch) that puts `point` in the screen centre of `id` from where it stands
    /// now (with its current zoom and recoil). The camera moves with the look, so this is solved
    /// by iteration.
    pub fn look_to(&self, id: EntityId, point: Vec3) -> Option<(f32, f32)> {
        let mut eye = self.avatar(id)?.camera_eye(&self.cfg);
        let recoil = (eye.recoil.x.to_radians(), eye.recoil.y.to_radians());
        let aim = |from: Vec3| {
            let (yaw, pitch) = camera::angles(point - from);
            (yaw - recoil.0, pitch - recoil.1)
        };
        (eye.yaw, eye.pitch) = aim(eye.pivot);
        for _ in 0..64 {
            let next = aim(self.camera_at(id, &eye).position);
            let done = (next.0 - eye.yaw).abs() + (next.1 - eye.pitch).abs() < 1e-6;
            (eye.yaw, eye.pitch) = next;
            if done {
                break;
            }
        }
        Some((eye.yaw, eye.pitch))
    }

    /// `RangedWeaponModel.GetSpreadShotRay`: the pellet leaves along the camera ray, unless the
    /// gun's muzzle has something within `_minDistanceForCrosshairRay` on the way to where that
    /// ray ends; then it leaves from the muzzle towards that point. `_alwaysUseMuzzleBeam`
    /// always shoots muzzle to aim point (no spread); `_alwaysUseCrosshair` aims at full range.
    fn pellet_ray(
        &self,
        id: EntityId,
        def: &WeaponDef,
        (origin, dir): (Vec3, Vec3),
        muzzle: Vec3,
        aim: Vec3,
    ) -> (Vec3, Vec3) {
        if def.always_use_muzzle_beam == Some(true) {
            return (muzzle, (aim - muzzle).normalize_or(dir));
        }
        let end = if def.always_use_crosshair == Some(true) {
            origin + dir * def.range
        } else {
            origin
                + dir
                    * self
                        .cast(id, origin, dir, def.range)
                        .map_or(def.range, |h| h.1)
        };
        let from_muzzle = (end - muzzle).normalize_or(dir);
        let near = def.min_distance_for_crosshair_ray.unwrap_or(0.0);
        if self.cast(id, muzzle, from_muzzle, near).is_some() {
            (muzzle, from_muzzle)
        } else {
            (origin, dir)
        }
    }

    /// One trigger pull: `RoundsPerShot` pellet rays from the camera (see `pellet_ray`), each
    /// hitting the nearest avatar hitbox or solid; pellets on the same target combine. The damage
    /// distance is measured from the gun (`CombatHelper.GetHitInfo`).
    fn fire(&mut self, id: EntityId, slot: u8, events: &mut Vec<SimEvent>) {
        let a = &self.avatars[id as usize];
        let (def_i, aiming) = (a.weapons[slot as usize].def, a.aim.aiming);
        let level = a.weapons[slot as usize].level;
        let muzzle = a.muzzle(&self.cfg);
        let Some((origin, forward)) = self.shot_ray(id) else {
            return;
        };
        let leveled = combat::at_level(&self.cfg.kit[def_i], level);
        let def = combat::firing(&leveled, aiming).into_owned();
        // `AimPointHit`: where the screen centre ray ends, without spread.
        let Some(aim) = self.aim_point(id, def.range) else {
            return;
        };
        events.push(SimEvent::ShotFired {
            player: id,
            slot,
            origin,
            dir: forward,
        });
        let mut hits: Vec<ShotHit> = Vec::new();
        if def.attack_type == rusty1v1_data::combat::AttackType::Projectile {
            crate::projectile::fire(self, id, slot, def_i, level, aim, events);
        } else if combat::is_melee(&def) {
            // The cast waits for the swing's `MeleeSwingHit` event (`World::swing_hit`).
            let n = ticks(self.cfg.player.aim.melee_hit_time, self.cfg.dt).max(1);
            self.avatars[id as usize].swing = Some(n as u8);
        } else {
            for _ in 0..def.rounds_per_shot.max(1) {
                let off = combat::spread_offset(&def, aiming, &mut self.rng);
                let spread = (origin, (forward + off).normalize());
                let (o, d) = self.pellet_ray(id, &def, spread, muzzle, aim);
                let found = if def.max_targets_hit > 1 {
                    self.pierce(id, &def, o, d, muzzle)
                } else {
                    let hit = self.cast(id, o, d, def.range);
                    hit.map(|(target, t, head)| (target, o + d * t, head))
                        .into_iter()
                        .collect()
                };
                for (target, point, head) in found {
                    match hits.iter_mut().find(|h| h.target == target) {
                        Some(h) => {
                            h.shots += 1;
                            h.headshots += head as u32;
                        }
                        None => hits.push(ShotHit {
                            target,
                            point,
                            distance: muzzle.distance(point),
                            shots: 1,
                            headshots: head as u32,
                        }),
                    }
                }
            }
        }
        for h in hits {
            self.apply_hit(id, slot, &def, h, events);
        }
        // The camera kicks after the shot (`WeaponModel.ExecuteAttack`).
        let stats = combat::level(&def);
        let a = &mut self.avatars[id as usize];
        if stats.recoil_force > 0.0 {
            a.kick.recoil(
                stats.recoil_force,
                stats.recoil_duration,
                stats.recoil_return_force,
                &mut self.rng,
            );
        }
        if def.camera_shake_intensity > 0.0 {
            a.kick
                .shake(def.camera_shake_intensity, def.camera_shake_duration);
        }
    }

    /// A shot of a weapon that hits more than one target (`MaxTargetsHit` > 1: the railgun, the flamethrower, the
    /// Tesla Cannon), `HitscanWeaponModel.GetTargetsFromRaycastNonAlloc` (`:123-163`): every collider the ray, sphere
    /// or box of `RaycastType` meets, the nearest first; a player once; at most `MaxTargetsHit` players; past
    /// `MaxTerrainPierceCount` walls a ray stops, and a sphere or box goes on to what the muzzle can see.
    /// Returns (target, hit point, head).
    fn pierce(
        &self,
        id: EntityId,
        def: &WeaponDef,
        o: Vec3,
        d: Vec3,
        muzzle: Vec3,
    ) -> Vec<(Target, Vec3, bool)> {
        use rusty1v1_data::combat::RaycastType;
        let [x, y] = def.box_cast_size;
        let reach = match def.raycast_type {
            RaycastType::Ray | RaycastType::Unknown(_) => 0.0,
            RaycastType::Sphere => def.sphere_cast_size,
            RaycastType::Box => Vec2::new(x, y).length() / 2.0,
        };
        let end = o + d * def.range;
        let bounds = (o.min(end) - reach, o.max(end) + reach);
        let (capsules, solids) = self.melee_targets(id, bounds);
        // Does the cast touch `s` between `from` and `to` metres along the way?
        let touches = |s: &Solid, from: f32, to: f32| match def.raycast_type {
            RaycastType::Ray | RaycastType::Unknown(_) => false,
            RaycastType::Sphere => s.sphere_contact(o + d * to, reach).is_some(),
            // `BoxCastSize * 0.5f` has no depth: the slab it sweeps between the two.
            RaycastType::Box => {
                let half = Vec3::new(x / 2.0, y / 2.0, (to - from) / 2.0);
                s.overlaps_obb(&melee_box(o + d * ((from + to) / 2.0), half, d))
            }
        };
        // The distance along the cast and the point. A sphere or box that starts on a collider reports it at
        // distance 0 and the world's origin (Unity's manual, `Physics.SphereCastAll`).
        let meet = |s: &Solid| -> Option<(f32, Vec3)> {
            if def.raycast_type == RaycastType::Ray {
                return s.ray(o, d, def.range).map(|t| (t, o + d * t));
            }
            if touches(s, 0.0, 0.0) {
                return Some((0.0, Vec3::ZERO));
            }
            let steps = (def.range / 0.25).ceil() as usize;
            let at = |k: usize| def.range * k as f32 / steps as f32;
            let k = (1..=steps).find(|&k| touches(s, at(k - 1), at(k)))?;
            let (from, mut lo, mut hi) = (at(k - 1), at(k - 1), at(k));
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                if touches(s, from, mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            Some((hi, s.closest_point(o + d * hi)))
        };
        let mut met: Vec<(f32, Vec3, Target, bool)> = capsules
            .iter()
            .map(|(target, head, s)| (*target, *head, s))
            .chain(solids.iter().map(|(target, s)| (*target, false, *s)))
            .filter_map(|(target, head, s)| meet(s).map(|(t, p)| (t, p, target, head)))
            .collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut out, mut players, mut walls) = (Vec::new(), Vec::new(), 0);
        for (_, point, target, head) in met {
            if walls > def.max_terrain_pierce_count {
                // A millimetre off the surface it lies on.
                let back = (muzzle - point).normalize_or(-d);
                let far = muzzle.distance(point) - 1e-3;
                if self.solid_ray(point + back * 1e-3, back, far).is_some() {
                    continue;
                }
            }
            match target {
                Target::Avatar(v) if players.contains(&v) => continue,
                Target::Avatar(v) => players.push(v),
                Target::World | Target::Piece(_) => walls += 1,
                _ => {}
            }
            out.push((target, point, head));
            let stopped =
                walls > def.max_terrain_pierce_count && def.raycast_type == RaycastType::Ray;
            if players.len() as i32 >= def.max_targets_hit || stopped {
                break;
            }
        }
        out
    }

    /// `PlayerChannellingController.OnCharacterActionOccurred`: what `id` just did stops its potion, and its
    /// railgun's charge too when `railgun` (everything but a jump).
    fn stop_channel(&mut self, id: EntityId, railgun: bool, events: &mut Vec<SimEvent>) {
        let a = &mut self.avatars[id as usize];
        let Some((slot, _)) = a.channel else { return };
        let def = a
            .weapons
            .get(usize::from(slot))
            .map(|w| &self.cfg.kit[w.def]);
        let charges =
            def.is_some_and(|d| d.channel_type == rusty1v1_data::combat::ChannelType::Railgun);
        if railgun || !charges {
            a.channel = None;
            events.push(SimEvent::ChannelEnded {
                player: id,
                slot,
                used: false,
            });
        }
    }

    /// `MeleeWeaponModel.OnDamageTimeStart`: the swing's hit, with the weapon in hand and the aim point as they
    /// are now. A bot overlaps a box instead of casting (`HandleBotMeleeAttack`).
    fn swing_hit(&mut self, id: EntityId, events: &mut Vec<SimEvent>) {
        let a = &self.avatars[id as usize];
        let slot = a.slot;
        let Some(w) = a
            .weapons
            .get(slot as usize)
            .filter(|_| a.building.is_none())
        else {
            return;
        };
        let def = combat::at_level(&self.cfg.kit[w.def], w.level).into_owned();
        if !combat::is_melee(&def) {
            return;
        }
        let (Some((_, forward)), Some(aim)) = (self.shot_ray(id), self.aim_point(id, def.range))
        else {
            return;
        };
        let hit = if self.bots.iter().any(|b| b.id == id) {
            self.bot_swing(id, aim, forward)
        } else {
            self.swing(id, &def, aim, forward)
        };
        if let Some(h) = hit {
            self.apply_hit(id, slot, &def, h, events);
        }
    }

    /// What a melee cast can touch (`WeaponsController.HitLayerMask`) near `bounds`: capsules (the other
    /// avatars' hit colliders with their head flag, the decoys) and solids (the map and props, pieces, ability
    /// constructs).
    #[allow(clippy::type_complexity)]
    fn melee_targets(
        &self,
        shooter: EntityId,
        bounds: (Vec3, Vec3),
    ) -> (Vec<(Target, bool, Solid)>, Vec<(Target, &Solid)>) {
        let near = |(lo, hi): (Vec3, Vec3)| lo.cmple(bounds.1).all() && hi.cmpge(bounds.0).all();
        let mut capsules = Vec::new();
        for v in &self.avatars {
            if v.id == shooter || !v.alive || crate::abilities::mobility::intangible(self, v.id) {
                continue;
            }
            let middle = v.pos + Vec3::Y * rig::MIDDLE;
            if !near((middle - rig::REACH, middle + rig::REACH)) {
                continue;
            }
            for c in self.hit_colliders(v) {
                let (a, b, r) = (c.a, c.b, c.r);
                capsules.push((Target::Avatar(v.id), c.head, Solid::Capsule { a, b, r }));
            }
        }
        for (d, (a, b, r)) in crate::abilities::mobility::decoy_capsules(self, shooter) {
            capsules.push((Target::Decoy(d), false, Solid::Capsule { a, b, r }));
        }
        for (c, s) in crate::abilities::construct_solids(self, Some(shooter)) {
            capsules.push((Target::Construct(c), false, s));
        }
        capsules.retain(|(_, _, s)| near(s.aabb()));
        let statics = self.cfg.static_solids.near(bounds.0, bounds.1);
        let mut solids: Vec<(Target, &Solid)> = statics
            .filter(|s| near(s.aabb()))
            .map(|s| (self.solid_target(s), s))
            .collect();
        for (&pid, shape) in self.shapes.iter().filter(|(_, s)| near(s.aabb)) {
            let shot = shape.solids.iter().filter(|s| s.blocks_shots);
            solids.extend(shot.map(|s| (Target::Piece(pid), &s.solid)));
        }
        (capsules, solids)
    }

    /// The pickaxe swing (`MeleeWeaponModel.CastHit`), from the melee origin towards the aim point.
    /// `PhysicsUtils.PyramidRaycasts`: five line casts to the front of the box `_hitBoxCastExtends` (its centre,
    /// then the corners top-left, top-right, bottom-left, bottom-right as seen along the swing: `DebugExtension.Box`
    /// has its "front" at local -z and is turned to look backwards); the `OverlapBox` before them only skips
    /// them when nothing is in the box, where no line could hit either. Else `Physics.BoxCast` of the same half
    /// extents over the weapon's range.
    fn swing(&self, id: EntityId, def: &WeaponDef, aim: Vec3, forward: Vec3) -> Option<ShotHit> {
        let a = &self.avatars[id as usize];
        let from = a.melee_origin(&self.cfg);
        let dir = (aim - from).normalize_or(forward);
        let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(dir);
        let half = self.cfg.player.aim.melee_box_half;
        let face = |x: f32, y: f32| from + dir * half.z + side * (x * half.x) + up * (y * half.y);
        let lines = [
            (0.0, 0.0),
            (-1.0, 1.0),
            (1.0, 1.0),
            (-1.0, -1.0),
            (1.0, -1.0),
        ];
        let line = lines.iter().find_map(|&(x, y)| {
            let to = face(x, y) - from;
            let (o, d) = (from, to.normalize());
            let (target, t, head) = self.cast(id, o, d, to.length())?;
            Some(ShotHit {
                target,
                point: o + d * t,
                distance: from.distance(o + d * t),
                shots: 1,
                headshots: head as u32,
            })
        });
        line.or_else(|| self.box_cast(id, from, half, dir, def.range))
    }

    /// `Physics.BoxCast(from, half, dir, LookRotation(dir), range, HitLayerMask)`: the box moves along `dir`
    /// and the first collider it comes to touch is the hit; one it overlaps at the start is not reported (as
    /// Unity's sphere cast, `projectile::sweep`). The box is tested every `STEP` (it is 2.4 m long, so nothing
    /// slips between two tests) and the first touch refined by bisection. (inferred): the hit point is the
    /// target's point nearest the box's centre at the touch (PhysX gives its contact point).
    fn box_cast(
        &self,
        shooter: EntityId,
        from: Vec3,
        half: Vec3,
        dir: Vec3,
        range: f32,
    ) -> Option<ShotHit> {
        const STEP: f32 = 0.25;
        let at = |t: f32| melee_box(from + dir * t, half, dir);
        let ((lo0, hi0), (lo1, hi1)) = (at(0.0).aabb(), at(range).aabb());
        let (capsules, solids) = self.melee_targets(shooter, (lo0.min(lo1), hi0.max(hi1)));
        let touch = |s: &Solid| -> Option<f32> {
            if s.overlaps_obb(&at(0.0)) {
                return None;
            }
            let mut prev = 0.0;
            for k in 1..=(range / STEP).ceil() as usize {
                let t = (k as f32 * STEP).min(range);
                if s.overlaps_obb(&at(t)) {
                    let (mut lo, mut hi) = (prev, t);
                    for _ in 0..12 {
                        let mid = (lo + hi) / 2.0;
                        if s.overlaps_obb(&at(mid)) {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    return Some(hi);
                }
                prev = t;
            }
            None
        };
        let all = capsules
            .iter()
            .map(|(target, head, s)| (*target, *head, s))
            .chain(solids.iter().map(|(target, s)| (*target, false, *s)));
        let (t, target, head, s) = all
            .filter_map(|(target, head, s)| Some((touch(s)?, target, head, s)))
            .min_by(|x, y| x.0.total_cmp(&y.0))?;
        let point = s.closest_point(from + dir * t);
        Some(ShotHit {
            target,
            point,
            distance: from.distance(point),
            shots: 1,
            headshots: head as u32,
        })
    }

    /// `MeleeWeaponModel.HandleBotMeleeAttack`: `Physics.OverlapBox` of `_botsMeleeOverlapBoxExtents` at the
    /// melee origin, along the line to the aim point; the first collider that is not the bot's own is hit, at
    /// the aim point (`HandleBotValidColliderHit`). (inferred): which collider PhysX lists first cannot be
    /// known (and its buffer holds only 6, the bot's own included); here a player or bot in the box comes
    /// before a decoy or construct, those before a build or the map, the nearest to the origin first. Never a
    /// headshot from the list's order: melee weapons cannot headshot.
    fn bot_swing(&self, id: EntityId, aim: Vec3, forward: Vec3) -> Option<ShotHit> {
        let from = self.avatars[id as usize].melee_origin(&self.cfg);
        let dir = (aim - from).normalize_or(forward);
        let area = melee_box(from, self.cfg.player.aim.melee_bot_box_half, dir);
        let (capsules, solids) = self.melee_targets(id, area.aabb());
        let nearest = |s: &Solid| from.distance(s.closest_point(from));
        let rank = |t: &Target| !matches!(t, Target::Avatar(_));
        let target = capsules
            .iter()
            .filter(|(_, _, s)| s.overlaps_obb(&area))
            .map(|(t, _, s)| (rank(t), nearest(s), *t))
            .min_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)))
            .map(|x| x.2)
            .or_else(|| {
                solids
                    .iter()
                    .filter(|(_, s)| s.overlaps_obb(&area))
                    .map(|(t, s)| (nearest(s), *t))
                    .min_by(|x, y| x.0.total_cmp(&y.0))
                    .map(|x| x.1)
            })?;
        Some(ShotHit {
            target,
            point: aim,
            distance: from.distance(aim),
            shots: 1,
            headshots: 0,
        })
    }

    /// Damage of the pellets of one shot on one target (`CombatHelper.CalculateHitResult`).
    pub(crate) fn apply_hit(
        &mut self,
        id: EntityId,
        slot: u8,
        def: &WeaponDef,
        h: ShotHit,
        events: &mut Vec<SimEvent>,
    ) {
        let mult = combat::distance_multiplier(def, h.distance);
        match h.target {
            Target::Avatar(v) => {
                // `CombatHelper.ShouldProcessHit`: a teammate only with `CanHitAllies`
                // (`PlayerControllerExtensions.IsOnMyTeam`).
                let team = |p| self.game.as_ref().and_then(|g| g.team_of(p));
                if v != id
                    && self.cfg.mode.is_teams
                    && team(v).is_some()
                    && team(v) == team(id)
                    && !def.can_hit_allies
                {
                    return;
                }
                let a = &self.avatars[id as usize];
                // `CalculateDamageResult`: times the victim's `DefenceMultiplier` and the shooter's
                // `OffenceMultiplier` (abilities, Task 16; 1 without), then the damage modifiers' bonus.
                let base = combat::player_base_damage(def, a.max_health, a.max_armor)
                    * crate::abilities::damage_mult(self, Some(id), v);
                let lv = combat::level(def);
                let heads = if lv.damage.can_headshot {
                    h.headshots
                } else {
                    0
                };
                let d =
                    combat::hit_damage(base, h.shots, heads, lv.damage.headshot_multiplier, mult);
                let d = crate::abilities::damage_bonus(self, id, v, h.point, d);
                events.push(hit_event(id, slot, &h, d));
                let cause = DamageCause::Weapon { slot };
                self.damage(v, Some(id), cause, d, false, heads > 0, events);
            }
            Target::Piece(pid) => {
                let d = combat::building_damage(def, h.shots, mult);
                events.push(hit_event(id, slot, &h, d));
                self.damage_piece(pid, id, d, combat::is_melee(def), events);
            }
            Target::Prop(i) => {
                // `CalculateDamageResult`: a `DestructibleProp` takes `DamageToBuildings` (Task 13).
                let d = combat::building_damage(def, h.shots, mult);
                events.push(hit_event(id, slot, &h, d));
                crate::projectile::damage_prop(self, i as usize, Some(id), d, events);
            }
            Target::Construct(c) => {
                // `CalculateDamageResult` on an `IDamageable` that is no build or prop: `DamageToPlayers`
                // times the shooter's `OffenceMultiplier`, no headshot, no damage modifiers (Task 16).
                let a = &self.avatars[id as usize];
                let base = combat::player_base_damage(def, a.max_health, a.max_armor)
                    * crate::abilities::offence_mult(self, id);
                let lv = combat::level(def);
                let d = combat::hit_damage(base, h.shots, 0, lv.damage.headshot_multiplier, mult);
                events.push(hit_event(id, slot, &h, d));
                crate::abilities::hit_construct(self, Some(id), c, d, h.point, events);
            }
            Target::World => events.push(hit_event(id, slot, &h, 0)),
            // `HitShadowCloneRPC`: any hit dissipates the decoy (Task 16).
            Target::Decoy(decoy) => {
                events.push(hit_event(id, slot, &h, 0));
                crate::abilities::mobility::dissipate(self, decoy, events);
            }
        }
    }

    /// Hits of a ray on the pieces' shot colliders: (distance, piece).
    pub(crate) fn piece_hits(
        &self,
        o: Vec3,
        d: Vec3,
        max: f32,
    ) -> impl Iterator<Item = (f32, PieceId)> + '_ {
        self.shapes
            .iter()
            .filter(move |(_, s)| collide::ray_near(o, d, max, s.aabb))
            .flat_map(move |(&pid, s)| {
                s.solids
                    .iter()
                    .filter(|s| s.blocks_shots)
                    .filter_map(move |s| Some((s.solid.ray(o, d, max)?, pid)))
            })
    }

    /// Nearest thing a ray hits: (target, distance, headshot). The shooter's own hitboxes are
    /// skipped (`HitscanWeaponModel.ShouldIgnoreHit`); a ray starting inside a solid ignores it.
    fn cast(&self, shooter: EntityId, o: Vec3, d: Vec3, range: f32) -> Option<(Target, f32, bool)> {
        let mut best: Option<(Target, f32, bool)> = None;
        let mut take = |t: f32, target: Target, head: bool| {
            if best.is_none_or(|b| t < b.1 || (t == b.1 && head)) {
                best = Some((target, t, head));
            }
        };
        for v in &self.avatars {
            // Bat Swarm's flight turns the colliders off (Task 16).
            if v.id == shooter || !v.alive || crate::abilities::mobility::intangible(self, v.id) {
                continue;
            }
            // A shot that passes the body by needs no pose.
            let middle = v.pos + Vec3::Y * rig::MIDDLE;
            let nearest = o + d * (middle - o).dot(d).clamp(0.0, range);
            if nearest.distance(middle) > rig::REACH {
                continue;
            }
            // `RaycastNonAlloc` with `HitLayerMask`, triggers included, sorted: the nearest of the player's
            // colliders decides, and it is a headshot when that one is tagged `Head`
            // (`HitscanWeaponModel.cs:68-121`, `PlayerController.cs:660-675`).
            for c in self.hit_colliders(v) {
                if let Some(t) = collide::ray_capsule(o, d, c.a, c.b, c.r, range) {
                    take(t, Target::Avatar(v.id), c.head);
                }
            }
        }
        let statics = self.cfg.static_solids.along(o, d, range);
        for b in statics.filter(|b| collide::ray_may_hit(o, d, range, b)) {
            if let Some(t) = b.ray(o, d, range) {
                take(t, self.solid_target(b), false);
            }
        }
        for (t, pid) in self.piece_hits(o, d, range) {
            take(t, Target::Piece(pid), false);
        }
        // Ability constructs (Task 16): nothing without champions.
        for (c, s) in crate::abilities::construct_solids(self, Some(shooter)) {
            if let Some(t) = s.ray(o, d, range) {
                take(t, Target::Construct(c), false);
            }
        }
        if let Some((t, decoy)) = crate::abilities::mobility::decoy_ray(self, shooter, o, d, range)
        {
            take(t, Target::Decoy(decoy), false);
        }
        best
    }

    /// What a static solid is: an explosive prop's collider (Task 13), or map geometry.
    pub(crate) fn solid_target(&self, s: &Solid) -> Target {
        match self.prop_cache.props.iter().position(|p| p.contains(s)) {
            Some(i) => Target::Prop(i as u32),
            None => Target::World,
        }
    }

    /// Every piece's colliders.
    pub(crate) fn piece_shapes(&self) -> impl Iterator<Item = (&PieceId, &Shape)> {
        self.shapes.iter()
    }

    /// Applies damage to an avatar, emitting `Damaged` and possibly `Downed` (`br.rs`) or `Killed`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn damage(
        &mut self,
        victim: EntityId,
        attacker: Option<EntityId>,
        cause: DamageCause,
        dmg: i32,
        pierce: bool,
        headshot: bool,
        events: &mut Vec<SimEvent>,
    ) {
        // `PlayerHealth.IsImmune` from an ability (Bat Swarm, Task 16).
        if crate::abilities::immune(self, victim) {
            return;
        }
        let a = &mut self.avatars[victim as usize];
        let Some((health_lost, armor_lost)) = a.apply_hit(dmg, pierce) else {
            return;
        };
        events.push(SimEvent::Damaged {
            victim,
            attacker,
            cause,
            health_lost,
            armor_lost,
            health: a.health,
            armor: a.armor,
        });
        // `DamageData.Damage`: the hit's damage, not what was left to lose (`PlayerHealth.cs:528-541`).
        crate::abilities::on_damaged(self, victim, attacker, cause, dmg, events);
        if self.avatars[victim as usize].health > 0 {
            return;
        }
        // `ShouldDownPlayer`: knocked down instead (Battle Royale teams).
        if crate::br::down(self, victim, attacker, events) {
            return;
        }
        let a = &mut self.avatars[victim as usize];
        // Death (`player.md` §6.2): respawn after `max(RespawnDelay, 2 s)` in `RespawnOnDeath`
        // modes; dummies after their own `_shouldRespawn` delay (`modes.md` §8.2).
        a.alive = false;
        a.vel = Vec3::ZERO;
        a.channel = None;
        a.downed = None;
        let (m, dt) = (&self.cfg.mode, self.cfg.dt);
        // `PlayersManager.PlayerDiedRemote`: no respawn of its own for `RespawnType` Custom (Clash's
        // round manager respawns), none once the match is decided (`InstantiateNetworkedPlayer`).
        let decided = self.game.as_ref().is_some_and(Match::decided);
        a.respawn_ticks = match a.kind {
            AvatarKind::Human => (m.respawn_on_death
                && m.respawn_type != rusty1v1_data::modes::RespawnGameType::Custom
                && !decided)
                .then(|| ticks((m.respawn_delay as f32).max(self.cfg.min_respawn_time), dt)),
            AvatarKind::Dummy { respawn_delay, .. } => respawn_delay.map(|s| ticks(s, dt)),
        };
        // A shot from a lower id lands before the victim's turn in this step's avatar loop, which
        // would count the first respawn tick at once: one more keeps the delay whole.
        if matches!(cause, DamageCause::Weapon { .. }) && attacker.is_some_and(|k| k < victim) {
            a.respawn_ticks = a.respawn_ticks.map(|t| t + 1);
        }
        if let Some(g) = &mut self.game {
            // `UpdatePlayerInfoOnDeath`: out of play without a respawn or when eliminated.
            if !m.respawn_on_death
                || m.respawn_type == rusty1v1_data::modes::RespawnGameType::Elimination
            {
                g.out_of_play.push(victim);
            }
            g.on_death(victim, attacker, m);
        }
        events.push(SimEvent::Killed {
            victim,
            killer: attacker,
            cause,
            headshot,
        });
        // `PlayerStatusEffects.OnPlayerDied`, abilities cancelled with the dead controller.
        crate::abilities::on_death(self, victim, events);
        crate::items::on_death(self, victim);
        // `Siphon`: the killer heals (`player.md` §6.1; 0 in Practice).
        if let Some(k) = attacker.filter(|&k| k != victim) {
            let siphon = self.cfg.mode.siphon;
            let k = &mut self.avatars[k as usize];
            if siphon > 0 && k.alive {
                k.heal(siphon);
            }
        }
        // `CheckIfTeamWiped`: downed teammates nobody can revive now die too.
        crate::br::team_wipe(self, victim, events);
    }

    fn tick_respawn(&mut self, id: EntityId, events: &mut Vec<SimEvent>) {
        let a = &mut self.avatars[id as usize];
        let Some(t) = a.respawn_ticks else { return };
        if t > 1 {
            a.respawn_ticks = Some(t - 1);
            return;
        }
        let (pos, yaw) = match a.kind {
            // Respawn point: random single spawn (`GetPlayerSpawnPoint` "random otherwise").
            AvatarKind::Human => {
                if self.game.as_ref().is_some_and(Match::decided) {
                    a.respawn_ticks = None;
                    return;
                }
                self.spawn_point(id, true)
            }
            AvatarKind::Dummy { .. } => {
                let d = self
                    .cfg
                    .map
                    .dummies
                    .get(id as usize)
                    .map_or(a.pos, |d| d.position);
                (d, a.yaw)
            }
        };
        self.reset_avatar(id, pos, yaw, true);
        // `RegisterActivePlayer`: in play again.
        if let Some(g) = &mut self.game {
            g.out_of_play.retain(|&p| p != id);
        }
        events.push(SimEvent::Respawned { player: id, pos });
    }

    /// The input of a player who sent nothing: no buttons, same look direction.
    fn idle_input(&self, id: usize) -> PlayerInput {
        let a = &self.avatars[id];
        PlayerInput {
            yaw: a.yaw,
            pitch: a.pitch,
            ..PlayerInput::default()
        }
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
        h.u64(self.next_piece as u64);
        for p in self.pieces.values() {
            p.hash_into(&mut h);
        }
        // Only modes with a match flow: Practice hashes as before.
        if let Some(g) = &self.game {
            g.hash_into(&mut h);
        }
        if let Some(z) = &self.zone {
            z.hash_into(&mut h);
        }
        if let Some(c) = &self.clash {
            c.hash_into(&mut h);
        }
        // Task 12's state, only where it exists: earlier modes hash as before.
        if let Some(i) = &self.items {
            i.hash_into(&mut h);
        }
        for b in &self.bots {
            b.hash_into(&mut h);
        }
        if let Some(s) = &self.br {
            s.hash_into(&mut h);
        }
        if let Some(s) = &self.ball {
            s.hash_into(&mut h);
        }
        if let Some(s) = &self.zombies {
            s.hash_into(&mut h);
        }
        if let Some(s) = &self.training {
            s.hash_into(&mut h);
        }
        if let Some(s) = &self.projectiles {
            s.hash_into(&mut h);
        }
        // Task 16: only with a champion in play.
        if let Some(s) = &self.abilities {
            s.hash_into(&mut h);
        }
        // Task 26: only once a group was switched off.
        for g in &self.solid_groups_off {
            h.u64(u64::from(*g));
        }
        h.0
    }
}

/// The box of a melee cast: half extents `half` (x across, y up, z along `dir`) around `center`
/// (`Quaternion.LookRotation(dir, Vector3.up)`; straight up or down the side is (inferred) world X).
fn melee_box(center: Vec3, half: Vec3, dir: Vec3) -> Obb {
    let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = side.cross(dir);
    Obb::new(
        center,
        half,
        Quat::from_mat3(&glam::Mat3::from_cols(side, up, -dir)),
    )
}

/// `WeaponModel.Reload`'s conditions: not reloading, not full, ammo left (`WeaponModel.cs:294-307`); melee
/// weapons use no ammo.
fn can_reload(def: &WeaponDef, w: &WeaponState, unlimited: bool) -> bool {
    !combat::is_melee(def)
        && def.uses_ammo
        && w.reload_ticks.is_none()
        && w.magazine < combat::level(def).ammo.magazine_size
        && (unlimited || w.reserve > 0)
}

fn hit_event(shooter: EntityId, slot: u8, h: &ShotHit, damage: i32) -> SimEvent {
    SimEvent::Hit {
        shooter,
        slot,
        target: h.target,
        point: h.point,
        distance: h.distance,
        shots: h.shots,
        headshots: h.headshots,
        damage,
    }
}

/// `ModesProperties.PickRandomSceneFromPool`: a weighted pick of the mode's scene pool, from a
/// generator of its own seeded by the room's seed (every client of the room picks the same).
pub fn pick_scene(m: &ModeInfo, seed: u64) -> String {
    let pool = &m.scene_pool;
    if pool.len() <= 1 {
        return pool.first().map(|e| e.scene.clone()).unwrap_or_default();
    }
    let total: i64 = pool.iter().map(|e| i64::from(e.weight.max(0))).sum();
    let mut roll = Rng::new(seed ^ 0x5CE7_E5EE_D000_0001).index(total.max(1) as usize) as i64;
    for e in pool {
        roll -= i64::from(e.weight.max(0));
        if roll < 0 {
            return e.scene.clone();
        }
    }
    pool[0].scene.clone()
}

/// Map colliders a player collides with ([`collide::map_solids`]), without those of the scene builds
/// (pieces of their own, [`bld::ScenePiece`]).
fn static_solids(map: &MapLayout) -> Vec<Solid> {
    collide::map_solids(map, |_, build| build.is_none())
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}

/// Yaw (Bevy convention, see [`PlayerInput::yaw`]) of a rotation's forward (-Z).
pub fn yaw_of(q: Quat) -> f32 {
    let f = q * Vec3::NEG_Z;
    crate::math::atan2(-f.x, -f.z)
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
