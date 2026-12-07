//! The match lifecycle: `GameManager`'s state machine with the `LastManStandingWinCondition`
//! (`docs/map/modes.md` §3.2, §4; `ignored/decompiled/1v1/Assets/Scripts/GameManager.cs`,
//! `LastManStandingWinCondition.cs`, `WinConditionHandler.cs`). Only for online modes whose win
//! condition is `LastPlayersStanding` without teams (`1v1`, `1v1_Competitive`, `BoxFight_1v1`...);
//! other modes keep running without one ([`Match::applies`]), so Practice is unchanged.
//!
//! The original has one round per match: a kill, a leaver or the time limit ends it, then the
//! result screen offers "Play again", which leaves the room and queues for a new match
//! (`MatchResultScreen.cs:30-37`). Here the two players stay in the room instead: once everyone
//! present asks for a rematch the next match starts in place, and the room counts wins (our
//! addition).
use rusty1v1_data::modes::{ModeInfo, WinConditionType};
use serde::{Deserialize, Serialize};

use crate::world::{ticks, EntityId, Hasher};

/// `MatchState` without `Matchmaking` (no in-game matchmaking here).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// `WaitingForPlayers`: fewer than `MinPlayers` in the room. Nobody can act
    /// (`CanPlayersMoveWhileWaiting`, `GameManager.cs:114-131`).
    Waiting,
    /// `Starting`: `ticks` left of the start delay (`GameManager.cs:830-833`, 3 s on NormalMap);
    /// nobody can act.
    Starting { ticks: u32 },
    /// `InProgress`: ticks left of `GameLength`, `None` when the mode cannot time out
    /// (`GameManager.cs:367-375`).
    InProgress { ticks: Option<u32> },
    /// `Ending`: decided; players can still act until the result screen, after the win/defeat
    /// transition and `DelayBeforeResultScreenDisplay` (`ResultScreenManager.cs:491-503`).
    Ending { ticks: u32 },
    /// `Ended`: the result screen; nobody can act (`GameManager.cs:725-730`).
    Ended,
}

/// How a match ended (`WinConditionHandler.CheckForGameOver`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// The players still in play; on a tie, everyone who was (`GetTiedPlayers`).
    pub winners: Vec<EntityId>,
    pub tie: bool,
    /// `GameLength` ran out (`HasTimedOut`).
    pub timed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub phase: Phase,
    /// Matches started in this room, from 1 (0 while the first one waits for players).
    pub round: u32,
    /// Players in the room, in join order (their spawn order, `GetPlayerSpawnPoint`).
    pub players: Vec<EntityId>,
    /// Matches won in this room, by player (our addition; the original has no series).
    pub wins: Vec<(EntityId, u32)>,
    /// The last match's result.
    pub outcome: Option<Outcome>,
    /// Players on the result screen who asked for a rematch.
    pub rematch: Vec<EntityId>,
}

/// What the match did this step, for [`crate::SimEvent`]s and the world.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A new match: reset the arena and the players, then count down.
    Start,
    Started,
    Ended(Outcome),
    ResultScreen,
}

impl Match {
    /// Whether `mode` runs the match flow: online, solo, last player standing.
    pub fn applies(mode: &ModeInfo) -> bool {
        !mode.is_offline
            && !mode.is_teams
            && mode.win_condition_type == WinConditionType::LastPlayersStanding
    }

    pub fn new() -> Self {
        Self {
            phase: Phase::Waiting,
            round: 0,
            players: Vec::new(),
            wins: Vec::new(),
            outcome: None,
            rematch: Vec::new(),
        }
    }

    /// `CanPlayersAct`: moving, shooting and building (looking around always works).
    pub fn can_act(&self) -> bool {
        matches!(self.phase, Phase::InProgress { .. } | Phase::Ending { .. })
    }

    pub fn wins_of(&self, id: EntityId) -> u32 {
        self.wins.iter().find(|w| w.0 == id).map_or(0, |w| w.1)
    }

