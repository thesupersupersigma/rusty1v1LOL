//! The match lifecycle: `GameManager`'s state machine, `WinConditionManager`'s handlers, `GameScoreManager`
//! and team assignment (`docs/map/modes.md` §3-§4; `ignored/decompiled/1v1/Assets/Scripts/GameManager.cs`,
//! `WinConditionHandler.cs`, `LastManStandingWinCondition.cs`, `LastTeamStandingWinCondition.cs`,
//! `ScoreBasedWinCondition.cs`, `TeamScoreBasedWinCondition.cs`, `GameScoreManager.cs`,
//! `Justplay/Utils/TeamUtils.cs`). Every online mode runs it ([`Match::applies`]); offline modes
//! (Practice) have none and keep their hashes.
//!
//! The original has one match per room: a win condition, a leaver or the time limit ends it, then the
//! result screen offers "Play again", which leaves the room and queues for a new match
//! (`MatchResultScreen.cs:30-37`). So does this port since v0.10.0 (`brainstorm.md` §1.23).
use rusty1v1_data::modes::{GameModeType, ModeInfo, WinConditionType};
use serde::{Deserialize, Serialize};

use crate::rng::Rng;
use crate::world::{ticks, EntityId, Hasher};

/// `GameScoreManager._pointsGainedOnKill` / `_pointsLostOnSuicide`: 1 and 0 in all 29 map scenes
/// (`docs/map/modes.md` §4).
pub const POINTS_ON_KILL: i32 = 1;
pub const POINTS_LOST_ON_SUICIDE: i32 = 0;

/// `MatchState` without `Matchmaking` (the lobby matchmakes before the room exists).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// `WaitingForPlayers`: the room is not full yet. Nobody can act
    /// (`CanPlayersMoveWhileWaiting`, `GameManager.cs:114-131`).
    Waiting,
    /// `Starting`: `ticks` left of the start delay (`GameManager.cs:830-833`); nobody can act.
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
    /// The winners; on a tie, the tied players (`GetTiedPlayers`).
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
    /// Players in the room, in join order (`PhotonNetwork.PlayerList` / actor order).
    pub players: Vec<EntityId>,
    /// The match's result, once decided.
    pub outcome: Option<Outcome>,
    /// Players the room waits for before it starts (the lobby's room size; `MinPlayers` by default).
    #[serde(default)]
    pub expected: u32,
    /// `Teams.Team` (A = 0 ...) of every player of a team mode, assigned at the start
    /// (`TeamUtils.UpdateTeams`). Players who left keep theirs (their `PlayerInfo` stays).
    #[serde(default)]
    pub teams: Vec<(EntityId, u8)>,
    /// `GameScoreManager.PlayerScores` / `TeamScores` (index = team).
    #[serde(default)]
    pub scores: Vec<(EntityId, i32)>,
    #[serde(default)]
    pub team_scores: Vec<i32>,
    /// Players out of play although they may respawn (`RespawnType` Elimination: `IsInPlay` is off
    /// from their death until they spawn again, `PlayersManager.UpdatePlayerInfoOnDeath`).
    #[serde(default)]
    pub out_of_play: Vec<EntityId>,
    /// Who left the room (their `PlayerInfo` stays, out of play).
    #[serde(default)]
    pub left: Vec<EntityId>,
    /// The team each player picked in the lobby (`Player.SetTeam` from the party room's team dropdown,
    /// `PartyRoomConnector.OnPlayerTeamChanged`), kept in `CanSelectTeamInLobby` modes.
    #[serde(default)]
    pub chosen: Vec<(EntityId, u8)>,
    /// The party each player came with (`Player.Party`, the backend's party; `TeamUtils.UpdateTeams` keeps a
    /// party on one team).
    #[serde(default)]
    pub parties: Vec<(EntityId, u64)>,
    /// The party of the next player to join (set by the lobby just before its hello, so a match that starts with
    /// that join already knows it).
    #[serde(default)]
    pub next_party: Option<u64>,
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

/// The players a win handler looks at, from the world.
pub struct Roll<'a> {
    /// Players with a controller (alive), the `PlayerControllers` keys.
    pub alive: &'a [EntityId],
}

