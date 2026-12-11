//! The Battle Royale bots (`JustPlay.Bots`, `docs/port/modes-bots.md`): `BotStateMachine` with its four states
//! (`BotWaitingPlatform` → `BotLanding` → `BotWandering` ↔ `BotAttacking`, itself `BotRunningAttack` ↔
//! `BotStrafeAttack`), `BotMovement`, `BotObstacleHandler`, `BotUtils` (targets, aim rolls, node paths) and the
//! scene's `BotsManager` (spawn points, weapons, loadouts: [`init_bot`], [`extend_kit`]).
//!
//! The brain acts only through the [`PlayerInput`] it returns. The original's coroutines and `Update`s become
//! deadlines on the world clock (`tick * dt`, its `PhotonNetwork.Time`); its `Random` draws come from the
//! brain's own seeded generator with the same ranges. Short paths: DEC = `ignored/decompiled/1v1/`, PREFAB =
//! `Resources/BattleRoyaleBot.prefab` (`RE/modes/prefabs/BattleRoyaleBot.jsonl`).
use glam::{Quat, Vec2, Vec3};
use rusty1v1_data::bots::{BotDifficulty, BotsFile, BotsManager};
use rusty1v1_data::combat::AttackType;

use crate::bot::Brain;
use crate::combat::WeaponState;
use crate::event::SimEvent;
use crate::game::Phase;
use crate::input::PlayerInput;
use crate::player::AvatarKind;
use crate::rng::Rng;
use crate::world::{EntityId, World};

// PREFAB values (the C# defaults where the prefab keeps them).
/// `BotMovement._rotationSpeed`: `rotation = Lerp(rotation, look, 5 * fixedDeltaTime)`.
const ROTATION_SPEED: f32 = 5.0;
/// `BotObstacleHandler`: cycle, `OverlapSphere` radius, mobility window and distance.
const OBSTACLE_CYCLE: f64 = 0.15;
const PICKAXE_REACH: f32 = 1.45;
const MOBILITY_TIME: f64 = 0.5;
const MIN_MOBILE_DISTANCE: f32 = 0.4;
/// `BotWaitingPlatform`: `_emoteStartingDistance` (doubles each cycle), the 3-5 s between targets.
const EMOTE_DISTANCE: f32 = 5.0;
const EMOTE_TARGET_DELAY: (f32, f32) = (3.0, 5.0);
/// `BotWaitingPlatform.OnReachedTarget`: the emote starts 0.1-1.5 s after reaching the target.
const EMOTE_DELAY: (f32, f32) = (0.1, 1.5);
/// `BotLanding._landingStateChecksCycleTime`, `_minimumDistanceFromLandingSpot`.
const LANDING_CHECK: f64 = 0.1;
const LANDING_REACHED: f32 = 1.0;
/// `BotWandering`: `_wanderingSpeed`, `_pauseTimeOnEachNode`, `_numberOfNodes`, `_timeBetweenStateChangeChecks`,
/// the 1 m node radius (`CalculateTargetNode`), shoot back (0.3 s apart, after 0.6 s).
const WANDER_SPEED: f32 = 0.8;
const NODE_PAUSE: f32 = 1.0;
const ZONE_PATH_NODES: usize = 4;
const WANDER_CHECK: f32 = 2.0;
const NODE_REACHED: f32 = 1.0;
const SHOOT_BACK_INTERVAL: f64 = 0.300_000_011_920_928_96;
const SHOOT_BACK_DELAY: f64 = 0.6;
/// `BotAttacking._timeBetweenStateChangeChecks`.
const ATTACK_CHECK: f32 = 0.5;
/// `BotRunningAttack`: loop cycle, melee distance, strafe start offset (`Random.Range(-5, 5)` in `Awake`).
const RUN_CYCLE: f64 = 0.33;
const MELEE_ATTACK_DISTANCE: f32 = 2.0;
const STRAFE_START_OFFSET: f32 = 5.0;
/// `BotStrafeAttack` (PREFAB).
const STRAFE_NODES: usize = 5;
const STRAFE_MELEE_DISTANCE: f32 = 0.6;
const STRAFE_START_DELAY: (f32, f32) = (0.2, 1.0);
const STRAFE_PAUSE: (f32, f32) = (-2.0, 2.0);
const STRAFE_NODE_TIME: f64 = 1.3;
const STRAFE_MIN_TARGET_DISTANCE: f32 = 2.0;
const STRAFE_ANGLE: (f32, f32) = (20.0, 33.0);
const STRAFE_RADIUS: (f32, f32) = (0.9, 1.1);
const STRAFE_NODE_REACHED: f32 = 0.4;
/// `BotUtils.GetAimPointInternal`: a hit lands within ±0.1 m of the target's centre, a miss 0.8-1.2 m off
/// on each axis; a bot target triples the hit chance; no target: 100 m ahead.
const HIT_SPREAD: f32 = 0.1;
const MISS_SPREAD: (f32, f32) = (0.8, 1.2);
const BOT_HIT_MULTIPLIER: f32 = 3.0;
const AIM_AHEAD: f32 = 100.0;
/// `PlayerController.CenterPosition`: `MainCollider.height * 0.5` above the feet (capsule 1.5026, `player.md`).
pub const CENTER: f32 = 0.7513;
/// The hip a crouching target is aimed at (inferred: the `LegsCollider` centre, `player.md`).
const HIP: f32 = 0.56;
/// `PhotonUtils.GetRoomAveragePowerScore` (inferred: the port has no power scores) and the weapon level it
/// averages (the port's weapons are all level 1).
const ROOM_POWER_SCORE: i32 = 0;
const ROOM_WEAPON_LEVEL: f32 = 1.0;
/// `WeaponStatsDatabase.LoadoutMeleeWeapon` (`modes.ron` `loadout.loadout_melee_weapon`).
pub const LOADOUT_MELEE: &str = "lol.1v1.weapons.melee.defaultpickaxe_loadout";

/// `bots.ron`, compiled in: a brain gets no data pack (`bot::brain(kind, seed)`). Parsed once: a room's
/// fifteen brains parsing it each took ~70 ms of one tick.
pub fn file() -> &'static BotsFile {
    static FILE: std::sync::OnceLock<BotsFile> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        rusty1v1_data::io::from_ron(
            include_str!("../../../data/original/bots.ron"),
            std::path::Path::new("bots.ron"),
        )
        .expect("data/original/bots.ron parses")
    })
}

/// The `BotsManager` of `w`'s scene.
pub fn manager<'a>(f: &'a BotsFile, w: &World) -> Option<&'a BotsManager> {
    f.managers.iter().find(|m| m.scene == w.cfg.map.scene)
}

