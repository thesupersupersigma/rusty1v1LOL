//! The offline training modes: AimTrainer, WeaponTest and the two tutorials (`docs/port/modes-training.md`).
//!
//! * **Targets** (AimTrainer, WeaponTest): the scenes' `BotController`s with `_isStaticBot`
//!   (`DEC/BotController.cs`). The ones without a `NodePath` never act: they are [`AvatarKind::Dummy`]s (the core
//!   respawns them after `_respawnTime` where they died, `BotController.Respawn`, and kills one-hit ones at once).
//!   The three with a path walk it like a player (`NavigateToNode` drives `vThirdPersonController.input`, not a
//!   kinematic move), so they are bots ([`BotKind::Tutorial`]) whose brain sends [`PlayerInput`]s; this module
//!   respawns them itself after their own `_respawnTime`, at the spot they died, whatever the mode's
//!   `RespawnOnDeath`.
//! * **Tutorials**: `TutorialManager`'s sequence (`DEC/TutorialManager.cs`): the start fade, each
//!   `TutorialInstruction` in turn until its completion condition holds, `_instructionDelay` between them, the
//!   instructions' effects when they start and end (`training.ron`), the tutorial bots (bots that turn to the
//!   player: `_isStaticBot` 0, `_canMove` 0), `DecreasePlayerHealth`, the finish.
//!
//! State rides in [`World`] (hashed and sent only when `Some`), [`after_step`] runs at the end of every step.
//! Offline modes have no match flow, so nothing calls [`on_start`]; the scene is set up on the first step that
//! has a player.
use glam::{Quat, Vec3};
use rusty1v1_data::combat::WeaponType;
use rusty1v1_data::training::{Done, Effect, TrainingFile, TrainingScene};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::bot::{BotKind, Brain};
use crate::collide::Solid;
use crate::event::{DamageCause, SimEvent};
use crate::input::PlayerInput;
use crate::items::{CrateState, PickupId};
use crate::player::{Avatar, AvatarKind};
use crate::world::{ticks, yaw_of, EntityId, Hasher, World};

/// shortcut: an embedded copy of `data/original/training.ron`, because `World::new` does not hand the `DataPack`
/// to the families' hooks; upgrade when `Config` carries the scene's `TrainingScene` (requested of the core).
fn file() -> &'static TrainingFile {
    static FILE: OnceLock<TrainingFile> = OnceLock::new();
    FILE.get_or_init(|| {
        rusty1v1_data::io::from_ron(
            include_str!("../../../data/original/training.ron"),
            std::path::Path::new(rusty1v1_data::files::TRAINING),
        )
        .expect("data/original/training.ron parses")
    })
}

/// This world's scene in `training.ron`, if it is a training scene.
pub fn data(w: &World) -> Option<&'static TrainingScene> {
    file().scene(w.cfg.map.scene.rsplit('/').next()?)
}

/// `TutorialManager.SequenceStart`: `TurnOffBlackScreen` waits 0.5 s, fades for `_blackScreenAnimationTime`,
/// then 1 s more before the first instruction.
const FADE_WAIT: f32 = 0.5;
const WELCOME: f32 = 1.0;
/// `IsHeightReachable` threshold of a bot holding no weapon (`BotController.IsHeightReachable`).
const REACH: f32 = 1.5;
/// `CalculateTargetNode`: the next node once this close (flat).
const NODE_REACHED: f32 = 1.0;
/// Moving this far (flat) since the instruction began counts as the move stick's value change **(inferred)**.
const MOVED: f32 = 0.05;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// The scene's targets are in place (the first step with a player).
    pub placed: bool,
    /// Every bot this module made; `BotKind::Tutorial { index }` indexes this list.
    pub bots: Vec<TrainingBot>,
    pub tutorial: Option<TutorialState>,
}