impl Match {
    /// Whether `mode` runs the match flow: every online mode (`GameManager` runs in every map scene),
    /// and the offline ones with a win condition; offline Practice has none and is left as it was.
    pub fn applies(mode: &ModeInfo) -> bool {
        // Offline modes with a win condition (bots practice, offline Showdown, Zombies; Task 12) run the
        // match flow too; Practice, the trainers and the tutorials (`Undefined`) do not.
        !mode.is_offline || mode.win_condition_type != WinConditionType::Undefined
    }

    pub fn new() -> Self {
        Self {
            phase: Phase::Waiting,
            round: 0,
            players: Vec::new(),
            outcome: None,
            expected: 0,
            teams: Vec::new(),
            scores: Vec::new(),
            team_scores: Vec::new(),
            out_of_play: Vec::new(),
            left: Vec::new(),
            chosen: Vec::new(),
            parties: Vec::new(),
            next_party: None,
        }
    }

    /// `CanPlayersAct`: moving, shooting and building (looking around always works).
    pub fn can_act(&self, mode: &ModeInfo) -> bool {
        match self.phase {
            Phase::InProgress { .. } | Phase::Ending { .. } => true,
            Phase::Waiting | Phase::Starting { .. } => mode.can_players_move_while_waiting,
            Phase::Ended => false,
        }
    }

    fn enough(&self, mode: &ModeInfo) -> bool {
        let want = (self.expected as usize).max(mode.min_players.max(1) as usize);
        self.players.len() >= want
    }

    /// The team of a player in a team mode.
    pub fn team_of(&self, id: EntityId) -> Option<u8> {
        self.teams.iter().find(|(p, _)| *p == id).map(|(_, t)| *t)
    }

    pub fn score_of(&self, id: EntityId) -> i32 {
        self.scores
            .iter()
            .find(|(p, _)| *p == id)
            .map_or(0, |(_, s)| *s)
    }

    /// `IsInPlay`: in the room and not out of play (no respawn, or eliminated until the respawn).
    pub fn in_play(&self, id: EntityId, alive: bool, mode: &ModeInfo) -> bool {
        use rusty1v1_data::modes::RespawnGameType::Elimination;
        self.players.contains(&id)
            && !self.out_of_play.contains(&id)
            && (alive || mode.respawn_on_death && mode.respawn_type != Elimination)
    }

    /// A player joined. A full room starts the match from the waiting room; a decided match stays
    /// decided.
    pub fn join(&mut self, id: EntityId, mode: &ModeInfo) -> Option<Change> {
        self.players.push(id);
        if let Some(p) = self.next_party.take() {
            self.parties.push((id, p));
        }
        (self.phase == Phase::Waiting && self.enough(mode)).then_some(Change::Start)
    }

    /// A player left (`PlayerLeftRoom` → `CheckForGameOver`). Before the start the others wait
    /// again; during a match the win condition decides.
    pub fn leave(
        &mut self,
        id: EntityId,
        mode: &ModeInfo,
        in_play: &[EntityId],
        roll: &Roll,
    ) -> Option<Change> {
        self.players.retain(|&p| p != id);
        self.left.push(id);
        match self.phase {
            Phase::Starting { .. } => {
                self.phase = Phase::Waiting;
                None
            }
            Phase::InProgress { .. } => self.check(mode, in_play, roll, false),
            _ => None,
        }
    }