/// `BotsManager.UpdateBotsDifficulty` (`DEC/Justplay/Bots/BotsManager.cs:124-128`): offline the scene's
/// `_defaultBotsDifficulty`, online the room property `BotsDifficulty`. `BattleRoyaleFirstMatch`'s connector
/// (`FirstBattleRoyale`, MainMenu #105916) sets it to Easy (`DEC/FirstBattleRoyale.cs:17-26`); every other
/// connector sets it only with `ShouldUseBotsWithPhotonMatchmaking`, from `ModeInfoOverrideByPlayerRating`
/// (`MinRating` → `BotDifficulty`, `DEC/ModeInfo.cs:590-593`, `:717-728`, `GameModeConnector.cs:149-152`). Both come
/// only from remote config (`GameModesV5.modes_info`, `DEC/ModeInfo.cs:650-658`; the default `ModeInfoOverrides`
/// is empty), which is not on disk: Easy **(inferred)**. Without remote config the original would have set
/// no difficulty and spawned no bots online (`PhotonUtils.GetNumberOfBotsInMatch`, `PhotonUtils.cs:233-248`).
pub fn difficulty(f: &BotsFile, w: &World) -> BotDifficulty {
    let level = match manager(f, w) {
        Some(m) if w.cfg.mode.is_offline => m.default_difficulty,
        _ => 1,
    };
    let d = &f.difficulties;
    d.iter()
        .find(|d| d.level == level)
        .or(d.first())
        .cloned()
        .unwrap_or_default()
}

/// `NicknamesGenerator.GeneratedNickname` (`DEC/NicknamesGenerator.cs:45-48`): `_nicknames[Random.Range(0, n)]`,
/// names may repeat. The original draws it on every client (`BotsManager.GetBotPlayerInfo`, `:195-198`), so
/// each player saw other names; the room draws it once and the roster sends it to all **(deliberate)**.
pub fn nickname(f: &BotsFile, rng: &mut Rng) -> Option<String> {
    (!f.nicknames.is_empty()).then(|| f.nicknames[rng.index(f.nicknames.len())].clone())
}

/// `BattleRoyaleBotController.UpdateSkin` (`DEC/Justplay/Bots/BattleRoyaleBotController.cs:166-172`, master only,
/// sent to all by `ChangeSkinRemote`): a random entry of `_skinIdsOptions`, which `InitBot` (`:83`) takes from
/// the scene's `BotSkins[index]`. `BotsManager.InitializeBot` (`BotsManager.cs:135-147`) would first replace it
/// with the champion's skins (25 % `_championSkinChance`, `RandomExtensions.Probability`) or its default skin, but
/// only when `ChampionProductDataFactory.TryGetProduct` finds the pool's champion: the products come from
/// remote config (`FirebaseChampionsData.Products`, `ChampionProductDataFactory.cs:12-24`), not on disk, so the
/// scene's skins stay, as in a client without it. `None` (the prefab's skin): no skins listed, or a scene
/// without a graph, whose `InitBot` throws before `:83` (see [`init_bot`]).
pub fn skin(f: &BotsFile, w: &World, index: u32, rng: &mut Rng) -> Option<String> {
    let skins = &manager(f, w)?.bots.get(index as usize)?.skins;
    (w.cfg.map.bot_graph.is_some() && !skins.is_empty())
        .then(|| skins[rng.index(skins.len())].clone())
}

/// The weapon ids bot `index` starts with (`BotsManager.InitializeBot` / `BattleRoyaleBotController.InitBot`):
/// with `UsesLoadout` the loadout melee weapon and `WeaponPool[index % n]` of the first `_botsLoadoutData`
/// entry the room's power score reaches, else the scene's `BotWeaponsIds`.
pub fn weapons_of(m: &BotsManager, uses_loadout: bool, melee: &str, index: usize) -> Vec<String> {
    if uses_loadout {
        m.loadouts
            .iter()
            .find(|l| ROOM_POWER_SCORE >= l.min_power_score)
            .and_then(|l| (!l.weapons.is_empty()).then(|| &l.weapons[index % l.weapons.len()]))
            .map(|g| vec![melee.to_owned(), g.clone()])
            .unwrap_or_default()
    } else {
        m.bots
            .get(index)
            .map(|b| b.weapons.clone())
            .unwrap_or_default()
    }
}

/// `GetSyncedLevel(GetRoomAverageWeaponLevel(), _loadoutLevelMult, min, max)`: `Mathf.RoundToInt` rounds half to
/// even.
pub fn loadout_level(m: &BotsManager) -> i32 {
    let x = ROOM_WEAPON_LEVEL * m.loadout_level_mult;
    let r = x.round();
    let r = if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    };
    (r as i32).clamp(m.loadout_min_level, m.loadout_max_level)
}

/// Adds the weapons every bot of `w`'s scene can start with to the kit (after the loot ones), so their
/// indices are the same on the server and every client. Call once, at the end of `World::new`.
pub fn extend_kit(w: &mut World, data: &rusty1v1_data::DataPack) {
    if !w.cfg.mode.is_br_bots_mode {
        return;
    }
    let Some(m) = manager(&data.bots, w) else {
        return;
    };
    let ids: Vec<String> = (0..m.bots.len())
        .flat_map(|i| weapons_of(m, w.cfg.mode.uses_loadout, LOADOUT_MELEE, i))
        .collect();
    for id in ids {
        if w.cfg.kit.iter().any(|d| d.id == id) {
            continue;
        }
        if let Some(def) = data.weapons.by_id(&id) {
            w.cfg.kit.push(def.clone());
        }
    }
}

/// `BotsManager.CreateBot` + `InitializeBot` for BR bot `id`: it stands at `_spawnPoint[index]` and holds its
/// weapons (those in the kit, see [`extend_kit`]). A scene whose `BotsManager` has no graph (BR_Practice_City:
/// `_nodesGraph` is `{fileID: 0}`) throws in `BotWandering.InitPaths` before the weapons are set, so its bots
/// keep the mode's. Call after every reset of the bot's avatar (it joins; a match starts).
pub fn init_bot(w: &mut World, id: EntityId) {
    let Some(index) = br_index(w, id) else {
        return;
    };
    let Some(m) = manager(file(), w) else {
        return;
    };
    if let Some(&p) = m.spawn_points.get(index) {
        let a = &mut w.avatars[id as usize];
        (a.pos, a.spawn, a.vel, a.yaw) = (p, p, Vec3::ZERO, 0.0);
    }
    if w.cfg.map.bot_graph.is_none() {
        return;
    }
    let level = loadout_level(m);
    let (mode, kit) = (&w.cfg.mode, &w.cfg.kit);
    let weapons: Vec<WeaponState> = weapons_of(m, mode.uses_loadout, LOADOUT_MELEE, index)
        .iter()
        .filter_map(|wid| kit.iter().position(|d| &d.id == wid))
        .enumerate()
        .map(|(i, k)| {
            let mut s = WeaponState::new(
                k,
                &kit[k],
                mode.is_weapon_ammo_unlimited,
                mode.starting_weapon_ammo_percentage,
            );
            // `GetLoadoutSlot` sets the pool weapon's level; the melee weapon is level 1.
            if mode.uses_loadout && i > 0 {
                s.level = level;
            }
            s
        })
        .collect();
    if !weapons.is_empty() {
        let a = &mut w.avatars[id as usize];
        (a.weapons, a.slot) = (weapons, 0);
    }
}