/// Which entry of `training.ron` a bot is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// `targets[i]` (a path walker).
    Target(u32),
    /// `tutorial.bots[i]`.
    Tutor(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingBot {
    pub id: EntityId,
    pub source: Source,
    /// `BotController.enabled`.
    pub on: bool,
    /// `InfiniteHealth.enabled` (`SetPlayerImmunity`).
    pub immune: bool,
    /// Ticks until a dead target respawns.
    pub respawn: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TutorialState {
    /// The current instruction (`_instructionIndex`); `None` before the first.
    pub index: Option<u32>,
    /// Ticks until the next instruction starts (the start fade, then `_instructionDelay`).
    pub wait: u32,
    /// The current instruction is complete.
    pub done: bool,
    /// `SequenceFinish` ran: the finish screen shows.
    pub finished: bool,
    /// The player's look and place when the current instruction began.
    pub look: (f32, f32),
    pub at: Vec3,
    /// World GameObjects the instructions have activated.
    pub active: Vec<String>,
    /// World GameObjects the instructions have deactivated (and not activated again since).
    #[serde(default)]
    pub off: Vec<String>,
    /// `MonitorPickedUpLoot._items`: pickups dropped since it started and not taken yet.
    pub tracked: Vec<PickupId>,
    /// `BuildingManager.BuildingsUsed > 0`.
    pub built: bool,
    /// `HealingInstruction`: a healing item's `AmmoQuantityChanged` (one was used up).
    #[serde(default)]
    pub healed: bool,
    /// `DecreasePlayerHealth`'s next hit, while its GameObject is active.
    pub hurt: Option<u32>,
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.bool(self.placed);
        for b in &self.bots {
            h.u64(b.id as u64);
            h.u64(match b.source {
                Source::Target(i) => i as u64,
                Source::Tutor(i) => 1000 + i as u64,
            });
            h.bool(b.on);
            h.bool(b.immune);
            h.u64(b.respawn.map_or(u64::MAX, u64::from));
        }
        if let Some(t) = &self.tutorial {
            h.u64(t.index.map_or(u64::MAX, u64::from));
            h.u64(t.wait as u64);
            h.bool(t.done);
            h.bool(t.finished);
            h.u64(t.active.len() as u64);
            h.u64(t.tracked.len() as u64);
            h.bool(t.built);
            // Only once something was turned off or healed, so hashes from before stay.
            if !t.off.is_empty() || t.healed {
                h.u64(t.off.len() as u64);
                h.bool(t.healed);
            }
            h.u64(t.hurt.map_or(u64::MAX, u64::from));
        }
    }
}

/// This family's state for a new world; `None` when the mode is not one of its own.
pub fn init(w: &World) -> Option<State> {
    data(w).map(|_| State::default())
}

/// A match starts (a fresh arena: `GameManager.StartGame`). The training modes are offline without a match flow,
/// so this never runs for them.
pub fn on_start(_w: &mut World, _events: &mut Vec<SimEvent>) {}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let (Some(def), Some(mut s)) = (data(w), w.training.take()) else {
        return;
    };
    if let Some(me) = human(w) {
        if !s.placed {
            place(w, &mut s, def, events);
        }
        respawn(w, &mut s, def, events);
        if let Some(mut t) = s.tutorial.take() {
            tutorial(w, &mut s, &mut t, def, me, events);
            sync_colliders(w, &t, def);
            s.tutorial = Some(t);
        }
        for b in &s.bots {
            if b.immune {
                w.avatars[b.id as usize].immune_ticks = u32::MAX;
            }
        }
    }
    w.training = Some(s);
}

/// The player (the first avatar that is a person, not a bot).
pub fn human(w: &World) -> Option<EntityId> {
    w.avatars
        .iter()
        .find(|a| a.kind == AvatarKind::Human && !w.bots.iter().any(|b| b.id == a.id))
        .map(|a| a.id)
}

