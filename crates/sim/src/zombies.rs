//! Zombies: the waves (`ZombiesModeManager`), the win condition (`ZombiesWinCondition`) and the zombies'
//! brain (`BotController`); `docs/port/modes-zombies.md`, `docs/map/modes.md` §7.3, §9. Farm (the other half
//! of this family) needs nothing of its own here: it is a last-player-standing match with the zone.
//!
//! Numbers: `data/original/zombies.ron` (`EXP/Scenes/Maps/Zombies.unity` and the two zombie prefabs), embedded
//! so the world needs no extra table (the sim only sees its `World`).
//!
//! The state rides in [`World::zombies`] (`Some` in `WinConditionType::Zombies` modes only, so other modes hash
//! as before). Its timers are absolute ticks, so it changes only when a wave moves on (the snapshots send it
//! whole when it changes).
use std::path::Path;
use std::sync::OnceLock;

use glam::Vec3;
use rusty1v1_data::modes::WinConditionType;
use rusty1v1_data::zombies::{ZombieType, ZombiesFile};
use serde::{Deserialize, Serialize};

use crate::bot::{BotKind, Brain};
use crate::event::SimEvent;
use crate::game::{Outcome, Phase};
use crate::input::PlayerInput;
use crate::rng::Rng;
use crate::world::{ticks, EntityId, Hasher, World};

/// `data/original/zombies.ron`.
pub fn table() -> &'static ZombiesFile {
    static T: OnceLock<ZombiesFile> = OnceLock::new();
    T.get_or_init(|| {
        rusty1v1_data::io::from_ron(
            include_str!("../../../data/original/zombies.ron"),
            Path::new(rusty1v1_data::files::ZOMBIES),
        )
        .expect("data/original/zombies.ron parses")
    })
}

/// The prefab numbers of a zombie (`FastZombie` is the type that does not always walk).
pub fn zombie_type(fast: bool) -> &'static ZombieType {
    let t = &table().zombie_types;
    t.iter().find(|z| z.always_walk != fast).unwrap_or(&t[0])
}

/// Where the waves are.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Stage {
    /// Before `GameStarted`.
    Idle,
    /// `CallNextWaveRemote` → `Invoke("StartWave", _wavesBreakTime)`: the break until tick `until`.
    Break { until: u64 },
    /// `SpawnZombies` (`_isWaveRunning`): `left` is the coroutine's `leftTime` after the last spawn (f32, as
    /// the original counts), the next check at tick `next`.
    Spawning { left: f32, next: u64 },
    /// The wave is fully spawned: the next one is called once no zombie is alive (`CheckIsWaveEnded`).
    Clearing,
    /// The match is decided.
    Over,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `_currentWave`: -1 before the first `NextWave`, then the wave called last (from 0).
    pub wave: i32,
    pub stage: Stage,
    /// Zombies spawned so far (all waves).
    pub spawned: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            wave: -1,
            stage: Stage::Idle,
            spawned: 0,
        }
    }
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.wave as u64);
        let (tag, a, b) = match self.stage {
            Stage::Idle => (0, 0, 0),
            Stage::Break { until } => (1, until, 0),
            Stage::Spawning { left, next } => (2, next, u64::from(left.to_bits())),
            Stage::Clearing => (3, 0, 0),
            Stage::Over => (4, 0, 0),
        };
        h.u64(tag);
        h.u64(a);
        h.u64(b);
        h.u64(self.spawned.into());
    }

    /// The HUD's wave counter (`_waveCounter`, set by `StartWave` to `_currentWave + 1`): during a break it
    /// still shows the wave before. 0 before the first wave starts.
    pub fn counter(&self) -> u32 {
        let started = !matches!(self.stage, Stage::Break { .. } | Stage::Idle);
        (self.wave + i32::from(started)).max(0) as u32
    }

    /// Seconds left of the break (`_waveBreakCountDown`), if one runs.
    pub fn break_left(&self, tick: u64, dt: f32) -> Option<f32> {
        match self.stage {
            Stage::Break { until } => Some(until.saturating_sub(tick) as f32 * dt),
            _ => None,
        }
    }
}

/// This family's state for a new world: Zombies modes (`ZombiesModeManager.Awake`: `WinConditionType.Zombies`).
pub fn init(w: &World) -> Option<State> {
    (w.cfg.mode.win_condition_type == WinConditionType::Zombies && w.game.is_some())
        .then(State::default)
}

/// A match starts: the waves start over.
pub fn on_start(w: &mut World, _events: &mut Vec<SimEvent>) {
    if let Some(s) = &mut w.zombies {
        *s = State::default();
    }
}