/// The free ammo of `BotRunningAttack` / `BotStrafeAttack`: a BR bot whose held gun is out of ammo gets
/// `2 * MagazineSize` more (`WeaponModel.AddAmmo`, capped at `MaxAmmoCapacity - magazine`). Run at the end of
/// every step.
pub fn after_step(w: &mut World) {
    for b in &w.bots {
        if !matches!(b.kind, crate::bot::BotKind::Br { .. }) {
            continue;
        }
        let a = &mut w.avatars[b.id as usize];
        let Some(s) = a.weapons.get_mut(a.slot as usize) else {
            continue;
        };
        let def = &w.cfg.kit[s.def];
        let ammo = &crate::combat::level(def).ammo;
        if a.alive && def.uses_ammo && s.magazine <= 0 && s.reserve <= 0 {
            s.reserve = (2 * ammo.magazine_size).min(ammo.max_ammo_capacity - s.magazine);
        }
    }
}

fn br_index(w: &World, id: EntityId) -> Option<usize> {
    w.bots
        .iter()
        .find(|b| b.id == id)
        .and_then(|b| match b.kind {
            crate::bot::BotKind::Br { index } => Some(index as usize),
            _ => None,
        })
}

/// The brain of the BR bot with this `BotsManager` index.
pub fn brain(index: u32, seed: u64) -> Box<dyn Brain> {
    Box::new(BrBot::new(index, seed))
}

/// `BotState` with each state's own memory.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Before `InitBot` ran (the first think), or for good when it threw (no graph).
    Uninitialized,
    WaitingPlatform(Platform),
    Landing {
        next_check: f64,
        reached: bool,
    },
    Wandering {
        check: f32,
        attack_at: Option<f64>,
    },
    Attacking {
        check: f32,
        sub: Attack,
    },
}

/// `BotWaitingPlatform.EmoteOnRandomPlayer`.
#[derive(Debug, Clone, PartialEq)]
pub struct Platform {
    started: bool,
    stopped: bool,
    target: Option<EntityId>,
    /// While waiting at a target: when to pick the next.
    until: Option<f64>,
    distance: f32,
}

/// `BotAttackingState`.
#[derive(Debug, Clone, PartialEq)]
pub enum Attack {
    Running { next: f64 },
    Strafe { start: f64 },
}

/// What `BotMovement` moves or turns toward: a point, or a player as it moves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goal {
    At(Vec3),
    Player(EntityId),
}

#[derive(Debug, Clone, Default)]
struct Movement {
    to: Option<Goal>,
    sprint: bool,
    speed: f32,
    look: Option<Goal>,
}

pub struct BrBot {
    index: usize,
    rng: Rng,
    data: &'static BotsFile,
    diff: BotDifficulty,
    pub state: State,
    pub target: Option<EntityId>,
    mv: Movement,
    /// The loop of points `BotWandering` walks (`_nodes`), its current one and the zone route's length.
    pub nodes: Vec<Vec3>,
    pub cur: usize,
    pub intermediate: usize,
    since_node: f32,
    landing: Vec3,
    strafe_offset: f32,
    // `BotStrafeAttack`.
    strafe: [Vec3; STRAFE_NODES],
    strafe_cur: usize,
    final_node_at: f64,
    last_node_at: f64,
    // `BotObstacleHandler` (from the dive on).
    obstacles: bool,
    next_obstacle: f64,
    last_pos: Vec3,
    travelled: f32,
    mobility_time: f64,
    last_shot: f64,
    shrinking: bool,
    /// `AsyncHelper.WaitAndExecute(.., ShowRandomEmote)`: when the pending emote starts (Task 13).
    emote_at: Option<f64>,
    // This think's actions.
    fire: bool,
    jump: bool,
    equip: Option<u8>,
    emote: Option<u16>,
    stop_emote: bool,
}

impl BrBot {
    pub fn new(index: u32, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        // `BotRunningAttack.Awake`.
        let strafe_offset = rng.range(STRAFE_START_OFFSET);
        Self {
            index: index as usize,
            rng,
            data: file(),
            diff: BotDifficulty::default(),
            state: State::Uninitialized,
            target: None,
            mv: Movement::default(),
            nodes: Vec::new(),
            cur: 0,
            intermediate: 0,
            since_node: 0.0,
            landing: Vec3::ZERO,
            strafe_offset,
            strafe: [Vec3::ZERO; STRAFE_NODES],
            strafe_cur: 0,
            final_node_at: 0.0,
            last_node_at: 0.0,
            obstacles: false,
            next_obstacle: 0.0,
            last_pos: Vec3::ZERO,
            travelled: 0.0,
            mobility_time: 0.0,
            last_shot: f64::NEG_INFINITY,
            shrinking: false,
            emote_at: None,
            fire: false,
            jump: false,
            equip: None,
            emote: None,
            stop_emote: false,
        }
    }

    fn range(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + self.rng.next_f32() * (hi - lo)
    }

    /// `BattleRoyaleBotController.InitBot`; `false` when it throws (the scene has no graph).
    fn init(&mut self, w: &World, me: EntityId) -> bool {
        self.diff = difficulty(self.data, w);
        let Some(first) = manager(self.data, w)
            .and_then(|m| m.bots.get(self.index))
            .and_then(|b| b.paths.first())
            .cloned()
        else {
            return false;
        };
        let Some(nav) = crate::bot::Nav::of(w) else {
            return false;
        };
        // `BotWandering.InitPaths` (`_usingPredefinedPaths` 0) and `BotLanding.LandingTransform`.
        self.landing = first.first().copied().unwrap_or(w.avatars[me as usize].pos);
        self.nodes = loop_through(&nav, &first);
        true
    }

    fn set_state(&mut self, w: &World, me: EntityId, s: State) {
        // `ExitState`.
        match &self.state {
            State::WaitingPlatform(_) => self.stop_emote = true,
            State::Wandering { .. } => self.stop(),
            State::Attacking { .. } => {
                self.target = None;
                self.equip_kind(w, me, false);
            }
            _ => {}
        }
        self.state = s;
        // `EnterState`.
        match &mut self.state {
            State::Landing { .. } => {
                let l = self.landing;
                self.move_to(Goal::At(l), false, 1.0, true);
            }
            State::Wandering { .. } => {
                self.cur = 0;
                self.stop();
            }
            State::Attacking { .. } => {
                if self.target.is_none() {
                    self.target = viable_target(w, me, &self.diff);
                }
                self.set_attack(w, true);
            }
            _ => {}
        }
    }

