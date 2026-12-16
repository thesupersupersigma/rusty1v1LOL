//! The backend's JSON shapes (`/api/v1/...` on the game server's port, `docs/port/backend.md`) and the
//! match-result rules both ends use: the client for its result screen and offline profile, the game server for
//! the stats it writes into the backend (brainstorm 1.26: results are never taken from a client).
use crate::RosterEntry;
use rusty1v1_data::modes::{ModeInfo, WinConditionType};
use rusty1v1_sim::game::{Match, Outcome};
use rusty1v1_sim::EntityId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod battle_pass;
pub mod boxes;
pub mod champion_skins;
pub mod events;
pub mod leaderboards;
pub mod news;
pub mod progression;
pub mod quests;
pub mod social;
pub mod spins;
pub mod wallet;

/// `data/inferred/rewards.ron`, embedded and checked: what players earn (match rewards, battle pass, spins, the
/// weekly event, quests). Every value is (inferred) and tunable there (`docs/port/backend.md` "Real values").
pub fn rewards() -> &'static rusty1v1_data::rewards::RewardsFile {
    static T: std::sync::OnceLock<rusty1v1_data::rewards::RewardsFile> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let t: rusty1v1_data::rewards::RewardsFile = rusty1v1_data::io::from_ron(
            include_str!("../../../data/inferred/rewards.ron"),
            std::path::Path::new(rusty1v1_data::files::REWARDS),
        )
        .expect("data/inferred/rewards.ron parses");
        t.validate().expect("data/inferred/rewards.ron is valid");
        assert_eq!(
            t.battle_pass.tiers.len(),
            battle_pass::TIERS,
            "data/inferred/rewards.ron: the battle pass has the scene's 31 tiers"
        );
        t
    })
}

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
    /// `MatchResultInfo.GetPlayerPlacement`, from 1 ([`placement`]).
    pub placement: u32,
    /// Players, or teams in a team mode (`RankRoadManager.GetModeRankXPGain`'s count).
    pub places: u32,
    /// My teammates' kills (`PlayersManager.GetTeamKills`).
    pub team_kills: u32,
    /// Left mid-game (`MatchResultInfo.LeftMidGame`).
    pub left: bool,
    /// The match ran out of time (no legacy rating change: `GameManager`'s `_remainingTime > 0`).
    pub timed_out: bool,
    /// The champion played (`PlayerChampion`'s id, the room's roster); what its shards go to (Task 17, `wallet`).
    #[serde(default)]
    pub champion: String,
}

/// The results of the players of `roster` that have an account (`accounts`: player → account). A player whose
/// row says they left lost (`MatchResultInfo`: "left mid-game"). `deaths`: when each player last died (tick).
pub fn results(
    mode: &ModeInfo,
    g: &Match,
    roster: &[RosterEntry],
    accounts: &[(EntityId, u64)],
    deaths: &[(EntityId, u64)],
) -> Vec<PlayerResult> {
    let Some(outcome) = g.outcome.as_ref() else {
        return Vec::new();
    };
    let mut teams: Vec<u8> = g.players.iter().filter_map(|&p| g.team_of(p)).collect();
    teams.sort_unstable();
    teams.dedup();
    let places = if mode.is_teams {
        teams.len()
    } else {
        g.players.len()
    };
    accounts
        .iter()
        .filter_map(|&(player, account)| {
            let row = roster.iter().find(|r| r.player == player)?;
            let team_kills = roster
                .iter()
                .filter(|r| {
                    r.player != player && mode.is_teams && g.team_of(r.player) == g.team_of(player)
                })
                .map(|r| r.kills)
                .sum();
            Some(PlayerResult {
                account,
                result: result_of(mode, Some(outcome), player, !row.connected),
                kills: row.kills,
                deaths: row.deaths,
                placement: placement(mode, g, player, deaths) as u32,
                places: places as u32,
                team_kills,
                left: !row.connected,
                timed_out: outcome.timed_out,
                champion: row.champion.clone(),
            })
        })
        .collect()
}