    /// `TeamUtils.UpdateTeams` with parties and without ranks (no backend ranks: every rank is 0, so the
    /// `OrderBy(RankXP)` keeps join order): an odd player out goes first to a random open team, then
    /// the first and the last of the rest in turn (`AssignTeamForPlayerByRank`). A team is full at
    /// `MaxPlayers / NumberOfTeams` (`IsTeamFull`).
    pub fn assign_teams(&mut self, mode: &ModeInfo, rng: &mut Rng) {
        self.teams.clear();
        if !mode.is_teams {
            return;
        }
        let n = mode.number_of_teams.max(1) as usize;
        if can_select_team_in_lobby(mode) {
            // `TeamUtils.UpdateTeams`: every player keeps the team they picked. One who picked none (or one
            // the mode does not have) gets `PartyInfo.GetOpenTeam`: the first team with the fewest players
            // (the party room's default for a newcomer, `UpdatePartyGameMode`).
            let mut counts = vec![0usize; n];
            for &p in &self.players {
                let pick = self
                    .chosen
                    .iter()
                    .find(|c| c.0 == p)
                    .map(|c| c.1 as usize)
                    .filter(|&t| t < n);
                let t = pick.unwrap_or_else(|| {
                    let least = counts.iter().copied().min().unwrap_or(0);
                    counts.iter().position(|&c| c == least).unwrap_or(0)
                });
                counts[t] += 1;
                self.teams.push((p, t as u8));
            }
            self.teams.sort_unstable();
            self.team_scores = vec![0; n];
            return;
        }
        // `Teams.ResetTeamsRequirements` at the start: a room of at least `MinPlayers` that splits evenly
        // (`PhotonUtils.ArePlayersDividableToTeams`) sizes the teams by its own players, and its number of teams
        // by `ResetPlayersPerTeam` when that number is not constant. Task 12 (until v0.11.0 a room short of
        // `MaxPlayers` filled the first team up).
        let players = self.players.len();
        let reset = mode.reset_players_per_team.max(1) as usize;
        let dividable = if mode.is_number_of_teams_constant {
            players.is_multiple_of(n)
        } else {
            players.is_multiple_of(reset)
        };
        let (n, max) = if players >= mode.min_players.max(1) as usize && dividable && players > 0 {
            let n = if mode.is_number_of_teams_constant {
                n
            } else {
                (players / reset).max(1)
            };
            (n, players)
        } else {
            (n, mode.max_players.max(1) as usize)
        };
        let per_team = (max / n).max(1);
        let mut counts = vec![0usize; n];
        let open = |counts: &mut Vec<usize>| -> Option<u8> {
            let t = counts.iter().position(|&c| c < per_team)?;
            counts[t] += 1;
            Some(t as u8)
        };
        // `TeamUtils.UpdateTeams` (`DEC/Justplay/Utils/TeamUtils.cs:65-90`): a party member not placed yet goes to
        // the team with the fewest players (the first on a tie) and takes the rest of its party there while the team
        // has room. Only the mode's teams are looked at (the original's dictionary holds every `Teams.Team`).
        let parties = self.parties.clone();
        let party = |p: EntityId| parties.iter().find(|x| x.0 == p).map(|x| x.1);
        for &p in &self.players {
            let Some(id) = party(p) else { continue };
            if self.teams.iter().any(|t| t.0 == p) {
                continue;
            }
            let least = counts.iter().copied().min().unwrap_or(0);
            let t = counts.iter().position(|&c| c == least).unwrap_or(0);
            if least >= per_team {
                continue;
            }
            for &q in &self.players {
                if counts[t] >= per_team {
                    break;
                }
                if party(q) == Some(id) && !self.teams.iter().any(|x| x.0 == q) {
                    counts[t] += 1;
                    self.teams.push((q, t as u8));
                }
            }
        }
        // The rest by rank (`AssignTeamForPlayerByRank`).
        let mut list: Vec<EntityId> = self
            .players
            .iter()
            .copied()
            .filter(|p| !self.teams.iter().any(|t| t.0 == *p))
            .collect();
        if !list.len().is_multiple_of(2) {
            let p = list.remove(rng.index(list.len()));
            if let Some(t) = open(&mut counts) {
                self.teams.push((p, t));
            }
        }
        while !list.is_empty() {
            for p in [Some(list.remove(0)), list.pop()].into_iter().flatten() {
                if let Some(t) = open(&mut counts) {
                    self.teams.push((p, t));
                }
            }
        }
        self.teams.sort_unstable();
        self.team_scores = vec![0; n];
    }

    /// A player's lobby pick (see [`Match::chosen`]).
    pub fn choose_team(&mut self, player: EntityId, team: u8) {
        self.chosen.retain(|c| c.0 != player);
        self.chosen.push((player, team));
    }

    /// `GameScoreManager.UpdateScoreOnPlayerDeath` (non-Clash modes): +1 to the killer and, in team
    /// modes other than LOL Ball and DogTags, to its team; a suicide costs 0. Nothing without
    /// `ShouldRaiseScoreOnDeath`, without a killer in the room, or after the match ended. Returns
    /// whether a score changed (`PlayerScoreChanged` → `CheckForGameOver`).
    pub fn on_death(
        &mut self,
        victim: EntityId,
        killer: Option<EntityId>,
        mode: &ModeInfo,
    ) -> bool {
        let decided = matches!(self.phase, Phase::Ending { .. } | Phase::Ended);
        if decided || !mode.should_raise_score_on_death {
            return false;
        }
        let Some(k) = killer.filter(|k| self.players.contains(k)) else {
            return false;
        };
        let add = if k == victim {
            -POINTS_LOST_ON_SUICIDE
        } else {
            POINTS_ON_KILL
        };
        let objective = matches!(
            mode.game_mode_type,
            GameModeType::LOLBall | GameModeType::DogTags
        );
        if mode.is_teams && !objective {
            if let Some(t) = self.team_of(k) {
                self.add_team_score(t, add);
            }
        }
        self.add_score(k, add);
        true
    }