/// The scene's targets, and the tutorial's start.
fn place(w: &mut World, s: &mut State, def: &TrainingScene, events: &mut Vec<SimEvent>) {
    s.placed = true;
    for (i, t) in def.targets.iter().enumerate() {
        let yaw = yaw_of(t.rotation);
        if t.path.is_empty() {
            let id = w.avatars.len() as EntityId;
            let kind = AvatarKind::Dummy {
                respawn_delay: t.respawn_delay,
                die_in_one_hit: t.die_in_one_hit,
            };
            w.avatars.push(Avatar::new(id, kind, t.position, yaw));
            w.reset_avatar(id, t.position, yaw, false);
        } else {
            let src = Source::Target(i as u32);
            spawn_bot(w, s, src, &t.source, t.position, yaw, true, false, events);
        }
    }
    if let Some(t) = &def.tutorial {
        s.tutorial = Some(TutorialState {
            wait: ticks(FADE_WAIT + t.black_screen_time + WELCOME, w.cfg.dt),
            ..TutorialState::default()
        });
        // `MonitorPickedUpLoot` needs pickups; the tutorials' maps may have no loot of their own.
        w.items.get_or_insert_with(Default::default);
    }
}

/// A bot of this module at `pos` (a player like any other, `World::add_bot`, then put where its scene has it).
#[allow(clippy::too_many_arguments)]
fn spawn_bot(
    w: &mut World,
    s: &mut State,
    source: Source,
    path: &str,
    pos: Vec3,
    yaw: f32,
    on: bool,
    immune: bool,
    events: &mut Vec<SimEvent>,
) -> EntityId {
    let index = s.bots.len() as u32;
    // The `PolyPlayer`'s parent names it (`Bot (1)`, `TutorialBot`).
    let name = path.rsplit('/').nth(1).unwrap_or(path);
    let id = w.add_bot(BotKind::Tutorial { index }, name, events);
    w.reset_avatar(id, pos, yaw, false);
    for e in events.iter_mut().rev() {
        if let SimEvent::Spawned { player, pos: p } = e {
            if *player == id {
                *p = pos;
                break;
            }
        }
    }
    s.bots.push(TrainingBot {
        id,
        source,
        on,
        immune,
        respawn: None,
    });
    id
}

/// `BotController.OnBotDied` → `Respawn` after `_respawnTime`, at `_playerController.transform.position`.
fn respawn(w: &mut World, s: &mut State, def: &TrainingScene, events: &mut Vec<SimEvent>) {
    for b in &mut s.bots {
        let Source::Target(i) = b.source else {
            continue;
        };
        let a = &mut w.avatars[b.id as usize];
        if a.alive {
            continue;
        }
        // Not the mode's own respawn (`RespawnOnDeath`, at a spawn point).
        a.respawn_ticks = None;
        match b.respawn {
            None => {
                b.respawn = def.targets[i as usize]
                    .respawn_delay
                    .map(|d| ticks(d, w.cfg.dt))
            }
            Some(n) if n > 1 => b.respawn = Some(n - 1),
            Some(_) => {
                b.respawn = None;
                let (pos, yaw) = (a.pos, a.yaw);
                w.reset_avatar(b.id, pos, yaw, true);
                events.push(SimEvent::Respawned { player: b.id, pos });
            }
        }
    }
}