    fn set_attack(&mut self, w: &World, running: bool) {
        let now = now(w);
        let sub = if running {
            Attack::Running { next: now }
        } else {
            let d = self.range(STRAFE_START_DELAY) as f64;
            Attack::Strafe { start: now + d }
        };
        // A sub-state change keeps `BotAttacking`'s timer; entering checks at once (`float.MaxValue`).
        let check = match self.state {
            State::Attacking { check, .. } => check,
            _ => f32::MAX,
        };
        self.state = State::Attacking { check, sub };
    }

    // --- BotMovement ---------------------------------------------------------------------------

    fn move_to(&mut self, to: Goal, sprint: bool, speed: f32, rotate: bool) {
        self.mv.to = Some(to);
        (self.mv.sprint, self.mv.speed) = (sprint, speed);
        if rotate {
            self.mv.look = Some(to);
        }
    }

    fn stop_moving(&mut self) {
        self.mv.to = None;
    }

    fn stop(&mut self) {
        self.mv.to = None;
        self.mv.look = None;
    }

    fn goal(w: &World, g: Goal) -> Option<Vec3> {
        match g {
            Goal::At(p) => Some(p),
            Goal::Player(p) => w.avatar(p).map(|a| a.pos),
        }
    }

    /// Selects the pickaxe (`melee`) or the shooting weapon (the first non-melee starting weapon).
    fn equip_kind(&mut self, w: &World, me: EntityId, gun: bool) {
        if let Some(s) = weapon_slot(w, me, gun) {
            if w.avatars[me as usize].slot != s {
                self.equip = Some(s);
            }
        }
    }

    fn fire_now(&mut self) {
        self.fire = true;
    }

    // --- States --------------------------------------------------------------------------------

    fn platform(&mut self, w: &World, me: EntityId, mut p: Platform) {
        let now = now(w);
        let started = w.game.as_ref().is_some_and(|g| {
            matches!(
                g.phase,
                Phase::InProgress { .. } | Phase::Ending { .. } | Phase::Ended
            )
        });
        // `OnGameStarted` → `StopBehaviour`; the loop ends at the target (`OnReachedTarget`: `StopPlayer`).
        if started && !p.stopped {
            p.stopped = true;
            self.stop();
            self.stop_emote = true;
        }
        // `OurPlayerSpawned`: a human of the room is in (inferred: the master's own player).
        if !p.started
            && !p.stopped
            && w.avatars
                .iter()
                .any(|a| a.kind == AvatarKind::Human && !w.bots.iter().any(|b| b.id == a.id))
        {
            p.started = true;
            p.distance = EMOTE_DISTANCE;
            p.target = self.random_player(w, me);
        }
        if p.started && !p.stopped {
            if let Some(until) = p.until {
                if now >= until {
                    // Next cycle: twice the distance, another player, the emote stopped.
                    p.until = None;
                    p.distance *= 2.0;
                    p.target = self.random_player(w, me);
                    self.stop_emote = true;
                }
            } else if let Some(t) = p.target {
                let (a, b) = (w.avatars[me as usize].pos, w.avatars[t as usize].pos);
                if flat(a).distance(flat(b)) > p.distance {
                    self.move_to(Goal::Player(t), false, 1.0, true);
                } else {
                    // `OnReachedTarget`: stop, emote after 0.1-1.5 s, wait 3-5 s (that order of draws).
                    self.stop();
                    self.emote_at = Some(now + self.range(EMOTE_DELAY) as f64);
                    let wait = self.range(EMOTE_TARGET_DELAY) as f64;
                    p.until = Some(now + wait);
                }
            }
        }
        // `DiveStateChanged(true)`: falling through the `DiveStateTrigger` after the start.
        if started && diving(w, me) {
            self.obstacles = true;
            self.set_state(
                w,
                me,
                State::Landing {
                    next_check: now,
                    reached: false,
                },
            );
            return;
        }
        self.state = State::WaitingPlatform(p);
    }

    fn landing_state(&mut self, w: &World, me: EntityId, mut next_check: f64, mut reached: bool) {
        let a = &w.avatars[me as usize];
        // `DiveStateChanged(false)`: on the ground again (`groundDistance <= _fallStopDistance`); a body at rest
        // that the sim's ground check does not count (a ledge) has landed too (inferred).
        if a.grounded || a.vel.length_squared() < 1e-6 {
            self.set_state(
                w,
                me,
                State::Wandering {
                    check: 0.0,
                    attack_at: None,
                },
            );
            return;
        }
        let now = now(w);
        if !reached && now >= next_check {
            next_check = now + LANDING_CHECK;
            if flat(self.landing).distance(flat(a.pos)) < LANDING_REACHED {
                self.stop();
                reached = true;
            }
        }
        self.state = State::Landing {
            next_check,
            reached,
        };
    }

    fn wandering(&mut self, w: &World, me: EntityId, mut check: f32, attack_at: Option<f64>) {
        let dt = w.cfg.dt;
        // `StartAttackingAfterTime` (shoot back).
        if attack_at.is_some_and(|t| now(w) >= t) {
            self.set_state(
                w,
                me,
                State::Attacking {
                    check: f32::MAX,
                    sub: Attack::Running { next: 0.0 },
                },
            );
            return;
        }
        if check > WANDER_CHECK {
            check = 0.0;
            if viable_target(w, me, &self.diff).is_some() {
                self.set_state(
                    w,
                    me,
                    State::Attacking {
                        check: f32::MAX,
                        sub: Attack::Running { next: 0.0 },
                    },
                );
                return;
            }
        } else {
            check += dt;
        }
        self.state = State::Wandering { check, attack_at };
        if self.nodes.is_empty() {
            return;
        }
        // `NavigateToNode` / `CalculateTargetNode`.
        self.since_node += dt;
        let pos = w.avatars[me as usize].pos;
        if flat(pos).distance(flat(self.nodes[self.cur])) < NODE_REACHED {
            self.cur = (self.cur + 1) % self.nodes.len();
            self.since_node = 0.0;
        }
        let target = self.nodes[self.cur];
        if self.cur + 1 >= self.intermediate && self.intermediate > 0 {
            self.nodes.drain(..self.intermediate.min(self.nodes.len()));
            (self.cur, self.intermediate) = (0, 0);
        }
        if self.since_node <= NODE_PAUSE {
            self.stop();
        } else if self.mv.to != Some(Goal::At(target)) {
            self.move_to(Goal::At(target), true, WANDER_SPEED, true);
        }
    }

