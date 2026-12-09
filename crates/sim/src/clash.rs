//! Clash rounds (`ignored/decompiled/1v1/Justplay/Gameplay/Modes/ClashModeManager.cs`, `docs/map/modes.md`
//! §3.4; `docs/port/modes-box.md` §4, `docs/port/modes-clashmaps.md`): the Box family wrote it (Task 11), the
//! Clash-maps family carries it on (Task 12). [`World::clash`] holds the state (in `WorldState` and the
//! hash); [`after_step`] runs at the end of every [`World::step`].
//!
//! A Clash match (`GameModeType::Clash`: `1v1_Clash_Box` .. `4v4_Clash_Box` on the box maps; `1v1_Clash`,
//! `1v1_Clash_Custom`, `2v2_Clash` .. `4v4_Clash`, `Clash_Custom` on Zombies, Clash_City and Clash_Western)
//! is rounds inside one
//! match: a round ends when at most one player (or one team) is alive (`ShouldRoundEnd`, :68-90); the
//! survivor's side scores 1 (`EndRound`, :115-133), which may end the match (`ScoreToWin` 2, the
//! shared `ScoreBased` handler); else, 3 s after the last death (`_delayUntilRespawn`), builds go,
//! everyone respawns frozen, the zone resets, and the next round starts after `GameStartDelay` (7 s,
//! `CustomGameStartDelay`) with the zone closing after `GameLength` (90 s).
//!
//! Kills score only in `1v1_Clash_Custom` and `Clash_Custom`, the two Clash modes with
//! `ShouldRaiseScoreOnDeath` 1 ([`score_deaths`]); in the other eight it is 0, so
//! `GameScoreManager.ShouldUpdateScore` returns false before its Clash branch (`GameScoreManager.cs:158`)
//! and the round point is the only score.
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::event::PieceEnd;
use crate::game::{Change, Phase, Roll};
use crate::world::{ticks, yaw_of, EntityId, Hasher, World, WorldState};
use crate::zone::{Stage as ZoneStage, Zone};
use crate::SimEvent;

/// `ClashModeManager._delayUntilRespawn` (3 in the BoxFight, BoxFight_Teams and BoxFight_Big scenes).
pub const DELAY_UNTIL_RESPAWN: f32 = 3.0;

/// Where the round is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// `IsWaitingToStart`: players are frozen (`OnPlayerSpawned` → `SetFrozen`, :63-66) until
    /// `StartRound`. `ticks`: left of the start delay after a reset (`OnRoundReset`, :160-165); `None`
    /// before the first round, which the match's own countdown starts (`GameStarted` → `StartRound`).
    Waiting {
        ticks: Option<u32>,
    },
    Playing,
    /// `_isRoundOver`: ticks left until the reset (death time + `_delayUntilRespawn`, :141-145).
    Over {
        ticks: u32,
    },
}

/// The Clash round state (`GameModeType::Clash` modes only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clash {
    /// `ClashModeManager.Round`, from 1.
    pub round: u32,
    pub stage: Stage,
    /// Who took each round so far (`RoundOver`, for the score dots of `ClashModeScoreboard`): the team in
    /// team modes, else the player; `None` when nobody survived (nobody scores).
    pub results: Vec<Option<u32>>,
}

impl Default for Clash {
    fn default() -> Self {
        Self {
            round: 1,
            stage: Stage::Waiting { ticks: None },
            results: Vec::new(),
        }
    }
}

impl Clash {
    pub fn hash_into(&self, h: &mut Hasher) {
        h.u64(self.round.into());
        let (tag, t) = match self.stage {
            Stage::Waiting { ticks } => (0, ticks.unwrap_or(u32::MAX)),
            Stage::Playing => (1, 0),
            Stage::Over { ticks } => (2, ticks),
        };
        h.u64(tag);
        h.u64(t.into());
        for r in &self.results {
            h.u64(r.map_or(u64::MAX, u64::from));
        }
    }

    /// `ClashModeScoreboard.SetRoundStartText`: "Final Round" once a round could decide the match for
    /// either side (`round > ScoreToWin * 2 - 2`).
    pub fn final_round(&self, score_to_win: i32) -> bool {
        self.round as i32 > score_to_win * 2 - 2
    }
}

/// Whether player `id` is frozen (`PlayerController.SetFrozen`: no movement, no turning of the body, no
/// shots (`WeaponsController.cs:1050`), no builds (`BuildingManager.cs:298`); the camera still turns).
/// True for everyone alive while the round waits to start, also during the first countdown, although
/// Clash modes have `CanPlayersMoveWhileWaiting`.
pub fn frozen(w: &World, id: EntityId) -> bool {
    let (Some(c), Some(g)) = (&w.clash, &w.game) else {
        return false;
    };
    let waiting = matches!(g.phase, Phase::Waiting | Phase::Starting { .. })
        || matches!(c.stage, Stage::Waiting { .. });
    waiting && !g.decided() && w.avatar(id).is_some_and(|a| a.alive)
}