/// One step of `TutorialManager.RunSequence`.
fn tutorial(
    w: &mut World,
    s: &mut State,
    t: &mut TutorialState,
    def: &TrainingScene,
    me: EntityId,
    events: &mut Vec<SimEvent>,
) {
    let Some(td) = &def.tutorial else { return };
    t.built |= events
        .iter()
        .any(|e| matches!(e, SimEvent::PieceBuilt { creator, .. } if *creator == me));
    // `HealingInstruction` (`DEC/Tutorial/HealingInstruction.cs`): `Complete` on the healing item's
    // `AmmoQuantityChanged`, whenever it is used (before its instruction too: it completes at once then).
    // The only consumables that channel are the healing items (inferred: any of them counts).
    t.healed |= events
        .iter()
        .any(|e| matches!(e, SimEvent::ChannelEnded { player, used: true, .. } if *player == me));
    if t.finished {
        return;
    }
    // `DecreasePlayerHealthCoroutine`: wait, then a hit while health > `_minHealth`, `Random.Range(min, max)` apart.
    if let (Some(n), Some(h)) = (t.hurt, &td.hurt) {
        t.hurt = if n > 1 {
            Some(n - 1)
        } else if w.avatars[me as usize].health > h.min_health {
            decrease_health(w, me, h.damage, h.min_health, events);
            let gap = h.min_between + w.rng.next_f32() * (h.max_between - h.min_between);
            Some(ticks(gap, w.cfg.dt).max(1))
        } else {
            None
        };
    }
    if t.wait > 0 {
        t.wait -= 1;
        if t.wait > 0 {
            return;
        }
        // `SequenceRunInstructions`: the last's `Deactivate`, the next's `Activate`; after the last, the finish.
        let next = t.index.map_or(0, |i| i as usize + 1);
        if next >= td.instructions.len() {
            t.finished = true;
            return;
        }
        if let Some(i) = t.index {
            effects(
                w,
                s,
                t,
                def,
                me,
                &td.instructions[i as usize].on_deactivate,
                events,
            );
        }
        let a = &w.avatars[me as usize];
        (t.index, t.done, t.look, t.at) = (Some(next as u32), false, (a.yaw, a.pitch), a.pos);
        effects(w, s, t, def, me, &td.instructions[next].on_activate, events);
        return;
    }
    let Some(i) = t.index else { return };
    if !t.done && complete(w, s, t, def, me, &td.instructions[i as usize].done) {
        t.done = true;
        t.wait = ticks(td.instruction_delay, w.cfg.dt).max(1);
    }
}

/// Whether the current instruction's condition holds.
fn complete(
    w: &World,
    s: &State,
    t: &TutorialState,
    def: &TrainingScene,
    me: EntityId,
    done: &Done,
) -> bool {
    let a = &w.avatars[me as usize];
    match done {
        Done::Look => (a.yaw, a.pitch) != t.look,
        Done::Move => {
            let d = a.pos - t.at;
            Vec3::new(d.x, 0.0, d.z).length() > MOVED
        }
        Done::PickUp => {
            let items = w.items.as_ref();
            !t.tracked.is_empty()
                && t.tracked
                    .iter()
                    .all(|p| items.is_none_or(|i| !i.pickups.contains_key(p)))
        }
        Done::Gone(paths) => paths.iter().all(|p| gone(w, s, def, p)),
        Done::Enter(path) => w.cfg.map.colliders.iter().any(|c| {
            let cap = &w.cfg.player.body.capsule;
            let p = c.rotation.inverse() * (a.pos + Vec3::Y * cap.height / 2.0 - c.center);
            c.path == *path && (p.abs() - c.half_extents).max_element() <= cap.radius
        }),
        Done::Build => t.built,
        Done::Heal => t.healed,
        Done::Hold(ty) => a
            .weapons
            .get(a.slot as usize)
            .is_some_and(|x| w.cfg.kit[x.def].weapon_type == WeaponType::from_i32(*ty)),
    }
}

/// `!activeSelf` of a tracked GameObject: a tutorial bot that died (`_shouldRespawn` 0), a crate gone after
/// opening, a scene build destroyed (`Building.Die` → `SetActive(false)`, `Building.cs:327-367`).
fn gone(w: &World, s: &State, def: &TrainingScene, path: &str) -> bool {
    if let Some(i) = w.cfg.map.scene_builds.iter().position(|b| b.path == path) {
        return !w.pieces.contains_key(&(i as crate::world::PieceId));
    }
    let bots = def.tutorial.as_ref().map_or(&[][..], |t| &t.bots[..]);
    if let Some(j) = bots.iter().position(|b| b.source == path) {
        return s
            .bots
            .iter()
            .find(|b| b.source == Source::Tutor(j as u32))
            .is_some_and(|b| !w.avatars[b.id as usize].alive);
    }
    let crates = w.cfg.map.loot.as_ref().map_or(&[][..], |l| &l.crates[..]);
    crates.iter().position(|c| c.path == path).is_some_and(|k| {
        w.items
            .as_ref()
            .and_then(|i| i.crates.get(k))
            .is_some_and(|c| *c == CrateState::Gone)
    })
}