    fn attacking(&mut self, w: &World, me: EntityId, mut check: f32, sub: Attack) {
        let dt = w.cfg.dt;
        // `CheckBotTargetChanged` (`PlayersManager.PlayerDied` / `PlayerLeftRoom` of the target).
        if let Some(t) = self.target {
            if !w.avatars[t as usize].alive {
                match viable_target(w, me, &self.diff) {
                    Some(n) => self.target = Some(n),
                    None => {
                        self.set_state(
                            w,
                            me,
                            State::Wandering {
                                check: 0.0,
                                attack_at: None,
                            },
                        );
                        return;
                    }
                }
            }
        }
        // `BotAttacking.Update` / `CheckStateChange`.
        if check > ATTACK_CHECK {
            let lost = self.target.is_none_or(|t| {
                let (a, b) = (&w.avatars[me as usize], &w.avatars[t as usize]);
                !b.alive
                    || !crate::abilities::mobility::targettable(w, t)
                    || a.pos.distance_squared(b.pos) > self.diff.target_loss_distance.powi(2)
            });
            if lost {
                self.set_state(
                    w,
                    me,
                    State::Wandering {
                        check: 0.0,
                        attack_at: None,
                    },
                );
                return;
            }
            check = 0.0;
        } else {
            check += dt;
        }
        self.state = State::Attacking {
            check,
            sub: sub.clone(),
        };
        let Some(t) = self.target else {
            return;
        };
        match sub {
            Attack::Running { next } => self.running(w, me, t, next),
            Attack::Strafe { start } => self.strafing(w, me, t, start),
        }
    }

    /// `BotRunningAttack.HandleRunningAttack`, one pass every 0.33 s.
    fn running(&mut self, w: &World, me: EntityId, t: EntityId, next: f64) {
        let now = now(w);
        if now < next {
            return;
        }
        if let State::Attacking { sub, .. } = &mut self.state {
            *sub = Attack::Running {
                next: now + RUN_CYCLE,
            };
        }
        let (a, b) = (&w.avatars[me as usize], &w.avatars[t as usize]);
        let distance = a.pos.distance(b.pos);
        let target_gun = has_gun(w, t);
        let radius = if target_gun {
            self.diff.shooting_start_distance
        } else {
            MELEE_ATTACK_DISTANCE
        };
        // `CheckStateChange`: close enough to an armed target → strafe.
        if target_gun {
            let base = if has_gun(w, me) {
                self.diff.min_shooting_distance
            } else {
                1.0
            };
            if flat(b.pos).distance(flat(a.pos)) <= base + self.strafe_offset {
                self.stop_moving();
                self.set_attack(w, false);
                return;
            }
        }
        if distance > radius {
            // `HandleOutsideShootingRadius`: rush with the pickaxe.
            self.equip_kind(w, me, false);
            self.move_to(Goal::Player(t), true, self.diff.rushing_target_speed, true);
        } else {
            // `HandleInsideShootingRadius`.
            self.move_to(
                Goal::Player(t),
                false,
                self.diff.shooting_player_speed,
                true,
            );
            if !holds(w, me, true) && target_gun {
                self.equip_kind(w, me, true);
            } else {
                self.fire_now();
            }
        }
    }

    /// `BotStrafeAttack.HandleStrafeAttack`, every 0.05 s after the start delay.
    fn strafing(&mut self, w: &World, me: EntityId, t: EntityId, start: f64) {
        let now = now(w);
        if now < start {
            return;
        }
        let (a, b) = (&w.avatars[me as usize], &w.avatars[t as usize]);
        if flat(b.pos).distance(flat(a.pos)) > self.diff.exit_strafe_distance {
            self.set_attack(w, true);
            return;
        }
        self.move_through_nodes(w, me, t);
        if !holds(w, me, true) && has_gun(w, t) {
            self.equip_kind(w, me, true);
            return;
        }
        self.fire_now();
    }

    /// `BotStrafeAttack.MoveThroughNodes`.
    fn move_through_nodes(&mut self, w: &World, me: EntityId, t: EntityId) {
        let now = now(w);
        let pause = self.range(STRAFE_PAUSE).max(0.0) as f64;
        if now - self.final_node_at <= pause {
            return;
        }
        let speed = self.range((self.diff.min_strafe_speed, self.diff.max_strafe_speed));
        if self.mv.to.is_none() {
            self.strafe_nodes(w, me, t);
            self.strafe_cur = 0;
            self.move_to(Goal::At(self.strafe[0]), false, speed, false);
            self.last_node_at = now;
        }
        let (me_xz, t_xz) = (
            flat(w.avatars[me as usize].pos),
            flat(w.avatars[t as usize].pos),
        );
        let to_node = flat(self.strafe[self.strafe_cur]).distance(me_xz);
        if to_node < STRAFE_NODE_REACHED
            || now - self.last_node_at > STRAFE_NODE_TIME
            || t_xz.distance(me_xz) < STRAFE_MIN_TARGET_DISTANCE
        {
            if self.strafe_cur >= STRAFE_NODES - 1 {
                self.stop_moving();
                self.final_node_at = now;
                return;
            }
            self.strafe_cur += 1;
            self.move_to(Goal::At(self.strafe[self.strafe_cur]), false, speed, false);
            self.last_node_at = now;
        }
        self.mv.look = Some(Goal::Player(t));
    }

    /// `BotStrafeAttack.GenerateStrafeMovementNodes`: five points on an arc around the target.
    fn strafe_nodes(&mut self, w: &World, me: EntityId, t: EntityId) {
        let base = if holds(w, me, true) {
            self.diff.min_shooting_distance
        } else {
            STRAFE_MELEE_DISTANCE
        };
        let r = self.range((STRAFE_RADIUS.0 * base, STRAFE_RADIUS.1 * base));
        let sign = if self.rng.index(2) == 0 { 1.0 } else { -1.0 };
        let angle = self.range(STRAFE_ANGLE);
        let (a, b) = (w.avatars[me as usize].pos, w.avatars[t as usize].pos);
        for i in 0..STRAFE_NODES {
            let ri = self.range((0.95, 1.05)) * r;
            let v = (a - b).normalize_or_zero() * ri;
            let deg = (i + 2) as f32 * sign * (angle / (STRAFE_NODES + 1) as f32);
            self.strafe[i] = b + Quat::from_rotation_y(deg.to_radians()) * v;
        }
    }

    // --- BotObstacleHandler, zone paths, output ------------------------------------------------

