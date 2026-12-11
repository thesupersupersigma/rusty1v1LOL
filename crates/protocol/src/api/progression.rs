//! Trophies and the rank road (Task 14 Part C.1, `docs/port/backend.md` §9.1): the JSON of `GET /api/v1/me/progression`
//! and the rules of what a decided match adds, shared by the game server (which writes it) and the client (which
//! shows the same numbers on the result screen, as the original's client did). The data: `progression.ron`.
use super::{MatchResult, PlayerResult};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_data::progression::ProgressionFile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

/// `data/original/progression.ron`, embedded (like `zombies.ron`).
pub fn table() -> &'static ProgressionFile {
    static T: OnceLock<ProgressionFile> = OnceLock::new();
    T.get_or_init(|| {
        rusty1v1_data::io::from_ron(
            include_str!("../../../../data/original/progression.ron"),
            Path::new(rusty1v1_data::files::PROGRESSION),
        )
        .expect("data/original/progression.ron parses")
    })
}

/// `GET /api/v1/me/progression`: written by the game server only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progression {
    /// Trophies: the rank road's XP (`UserRankRoadSeason.XP`; one road, the account road, no seasons).
    pub trophies: i32,
    /// `UserRankRoadSeason.HighestXP`.
    pub highest: i32,
    /// The legacy rating per `RankedGameType` (`GeneralData.CustomRating`, `BoxRating`, `DuosRating`), by name.
    pub ratings: BTreeMap<String, i32>,
}

/// `RankDataFactory.GetRankByXP`: the tier holding `xp` (the first one below it).
pub fn rank_at(t: &ProgressionFile, xp: i32) -> usize {
    t.tiers.iter().rposition(|r| xp >= r.xp).unwrap_or(0)
}

/// `RankData.MainRank`: a rank's number within its division, from 1 (`RankDataFactory.Init`).
pub fn main_rank(t: &ProgressionFile, i: usize) -> usize {
    let d = &t.tiers[i].division;
    t.tiers[..=i]
        .iter()
        .rev()
        .take_while(|r| &r.division == d)
        .count()
}

/// `RankBarDisplay.Display`: the bar's fill and its text, `{0}/{1}` (trophies / the next rank's), `{0}` at the last.
pub fn bar(t: &ProgressionFile, xp: i32) -> (f32, String) {
    let i = rank_at(t, xp);
    match t.tiers.get(i + 1) {
        Some(next) => {
            let min = t.tiers[i].xp;
            (
                (xp - min) as f32 / (next.xp - min) as f32,
                format!("{xp}/{}", next.xp),
            )
        }
        None => (1.0, xp.to_string()),
    }
}

/// `RankRoadManager.GetModeRankXPGain`: trophies for the placement, from the player's rank before the match; a win
/// takes the first step; nothing positive for a leaver.
pub fn placement_gain(
    t: &ProgressionFile,
    trophies: i32,
    mode: &ModeInfo,
    r: &PlayerResult,
) -> i32 {
    let rank = &t.tiers[rank_at(t, trophies)].rank_id;
    let Some((_, xp)) = t.xp_per_rank.iter().find(|x| &x.0 == rank) else {
        return 0;
    };
    let len = xp.len() as i32;
    let steps = i32::from(mode.max_players).min(len);
    // `Mathf.RoundToInt` rounds halves to even.
    let a = (r.placement as f32 / r.places.max(1) as f32 * steps as f32).round_ties_even() as i32;
    let a = a.min(len).max(2) - 1;
    let gain = if r.result == MatchResult::Win {
        xp[0]
    } else {
        xp.get(a as usize).copied().unwrap_or(0)
    };
    if r.left && gain > 0 {
        0
    } else {
        gain
    }
}

/// Trophies for eliminations (`ShouldGainTrophiesForKills`: mine and my team's, `RankRoadResultScreen`).
pub fn kill_gain(mode: &ModeInfo, r: &PlayerResult) -> i32 {
    if mode.should_gain_trophies_for_kills {
        (r.kills + r.team_kills) as i32
    } else {
        0
    }
}

/// `RatingSettings.GetRatingChange`: the step of the highest level at or below `rating`; nothing for a tie.
pub fn rating_change(t: &ProgressionFile, rating: i32, result: MatchResult) -> i32 {
    let level = t
        .rating
        .iter()
        .filter(|l| rating >= l.rating)
        .max_by_key(|l| l.rating);
    match (level, result) {
        (_, MatchResult::Tie) | (None, _) => 0,
        (Some(l), MatchResult::Win) => l.reward,
        (Some(l), _) => l.punish,
    }
}

impl Progression {
    /// The legacy rating of `mode`'s `RankType` (`LegacyRankSettings.GetRankByType`).
    pub fn rating(&self, mode: &ModeInfo) -> i32 {
        self.ratings
            .get(&format!("{:?}", mode.rank_type))
            .copied()
            .unwrap_or(0)
    }