/// Is `id` a zombie?
pub fn is_zombie(w: &World, id: EntityId) -> bool {
    w.bots
        .iter()
        .any(|b| b.id == id && matches!(b.kind, BotKind::Zombie { .. }))
}

/// `PlayersManager.PlayerControllers`: the living players that are not bots.
fn living_players(w: &World) -> impl Iterator<Item = EntityId> + '_ {
    let g = w.game.as_ref();
    g.into_iter()
        .flat_map(|g| g.players.iter().copied())
        .filter(move |&p| w.avatars[p as usize].alive && !w.bots.iter().any(|b| b.id == p))
}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let (Some(s), Some(g)) = (&w.zombies, &w.game) else {
        return;
    };
    let in_progress = matches!(g.phase, Phase::InProgress { .. });
    if !in_progress || s.stage == Stage::Over {
        return;
    }
    // `ZombiesWinCondition.OnPlayerDied` → `CheckForGameOver`: no living player left is a defeat (the
    // rewarded-ad revive popup is not offered: no ads).
    if living_players(w).next().is_none() {
        return end(w, Vec::new(), events);
    }
    let now = w.tick + 1;
    match s.stage {
        // `GameStarted` → `NextWave`.
        Stage::Idle => next_wave(w, events),
        Stage::Break { until } if now >= until => start_wave(w, events),
        Stage::Spawning { left, next } if now >= next => spawn_step(w, left, events),
        Stage::Clearing if zombies_alive(w) == 0 => next_wave(w, events),
        _ => {}
    }
}

/// `BotControllers.Count`.
pub fn zombies_alive(w: &World) -> usize {
    w.bots
        .iter()
        .filter(|b| matches!(b.kind, BotKind::Zombie { .. }) && w.avatars[b.id as usize].alive)
        .count()
}

/// `NextWave` → `CallNextWaveRemote(_currentWave + 1, now + _wavesBreakTime)`; `ZombiesWinCondition.
/// OnNextWaveCalled`: past the last wave the players win.
fn next_wave(w: &mut World, events: &mut Vec<SimEvent>) {
    let t = table();
    let until = w.tick + 1 + u64::from(ticks(t.waves_break_time, w.cfg.dt));
    let s = w.zombies.as_mut().expect("checked by after_step");
    s.wave += 1;
    s.stage = Stage::Break { until };
    events.push(SimEvent::ZombieWave {
        wave: s.wave as u32,
    });
    if s.wave as usize >= t.waves.len() {
        // `GetWinners`: every `PlayerInfo` (the players in the room, alive or not).
        let g = w.game.as_ref().expect("checked by after_step");
        let mut winners: Vec<EntityId> = g
            .players
            .iter()
            .chain(&g.left)
            .copied()
            .filter(|&p| !w.bots.iter().any(|b| b.id == p))
            .collect();
        winners.sort_unstable();
        end(w, winners, events);
    }
}

/// `StartWave` → `SpawnZombies(_waves[_currentWave])`.
fn start_wave(w: &mut World, events: &mut Vec<SimEvent>) {
    let s = w.zombies.as_ref().expect("checked by after_step");
    let wave = &table().waves[s.wave as usize];
    spawn_step(w, wave.length, events);
}

/// One turn of `SpawnZombies`' loop: `for (leftTime = Length; leftTime > 0; leftTime -= timeBetweenSpawns)
/// { SpawnZombie(); yield WaitForSeconds(timeBetweenSpawns); }`, then `_isWaveRunning = false` and
/// `CheckIsWaveEnded`. `timeBetweenSpawns = TimeBetweenSpawnings * _webSpawnTimeFactor`.
fn spawn_step(w: &mut World, left: f32, events: &mut Vec<SimEvent>) {
    let t = table();
    let s = w.zombies.as_ref().expect("checked by after_step");
    let between = t.waves[s.wave as usize].time_between_spawnings * t.web_spawn_time_factor;
    if left > 0.0 {
        spawn_zombie(w, events);
        let next = w.tick + 1 + u64::from(ticks(between, w.cfg.dt).max(1));
        let s = w.zombies.as_mut().expect("checked by after_step");
        s.stage = Stage::Spawning {
            left: left - between,
            next,
        };
    } else {
        w.zombies.as_mut().expect("checked by after_step").stage = Stage::Clearing;
        if zombies_alive(w) == 0 {
            next_wave(w, events);
        }
    }
}