/// `MatchResultInfo.GetPlayerPlacement`: teams by score or by their last death (`GetTeamsSortedByScore`,
/// `GetTeamsSortedByDeathTime(hasGameEnded)`), players by `GetPlayersSortedByTeamsAndScore` or by death time
/// (the living first, then the latest death; `GetPlayersSortedByDeathTime`). From 1.
pub fn placement(mode: &ModeInfo, g: &Match, me: EntityId, deaths: &[(EntityId, u64)]) -> usize {
    let died = |p: EntityId| deaths.iter().find(|d| d.0 == p).map_or(u64::MAX, |d| d.1);
    let winners = g.outcome.as_ref().map_or(&[][..], |o| &o.winners[..]);
    if mode.is_teams {
        let mut teams: Vec<u8> = g.players.iter().filter_map(|&p| g.team_of(p)).collect();
        teams.sort_unstable();
        teams.dedup();
        let key = |t: u8| -> u64 {
            if mode.win_condition_type == WinConditionType::ScoreBased {
                u64::MAX - g.team_scores.get(t as usize).copied().unwrap_or(0).max(0) as u64
            } else {
                // The latest death of the team; a living member counts as never (the game has ended).
                let last = g
                    .players
                    .iter()
                    .filter(|&&p| g.team_of(p) == Some(t))
                    .map(|&p| died(p))
                    .max()
                    .unwrap_or(0);
                u64::MAX - last
            }
        };
        teams.sort_by_key(|&t| key(t));
        return g
            .team_of(me)
            .and_then(|t| teams.iter().position(|&x| x == t))
            .map_or(0, |i| i + 1);
    }
    let mut ps = g.players.clone();
    if mode.win_condition_type == WinConditionType::ScoreBased {
        let score = |p: EntityId| g.scores.iter().find(|s| s.0 == p).map_or(0, |s| s.1);
        ps.sort_by_key(|&p| (!winners.contains(&p), std::cmp::Reverse(score(p))));
    } else {
        ps.sort_by_key(|&p| std::cmp::Reverse(died(p)));
    }
    ps.iter().position(|&p| p == me).map_or(0, |i| i + 1)
}

/// What a player wears, as ids of `skins.ron` / `locker.ron`; `None` is the default (`ServerUser.Skins`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cosmetics {
    pub skin: Option<String>,
    pub pickaxe: Option<String>,
    /// The emote wheel's slots (`""`: empty).
    pub emotes: Option<Vec<String>>,
    /// The champion played, an id of `abilities.ron` (`UserChampions.SelectedChampion`; `None`: Quick). Task 16.
    pub champion: Option<String>,
    /// The skin equipped per champion (`ServerSkinsEntry.EquippedChampionSkins`), champion id → skin id.
    pub champion_skins: Option<std::collections::BTreeMap<String, String>>,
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
    /// The sign-in providers linked to the account (`"google"`, `"discord"`, `"github"`; Task 25).
    pub links: Vec<String>,
    /// This device signed in with a provider and has a token of its own, not the account's recovery code: it has no
    /// code to show until it makes a new one (`false` from a server older than Task 25: the token is the code).
    pub own_token: bool,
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

/// `GET /api/v1/oauth`: the sign-in providers this server has on (`docs/port/backend.md` §3b).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthProviders {
    pub providers: Vec<String>,
}

/// `POST /api/v1/oauth/link-ticket`: a one-use ticket tying a browser's sign-in to the signed-in account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkTicket {
    pub ticket: String,
}

/// `POST /api/v1/oauth/redeem`: the login code the browser brought back and the client's PKCE verifier.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OAuthRedeem {
    pub code: String,
    pub verifier: String,
}

/// The answer to a redeemed login code: exactly one of the three.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthDone {
    /// A sign-in: this device's new token (a new account's is also its recovery code).
    pub token: Option<String>,
    /// A link: the provider now linked to the signed-in account.
    pub linked: Option<String>,
    /// A link whose provider account is already another account's: nothing changed; the player chooses.
    pub conflict: Option<OAuthConflict>,
}

/// The provider is linked to another account (never merged, `docs/port/backend.md` §3b).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthConflict {
    pub provider: String,
    /// That account's display name.
    pub name: Option<String>,
    /// A login code (10 minutes, same verifier) that signs this device in to that account, if the player says so.
    pub login: String,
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
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn leavers_lose_and_players_without_an_account_are_left_out() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        let data = rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap();
        let mode = data.modes.mode("1v1").unwrap();
        let row = |player, connected| RosterEntry {
            player,
            name: format!("p{player}"),
            skin: String::new(),
            pickaxe: String::new(),
            champion: String::new(),
            kills: player,
            deaths: 1,
            connected,
        };
        let outcome = Outcome {
            winners: vec![1],
            tie: false,
            timed_out: false,
        };
        let mut g = Match::new();
        g.players = vec![1, 2, 3];
        g.outcome = Some(outcome);
        let r = results(
            mode,
            &g,
            &[row(1, true), row(2, false), row(3, true)],
            &[(1, 10), (2, 20)],
            &[(2, 5), (3, 9)],
        );
        // The living first, then the latest death.
        assert_eq!((r[0].placement, r[1].placement, r[0].places), (1, 3, 3));
        assert!(r[1].left && !r[0].left);
        assert_eq!(
            r.iter().map(|p| (p.account, p.result)).collect::<Vec<_>>(),
            [(10, MatchResult::Win), (20, MatchResult::Loss)]
        );
        assert_eq!(r[0].kills, 1);
        assert!(!counts(mode), "1v1 is a custom game");
    }
}
