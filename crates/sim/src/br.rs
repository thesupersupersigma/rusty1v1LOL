//! Battle Royale (Showdown, Grand BR, Mini BR, the bot and FTUE modes; `docs/port/modes-br.md`): the waiting
//! platform and its dissolve, the dive trigger, the countdown's minimum wait, `DelayUntilAmmoIsConsumed`, and the
//! power cubes a player drops on death, and the team modes' downed state and revive (`HasDownedState`:
//! `PlayerHealth`, `PlayerRevive`). The dive and glide themselves are in `player.rs`, consumables in
//! `world.rs`, pickups and crates in `items.rs`, the 4-phase zone and its final showdown in `zone.rs`.
//!
//! Every map of the family has a `DiveStateTrigger` (`BR_City`, `BR_Western`, `BR_Dragons_Island`,
//! `Mini_BR_City`, `BR_Practice_City`); a mode played on one of them with a match flow gets this state.
use glam::Vec3;
use rusty1v1_data::map::MapLayout;
use rusty1v1_data::modes::GameStartTransitionType;
use serde::{Deserialize, Serialize};

use crate::collide::{self, Obb, Solid};
use crate::event::{DamageCause, SimEvent};
use crate::game::Phase;
use crate::input::PlayerInput;
use crate::items::{PickupId, PickupKind};
use crate::player::{AvatarKind, Dive, Downed};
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

