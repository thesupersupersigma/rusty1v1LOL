//! Battle Royale (Showdown, Grand BR, Mini BR, the bot and FTUE modes; `docs/port/modes-br.md`): the waiting
//! platform and its dissolve, the dive trigger, the countdown's minimum wait, `DelayUntilAmmoIsConsumed`, and the
//! power cubes a player drops on death. The dive and glide themselves are in `player.rs`, consumables in
//! `world.rs`, pickups and crates in `items.rs`, the 4-phase zone and its final showdown in `zone.rs`.
//!
//! Every map of the family has a `DiveStateTrigger` (`BR_City`, `BR_Western`, `BR_Dragons_Island`,
//! `Mini_BR_City`, `BR_Practice_City`); a mode played on one of them with a match flow gets this state.
use glam::Vec3;
use rusty1v1_data::map::MapLayout;
use rusty1v1_data::modes::GameStartTransitionType;
use serde::{Deserialize, Serialize};

use crate::collide::{self, Obb, Solid};
use crate::event::SimEvent;
use crate::game::Phase;
use crate::items::{PickupId, PickupKind};
use crate::player::Dive;
use crate::world::{ticks, EntityId, Hasher, World};

/// The scene's waiting platform (`WaitingPlatform`) and its colliders' parent (`_platformCollidersParent`).
const PLATFORM: &str = "BR_Waiting_Platform/";
const PLATFORM_COLLIDERS: &str = "BR_Waiting_Platform/Colliders/";
/// `DiveStateTrigger`'s object.
const DIVE_TRIGGER: &str = "DiveStateTrigger";
/// `WaitingPlatform._dissolveDuration`: colliders off after half of it, the object after all of it.
pub const DISSOLVE: f32 = 1.0;
/// `FirebaseGameModesData.MinWaitTimeForPlayers` without remote config (`GameManager.cs:836`: `?? 10f`).
pub const MIN_WAIT_FOR_PLAYERS: f32 = 10.0;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// The countdown got its minimum wait (once per match).
    pub countdown_set: bool,
    /// The tick of `GameStarted` (`GameManager.gameStartTime`).
    pub started_at: Option<u64>,
    /// 0: the platform stands; 1: its colliders are off; 2: it is gone.
    pub platform: u8,
    /// `DiveStateTrigger._playersEntered` (`_onlyTriggersOnce`).
    pub dived: Vec<EntityId>,
    /// Power cubes each player took (`PickupableDataTracker.GetAmountPickedUp(WeaponLevelBooster)`).
    pub cubes: Vec<(EntityId, u32)>,
    /// The power cubes lying around at the end of the last step (to tell which pickup a player took).
    pub cube_ids: Vec<PickupId>,
}

impl State {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.bool(self.countdown_set);
        h.u64(self.started_at.unwrap_or(u64::MAX));
        h.u64(self.platform as u64);
        for &p in &self.dived {
            h.u64(p as u64);
        }
        for &(p, n) in &self.cubes {
            h.u64(p as u64);
            h.u64(n as u64);
        }
        for &id in &self.cube_ids {
            h.u64(id as u64);
        }
    }
}

/// This family's state for a new world; `None` when the mode is not one of its own.
pub fn init(w: &World) -> Option<State> {
    let br = w.cfg.map.colliders.iter().any(|c| c.path == DIVE_TRIGGER);
    (br && w.game.is_some()).then(State::default)
}