    /// `SetPlayerScore`: clamped at 0.
    pub fn add_score(&mut self, id: EntityId, add: i32) {
        match self.scores.iter_mut().find(|(p, _)| *p == id) {
            Some((_, s)) => *s = (*s + add).max(0),
            None => self.scores.push((id, add.max(0))),
        }
    }

    pub fn add_team_score(&mut self, team: u8, add: i32) {
        if let Some(s) = self.team_scores.get_mut(team as usize) {
            *s = (*s + add).max(0);
        }
    }

    /// The handler `WinConditionManager.InitMatchWinCondition` picks: `CheckForGameOver(force)` →
    /// `force || !DoOpposingPlayersExist() || HasWinConditionBeenMet()`. `in_play`: the players in
    /// play (`IsInPlay`).
    pub fn check(
        &mut self,
        mode: &ModeInfo,
        in_play: &[EntityId],
        roll: &Roll,
        force: bool,
    ) -> Option<Change> {
        if !matches!(self.phase, Phase::InProgress { .. }) {
            return None;
        }
        let teams = mode.is_teams;
        let opponents = if teams {
            // `TeamGameWinCondition`: two different teams in play.
            let mut ts = in_play.iter().filter_map(|&p| self.team_of(p));
            let first = ts.next();
            ts.any(|t| Some(t) != first)
        } else {
            in_play.len() > 1
        };
        let met = match mode.win_condition_type {
            WinConditionType::LastPlayersStanding => !opponents,
            WinConditionType::ScoreBased if mode.has_target_score => {
                let best = if teams {
                    self.team_scores.iter().copied().max()
                } else {
                    self.scores.iter().map(|(_, s)| *s).max()
                };
                best.unwrap_or(0) >= mode.score_to_win
            }
            // Zombies, Race (wave 2) and Undefined: `CheckForGameOver` is a no-op without a handler.
            WinConditionType::ScoreBased => false,
            _ => return None,
        };
        if !(force || !opponents || met) {
            return None;
        }
        let everyone = || -> Vec<EntityId> {
            let mut v: Vec<EntityId> = self.players.iter().chain(&self.left).copied().collect();
            v.sort_unstable();
            v
        };
        let members = |t: u8| -> Vec<EntityId> {
            everyone()
                .into_iter()
                .filter(|&p| self.team_of(p) == Some(t))
                .collect()
        };
        // The first living controller's team (`PlayerControllers.ElementAt(0)`).
        let first_team = roll.alive.iter().find_map(|&p| self.team_of(p));
        let (winners, tied): (Vec<EntityId>, Vec<EntityId>) = match (mode.win_condition_type, teams)
        {
            (WinConditionType::LastPlayersStanding, false) => {
                let w = if opponents {
                    Vec::new()
                } else {
                    roll.alive.to_vec()
                };
                (w, roll.alive.to_vec())
            }
            (WinConditionType::LastPlayersStanding, true) => {
                let w = match (opponents, first_team) {
                    (false, Some(t)) => members(t),
                    _ => Vec::new(),
                };
                let mut tied: Vec<u8> =
                    roll.alive.iter().filter_map(|&p| self.team_of(p)).collect();
                tied.dedup();
                let tied = everyone()
                    .into_iter()
                    .filter(|&p| self.team_of(p).is_some_and(|t| tied.contains(&t)))
                    .collect();
                (w, tied)
            }
            (_, false) => {
                // `ScoreBasedWinCondition`: no opponents → the controllers; else a unique top score.
                let best = self.scores.iter().map(|(_, s)| *s).max().unwrap_or(0);
                let top: Vec<EntityId> = everyone()
                    .into_iter()
                    .filter(|&p| self.score_of(p) == best)
                    .collect();
                let w = if !opponents {
                    roll.alive.to_vec()
                } else if top.len() == 1 {
                    top.clone()
                } else {
                    Vec::new()
                };
                (w, top)
            }
            (_, true) => {
                let best = self.team_scores.iter().copied().max().unwrap_or(0);
                let top: Vec<u8> = (0..self.team_scores.len() as u8)
                    .filter(|&t| self.team_scores[t as usize] == best)
                    .collect();
                let w = match (opponents, first_team) {
                    (false, Some(t)) => members(t),
                    (false, None) => Vec::new(),
                    (true, _) if top.len() == 1 => members(top[0]),
                    _ => Vec::new(),
                };
                let tied = everyone()
                    .into_iter()
                    .filter(|&p| self.team_of(p).is_some_and(|t| top.contains(&t)))
                    .collect();
                (w, tied)
            }
        };
        let tie = winners.is_empty();
        let outcome = Outcome {
            winners: if tie {
                if tied.is_empty() {
                    self.players.clone()
                } else {
                    tied
                }
            } else {
                winners
            },
            tie,
            timed_out: force,
        };
        self.outcome = Some(outcome.clone());
        Some(Change::Ended(outcome))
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
        self.phase = Phase::Starting {
            ticks: ticks(delay, dt).max(1),
        };
    }

