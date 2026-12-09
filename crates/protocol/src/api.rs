//! The backend's JSON shapes (`/api/v1/...` on the game server's port, `docs/port/backend.md`) and the
//! match-result rules both ends use: the client for its result screen and offline profile, the game server for
//! the stats it writes into the backend (brainstorm 1.26: results are never taken from a client).
use crate::RosterEntry;
use rusty1v1_data::modes::{ModeInfo, WinConditionType};
use rusty1v1_sim::game::Outcome;
use rusty1v1_sim::EntityId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod progression;
pub mod quests;
pub mod social;

/// The API's path prefix; a breaking change gets a new version beside it.
pub const PREFIX: &str = "/api/v1";

/// `MatchResult` (`DEC/MatchResult.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchResult {
    None,
    Win,
    Loss,
    Tie,
}

/// `ServerUserStats` (`DEC/ServerUserStats.cs`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub total_kills: u32,
    pub total_deaths: u32,
    pub victories: BTreeMap<String, u32>,
    pub defeats: BTreeMap<String, u32>,
    pub total_games_played: u32,
    pub consecutive_wins: u32,
}

impl Stats {
    /// `GeneralDataModel.UpdateLocalStats` (`DEC/GeneralDataModel.cs:154-179`).
    pub fn update(&mut self, result: MatchResult, mode: &str, deaths: u32, kills: u32) {
        match result {
            MatchResult::Win => {
                self.consecutive_wins += 1;
                *self.victories.entry(mode.to_owned()).or_default() += 1;
            }
            MatchResult::Tie | MatchResult::None => self.consecutive_wins = 0,
            MatchResult::Loss => {
                self.consecutive_wins = 0;
                *self.defeats.entry(mode.to_owned()).or_default() += 1;
            }
        }
        self.total_deaths += deaths;
        self.total_kills += kills;
        self.total_games_played += 1;
    }

    /// `VictoriesAmountItemHandler` over `modes`.
    pub fn victories_in(&self, modes: &[&str]) -> u32 {
        modes.iter().filter_map(|m| self.victories.get(*m)).sum()
    }
}

/// `MatchResultInfo.GetMatchResult` (`DEC/MatchResultInfo.cs`): none without a win condition or an outcome; a
/// loss for a leaver or a player not among the winners; else a tie or a win.
pub fn result_of(
    mode: &ModeInfo,
    outcome: Option<&Outcome>,
    me: EntityId,
    left: bool,
) -> MatchResult {
    if mode.win_condition_type == WinConditionType::Undefined {
        return MatchResult::None;
    }
    let Some(o) = outcome else {
        return MatchResult::None;
    };
    if left || !o.winners.contains(&me) {
        MatchResult::Loss
    } else if o.tie {
        MatchResult::Tie
    } else {
        MatchResult::Win
    }
}

/// Whether a match counts into the stats (`ModeInfo.ShouldUpdateProgressAndStats`, `DEC/ModeInfo.cs:447`):
/// not offline, not a custom game (the `1v1` mode is one, so its wins are not counted: Super's decision
/// of 2026-12-08, `docs/port/ui.md` §4), not Zombies, Race or without a win condition. `GachaFTUE` is
/// never active here.
pub fn counts(mode: &ModeInfo) -> bool {
    !mode.is_offline
        && !mode.is_custom_game
        && !matches!(
            mode.win_condition_type,
            WinConditionType::Zombies | WinConditionType::Undefined | WinConditionType::Race
        )
}

/// One player's end of a match, as the game server writes it (`GameManager.PostGameUpdates`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerResult {
    /// The backend's account.
    pub account: u64,
    pub result: MatchResult,
    pub kills: u32,
    pub deaths: u32,
    /// Left mid-match (`GameEndedData.HasLeftMidGame`): such a match is not a played one for quests.
    #[serde(default)]
    pub left: bool,
}

/// The results of the players of `roster` that have an account (`accounts`: player → account). A player whose
/// row says they left lost (`MatchResultInfo`: "left mid-game").
pub fn results(
    mode: &ModeInfo,
    outcome: &Outcome,
    roster: &[RosterEntry],
    accounts: &[(EntityId, u64)],
) -> Vec<PlayerResult> {
    accounts
        .iter()
        .filter_map(|&(player, account)| {
            let row = roster.iter().find(|r| r.player == player)?;
            Some(PlayerResult {
                account,
                result: result_of(mode, Some(outcome), player, !row.connected),
                kills: row.kills,
                deaths: row.deaths,
                left: !row.connected,
            })
        })
        .collect()
}

/// What a player wears, as ids of `skins.ron` / `locker.ron`; `None` is the default (`ServerUser.Skins`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cosmetics {
    pub skin: Option<String>,
    pub pickaxe: Option<String>,
    /// The emote wheel's slots (`""`: empty).
    pub emotes: Option<Vec<String>>,
}

/// `GET /api/v1/me`: the signed-in player's account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Me {
    pub id: u64,
    /// The display name; `None` until chosen (the first login asks for it).
    pub name: Option<String>,
    pub cosmetics: Cosmetics,
    /// The client's settings as it stores them (the server keeps them as they come; `null`: none yet).
    pub settings: serde_json::Value,
    /// Written by the game server only.
    pub stats: Stats,
    /// The local profile was imported (once, on the first login).
    pub imported: bool,
}

/// `PUT /api/v1/me/profile` and `POST /api/v1/me/import` (the import may also suggest a name).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileUpdate {
    pub name: Option<String>,
    pub cosmetics: Cosmetics,
    pub settings: serde_json::Value,
}

/// `PUT /api/v1/me/name`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NameChange {
    pub name: String,
}

/// `POST /api/v1/guest` (dev mode only): the new guest's token, kept on the device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Guest {
    pub token: String,
}

/// Every error answer: `{"error": "..."}` with a 4xx/5xx status.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_count_like_the_original() {
        let mut s = Stats::default();
        s.update(MatchResult::Win, "a", 0, 2);
        s.update(MatchResult::Win, "a", 1, 1);
        assert_eq!(s.consecutive_wins, 2);
        s.update(MatchResult::Tie, "a", 0, 0);
        assert_eq!(s.consecutive_wins, 0);
        s.update(MatchResult::Loss, "b", 1, 0);
        assert_eq!(
            (s.total_kills, s.total_deaths, s.total_games_played),
            (3, 2, 4)
        );
        assert_eq!((s.victories_in(&["a", "b"]), s.defeats["b"]), (2, 1));
    }

    #[test]
    fn leavers_lose_and_players_without_an_account_are_left_out() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        let data = rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap();
        let mode = data.modes.mode("1v1").unwrap();
        let row = |player, connected| RosterEntry {
            player,
            name: format!("p{player}"),
            skin: String::new(),
            pickaxe: String::new(),
            kills: player,
            deaths: 1,
            connected,
        };
        let outcome = Outcome {
            winners: vec![1],
            tie: false,
            timed_out: false,
        };
        let r = results(
            mode,
            &outcome,
            &[row(1, true), row(2, false), row(3, true)],
            &[(1, 10), (2, 20)],
        );
        assert_eq!(
            r.iter().map(|p| (p.account, p.result)).collect::<Vec<_>>(),
            [(10, MatchResult::Win), (20, MatchResult::Loss)]
        );
        assert_eq!(r[0].kills, 1);
        assert!(!counts(mode), "1v1 is a custom game");
    }
}