/// A match starts (a fresh arena: `GameManager.StartGame`): a new scene, so the platform stands again.
pub fn on_start(w: &mut World, _events: &mut Vec<SimEvent>) {
    if w.br.is_none() {
        return;
    }
    w.br = Some(State::default());
    sync_platform(w);
}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let Some(mut s) = w.br.take() else { return };
    let (dt, tick) = (w.cfg.dt, w.tick);
    let phase = w.game.as_ref().map(|g| g.phase);
    // `CheckPlayersReady` with `Countdown`: `TimeWhenGameShouldStart = max(sceneLoaded + MinWaitTimeForPlayers,
    // now + gameStartDelay)`; the room starts when it is full, so the wait counts from then.
    if let (Some(Phase::Starting { ticks: t }), false) = (phase, s.countdown_set) {
        s.countdown_set = true;
        if w.cfg.mode.game_start_transition_type == GameStartTransitionType::Countdown {
            let want = ticks(MIN_WAIT_FOR_PLAYERS, dt).saturating_sub(1).max(t);
            if let Some(g) = &mut w.game {
                g.phase = Phase::Starting { ticks: want };
            }
        }
    }
    if events
        .iter()
        .any(|e| matches!(e, SimEvent::RoundStarted { .. }))
    {
        s.started_at = Some(tick);
    }
    // `WaitingPlatform.OnGameStarted` → `DeactivatePlatformCoroutine`.
    if let Some(t0) = s.started_at {
        let since = (tick - t0 + 1) as f32 * dt;
        let want = if since >= DISSOLVE - 1e-4 {
            2
        } else if since >= DISSOLVE * 0.5 - 1e-4 {
            1
        } else {
            0
        };
        if want > s.platform {
            s.platform = want;
            if want == 2 {
                events.push(SimEvent::PlatformDissolved);
            }
        }
    }
    // `DiveStateTrigger.OnPlayerEntered` (the legs enter its box) once `HasGameStarted`.
    let started = matches!(phase, Some(Phase::InProgress { .. } | Phase::Ending { .. }));
    if let (true, Some(b)) = (started, dive_trigger(&w.cfg.map)) {
        for a in w.avatars.iter_mut() {
            if !a.alive || s.dived.contains(&a.id) || !inside(&b, a.pos) {
                continue;
            }
            s.dived.push(a.id);
            // `SetDiveState(true)`; `OnDiveStateChanged` forgets where the fall began.
            if a.dive == Dive::None && !a.grounded {
                a.dive = Dive::Diving { strength: 0.0 };
                a.fall_start_y = None;
                events.push(SimEvent::DiveChanged {
                    player: a.id,
                    dive: a.dive,
                });
            }
        }
    }
    count_cubes(w, &mut s, events);
    w.br = Some(s);
    sync_platform(w);
    drop_cubes(w, events);
}

/// `WeaponModel.ExecuteAttack` / `PerformReload`: ammo is used only once `HasGameStarted` and
/// `ElapsedMatchTime >= DelayUntilAmmoIsConsumed`. Applied in this family only (other modes as before).
pub fn consumes_ammo(w: &World) -> bool {
    let Some(s) = &w.br else { return true };
    s.started_at.is_some_and(|t| {
        (w.tick.saturating_sub(t)) as f32 * w.cfg.dt
            >= w.cfg.mode.delay_until_ammo_is_consumed - 1e-4
    })
}

/// The dive trigger's box (`BoxCollider`, a trigger on `PlayerDetection`).
fn dive_trigger(map: &MapLayout) -> Option<Obb> {
    let c = map.colliders.iter().find(|c| c.path == DIVE_TRIGGER)?;
    Some(Obb::new(c.center, c.half_extents, c.rotation))
}

/// Whether the feet are in the box (the legs collider's bottom touches it first when falling in).
fn inside(b: &Obb, p: Vec3) -> bool {
    let l = b.rot.inverse() * (p - b.center);
    l.abs().cmple(b.half).all()
}