    fn obstacle_handler(&mut self, w: &World, me: EntityId) {
        let now = now(w);
        if !self.obstacles || now < self.next_obstacle {
            return;
        }
        if self.next_obstacle == 0.0 {
            // `OnEnable`.
            self.last_pos = w.avatars[me as usize].pos;
        }
        self.next_obstacle = now + OBSTACLE_CYCLE;
        let a = &w.avatars[me as usize];
        // `OverlapSphere(MeleeHitOrigin, 1.45, BuildingsLayerMask)`: swing at a build in reach.
        let origin = a.melee_origin(&w.cfg);
        let mut near = w
            .shapes_near(origin, PICKAXE_REACH)
            .filter(|p| w.pieces.contains_key(&p.0));
        let near = near.any(|(_, s)| {
            s.solids
                .iter()
                .any(|p| p.solid.sphere_contact(origin, PICKAXE_REACH).is_some())
        });
        if near {
            self.fire_now();
        }
        // `HandleBotMobility`: jump when it moved under 0.4 m in 0.5 s while it has somewhere to go.
        if self.mv.to.is_none() {
            (self.travelled, self.mobility_time) = (0.0, 0.0);
            return;
        }
        self.travelled += a.pos.distance(self.last_pos);
        self.mobility_time += OBSTACLE_CYCLE;
        self.last_pos = a.pos;
        if self.mobility_time >= MOBILITY_TIME {
            if self.travelled < MIN_MOBILE_DISTANCE {
                self.jump = true;
            }
            (self.travelled, self.mobility_time) = (0.0, 0.0);
        }
    }

    /// `ZoneCircle.StartedShrinking` → `BotWandering.TrySetNextNodesPath`: a new loop inside the next circle,
    /// reached by the route from the bot's nearest node.
    fn zone_path(&mut self, w: &World, me: EntityId) {
        let Some(z) = &w.zone else {
            return;
        };
        let shrinking = z.stage == crate::zone::Stage::Shrinking;
        let started = shrinking && !self.shrinking;
        self.shrinking = shrinking;
        let (Some(nav), Some(def), true) = (crate::bot::Nav::of(w), &w.cfg.map.zone, started)
        else {
            return;
        };
        self.cur = 0;
        // `NextTargetLocationCalculated(NextTargetCenter, NextRadius)` (inferred: the radius in metres).
        let (center, radius) = (z.to_center, z.radius * def.collider_radius);
        let ratio = self.range((0.0, 0.5));
        let off = self.range((0.0, 0.5)) * radius;
        let dir = Quat::from_rotation_y((self.rng.index(360) as f32).to_radians()) * Vec3::NEG_Z;
        let c = center + dir * off;
        let spread = (1.0 - ratio) * radius;
        let points: Vec<Vec3> = (0..ZONE_PATH_NODES)
            .map(|i| {
                let d = self.range((0.0, 0.5)) * spread;
                let deg = 360.0 / ZONE_PATH_NODES as f32 * i as f32;
                c + Quat::from_rotation_y(deg.to_radians()) * Vec3::NEG_Z * d
            })
            .collect();
        let mut nodes = loop_through(&nav, &points);
        let route = closest(&nav, w.avatars[me as usize].pos, &[])
            .zip(nodes.first().and_then(|&p| closest(&nav, p, &[])))
            .map(|(a, b)| path(&nav, a, b))
            .unwrap_or_default();
        self.intermediate = route.len();
        nodes.extend(route.iter().map(|&n| nav.pos(n)));
        self.nodes = nodes;
    }

    /// The command this think ends with: `BotMovement.FixedUpdate` plus the actions taken.
    fn output(&mut self, w: &World, me: EntityId) -> PlayerInput {
        let a = &w.avatars[me as usize];
        let mut yaw = a.yaw;
        if let Some(p) = self.mv.look.and_then(|g| Self::goal(w, g)) {
            let d = p - a.pos;
            if d.x * d.x + d.z * d.z > 1e-8 {
                let want = crate::math::atan2(-d.x, -d.z);
                let diff = wrap(want - yaw);
                yaw = wrap(yaw + diff * (ROTATION_SPEED * w.cfg.dt).min(1.0));
            }
        }
        let (mut move_x, mut move_y) = (0.0, 0.0);
        if let Some(p) = self.mv.to.and_then(|g| Self::goal(w, g)) {
            let d = p - a.pos;
            let (s, c) = crate::math::sin_cos(yaw);
            let (fwd, right) = (Vec2::new(-s, -c), Vec2::new(c, -s));
            let flat = round_bodies(w, me, Vec2::new(d.x, d.z));
            let local = Vec2::new(flat.dot(right), flat.dot(fwd)).normalize_or_zero();
            // `Sprint(false)` runs (`vThirdPersonAnimator`: tier 1 instead of 1.5); the port always sprints, so
            // a run is the same input scaled by run / sprint speed.
            let m = &w.cfg.player.movement;
            let k = if self.mv.sprint {
                1.0
            } else {
                m.strafe_running_speed / m.strafe_sprint_speed
            };
            (move_x, move_y) = (local.x * self.mv.speed * k, local.y * self.mv.speed * k);
        }
        let mut pitch = 0.0;
        let held = a.weapons.get(a.slot as usize).map(|s| &w.cfg.kit[s.def]);
        let mut fire = false;
        if self.fire {
            // `TryFireWeapon(isFirstClick: true)`: a fresh press for guns that need one.
            fire = held.is_some_and(|d| d.can_hold_to_fire) || !a.fire_held;
            if fire {
                let point = self.aim_point(w, me);
                if let Some((y, p)) = w.look_to(me, point) {
                    (yaw, pitch) = (y, p);
                }
            }
        }
        let input = PlayerInput {
            player: me,
            move_x,
            move_y,
            yaw,
            pitch,
            jump: self.jump,
            fire,
            slot: self.equip,
            emote: self.emote,
            stop_emote: self.stop_emote,
            ..PlayerInput::default()
        };
        (self.fire, self.jump, self.equip) = (false, false, None);
        (self.emote, self.stop_emote) = (None, false);
        input
    }

    /// `BotUtils.GetAimPoint`.
    fn aim_point(&mut self, w: &World, me: EntityId) -> Vec3 {
        let a = &w.avatars[me as usize];
        let center = a.pos + Vec3::Y * CENTER;
        let target = self
            .target
            .filter(|_| matches!(self.state, State::Attacking { .. }))
            .and_then(|t| w.avatar(t));
        let Some(t) = target else {
            let (s, c) = crate::math::sin_cos(a.yaw);
            return center + Vec3::new(-s, 0.0, -c) * AIM_AHEAD;
        };
        let bot = w.bots.iter().any(|b| b.id == t.id);
        let hitscan = a
            .weapons
            .get(a.slot as usize)
            .is_some_and(|s| w.cfg.kit[s.def].attack_type == AttackType::Hitscan);
        let (_, off) = aim_roll(&mut self.rng, &self.diff, hitscan, bot);
        aim_offset(
            center,
            t.pos + Vec3::Y * if t.crouched { HIP } else { CENTER },
            off,
        )
    }
}