/// `SpawnZombie`: a type by `AppearanceFactor` (`GetRandomZombie`), at a random spawn centre plus a random
/// offset in its square of `Radius` (`GetRandomSpawnPosition`), facing `Quaternion.identity`.
fn spawn_zombie(w: &mut World, events: &mut Vec<SimEvent>) {
    let t = table();
    let total: f32 = t.zombie_types.iter().map(|z| z.appearance_factor).sum();
    let roll = w.rng.next_f32() * total;
    let mut sum = 0.0;
    let kind = t
        .zombie_types
        .iter()
        .find(|z| {
            sum += z.appearance_factor;
            roll < sum
        })
        .unwrap_or(&t.zombie_types[0]);
    let c = &t.spawning_centers[w.rng.index(t.spawning_centers.len())];
    let (dx, dz) = (w.rng.range(c.radius), w.rng.range(c.radius));
    let pos = c.position + Vec3::new(dx, 0.0, dz);
    let fast = !kind.always_walk;
    // `add_bot` puts it at a player spawn point first: the world learns where it really is right after.
    let id = w.add_bot(BotKind::Zombie { fast }, &kind.prefab, &mut Vec::new());
    w.reset_avatar(id, pos, 0.0, false);
    // Bots get no spawn immunity (`PlayerHealth.cs:149`, `!IsBot`).
    w.avatars[id as usize].immune_ticks = 0;
    events.push(SimEvent::Spawned { player: id, pos });
    w.zombies.as_mut().expect("checked by after_step").spawned += 1;
}

/// `WinConditionHandler.CheckForGameOver` → `GameManager.EndGame`: winners as `GetWinners` gives them. A
/// defeat is `isTie` with no players in the original, which every result reads as a loss (`MatchResultInfo.
/// GetMatchResult`: the player is not among the winners); here it is no winners and no tie.
fn end(w: &mut World, winners: Vec<EntityId>, events: &mut Vec<SimEvent>) {
    let transition = w.cfg.result_transition_duration;
    let (mode, dt) = (&w.cfg.mode, w.cfg.dt);
    let g = w.game.as_mut().expect("checked by after_step");
    let o = Outcome {
        winners,
        tie: false,
        timed_out: false,
    };
    g.outcome = Some(o.clone());
    g.end(mode, transition, dt);
    events.push(SimEvent::RoundEnded {
        round: g.round,
        winners: o.winners,
        tie: o.tie,
        timed_out: o.timed_out,
    });
    w.zombies.as_mut().expect("checked by after_step").stage = Stage::Over;
}

// --- The brain -----------------------------------------------------------------------------------

/// A zombie's brain (`fast`: a `FastZombie`): `BotController` with the prefab's values.
pub fn brain(fast: bool, seed: u64) -> Box<dyn Brain> {
    Box::new(Zombie {
        kind: zombie_type(fast),
        rng: Rng::new(seed),
        sleep: None,
        target: None,
    })
}

/// `BotController` of a zombie (`_isStaticBot` 0, `_canMove` 1, `_canShoot` 1).
struct Zombie {
    kind: &'static ZombieType,
    rng: Rng,
    /// Ticks of `initalSleepTime` left (`None` until the first think).
    sleep: Option<u32>,
    /// `_targetPlayer` (with `_hasTarget`).
    target: Option<EntityId>,
}