/// An instruction's effects when it starts or ends (`training.ron`).
fn effects(
    w: &mut World,
    s: &mut State,
    t: &mut TutorialState,
    def: &TrainingScene,
    me: EntityId,
    list: &[Effect],
    events: &mut Vec<SimEvent>,
) {
    let Some(td) = &def.tutorial else { return };
    let bot = |s: &mut State, path: &str| {
        let j = td.bots.iter().position(|b| b.source == path)? as u32;
        s.bots.iter_mut().position(|b| b.source == Source::Tutor(j))
    };
    for e in list {
        match e {
            Effect::Activate(p) => {
                t.off.retain(|x| x != p);
                if t.active.contains(p) {
                    continue;
                }
                t.active.push(p.clone());
                // A tutorial bot appears with its GameObject or a parent of it.
                for (j, b) in td.bots.iter().enumerate() {
                    let under = b.source == *p || b.source.starts_with(&format!("{p}/"));
                    let there = s.bots.iter().any(|x| x.source == Source::Tutor(j as u32));
                    if under && !there {
                        let src = Source::Tutor(j as u32);
                        let yaw = yaw_of(b.rotation);
                        spawn_bot(
                            w, s, src, &b.source, b.position, yaw, true, b.immune, events,
                        );
                    }
                }
                // `DecreasePlayerHealth.Start` (its first activation): `_delayTime` first.
                if td.hurt.as_ref().is_some_and(|h| h.source == *p) {
                    t.hurt =
                        Some(ticks(td.hurt.as_ref().map_or(0.0, |h| h.delay), w.cfg.dt).max(1));
                }
            }
            Effect::Deactivate(p) => {
                t.active.retain(|x| x != p);
                if !t.off.contains(p) {
                    t.off.push(p.clone());
                }
                // A scene build switched off leaves the world (`Door_Center_fixed_Brown_House` after the
                // balcony step): no destruction, it is just gone.
                let builds = &w.cfg.map.scene_builds;
                let ids: Vec<_> = (0..builds.len() as crate::world::PieceId)
                    .filter(|&i| under(&builds[i as usize].path, p))
                    .filter(|i| w.pieces.contains_key(i))
                    .collect();
                if !ids.is_empty() {
                    // `set_state` drops the colliders of removed pieces with them.
                    let mut st = w.state();
                    st.pieces.retain(|id, _| !ids.contains(id));
                    w.set_state(st);
                }
                if td.hurt.as_ref().is_some_and(|h| h.source == *p) {
                    t.hurt = None;
                }
            }
            Effect::SpawnWeapon(id) => {
                // `PickupableManager.CreateWeaponDrop`: needs the weapon in the world's kit.
                let (Some((at, vel)), Some(k)) = (td.weapon_spawn, crate::items::kit_index(w, id))
                else {
                    continue;
                };
                let kind = crate::items::weapon_drop(w, k);
                if let Some(p) = crate::items::spawn(w, kind, at, vel) {
                    t.tracked.push(p);
                }
            }
            Effect::Hurt(n) => {
                let min = td.hurt.as_ref().map_or(0, |h| h.min_health);
                decrease_health(w, me, *n, min, events);
            }
            Effect::BotBrain(p, on) => {
                if let Some(k) = bot(s, p) {
                    s.bots[k].on = *on;
                }
            }
            Effect::BotImmune(p, on) => {
                if let Some(k) = bot(s, p) {
                    s.bots[k].immune = *on;
                    if !on {
                        w.avatars[s.bots[k].id as usize].immune_ticks = 0;
                    }
                }
            }
            Effect::BotFullHealth(p) => {
                if let Some(k) = bot(s, p) {
                    let a = &mut w.avatars[s.bots[k].id as usize];
                    (a.health, a.armor) = (a.max_health, a.max_armor);
                }
            }
            // `DestroyAllBuildings` (`DEC/Tutorial/DestroyBuildings.cs`): the builds placed since
            // (`OnCreateBuilding`, the player's), not the scene's.
            Effect::ClearBuilds => w.kill_all_pieces(events),
            // shortcut: `SetWeaponControllerState` is not applied (the sim cannot hold back a player's commands);
            // upgrade with a core hook that drops `fire` for a player.
            Effect::Weapons(_) => {}
        }
    }
}