pub fn after_step(w: &mut World, events: &mut Vec<SimEvent>) {
    let (Some(c), Some(g)) = (&w.clash, &w.game) else {
        return;
    };
    if g.decided() {
        return;
    }
    let stage = c.stage;
    if score_deaths(w, events) {
        return;
    }
    if w.game
        .as_ref()
        .is_some_and(|g| matches!(g.phase, Phase::InProgress { .. }))
    {
        match stage {
            Stage::Waiting { ticks: None } => start_round(w, false),
            Stage::Waiting { ticks: Some(t) } if t <= 1 => start_round(w, true),
            Stage::Waiting { ticks: Some(t) } => {
                set_stage(w, Stage::Waiting { ticks: Some(t - 1) })
            }
            Stage::Playing if should_round_end(w) => end_round(w, events),
            Stage::Playing => {}
            Stage::Over { ticks } if ticks <= 1 => reset_round(w, events),
            Stage::Over { ticks } => set_stage(w, Stage::Over { ticks: ticks - 1 }),
        }
    }
    hold_frozen(w);
}

fn set_stage(w: &mut World, s: Stage) {
    if let Some(c) = &mut w.clash {
        c.stage = s;
    }
}

/// `PlayersManager.PlayerControllers`: the living players of the room.
fn alive(w: &World) -> Vec<EntityId> {
    let g = w.game.as_ref().expect("clash runs in a match");
    let mut v: Vec<EntityId> = g
        .players
        .iter()
        .copied()
        .filter(|&p| w.avatar(p).is_some_and(|a| a.alive))
        .collect();
    v.sort_unstable();
    v
}

/// `ShouldRoundEnd` (:68-90): at most one living player, or (teams) no two living teams.
fn should_round_end(w: &World) -> bool {
    let g = w.game.as_ref().expect("clash runs in a match");
    let alive = alive(w);
    if !w.cfg.mode.is_teams {
        return alive.len() <= 1;
    }
    let mut teams = alive.iter().filter_map(|&p| g.team_of(p));
    let first = teams.next();
    teams.all(|t| Some(t) == first)
}

/// `EndRound` (:109-158) up to the wait: +1 to the first living controller's side (the lowest id:
/// `PlayerControllers` enumerates in insertion order, (inferred) join order), then the win handler
/// (`PlayerScoreChanged` / `TeamScoreChanged` → `CheckForGameOver`); if the match goes on, the zone
/// stops (`StopZoneShrinking`: no shrink, no damage ticks) and the reset waits.
fn end_round(w: &mut World, events: &mut Vec<SimEvent>) {
    let first = alive(w).first().copied();
    let (mode, dt) = (w.cfg.mode.clone(), w.cfg.dt);
    let g = w.game.as_mut().expect("clash runs in a match");
    let side = first.and_then(|p| {
        if mode.is_teams {
            let t = g.team_of(p)?;
            g.add_team_score(t, 1);
            Some(u32::from(t))
        } else {
            g.add_score(p, 1);
            Some(p)
        }
    });
    if let Some(c) = &mut w.clash {
        c.results.push(side);
        c.stage = Stage::Over {
            ticks: ticks(DELAY_UNTIL_RESPAWN, dt).max(1),
        };
    }
    if game_over(w, events) {
        return;
    }
    if let Some(z) = &mut w.zone {
        z.stage = ZoneStage::Idle;
    }
}

/// `PlayerScoreChanged` / `TeamScoreChanged` → `CheckForGameOver` with the players in play (`IsInPlay`:
/// Clash's dead stay in play). Returns whether the match ended.
fn game_over(w: &mut World, events: &mut Vec<SimEvent>) -> bool {
    let (mode, dt) = (w.cfg.mode.clone(), w.cfg.dt);
    let g = w.game.as_ref().expect("clash runs in a match");
    let in_play: Vec<EntityId> = g
        .players
        .iter()
        .copied()
        .filter(|&p| g.in_play(p, w.avatar(p).is_some_and(|a| a.alive), &mode))
        .collect();
    let living = alive(w);
    let roll = Roll { alive: &living };
    let g = w.game.as_mut().expect("clash runs in a match");
    let Some(Change::Ended(o)) = g.check(&mode, &in_play, &roll, false) else {
        return false;
    };
    // `GameManager.EndGame`; the result screen's win/defeat transition is skipped in Clash
    // (`ResultScreenManager.cs:491`), so only `DelayBeforeResultScreenDisplay` (5 s) is waited.
    g.end(&mode, 0.0, dt);
    events.push(SimEvent::RoundEnded {
        round: g.round,
        winners: o.winners,
        tie: o.tie,
        timed_out: o.timed_out,
    });
    true
}