    fn enough(&self, mode: &ModeInfo) -> bool {
        self.players.len() >= mode.min_players.max(1) as usize
    }

    /// A player joined. A full room starts a match from the waiting room or the result screen
    /// (the newcomer's opponent left).
    pub fn join(&mut self, id: EntityId, mode: &ModeInfo) -> Option<Change> {
        self.players.push(id);
        self.rematch.clear();
        (matches!(self.phase, Phase::Waiting | Phase::Ended) && self.enough(mode))
            .then_some(Change::Start)
    }

    /// A player left (`PlayerLeftRoom` → `CheckForGameOver`). Before the start the others wait
    /// again; during a match the players still in play win.
    pub fn leave(&mut self, id: EntityId, alive: &[EntityId]) -> Option<Change> {
        self.players.retain(|&p| p != id);
        self.rematch.clear();
        match self.phase {
            Phase::Starting { .. } => {
                self.phase = Phase::Waiting;
                None
            }
            Phase::InProgress { .. } => self.check(alive, false),
            _ => None,
        }
    }

    /// `LastManStandingWinCondition`: after a death or a leave, or forced by the time limit.
    /// `alive`: the players in the room still alive (`IsInPlay`).
    pub fn check(&mut self, alive: &[EntityId], timed_out: bool) -> Option<Change> {
        if !matches!(self.phase, Phase::InProgress { .. }) {
            return None;
        }
        let opponents = alive.len() > 1;
        if opponents && !timed_out {
            return None;
        }
        // `GetWinners`: nobody while opponents remain (a time-out), else the survivors; no winner
        // is a tie among everyone still in the room (`GetTiedPlayers`).
        let winners: Vec<_> = if opponents {
            Vec::new()
        } else {
            alive.to_vec()
        };
        let tie = winners.is_empty();
        let outcome = Outcome {
            winners: if tie { self.players.clone() } else { winners },
            tie,
            timed_out,
        };
        if !outcome.tie {
            for &w in &outcome.winners {
                match self.wins.iter_mut().find(|e| e.0 == w) {
                    Some(e) => e.1 += 1,
                    None => self.wins.push((w, 1)),
                }
            }
        }
        self.outcome = Some(outcome.clone());
        Some(Change::Ended(outcome))
    }

    /// A rematch request from the result screen; everyone in a full room asking starts one.
    pub fn ask_rematch(&mut self, id: EntityId, mode: &ModeInfo) -> Option<Change> {
        if self.phase != Phase::Ended || !self.players.contains(&id) || self.rematch.contains(&id) {
            return None;
        }
        self.rematch.push(id);
        (self.enough(mode) && self.players.iter().all(|p| self.rematch.contains(p)))
            .then_some(Change::Start)
    }

    /// Enters `Starting` for the next match (after the world has reset the arena). `scene_delay`:
    /// the scene's `_gameStartDelay`, used unless the mode has its own (`GameManager.cs:253`).
    pub fn start(&mut self, mode: &ModeInfo, scene_delay: f32, dt: f32) {
        let delay = if mode.custom_game_start_delay >= 0.0 {
            mode.custom_game_start_delay
        } else {
            scene_delay
        };
        self.round += 1;
        self.rematch.clear();
        self.phase = Phase::Starting {
            ticks: ticks(delay, dt).max(1),
        };
    }