/// `path` is the GameObject `parent` or one under it.
fn under(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Whether a GameObject the instructions switch is active now: off once deactivated; every
/// `_objectsToActivate` of an instruction off until activated (`TutorialInstruction.Start`,
/// `DEC/Tutorial/TutorialInstruction.cs:28-34`; inferred: the data merges `OnActivate`'s `SetActive(true)`
/// calls into the same list, none of which has a collider); the rest as the scene saved it (on).
fn switched_on(t: &TutorialState, td: &rusty1v1_data::training::Tutorial, path: &str) -> bool {
    let starts_off = td
        .instructions
        .iter()
        .flat_map(|i| &i.on_activate)
        .any(|e| matches!(e, Effect::Activate(p) if p == path));
    !t.off.iter().any(|p| p == path) && (!starts_off || t.active.iter().any(|p| p == path))
}

/// The map's colliders under the GameObjects the instructions switch follow them (`Map/InvisWalls/Block
/// Door2`, off until the bots' step): taken out of the world's static solids while off, put back when on
/// (also after a rolled-back state). Scene builds' colliders go with their pieces instead.
fn sync_colliders(w: &mut World, t: &TutorialState, def: &TrainingScene) {
    let Some(td) = &def.tutorial else { return };
    let mut switched: Vec<&str> = td
        .instructions
        .iter()
        .flat_map(|i| i.on_activate.iter().chain(&i.on_deactivate))
        .filter_map(|e| match e {
            Effect::Activate(p) | Effect::Deactivate(p) => Some(p.as_str()),
            _ => None,
        })
        .collect();
    switched.sort_unstable();
    switched.dedup();
    let off: Vec<&str> = switched
        .iter()
        .copied()
        .filter(|p| !switched_on(t, td, p))
        .collect();
    let solids_under = |paths: &[&str]| -> Vec<Solid> {
        crate::collide::map_solids(&w.cfg.map, |path, build| {
            build.is_none() && paths.iter().any(|p| under(path, p))
        })
        .into_iter()
        .map(|(_, s)| s)
        .collect()
    };
    let (all, off) = (solids_under(&switched), solids_under(&off));
    let solids = &mut w.cfg.static_solids;
    for s in &all {
        let (present, want) = (solids.contains(s), !off.contains(s));
        if present && !want {
            solids.retain(|x| x != s);
        } else if !present && want {
            solids.push(s.clone());
        }
    }
}

/// `DecreasePlayerHealth.DecreaseHealth`: `TakeHit(min(damage, health + armor - _minHealth))`, a normal hit.
fn decrease_health(w: &mut World, me: EntityId, damage: i32, min: i32, events: &mut Vec<SimEvent>) {
    let a = &mut w.avatars[me as usize];
    let damage = damage.min(a.health + a.armor - min);
    if damage <= 0 {
        return;
    }
    if let Some((health_lost, armor_lost)) = a.apply_hit(damage, false) {
        // shortcut: shown as an unattributed hit (`DamageCause` has no scripted cause; adding one breaks the
        // HUD's exhaustive matches): upgrade with a `DamageCause::Scripted` in the core.
        events.push(SimEvent::Damaged {
            victim: me,
            attacker: None,
            cause: DamageCause::Fall,
            health_lost,
            armor_lost,
            health: a.health,
            armor: a.armor,
        });
    }
}

/// The brain of the bot with this index ([`State::bots`]).
pub fn brain(index: u32, _seed: u64) -> Box<dyn Brain> {
    Box::new(TrainingBrain {
        index,
        slept: 0,
        node: 0,
    })
}

/// `BotController.FixedUpdate` of a static target with a path, or of a tutorial bot.
struct TrainingBrain {
    index: u32,
    /// Ticks of `initalSleepTime` gone.
    slept: u32,
    /// `_currNode`.
    node: usize,
}

impl Brain for TrainingBrain {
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
        let (Some(def), Some(s)) = (data(w), &w.training) else {
            return idle;
        };
        let Some(b) = s.bots.get(self.index as usize) else {
            return idle;
        };
        let (sleep, speed) = match b.source {
            Source::Target(i) => {
                let t = &def.targets[i as usize];
                (t.initial_sleep, t.rotation_speed)
            }
            Source::Tutor(i) => {
                let t = &def.tutorial.as_ref().expect("a tutorial bot").bots[i as usize];
                (t.initial_sleep, t.rotation_speed)
            }
        };
        // `enabled` off: no `FixedUpdate`; `_initialTimePassed` counts down first; nothing while dead.
        if !b.on || !a.alive {
            return idle;
        }
        if self.slept < ticks(sleep, w.cfg.dt) {
            self.slept += 1;
            return idle;
        }
        let dt = w.cfg.dt;
        match b.source {
            // `NavigateToNode`: the next node once within 1 m, turn towards it, walk to it (sprinting).
            Source::Target(i) => {
                let nodes = &def.targets[i as usize].path;
                if flat(nodes[self.node] - a.pos).length() < NODE_REACHED {
                    self.node = (self.node + 1) % nodes.len();
                }
                let target = nodes[self.node];
                let yaw = look(a.yaw, target - a.pos, speed * dt);
                let (s, c) = crate::math::sin_cos(yaw);
                let (fwd, right) = (Vec3::new(-s, 0.0, -c), Vec3::new(c, 0.0, -s));
                let d = target - a.pos;
                // `InverseTransformPoint`: right and forward of the turned body; the stick clamps at 1 (inferred).
                let m = glam::Vec2::new(d.dot(right), d.dot(fwd)).clamp_length_max(1.0);
                PlayerInput {
                    yaw,
                    pitch: 0.0,
                    move_x: m.x,
                    move_y: m.y,
                    ..idle
                }
            }
            // `NavigateToAttackable` with `_canMove` 0: turn to the closest player within reach of its height.
            // No `Shoot`: the scene gives these bots no weapon (`_startingWeapons` one empty id, inferred).
            Source::Tutor(_) => {
                let origin = a.melee_origin(&w.cfg).y;
                let target = w
                    .avatars
                    .iter()
                    .filter(|o| o.alive && o.kind == AvatarKind::Human && o.id != me)
                    .filter(|o| !w.bots.iter().any(|b| b.id == o.id))
                    .filter(|o| (o.pos.y - origin).abs() <= REACH)
                    .min_by(|p, q| {
                        flat(p.pos - a.pos)
                            .length()
                            .total_cmp(&flat(q.pos - a.pos).length())
                    });
                match target {
                    Some(o) => PlayerInput {
                        yaw: look(a.yaw, o.pos - a.pos, speed * dt),
                        ..idle
                    },
                    None => idle,
                }
            }
        }
    }
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// `LookAtTarget`: `Quaternion.Lerp` (normalised) from the body's yaw towards `to`, by `t`.
fn look(yaw: f32, to: Vec3, t: f32) -> f32 {
    if flat(to).length_squared() < 1e-8 {
        return yaw;
    }
    let want = crate::math::atan2(-to.x, -to.z);
    yaw_of(Quat::from_rotation_y(yaw).lerp(Quat::from_rotation_y(want), t.min(1.0)))
}