impl Brain for Zombie {
    fn think(&mut self, w: &World, me: EntityId) -> PlayerInput {
        let Some(a) = w.avatar(me) else {
            return PlayerInput::default();
        };
        let idle = PlayerInput {
            player: me,
            yaw: a.yaw,
            pitch: a.pitch,
            ..PlayerInput::default()
        };
        // `FixedUpdate`: the sleep first, then only while a player lives and it does.
        let sleep = self
            .sleep
            .get_or_insert(ticks(self.kind.initial_sleep_time, w.cfg.dt));
        if *sleep > 0 {
            *sleep -= 1;
            return idle;
        }
        if !a.alive || living_players(w).next().is_none() {
            return idle;
        }
        // `NavigateToAttackable`.
        let held = a.weapons.get(a.slot as usize);
        let range = held.map(|h| w.cfg.kit[h.def].range);
        let origin = a.melee_origin(&w.cfg);
        let Some((target, distance)) = self.pick(w, me, a.pos, origin.y, range) else {
            return idle;
        };
        // `LookAtTarget`: `Quaternion.Lerp(rotation, flat look at the target, _rotationSpeed * dt)`.
        let flat = Vec3::new(target.x - a.pos.x, 0.0, target.z - a.pos.z);
        let mut yaw = a.yaw;
        if flat.length_squared() > 1e-6 {
            let want = crate::math::atan2(-flat.x, -flat.z);
            let mut d = want - a.yaw;
            d = (d + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            yaw = a.yaw + d * (self.kind.rotation_speed * w.cfg.dt).min(1.0);
        }
        // `WalkToTarget` while farther than `_maxNavigationDistance` (`_shouldWander` is off: else stand). The
        // input is the target in local space; a `BasicZombie` (`alwaysWalk`) moves at the walk speed, a
        // `FastZombie` (not `_isSprinting`) at the run speed: here the stick's length gives that speed
        // (players always sprint, `player.md` §0.5).
        let (mut move_x, mut move_y) = (0.0, 0.0);
        if distance > self.kind.max_navigation_distance {
            let m = &w.cfg.player.movement;
            let speed = if self.kind.always_walk {
                m.strafe_walk_speed
            } else {
                m.strafe_running_speed
            };
            let k = speed / m.strafe_sprint_speed;
            let (s, c) = crate::math::sin_cos(yaw);
            let (fwd, right) = (Vec3::new(-s, 0.0, -c), Vec3::new(c, 0.0, -s));
            let dir = flat.normalize_or_zero();
            (move_x, move_y) = (dir.dot(right) * k, dir.dot(fwd) * k);
        }
        // `Shoot`: swing when the target is within `_shootingDistance`, or the pickaxe touches a building
        // (`OverlapSphere(MeleeHitOrigin, 1.45)` on the buildings' layer).
        let near_build = w.pieces.keys().any(|&pid| {
            w.piece_shape(pid).is_some_and(|sh| {
                let p = origin.clamp(sh.aabb.0, sh.aabb.1);
                p.distance(origin) <= BUILDING_TOUCH
            })
        });
        let fire = distance <= self.kind.shooting_distance || near_build;
        // `GetAimPoint`: towards the target plus a random offset of `_shootingOffset` (only a swing uses it).
        let mut pitch = 0.0;
        if fire {
            let o = self.kind.shooting_offset;
            let jitter = Vec3::new(self.rng.range(o), self.rng.range(o), self.rng.range(o));
            pitch = w
                .look_to(me, target + Vec3::Y * AIM_HEIGHT + jitter)
                .map_or(a.pitch, |l| l.1);
        }
        PlayerInput {
            player: me,
            yaw,
            pitch,
            move_x,
            move_y,
            fire,
            ..PlayerInput::default()
        }
    }
}

/// `OverlapSphereNonAlloc(MeleeHitOrigin.position, 1.45f, ...)` (`BotController.cs:284`).
const BUILDING_TOUCH: f32 = 1.45;

/// Where on the target the swing goes, above its feet: (inferred) the chest, so the sim's swing (from the
/// camera's aim point, not the bots' `OverlapBox`) lands on the body.
const AIM_HEIGHT: f32 = crate::bot::CHEST;

impl Zombie {
    /// `CalculateTargetPlayer`, else `CalculateTargetBuilding`: the target's position and the flat distance
    /// the original goes on with.
    fn pick(
        &mut self,
        w: &World,
        me: EntityId,
        pos: Vec3,
        origin_y: f32,
        range: Option<f32>,
    ) -> Option<(Vec3, f32)> {
        let flat = |p: Vec3| Vec3::new(p.x - pos.x, 0.0, p.z - pos.z).length();
        // `IsHeightReachable`: within the held weapon's range (1.5 m without one) of the melee origin.
        let reach = |p: Vec3| (p.y - origin_y).abs() <= range.unwrap_or(1.5);
        if let Some(t) = self.target.and_then(|t| w.avatar(t)) {
            if t.alive && reach(t.pos) && flat(t.pos) < self.kind.search_distance {
                return Some((t.pos, flat(t.pos)));
            }
        }
        // `UpdateClosestPlayer`: the closest reachable one; it returns the distance of the last player it
        // looked at (a quirk kept: it only lasts the first step on a target).
        self.target = None;
        let (mut best, mut last) = (f32::MAX, 0.0);
        for p in living_players(w).filter(|&p| p != me) {
            let pp = w.avatars[p as usize].pos;
            last = flat(pp);
            if last < best && reach(pp) {
                (best, self.target) = (last, Some(p));
            }
        }
        if let Some(t) = self.target {
            return Some((w.avatars[t as usize].pos, last));
        }
        // `UpdateClosestBuilding`: the first building (grid order; here creation order, inferred) at a
        // reachable height (threshold: the weapon's range, 1 m without one).
        let threshold = range.unwrap_or(1.0);
        w.pieces
            .values()
            .find(|p| (p.pos.y - origin_y).abs() <= threshold)
            .map(|p| (p.pos, flat(p.pos)))
    }
}