/// `GameScoreManager.UpdateScoreOnPlayerDeath` in the two Clash modes with `ShouldRaiseScoreOnDeath`
/// (`1v1_Clash_Custom`, `Clash_Custom`; the other eight have 0). The shared `Match::on_death` already gave a
/// kill +1 (`_pointsGainedOnKill`, 1 in all three Clash scenes) to the killer and its team. Clash differs in
/// two ways: a killer without a controller (dead before its victim) scores nothing (`ShouldUpdateScore`,
/// `GameScoreManager.cs:162-173`), so that point is taken back; and a death without a killer or by the
/// victim's own hand (storm, fall) gives +1 to the first controller left (`:129-147`; the lowest id,
/// (inferred) as in [`end_round`]). Deaths are this step's `Killed` events in order: the controllers at a
/// death are the living plus those who die later in the step. Returns whether the match ended.
fn score_deaths(w: &mut World, events: &mut Vec<SimEvent>) -> bool {
    if !w.cfg.mode.should_raise_score_on_death {
        return false;
    }
    let deaths: Vec<(EntityId, Option<EntityId>)> = events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Killed { victim, killer, .. } => Some((*victim, *killer)),
            _ => None,
        })
        .collect();
    let living = alive(w);
    let teams = w.cfg.mode.is_teams;
    let mut scored = false;
    for (i, &(victim, killer)) in deaths.iter().enumerate() {
        let mut controllers: Vec<EntityId> = living
            .iter()
            .copied()
            .chain(deaths[i + 1..].iter().map(|d| d.0))
            .collect();
        controllers.sort_unstable();
        controllers.dedup();
        let g = w.game.as_mut().expect("clash runs in a match");
        let (who, add) = match killer.filter(|&k| k != victim) {
            Some(k) if controllers.contains(&k) => continue,
            Some(k) if g.players.contains(&k) => (k, -1),
            Some(_) => continue,
            None => match controllers.first() {
                Some(&first) => (first, 1),
                None => continue,
            },
        };
        g.add_score(who, add);
        if let Some(t) = g.team_of(who).filter(|_| teams) {
            g.add_team_score(t, add);
        }
        scored |= add > 0;
    }
    scored && game_over(w, events)
}

/// The rest of `EndRound` and `OnRoundReset` (:146-165): all player builds go
/// (`KillAllBuildings(shouldKillSceneBuildings: false)`: the scene builds stay as they are, broken ones
/// broken, until a new match loads the scene again), every player in the room respawns
/// (`InstantiateNetworkedPlayer(isRespawn: true)`) frozen, `Round++`, the timer restarts, the zone is
/// put back (`ResetZone`: `InitZone`) and `StartRound` waits `GameStartDelay`.
fn reset_round(w: &mut World, events: &mut Vec<SimEvent>) {
    for p in w.pieces.values().filter(|p| !p.is_scene()) {
        events.push(SimEvent::PieceRemoved {
            piece: p.id,
            why: PieceEnd::Destroyed,
        });
    }
    // The piece colliders are private to the world; `set_state` drops those of removed pieces.
    let mut pieces = w.pieces.clone();
    pieces.retain(|_, p| p.is_scene());
    w.set_state(WorldState {
        pieces,
        ..w.state()
    });
    let round = w.clash.as_ref().map_or(1, |c| c.round);
    let mut players = w.game.as_ref().map_or_else(Vec::new, |g| g.players.clone());
    players.sort_unstable();
    for p in players {
        let (pos, yaw) = spawn_point(w, p, round);
        respawn(w, p, pos, yaw);
        events.push(SimEvent::Respawned { player: p, pos });
    }
    let m = &w.cfg.mode;
    let delay = if m.custom_game_start_delay >= 0.0 {
        m.custom_game_start_delay
    } else {
        w.cfg.game_start_delay
    };
    let (dt, length) = (w.cfg.dt, m.game_length as f32);
    if let Some(c) = &mut w.clash {
        c.round += 1;
        c.stage = Stage::Waiting {
            ticks: Some(ticks(delay, dt).max(1)),
        };
    }
    // `TimerCounter.SetTimerValues(GameLength, now)`.
    if let Some(g) = &mut w.game {
        g.phase = Phase::InProgress {
            ticks: Some(ticks(length, dt)),
        };
    }
    if let Some(def) = &w.cfg.map.zone {
        w.zone = Some(Zone::new(def));
    }
}