pub fn after_step(w: &mut World, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    downed_step(w, cmd, events);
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

// ---- Downed and revive (`HasDownedState`: Showdown_Duos/Trios/Squads, ShowdownZeroBuilds_Duos,
// GrandBattleRoyale_Duos, MiniBattleRoyale_Duos, MiniBattleRoyaleBotsTeams). `DEC` = `ignored/decompiled/1v1/`.

fn team(w: &World, p: EntityId) -> Option<u8> {
    w.game.as_ref().and_then(|g| g.team_of(p))
}

fn is_bot(w: &World, p: EntityId) -> bool {
    w.bots.iter().any(|b| b.id == p)
}

/// `PlayerHealth.CanBeRevived` (`DEC/PlayerHealth.cs:605-612`): a teammate of the same kind is up (neither
/// downed nor dead). A bot looks at the bots of its team (`BotControllers`), a player at the players
/// (`PlayerControllers` with `IsTeammate`): a player whose only teammates are bots is never downed.
fn can_be_revived(w: &World, id: EntityId) -> bool {
    let Some(t) = team(w, id) else { return false };
    let bot = is_bot(w, id);
    w.avatars.iter().any(|o| {
        o.id != id
            && o.alive
            && o.downed.is_none()
            && o.kind == AvatarKind::Human
            && team(w, o.id) == Some(t)
            && is_bot(w, o.id) == bot
    })
}

/// `ApplyHit` at 0 health with `ShouldDownPlayer` (`DEC/PlayerHealth.cs:536-541`, `:596-603`) → `PlayerDown`
/// (`:249-264`): the health refills to `MaxDownedHealth` (= `_maxHealth`), 1 s of immunity
/// (`_downedImmunityDuration`), the bleed starts; `SetCrawling` (`vThirdPersonController.cs:119-131`: the legs
/// collider and the crouch camera height, as crouching), `UnequipAllWeapons` (`WeaponsController.cs:2034`, so
/// no reload and no consumable), `CancelActiveBuilding` (`PlayerBuildingManager.cs:298`). `false`: not downed.
pub(crate) fn down(
    w: &mut World,
    victim: EntityId,
    attacker: Option<EntityId>,
    events: &mut Vec<SimEvent>,
) -> bool {
    let a = &w.avatars[victim as usize];
    if !w.cfg.mode.has_downed_state || a.downed.is_some() || !can_be_revived(w, victim) {
        return false;
    }
    let (h, dt, cam) = (&w.cfg.player.health, w.cfg.dt, &w.cfg.player.camera);
    let a = &mut w.avatars[victim as usize];
    a.health = a.max_health;
    a.immune_ticks = ticks(h.downed_immunity_duration, dt);
    // The bleed's first wait counts from the next step (this step's `downed_step` runs after the hit), as the
    // immunity's does, so the first bleed lands as the immunity ends (both coroutines wait 1 s).
    a.downed = Some(Downed {
        by: attacker,
        bleed: ticks(h.downed_bleed_interval, dt) + 1,
        revive: None,
    });
    a.crouched = true;
    a.aim.stop(cam, cam.zoom_out_duration);
    if let Some(s) = a.weapons.get_mut(a.slot as usize) {
        s.reload_ticks = None;
    }
    if let Some((slot, _)) = a.channel.take() {
        events.push(SimEvent::ChannelEnded {
            player: victim,
            slot,
            used: false,
        });
    }
    if a.building.take().is_some() {
        events.push(SimEvent::BuildModeChanged {
            player: victim,
            piece: None,
        });
    }
    events.push(SimEvent::Downed { victim, attacker });
    true
}

/// `CanAct` is false while downed (`PlayerController.cs:297-306`): only the crawl and the look go through (no
/// fire, build, jump, crouch, interact: `TryFireWeapon`, `Crouch`, `Jump` refuse it). Being revived locks the
/// movement and the body's turn (`PlayerRevive.ChannelReviveRemote`: `LockMovement`, `LockRotationY`).
pub(crate) fn downed_input(w: &World, i: &mut PlayerInput) {
    let Some(a) = w.avatars.get(i.player as usize) else {
        return;
    };
    let Some(d) = a.downed else { return };
    let locked = d.revive.is_some();
    *i = PlayerInput {
        player: i.player,
        move_x: if locked { 0.0 } else { i.move_x },
        move_y: if locked { 0.0 } else { i.move_y },
        yaw: if locked { a.yaw } else { i.yaw },
        pitch: i.pitch,
        ..PlayerInput::default()
    };
}

/// `CheckIfTeamWiped` on a death (`DEC/PlayerHealth.cs:663-686`): a downed player whose team has nobody up to
/// revive it dies (its downer gets the kill, `SetActualKiller`). Only players (`IsMine()` leaves bots out): a
/// downed bot bleeds out instead. The port lands it as a bleed hit of the health left.
pub(crate) fn team_wipe(w: &mut World, dead: EntityId, events: &mut Vec<SimEvent>) {
    if !w.cfg.mode.has_downed_state {
        return;
    }
    let Some(t) = team(w, dead) else { return };
    let wiped: Vec<EntityId> = w
        .avatars
        .iter()
        .filter(|a| a.alive && a.downed.is_some() && team(w, a.id) == Some(t))
        .filter(|a| !is_bot(w, a.id) && !can_be_revived(w, a.id))
        .map(|a| a.id)
        .collect();
    for id in wiped {
        let a = &mut w.avatars[id as usize];
        let Some(d) = a.downed.filter(|_| a.alive) else {
            continue;
        };
        a.immune_ticks = 0;
        let hp = a.health;
        w.damage(id, d.by, DamageCause::Bleed, hp, true, false, events);
    }
}

/// `PlayerRevive.CanRevive` and its range (`DEC/PlayerRevive.cs:61-69`, `:92-98`): `reviver` is up, on the
/// target's team, standing still (`IsStandingStill`: grounded, no move input), not shooting (inferred: the
/// trigger held), and its legs collider (the `TriggerEvents` on `PolyPlayer`'s legs, inferred: the solid legs
/// capsule) touches the target's `ReviveCollider` sphere (r 1.32 at y 0.5, scaled with the body).
fn can_revive(w: &World, cmd: &[Option<PlayerInput>], reviver: EntityId, target: EntityId) -> bool {
    let (Some(r), Some(d)) = (w.avatar(reviver), w.avatar(target)) else {
        return false;
    };
    let input = cmd
        .get(reviver as usize)
        .copied()
        .flatten()
        .unwrap_or_default();
    if reviver == target
        || !r.alive
        || r.downed.is_some()
        || r.kind != AvatarKind::Human
        || team(w, reviver).is_none()
        || team(w, reviver) != team(w, target)
        || !r.grounded
        || input.move_x != 0.0
        || input.move_y != 0.0
        || input.fire
    {
        return false;
    }
    let (h, scale) = (&w.cfg.player.health, w.cfg.player.body.root_scale);
    let centre = d.pos + h.revive_center * scale;
    let (s, radius) = crate::player::body_spheres(&w.cfg, true);
    let (a, b) = (r.pos + s[0], r.pos + s[2]);
    let ab = b - a;
    let t = ((centre - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    centre.distance(a + ab * t) <= h.revive_radius * scale + radius
}

/// Each step, for every downed player: a teammate who can revive it channels `_timeToRevive`
/// (`StartChannelling(RevivePlayer, Revive, _timeToRevive)`), during which its bleed stops
/// (`ToggleHealthBleed(false)`); a channel that breaks restarts the bleed's wait. Otherwise `HealthBleed`
/// hits `_downedBleedPerSecond` every `downed_bleed_interval` (`DEC/PlayerHealth.cs:353-360`). Which teammate
/// when several stand by: the lowest id **(inferred: the original takes the last that entered the range)**.
fn downed_step(w: &mut World, cmd: &[Option<PlayerInput>], events: &mut Vec<SimEvent>) {
    if !w.cfg.mode.has_downed_state {
        return;
    }
    let h = w.cfg.player.health.clone();
    let dt = w.cfg.dt;
    for id in 0..w.avatars.len() as EntityId {
        let a = &w.avatars[id as usize];
        let Some(mut d) = a.downed.filter(|_| a.alive) else {
            continue;
        };
        match d.revive {
            Some((r, t)) if can_revive(w, cmd, r, id) => {
                if t <= 1 {
                    revive(w, id, r, events);
                    continue;
                }
                d.revive = Some((r, t - 1));
            }
            Some(_) => {
                d.revive = None;
                d.bleed = ticks(h.downed_bleed_interval, dt);
                events.push(SimEvent::Reviving {
                    player: id,
                    reviver: None,
                });
            }
            None => {
                let n = w.avatars.len() as EntityId;
                if let Some(r) = (0..n).find(|&r| can_revive(w, cmd, r, id)) {
                    d.revive = Some((r, ticks(h.time_to_revive, dt)));
                    events.push(SimEvent::Reviving {
                        player: id,
                        reviver: Some(r),
                    });
                } else if d.bleed <= 1 {
                    d.bleed = ticks(h.downed_bleed_interval, dt);
                    w.avatars[id as usize].downed = Some(d);
                    let dmg = h.downed_bleed_per_second;
                    w.damage(id, d.by, DamageCause::Bleed, dmg, true, false, events);
                    continue;
                } else {
                    d.bleed -= 1;
                }
            }
        }
        w.avatars[id as usize].downed = Some(d);
    }
}

/// `RevivePlayer` → `PlayerRevivedRemote` → `PlayerHealth.Revive` (`DEC/PlayerHealth.cs:266-282`): up again
/// with `_maxHealth * (_reviveHealthPercent / 100)` (integer division, as the original), no immunity, standing
/// (`SetCrawling(false)`), the held weapon equipped again (`EquipWeapon`, its `EquipDelay`, inferred as a
/// switch). The original keeps the movement locked until the stand-up animation ends; the port does not
/// **(inferred)**.
fn revive(w: &mut World, id: EntityId, reviver: EntityId, events: &mut Vec<SimEvent>) {
    let pct = w.cfg.player.health.revive_health_percent;
    let (cfg, a) = (&w.cfg, &mut w.avatars[id as usize]);
    a.health = a.max_health * (pct / 100);
    a.downed = None;
    a.immune_ticks = 0;
    a.crouched = false;
    if let Some(s) = a.weapons.get_mut(a.slot as usize) {
        s.cooldown = cfg.kit[s.def].equip_delay;
    }
    events.push(SimEvent::Revived {
        player: id,
        reviver,
    });
}