    /// One step of the timers; `alive` as in [`Match::check`].
    pub fn tick(&mut self, mode: &ModeInfo, dt: f32, alive: &[EntityId]) -> Option<Change> {
        match self.phase {
            Phase::Starting { ticks: 1 } => {
                // `StartGame`; a room already short of players is decided at once
                // (`GameManager.cs:1000-1003`).
                self.phase = Phase::InProgress {
                    ticks: mode
                        .can_time_out
                        .then(|| ticks(mode.game_length as f32, dt)),
                };
                Some(Change::Started)
            }
            Phase::Starting { ticks } => {
                self.phase = Phase::Starting { ticks: ticks - 1 };
                None
            }
            Phase::InProgress { ticks: Some(1) } => {
                self.phase = Phase::InProgress { ticks: Some(0) };
                // `TimeRanOut` ends the match only if `DoesGameEndOnTimeOut`.
                self.check(alive, mode.does_game_end_on_time_out)
            }
            Phase::InProgress { ticks: Some(t) } if t > 1 => {
                self.phase = Phase::InProgress { ticks: Some(t - 1) };
                None
            }
            Phase::Ending { ticks } if ticks <= 1 => {
                self.phase = Phase::Ended;
                Some(Change::ResultScreen)
            }
            Phase::Ending { ticks } => {
                self.phase = Phase::Ending { ticks: ticks - 1 };
                None
            }
            _ => None,
        }
    }

    /// Enters `Ending` (`EndGame`); `transition`: the result screen's win/defeat transition.
    pub fn end(&mut self, mode: &ModeInfo, transition: f32, dt: f32) {
        let wait = transition + mode.delay_before_result_screen_display;
        self.phase = Phase::Ending {
            ticks: ticks(wait, dt).max(1),
        };
    }

    pub fn hash_into(&self, h: &mut Hasher) {
        let (tag, t) = match self.phase {
            Phase::Waiting => (0, 0),
            Phase::Starting { ticks } => (1, ticks),
            Phase::InProgress { ticks } => (2, ticks.unwrap_or(u32::MAX)),
            Phase::Ending { ticks } => (3, ticks),
            Phase::Ended => (4, 0),
        };
        h.u64(tag);
        h.u64(t.into());
        h.u64(self.round.into());
        for &p in &self.players {
            h.u64(p.into());
        }
        for &(p, w) in &self.wins {
            h.u64(p.into());
            h.u64(w.into());
        }
        for &p in &self.rematch {
            h.u64(p.into());
        }
        h.bool(self.outcome.as_ref().is_some_and(|o| o.tie));
    }
}

impl Default for Match {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> rusty1v1_data::DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    #[test]
    fn only_solo_last_player_standing_online() {
        let d = data();
        let on = |n: &str| Match::applies(d.modes.mode(n).unwrap());
        assert!(on("1v1") && on("1v1_Competitive"));
        assert!(!on("Practice") && !on("FFA_Normal") && !on("2v2"));
    }

    #[test]
    fn a_kill_ends_and_a_time_out_ties() {
        let d = data();
        let m1 = d.modes.mode("1v1").unwrap();
        let mut m = Match::new();
        assert_eq!(m.join(5, m1), None);
        assert_eq!(m.join(6, m1), Some(Change::Start));
        m.start(m1, d.modes.game_start_delay, 0.05);
        assert_eq!(m.phase, Phase::Starting { ticks: 60 }); // 3 s
        for _ in 0..59 {
            assert_eq!(m.tick(m1, 0.05, &[5, 6]), None);
        }
        assert_eq!(m.tick(m1, 0.05, &[5, 6]), Some(Change::Started));
        assert_eq!(m.phase, Phase::InProgress { ticks: Some(2000) }); // 100 s
        assert_eq!(m.check(&[5, 6], false), None);
        let won = m.check(&[6], false).unwrap();
        assert_eq!(
            won,
            Change::Ended(Outcome {
                winners: vec![6],
                tie: false,
                timed_out: false
            })
        );
        assert_eq!((m.wins_of(6), m.wins_of(5)), (1, 0));
        // Time out with both alive: a tie, nobody scores.
        let mut t = Match::new();
        t.join(1, m1);
        t.join(2, m1);
        t.start(m1, d.modes.game_start_delay, 0.05);
        t.phase = Phase::InProgress { ticks: Some(1) };
        let Some(Change::Ended(o)) = t.tick(m1, 0.05, &[1, 2]) else {
            panic!("time out ends the match")
        };
        assert!(o.tie && o.timed_out && o.winners == [1, 2]);
        assert_eq!(t.wins_of(1) + t.wins_of(2), 0);
    }
}