/// `StartRound` (:177-189): the zone starts closing after `GameLength` (`SetStartCloseTime`,
/// `StartZoneLifecycle`; the first round's lifecycle was started by `GameStarted`), players are
/// unfrozen with immunity (`SetImmunity(true)`: `ImmunityTime`), the timer restarts
/// (`SetRemainingTime(GameLength)`).
fn start_round(w: &mut World, reset: bool) {
    let (dt, mode) = (w.cfg.dt, w.cfg.mode.clone());
    if let (Some(z), Some(def)) = (&mut w.zone, &w.cfg.map.zone) {
        if reset {
            let half = (w.cfg.map.bounds.max.x - w.cfg.map.bounds.min.x) / 2.0;
            z.start(def, &mode, half, &mut w.rng);
        }
        z.time_until_closing_starts = mode.game_length as f32;
    }
    for p in alive(w) {
        let a = &mut w.avatars[p as usize];
        a.immune_ticks = ticks(mode.immunity_time, dt);
        a.build_cooldown = 0.0;
        for wp in &mut a.weapons {
            wp.cooldown = 0.0;
        }
    }
    set_stage(w, Stage::Playing);
    if let Some(g) = &mut w.game {
        g.phase = Phase::InProgress {
            ticks: Some(ticks(mode.game_length as f32, dt)),
        };
    }
}

/// `ClashModeManager.GetSpawnPoint` (:167-175) with the round before `Round++`: solo
/// `SpawnPoints[(PlayerId + Round) % n]` (`PlayerId` = the Photon actor number, from 1: (inferred) our
/// id + 1); teams `GetPlayerSpawnPoint(isRespawn: true, offset: Round - 1)`: the group
/// `(team + offset) % min(groups, NumberOfTeams)`, the child by the player's place among its team
/// (`PlayersManager.cs:409-426`).
fn spawn_point(w: &World, id: EntityId, round: u32) -> (Vec3, f32) {
    use rusty1v1_data::modes::SpawnPointsType;
    let (m, s) = (&w.cfg.mode, &w.cfg.map.spawns);
    let g = w.game.as_ref().expect("clash runs in a match");
    let team = g.team_of(id);
    if let (true, Some(t), false) = (
        m.is_teams && m.number_of_teams <= 4 && m.spawn_points_type == SpawnPointsType::Teams,
        team,
        s.teams.is_empty(),
    ) {
        let n = s.teams.len().min(m.number_of_teams.max(1) as usize);
        let group = &s.teams[(t as usize + round as usize - 1) % n];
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
    let points = match m.spawn_points_type {
        SpawnPointsType::FFA if !s.ffa.is_empty() => &s.ffa,
        _ => &s.single,
    };
    let sp = &points[(id as usize + 1 + round as usize) % points.len()];
    (sp.position, yaw_of(sp.rotation))
}

/// A new body at `pos` with the respawn values (`World::reset_avatar(respawn: true)`: full health,
/// `RespawnStartingArmor`, fresh weapons, the starting materials). No immunity yet: a body spawned while
/// the round waits only shows the bubble (`PlayerHealth.cs:150-156`, `SetImmunity(.., isVisualOnly)`).
fn respawn(w: &mut World, id: EntityId, pos: Vec3, yaw: f32) {
    w.reset_avatar(id, pos, yaw, true);
    w.avatars[id as usize].immune_ticks = 0;
}

/// Holds frozen players in place after the step moved them.
/// shortcut: the world's step lets them act first (its `CanPlayersAct` filter is per match, not per
/// player), so this puts the body back on its spawn's XZ, cancels jumps, and keeps the weapon and build
/// timers from running out; drop it once `World::step` blanks the inputs of [`frozen`] players.
fn hold_frozen(w: &mut World) {
    if w.clash.is_none() {
        return;
    }
    let ids: Vec<EntityId> = w
        .game
        .as_ref()
        .map_or_else(Vec::new, |g| g.players.clone())
        .into_iter()
        .filter(|&p| frozen(w, p))
        .collect();
    for p in ids {
        let a = &mut w.avatars[p as usize];
        a.pos.x = a.spawn.x;
        a.pos.z = a.spawn.z;
        a.vel = Vec3::new(0.0, a.vel.y.min(0.0), 0.0);
        a.jump_ticks = 0;
        a.build_cooldown = a.build_cooldown.max(1.0);
        for wp in &mut a.weapons {
            wp.cooldown = wp.cooldown.max(1.0);
        }
    }
}