    /// One step of the timers.
    pub fn tick(
        &mut self,
        mode: &ModeInfo,
        dt: f32,
        in_play: &[EntityId],
        roll: &Roll,
    ) -> Option<Change> {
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
                if mode.does_game_end_on_time_out {
                    self.check(mode, in_play, roll, true)
                } else {
                    None
                }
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

    /// Whether the match is decided (`HasGameEnded`): no respawns, no score.
    pub fn decided(&self) -> bool {
        matches!(self.phase, Phase::Ending { .. } | Phase::Ended)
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
        h.bool(self.outcome.as_ref().is_some_and(|o| o.tie));
        // Added in Task 11; only hashed when used, so a 1v1 without kills hashes as before.
        for &(p, t) in &self.teams {
            h.u64(p.into());
            h.u64(t.into());
        }
        for &(p, s) in &self.scores {
            h.u64(p.into());
            h.u64(s as u64);
        }
        for &s in &self.team_scores {
            h.u64(s as u64);
        }
        for &p in self.out_of_play.iter().chain(&self.left) {
            h.u64(p.into());
        }
    }
}

impl Default for Match {
    fn default() -> Self {
        Self::new()
    }
}

/// `ModeInfo.CanSelectTeamInLobby`: `IsTeams && IsCustomGame && CanSelectTeamsInMode` (`ModeInfo.cs`).
pub fn can_select_team_in_lobby(mode: &ModeInfo) -> bool {
    mode.is_teams && mode.is_custom_game && mode.can_select_teams_in_mode
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> rusty1v1_data::DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    fn roll(alive: &[EntityId]) -> Roll<'_> {
        Roll { alive }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn every_online_mode_has_a_match() {
        let d = data();
        let on = |n: &str| Match::applies(d.modes.mode(n).unwrap());
        assert!(on("1v1") && on("1v1_Competitive") && on("FFA_Normal") && on("2v2"));
        assert!(!on("Practice"));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_kill_ends_and_a_time_out_ties() {
        let d = data();
        let m1 = d.modes.mode("1v1").unwrap();
        let mut m = Match::new();
        assert_eq!(m.join(5, m1), None);
        assert_eq!(m.join(6, m1), Some(Change::Start));
        m.start(m1, d.modes.game_start_delay, 0.05);
        assert_eq!(m.phase, Phase::Starting { ticks: 60 }); // 3 s
        for _ in 0..59 {
            assert_eq!(m.tick(m1, 0.05, &[5, 6], &roll(&[5, 6])), None);
        }
        assert_eq!(
            m.tick(m1, 0.05, &[5, 6], &roll(&[5, 6])),
            Some(Change::Started)
        );
        assert_eq!(m.phase, Phase::InProgress { ticks: Some(2000) }); // 100 s
        assert_eq!(m.check(m1, &[5, 6], &roll(&[5, 6]), false), None);
        let won = m.check(m1, &[6], &roll(&[6]), false).unwrap();
        assert_eq!(
            won,
            Change::Ended(Outcome {
                winners: vec![6],
                tie: false,
                timed_out: false
            })
        );
        // Time out with both alive: a tie, nobody scores.
        let mut t = Match::new();
        t.join(1, m1);
        t.join(2, m1);
        t.start(m1, d.modes.game_start_delay, 0.05);
        t.phase = Phase::InProgress { ticks: Some(1) };
        let Some(Change::Ended(o)) = t.tick(m1, 0.05, &[1, 2], &roll(&[1, 2])) else {
            panic!("time out ends the match")
        };
        assert!(o.tie && o.timed_out && o.winners == [1, 2]);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_party_plays_on_one_team() {
        let d = data();
        let m2 = d.modes.mode("2v2").unwrap();
        let mut m = Match::new();
        m.players = vec![0, 1, 2, 3];
        // Without the party, 0 and 1 would be split (0,3 / 1,2).
        m.parties = vec![(1, 7), (0, 7)];
        m.assign_teams(m2, &mut Rng::new(1));
        assert_eq!(m.teams, [(0, 0), (1, 0), (2, 1), (3, 1)]);
        // A party bigger than a team fills it; the rest go by rank.
        let mut m = Match::new();
        m.players = vec![0, 1, 2, 3];
        m.parties = vec![(1, 7), (2, 7), (3, 7)];
        m.assign_teams(m2, &mut Rng::new(1));
        let on = |t: u8| m.teams.iter().filter(|x| x.1 == t).count();
        assert_eq!((on(0), on(1)), (2, 2));
        assert_eq!(m.teams.iter().find(|x| x.0 == 1).unwrap().1, 0);
        assert_eq!(m.teams.iter().find(|x| x.0 == 2).unwrap().1, 0);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn teams_pair_the_first_and_the_last() {
        let d = data();
        let m4 = d.modes.mode("4v4").unwrap(); // 2 teams, 8 players
        let mut m = Match::new();
        m.players = (0..8).collect();
        m.assign_teams(m4, &mut Rng::new(1));
        let team =
            |t: u8| -> Vec<EntityId> { m.teams.iter().filter(|x| x.1 == t).map(|x| x.0).collect() };
        // A: 0,7 then 1,6; B: 2,5 then 3,4 (`AssignTeamForPlayerByRank`, team full at 4).
        assert_eq!((team(0), team(1)), (vec![0, 1, 6, 7], vec![2, 3, 4, 5]));
        // An odd room: one random player first, to team A.
        let br = d.modes.mode("BattleRoyale_Custom").unwrap(); // 8 teams of 1
        let mut m = Match::new();
        m.players = vec![0, 1, 2];
        m.assign_teams(br, &mut Rng::new(1));
        let mut ts: Vec<u8> = m.teams.iter().map(|x| x.1).collect();
        ts.sort_unstable();
        assert_eq!(ts, [0, 1, 2]);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn last_team_standing_and_team_scores() {
        let d = data();
        let m2 = d.modes.mode("2v2").unwrap();
        let mut m = Match::new();
        for p in 0..4 {
            m.join(p, m2);
        }
        m.assign_teams(m2, &mut Rng::new(0)); // A: 0,3  B: 1,2
        m.phase = Phase::InProgress { ticks: Some(100) };
        assert!(m.on_death(1, Some(0), m2));
        assert_eq!((m.score_of(0), m.team_scores.clone()), (1, vec![1, 0]));
        // B's 2 still in play: no end.
        assert_eq!(m.check(m2, &[0, 2, 3], &roll(&[0, 2, 3]), false), None);
        let Some(Change::Ended(o)) = m.check(m2, &[0, 3], &roll(&[0, 3]), false) else {
            panic!("one team left")
        };
        assert_eq!((o.winners, o.tie), (vec![0, 3], false));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn score_based_needs_a_unique_top() {
        let d = data();
        let ffa = d.modes.mode("FFA_Normal").unwrap(); // no target score, 120 s
        let mut m = Match::new();
        for p in 0..3 {
            m.join(p, ffa);
        }
        m.phase = Phase::InProgress { ticks: Some(1) };
        m.on_death(1, Some(0), ffa);
        m.on_death(0, Some(2), ffa);
        let Some(Change::Ended(o)) = m.tick(ffa, 0.05, &[0, 1, 2], &roll(&[0, 1, 2])) else {
            panic!("time out")
        };
        assert!(o.tie && o.winners == [0, 2], "{o:?}");
    }
}