/// The platform's solids that are off now: those under `Colliders/` from stage 1, all of it at stage 2.
fn platform_solids(map: &MapLayout, stage: u8) -> Vec<Solid> {
    let off = |path: &str| match stage {
        0 => false,
        1 => path.starts_with(PLATFORM_COLLIDERS),
        _ => path.starts_with(PLATFORM),
    };
    // The same conversion and filter as the world's static solids (`world::static_solids`).
    let player = map.layers.iter().find(|l| l.name == "OurPlayer");
    let solid = |layer: &str, trigger: bool| {
        !trigger && player.is_none_or(|p| p.collides_with.iter().any(|l| l == layer))
    };
    let boxes = map
        .colliders
        .iter()
        .filter(|b| off(&b.path) && solid(&b.layer, b.is_trigger))
        .map(|b| Solid::Box(Obb::new(b.center, b.half_extents, b.rotation)));
    let meshes = map
        .meshes
        .iter()
        .filter(|m| off(&m.path) && solid(&m.layer, m.is_trigger))
        .map(|m| {
            let v = |i: u32| m.vertices[i as usize];
            Solid::Mesh(collide::TriMesh::new(
                m.triangles.iter().map(|t| t.map(v)).collect(),
            ))
        });
    boxes.chain(meshes).collect()
}

/// Makes the world's colliders match the platform's stage: removes what is off, and puts back what a
/// rolled-back state (a client's prediction) has on again.
fn sync_platform(w: &mut World) {
    let Some(stage) = w.br.as_ref().map(|s| s.platform) else {
        return;
    };
    let all = platform_solids(&w.cfg.map, 2);
    let off = platform_solids(&w.cfg.map, stage);
    let solids = &mut w.cfg.static_solids;
    for s in &all {
        let present = solids.contains(s);
        let want = !off.contains(s);
        if present && !want {
            solids.retain(|x| x != s);
        } else if !present && want {
            solids.push(s.clone());
        }
    }
}

/// Counts the power cubes players took this step: a `PickedUp` of a pickup that was a cube.
fn count_cubes(w: &World, s: &mut State, events: &[SimEvent]) {
    for e in events {
        if let SimEvent::PickedUp { player, pickup } = e {
            if s.cube_ids.contains(pickup) {
                match s.cubes.iter_mut().find(|c| c.0 == *player) {
                    Some(c) => c.1 += 1,
                    None => s.cubes.push((*player, 1)),
                }
            }
        }
    }
    s.cube_ids = w
        .items
        .as_ref()
        .map(|i| {
            i.pickups
                .iter()
                .filter(|(_, p)| p.kind == PickupKind::PowerCube)
                .map(|(&id, _)| id)
                .collect()
        })
        .unwrap_or_default();
}

/// `WeaponsController.OnPlayerDied` with `DoAmmoAndMaterialsDropOnDeath`: up to `MaxPowerCoreDropsOnDeath` of the
/// power cubes the player took, thrown `dir * 4 + up * 3` on the ring after the weapons, ammo and materials.
fn drop_cubes(w: &mut World, events: &[SimEvent]) {
    if !w.cfg.mode.do_ammo_and_materials_drop_on_death {
        return;
    }
    let dead: Vec<EntityId> = events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Killed { victim, .. } => Some(*victim),
            _ => None,
        })
        .collect();
    for victim in dead {
        let taken =
            w.br.as_ref()
                .and_then(|s| s.cubes.iter().find(|c| c.0 == victim))
                .map_or(0, |c| c.1);
        let n = taken.min(w.cfg.mode.max_power_core_drops_on_death.max(0) as u32) as usize;
        if n == 0 {
            continue;
        }
        let a = &w.avatars[victim as usize];
        let before = a.weapons.len() + 2;
        let total = (before + n) as f32;
        let (pos, yaw) = (a.pos + Vec3::Y, a.yaw);
        for j in 0..n {
            // `GetItemDropDirection`: the body's forward turned by index * 360 / count.
            let t = yaw - (before + j) as f32 * std::f32::consts::TAU / total;
            let (sin, cos) = crate::math::sin_cos(t);
            let dir = Vec3::new(-sin, 0.0, -cos);
            crate::items::spawn(
                w,
                PickupKind::PowerCube,
                pos,
                dir * crate::items::DEATH_DROP_OUT + Vec3::Y * crate::items::DEATH_DROP_UP,
            );
        }
        if let Some(s) = &mut w.br {
            s.cubes.retain(|c| c.0 != victim);
        }
    }
}