/// The roll of `BotUtils.GetAimPoint`: hit with `ShootingHitChance` (hitscan) or `MeleeHitChance` (anything
/// else), times 3 against a bot; the offset from the target's centre (`MathUtils.GetRandomVector3`).
pub fn aim_roll(rng: &mut Rng, d: &BotDifficulty, hitscan: bool, bot: bool) -> (bool, Vec3) {
    let chance = if hitscan {
        d.shooting_hit_chance
    } else {
        d.melee_hit_chance
    };
    let hit = rng.next_f32() < chance * if bot { BOT_HIT_MULTIPLIER } else { 1.0 };
    let v = |rng: &mut Rng| {
        if hit {
            return rng.range(HIT_SPREAD);
        }
        let s = if rng.index(2) == 0 { 1.0 } else { -1.0 };
        s * (MISS_SPREAD.0 + rng.next_f32() * (MISS_SPREAD.1 - MISS_SPREAD.0))
    };
    (hit, Vec3::new(v(rng), v(rng), v(rng)))
}

/// `GetAimPointInternal`: `off.x` along the screen's right, `off.y` along its up, as seen from `from`.
pub fn aim_offset(from: Vec3, at: Vec3, off: Vec3) -> Vec3 {
    let rhs = at - from;
    let right = rhs.normalize_or_zero().cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(rhs).normalize_or_zero();
    at + right * off.x + up * off.y
}

impl Brain for BrBot {
    fn think(&mut self, w: &World, me: EntityId) -> PlayerInput {
        let Some(a) = w.avatar(me) else {
            return PlayerInput::default();
        };
        // `OnPlayerDied` → `DisableBot`.
        if !a.alive {
            self.stop();
            return PlayerInput {
                player: me,
                yaw: a.yaw,
                ..PlayerInput::default()
            };
        }
        // Downed (`br.rs`): `BotRunningAttack.HandleRunningAttack` only waits while `IsDowned`
        // (`DEC/Justplay/Bots/BotRunningAttack.cs:79-83`); the other states stand still too **(inferred)**. The
        // bot code neither revives nor singles out downed players: a revive is `PlayerRevive`'s own (a teammate
        // standing still by it), and a downed enemy stays a target like any other.
        if a.downed.is_some() {
            return PlayerInput {
                player: me,
                yaw: a.yaw,
                pitch: a.pitch,
                ..PlayerInput::default()
            };
        }
        if self.state == State::Uninitialized {
            if !self.init(w, me) {
                return crate::bot::Idle.think(w, me);
            }
            self.state = State::WaitingPlatform(Platform {
                started: false,
                stopped: false,
                target: None,
                until: None,
                distance: EMOTE_DISTANCE,
            });
        }
        self.zone_path(w, me);
        match self.state.clone() {
            State::Uninitialized => {}
            State::WaitingPlatform(p) => self.platform(w, me, p),
            State::Landing {
                next_check,
                reached,
            } => self.landing_state(w, me, next_check, reached),
            State::Wandering { check, attack_at } => self.wandering(w, me, check, attack_at),
            State::Attacking { check, sub } => self.attacking(w, me, check, sub),
        }
        self.obstacle_handler(w, me);
        // `ShowRandomEmote` (`BotWaitingPlatform.cs:152-156`): one of the bot's `BotEmotes`, whatever the
        // state is by then (the delayed call is not cancelled); `isBot` sends no user id.
        if self.emote_at.is_some_and(|t| now(w) >= t) {
            self.emote_at = None;
            let ids = manager(self.data, w)
                .and_then(|m| m.bots.get(self.index))
                .map(|b| b.emotes.clone())
                .unwrap_or_default();
            if !ids.is_empty() {
                let id = &ids[self.rng.index(ids.len())];
                self.emote = w
                    .cfg
                    .emotes
                    .iter()
                    .position(|e| e.id == *id)
                    .map(|i| i as u16);
            }
        }
        self.output(w, me)
    }

    /// `BotWandering.OnPlayerDamaged` (subscribed while wandering): someone within view distance hurt a player
    /// (any player: the original does not check who was hit) → with `ChanceToShootBackAtOpponent` it targets
    /// them and attacks 0.6 s later.
    fn hear(&mut self, w: &World, me: EntityId, events: &[SimEvent]) {
        let State::Wandering { check, .. } = self.state else {
            return;
        };
        let now = now(w);
        for e in events {
            let SimEvent::Damaged {
                attacker: Some(by), ..
            } = e
            else {
                continue;
            };
            let (Some(a), Some(b)) = (w.avatar(me), w.avatar(*by)) else {
                continue;
            };
            if *by == me
                || b.kind != AvatarKind::Human
                || now - self.last_shot <= SHOOT_BACK_INTERVAL
            {
                continue;
            }
            self.last_shot = now;
            if b.pos.distance(a.pos) <= self.diff.max_view_distance
                && self.rng.next_f32() <= self.diff.chance_to_shoot_back_at_opponent
            {
                self.target = Some(*by);
                self.state = State::Wandering {
                    check,
                    attack_at: Some(now + SHOOT_BACK_DELAY),
                };
                return;
            }
        }
    }
}

// --- BotUtils ----------------------------------------------------------------------------------

fn now(w: &World) -> f64 {
    w.tick as f64 * w.cfg.dt as f64
}

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(t) - std::f32::consts::PI
}

/// In the `DiveStateTrigger` box after the start, off the ground (`SetDiveState(true)`); a map without the
/// trigger: off the ground (inferred).
fn diving(w: &World, me: EntityId) -> bool {
    let a = &w.avatars[me as usize];
    if a.grounded {
        return false;
    }
    let mut triggers = w
        .cfg
        .map
        .colliders
        .iter()
        .filter(|c| c.is_trigger && c.path == "DiveStateTrigger")
        .peekable();
    triggers.peek().is_none()
        || triggers.any(|c| {
            let l = c.rotation.inverse() * (a.pos - c.center);
            l.abs().cmple(c.half_extents).all()
        })
}

/// `WeaponsController.HasShootingWeaponAvailable`: a hitscan weapon that is not out of ammo.
pub fn has_gun(w: &World, id: EntityId) -> bool {
    let unlimited = w.cfg.mode.is_weapon_ammo_unlimited;
    w.avatars[id as usize].weapons.iter().any(|s| {
        let d = &w.cfg.kit[s.def];
        d.attack_type == AttackType::Hitscan
            && (!d.uses_ammo || unlimited || s.magazine > 0 || s.reserve > 0)
    })
}