    /// The legacy rating change the result boards show (`GameManager`: only `ShouldUpdateRank` modes, and only if the
    /// match did not run out of time).
    pub fn rating_gain(&self, t: &ProgressionFile, mode: &ModeInfo, r: &PlayerResult) -> i32 {
        if mode.should_update_rank && !r.timed_out {
            rating_change(t, self.rating(mode), r.result)
        } else {
            0
        }
    }

    /// What a decided match of a mode that counts adds (the original's server, from `player/updateProgressAndStats`).
    /// Trophies never go below 0 **(inferred)**.
    pub fn apply(&mut self, t: &ProgressionFile, mode: &ModeInfo, r: &PlayerResult) {
        let rating = self.rating_gain(t, mode, r);
        if rating != 0 {
            *self
                .ratings
                .entry(format!("{:?}", mode.rank_type))
                .or_default() += rating;
        }
        self.trophies =
            (self.trophies + placement_gain(t, self.trophies, mode, r) + kill_gain(mode, r)).max(0);
        self.highest = self.highest.max(self.trophies);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes() -> rusty1v1_data::modes::ModesFile {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        rusty1v1_data::DataPack::load_dir(Path::new(dir))
            .unwrap()
            .modes
    }

    fn result(result: MatchResult, placement: u32, places: u32) -> PlayerResult {
        PlayerResult {
            account: 1,
            result,
            kills: 3,
            deaths: 1,
            placement,
            places,
            team_kills: 2,
            left: false,
            timed_out: false,
            champion: String::new(),
        }
    }

    #[test]
    fn the_table_holds_and_ranks_count_within_their_division() {
        let t = table();
        t.validate().unwrap();
        assert_eq!(t.tiers.len(), 19);
        assert_eq!(rank_at(t, -5), 0);
        assert_eq!(rank_at(t, t.tiers[2].xp), 2);
        assert_eq!(
            (
                main_rank(t, 0),
                main_rank(t, 1),
                main_rank(t, 3),
                main_rank(t, 4)
            ),
            (1, 1, 3, 1),
            "UNRANKED 1, BRONZE 1, BRONZE 3, SILVER 1"
        );
        let last = t.tiers.last().unwrap().xp;
        assert_eq!(bar(t, last + 7), (1.0, format!("{}", last + 7)));
        let (fill, text) = bar(t, t.tiers[1].xp);
        assert_eq!(
            (fill, text),
            (0.0, format!("{}/{}", t.tiers[1].xp, t.tiers[2].xp))
        );
    }

    #[test]
    fn a_match_adds_trophies_by_placement_and_kills() {
        let (t, m) = (table(), modes());
        let xp = &t.xp_per_rank[0].1;
        // 1v1: the loser is the second step.
        let duel = m.mode("1v1_Competitive").unwrap();
        assert_eq!(
            placement_gain(t, 0, duel, &result(MatchResult::Win, 1, 2)),
            xp[0]
        );
        assert_eq!(
            placement_gain(t, 0, duel, &result(MatchResult::Loss, 2, 2)),
            xp[1]
        );
        let mut left = result(MatchResult::Loss, 2, 2);
        left.left = true;
        assert_eq!(
            placement_gain(t, 0, duel, &left),
            0,
            "a leaver gets nothing positive"
        );
        assert_eq!(kill_gain(duel, &left), 0);
        // Showdown (100 players): 50/100*5 = 2.5 rounds to 2 (even): the second step; the last: the fifth.
        let br = m.mode("Showdown").unwrap();
        assert!(br.should_gain_trophies_for_kills);
        assert_eq!(
            placement_gain(t, 0, br, &result(MatchResult::Loss, 50, 100)),
            xp[1]
        );
        assert_eq!(
            placement_gain(t, 0, br, &result(MatchResult::Loss, 100, 100)),
            xp[4]
        );
        let mut p = Progression::default();
        p.apply(t, br, &result(MatchResult::Win, 1, 100));
        assert_eq!((p.trophies, p.highest), (xp[0] + 5, xp[0] + 5));
        assert!(p.ratings.is_empty(), "Showdown is not ranked");
    }

    #[test]
    fn ranked_modes_keep_the_legacy_rating_per_rank_type() {
        let (t, m) = (table(), modes());
        let box1 = m.mode("BoxFight_1v1_Competitive").unwrap();
        let mut p = Progression::default();
        p.apply(t, box1, &result(MatchResult::Win, 1, 2));
        assert_eq!(p.ratings["BoxOneVsOne"], t.rating[0].reward);
        let mut timed = result(MatchResult::Win, 1, 2);
        timed.timed_out = true;
        assert_eq!(p.rating_gain(t, box1, &timed), 0);
        assert_eq!(rating_change(t, 1250, MatchResult::Loss), -12);
        assert_eq!(rating_change(t, 1250, MatchResult::Tie), 0);
        assert_eq!(rating_change(t, 50, MatchResult::Loss), -1);
        // Trophies stop at 0.
        p.trophies = 0;
        p.apply(t, box1, &result(MatchResult::Loss, 2, 2));
        assert!(p.trophies >= 0);
    }
}