/// The slot of the bot's pickaxe (`BotPickaxeID`: its last melee weapon) or shooting weapon
/// (`_botShootingWeaponID`: its first weapon that is not melee).
fn weapon_slot(w: &World, me: EntityId, gun: bool) -> Option<u8> {
    let ws = &w.avatars[me as usize].weapons;
    let melee = |s: &WeaponState| w.cfg.kit[s.def].attack_type == AttackType::Melee;
    if gun {
        ws.iter().position(|s| !melee(s))
    } else {
        ws.iter().rposition(melee)
    }
    .map(|i| i as u8)
}

fn holds(w: &World, me: EntityId, gun: bool) -> bool {
    weapon_slot(w, me, gun) == Some(w.avatars[me as usize].slot)
}

/// `BotUtils.TryGetClosestViablePlayer`: the nearest living player of another team (or of none) closer than
/// `TargetDetectionDistance` and in view (`IsPlayerInFieldOfView` with buildings). Not ported: "already the
/// target of 2 other bots" (other brains' targets are not in the world).
pub fn viable_target(w: &World, me: EntityId, d: &BotDifficulty) -> Option<EntityId> {
    let a = w.avatar(me)?;
    let team = |p: EntityId| w.game.as_ref().and_then(|g| g.team_of(p));
    w.avatars
        .iter()
        .filter(|b| b.id != me && b.alive && b.kind == AvatarKind::Human)
        // `IsTargettable`: off while invisible or in Bat Swarm (`SetTargettableState`, Task 16).
        .filter(|b| crate::abilities::mobility::targettable(w, b.id))
        .filter(|b| a.pos.distance(b.pos) < d.target_detection_distance)
        .filter(|b| team(me).is_none() || team(b.id) != team(me))
        .filter(|b| in_view(w, me, b.id, d))
        .min_by(|x, y| a.pos.distance(x.pos).total_cmp(&a.pos.distance(y.pos)))
        .map(|b| b.id)
}

/// `BotUtils.IsPlayerInFieldOfView`: within `MaxViewDistance` (feet to feet), inside half the horizontal angle
/// around the body's forward and half the vertical one, and no solid between the two centres.
pub fn in_view(w: &World, me: EntityId, other: EntityId, d: &BotDifficulty) -> bool {
    let (Some(a), Some(b)) = (w.avatar(me), w.avatar(other)) else {
        return false;
    };
    if b.pos.distance(a.pos) > d.max_view_distance {
        return false;
    }
    let (from, to) = (a.pos + Vec3::Y * CENTER, b.pos + Vec3::Y * CENTER);
    let full = to - from;
    let level = Vec3::new(to.x, from.y, to.z) - from;
    let (s, c) = crate::math::sin_cos(a.yaw);
    let fwd = Vec3::new(-s, 0.0, -c);
    let h = level.angle_between(fwd).to_degrees();
    let v = level.angle_between(full).to_degrees();
    let (h, v) = (
        if h.is_nan() { 0.0 } else { h },
        if v.is_nan() { 0.0 } else { v },
    );
    h <= d.horizontal_field_of_view / 2.0
        && v <= d.vertical_field_of_view / 2.0
        && crate::bot::line_of_sight(w, from, to)
}

/// `Graph.GetShortestPath`: an unreachable end gives just the end (the original's Dijkstra pops it last).
fn path(nav: &crate::bot::Nav, from: u32, to: u32) -> Vec<u32> {
    nav.path(from, to).unwrap_or_else(|| vec![to])
}

/// `BotUtils.GetNodeClosestToPosition`: by flat distance, skipping `ignore`.
fn closest(nav: &crate::bot::Nav, p: Vec3, ignore: &[u32]) -> Option<u32> {
    (0..nav.graph.nodes.len() as u32)
        .filter(|n| !ignore.contains(n))
        .min_by(|&a, &b| {
            flat(nav.pos(a))
                .distance_squared(flat(p))
                .total_cmp(&flat(nav.pos(b)).distance_squared(flat(p)))
        })
}

/// `BotUtils.GetGraphNodesFromRandomNodes`: the graph nodes nearest the points (distinct; a second pass
/// without the first's when only one), joined in a loop by shortest paths.
pub fn loop_through(nav: &crate::bot::Nav, points: &[Vec3]) -> Vec<Vec3> {
    let mut list: Vec<u32> = Vec::new();
    let add = |list: &mut Vec<u32>, ignore: &[u32]| {
        for &p in points {
            if let Some(n) = closest(nav, p, ignore) {
                if !list.contains(&n) {
                    list.push(n);
                }
            }
        }
    };
    add(&mut list, &[]);
    if list.len() == 1 {
        let first = list.clone();
        add(&mut list, &first);
    }
    let mut out = Vec::new();
    for i in 0..list.len() {
        let mut p = path(nav, list[i], list[(i + 1) % list.len()]);
        p.pop();
        out.extend(p.into_iter().map(|n| nav.pos(n)));
    }
    out
}

impl BrBot {
    fn random_player(&mut self, w: &World, me: EntityId) -> Option<EntityId> {
        let others: Vec<EntityId> = w
            .avatars
            .iter()
            .filter(|a| a.id != me && a.kind == AvatarKind::Human)
            .map(|a| a.id)
            .collect();
        (!others.is_empty()).then(|| others[self.rng.index(others.len())])
    }
}

/// The walk `to` (flat, towards the goal) turned 45° away from the nearest living body standing in the way: within
/// 1.2 m ahead, its centre under 0.7 m (two body radii and a margin) off the line, the goal beyond it. **(inferred)**
/// The original's bots have no avoidance (no `NavMeshAgent`; `BotMovement` pushes straight at the next point and
/// `HandleBotMobility` only jumps when stuck), but its physics slides capsules round each other; ours meet a body
/// exactly head-on and would stop there, so the bot steps round it (players block each other since Task 18).
fn round_bodies(w: &World, me: EntityId, to: Vec2) -> Vec2 {
    let a = &w.avatars[me as usize];
    let (dir, far) = (to.normalize_or_zero(), to.length());
    let ahead = |o: &crate::player::Avatar| {
        let rel = Vec2::new(o.pos.x - a.pos.x, o.pos.z - a.pos.z);
        let (along, side) = (rel.dot(dir), dir.perp_dot(rel));
        (o.id != me && o.alive && along > 0.0 && along < 1.2_f32.min(far) && side.abs() < 0.7)
            .then_some((along, side))
    };
    let Some((_, side)) = w
        .avatars
        .iter()
        .filter_map(ahead)
        .min_by(|x, y| x.0.total_cmp(&y.0))
    else {
        return to;
    };
    // `perp` is a quarter turn counter-clockwise; step to the side the body is not on (clockwise when dead ahead).
    let away = if side >= 0.0 { -dir.perp() } else { dir.perp() };
    (dir + away).normalize() * far
}
