//! The battle pass (Task 17 B2, `docs/port/backend.md` §11): the original's LOL Pass (`DEC/BattlePassManager.cs`,
//! `BattlePassScreenManager.cs`), its tiers, the battle-pass XP a match earns, the free track's rewards. The JSON of
//! `/api/v1/me/battle-pass` and the rules both ends use. **Earned only**: the premium track was bought
//! (`BattlePassPremiumBuyAction`, `battlePass/buyPremium`) and so was a tier (`buyTierUp`): neither is here, nothing
//! is shown locked behind them.
//!
//! The original's tiers, rewards and XP table were remote config (`BattlePassV4` → `battle_pass`, the stub's is
//! empty): the values here are **(inferred)**, the shapes and rules the client's.
use super::wallet::{Reward, RewardType};
use super::{MatchResult, PlayerResult};
use rusty1v1_data::modes::ModeInfo;
use serde::{Deserialize, Serialize};

/// Tiers 0 to 30 **(inferred)**: the scene's battle pass screen has 31 pre-built `TierItem`s (`Grid` #6918).
pub const TIERS: usize = 31;
/// XP from one tier to the next **(inferred)**: a month of play (a few matches and the quests a day) reaches the end.
pub const TIER_XP: u32 = 1000;
/// `BattlePassData.placement_xp` **(inferred)**: `[0]` a win, then by placement scaled to the mode's size
/// ([`match_xp`]).
pub const PLACEMENT_XP: [u32; 10] = [150, 100, 90, 80, 70, 60, 50, 40, 35, 30];
/// The champions whose shards the free track gives, in turn **(inferred)**: every champion of `abilities.ron`.
pub const SHARD_CHAMPIONS: [&str; 11] = [
    "lol.1v1.champions.quick",
    "lol.1v1.champions.tron",
    "lol.1v1.champions.jade",
    "lol.1v1.champions.fang",
    "lol.1v1.champions.frosty",
    "lol.1v1.champions.magma",
    "lol.1v1.champions.shadow",
    "lol.1v1.champions.violet",
    "lol.1v1.champions.sentinel",
    "lol.1v1.champions.poseidon",
    "lol.1v1.champions.caesar",
];

/// `BattlePassTierData.XP`: the XP tier `tier` needs (tier 0 needs none: `TierItem.InitBar`'s `index == 0 &&
/// tierXP == 0`, `BGProgressIndicator`'s `tiers[0].XP == 0`).
pub fn tier_xp(tier: usize) -> u32 {
    tier.min(TIERS - 1) as u32 * TIER_XP
}

/// The last tier's XP: a season's XP never goes past it (`BattlePassManager.ClampUserXP`).
pub fn max_xp() -> u32 {
    tier_xp(TIERS - 1)
}

/// `BattlePassManager.GetCurrentTier`: the highest tier whose XP is reached.
pub fn tier_of(xp: u32) -> usize {
    ((xp / TIER_XP) as usize).min(TIERS - 1)
}

/// `ModeInfo.GetModeBattlePassXP` (`DEC/ModeInfo.cs:637-648`) with `GetBpXpEarned`'s leaver rule
/// (`DEC/BattlePassManager.cs:239-262`): a win earns `placement_xp[0]`; else the placement scaled to the mode's
/// size, `RoundToInt(placement / players * maxPlayers)`, at most the list's length and at least 2, minus one, picks
/// the entry. A leaver earns nothing. The RV boost (`BoostEndTimeDate`, double XP for an ad) and the XP bank (a cap
/// refilled with a purchase, `XPBank.is_active` false in the stub) are left out.
pub fn match_xp(mode: &ModeInfo, r: &PlayerResult) -> u32 {
    if r.left {
        return 0;
    }
    if r.result == MatchResult::Win {
        return PLACEMENT_XP[0];
    }
    let scaled = r.placement as f32 / r.places.max(1) as f32 * f32::from(mode.max_players);
    // `Mathf.RoundToInt` rounds halves to even.
    let a = (scaled.round_ties_even() as usize)
        .min(PLACEMENT_XP.len())
        .max(2);
    PLACEMENT_XP[a - 1]
}

/// `BattlePassTierData.FreeRewards` of `tier` **(inferred)**: the original's were products (coin packs, loot boxes,
/// skins...); here what is earned: a spin at tier 0 and every fifth tier, 1000 LOL coins at the last, 150 coins on
/// the other odd tiers, 25 shards of a champion (in turn) on the rest: 12 x 150 + 1000 = 2800 coins, 6 spins and 12 x 25 shards
/// a season.
pub fn free_rewards(tier: usize) -> Vec<Reward> {
    if tier == TIERS - 1 {
        vec![Reward::new(RewardType::LOLCoins, 1000)]
    } else if tier.is_multiple_of(5) {
        vec![Reward::new(RewardType::Spin, 1)]
    } else if tier % 2 == 1 {
        vec![Reward::new(RewardType::LOLCoins, 150)]
    } else {
        // Tiers 2, 4, 6, 8, 12...: one champion after the other.
        let n = tier / 2 - tier / 10 - 1;
        vec![Reward::shards(
            SHARD_CHAMPIONS[n % SHARD_CHAMPIONS.len()],
            25,
        )]
    }
}

/// One tier of the free track and the player's state of it (`BattlepassItem`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    /// The XP it needs (`BattlePassTierData.XP`).
    pub xp: u32,
    pub rewards: Vec<Reward>,
    /// Reached (`BattlePassSeason.EarnedRewards`).
    pub earned: bool,
    /// `BattlePassSeason.ClaimedRewards`.
    pub claimed: bool,
}

impl Tier {
    /// `BattlepassItem.CanClaim`.
    pub fn claimable(&self) -> bool {
        self.earned && !self.claimed
    }
}

/// `GET /api/v1/me/battle-pass` and the answer to a claim: the season (`FirebaseBattlePassData`) with the player's
/// `BattlePassSeason`. Seasons are calendar months, UTC (**inferred**, `start_date`/`end_date` were remote).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BattlePass {
    /// `current_season`: `YYYY-MM`.
    pub season: String,
    /// Unix seconds: the server's clock and the season's end (`end_date`).
    pub now: u64,
    pub ends: u64,
    /// This season's XP (`BattlePassSeason.XP`).
    pub xp: u32,
    pub tiers: Vec<Tier>,
}

impl BattlePass {
    /// `GetCurrentTier`.
    pub fn tier(&self) -> usize {
        tier_of(self.xp)
    }

    /// The tiers claimable now (the lobby button's notification).
    pub fn claimable(&self) -> usize {
        self.tiers.iter().filter(|t| t.claimable()).count()
    }
}

/// `POST /api/v1/me/battle-pass/claim` (the original's `battlePass/claimReward`, one reward a call; here any number
/// of the free track's tiers at once): all or nothing, `409` if any is not reached or already claimed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BattlePassClaim {
    pub tiers: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> rusty1v1_data::DataPack {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap()
    }

    fn mode(max_players: u8) -> ModeInfo {
        let mut m = data().modes.mode("1v1").unwrap().clone();
        m.max_players = max_players;
        m
    }

    fn result(result: MatchResult, placement: u32, places: u32, left: bool) -> PlayerResult {
        PlayerResult {
            account: 1,
            result,
            kills: 0,
            deaths: 0,
            placement,
            places,
            team_kills: 0,
            left,
            timed_out: false,
            champion: String::new(),
        }
    }

    #[test]
    fn tiers_and_xp() {
        assert_eq!((tier_xp(0), tier_xp(1), tier_xp(30)), (0, 1000, 30_000));
        assert_eq!(max_xp(), 30_000);
        // 999 XP: still tier 0; 1000: tier 1; 30 500 (past the end): the last.
        assert_eq!((tier_of(0), tier_of(999), tier_of(1000)), (0, 0, 1));
        assert_eq!(tier_of(30_500), 30);
    }

    #[test]
    fn match_xp_like_get_mode_battle_pass_xp() {
        let m = mode(10);
        assert_eq!(match_xp(&m, &result(MatchResult::Win, 1, 10, false)), 150);
        // 5th of 10 in a 10-player mode: round(5) = 5 → [4] = 70.
        assert_eq!(match_xp(&m, &result(MatchResult::Loss, 5, 10, false)), 70);
        // 2nd of 10: round(2) = 2 → [1] = 100; at least 2, so a tie at 1st is [1] too.
        assert_eq!(match_xp(&m, &result(MatchResult::Loss, 2, 10, false)), 100);
        assert_eq!(match_xp(&m, &result(MatchResult::Tie, 1, 10, false)), 100);
        // 3rd of 4 players in a 10-player mode: round(7.5) = 8 (even) → [7] = 40.
        assert_eq!(match_xp(&m, &result(MatchResult::Loss, 3, 4, false)), 40);
        // Last of 100 in a 100-player mode: capped at the list's length → [9] = 30.
        assert_eq!(
            match_xp(&mode(100), &result(MatchResult::Loss, 100, 100, false)),
            30
        );
        // 1v1: a loss is 2nd of 2 → [1] = 100; a leaver earns nothing.
        assert_eq!(
            match_xp(&mode(2), &result(MatchResult::Loss, 2, 2, false)),
            100
        );
        assert_eq!(
            match_xp(&mode(2), &result(MatchResult::Loss, 2, 2, true)),
            0
        );
        assert_eq!(match_xp(&mode(2), &result(MatchResult::Win, 1, 2, true)), 0);
    }

    #[test]
    fn the_free_track() {
        let kinds: Vec<_> = (0..TIERS).map(|t| free_rewards(t)[0].kind).collect();
        assert_eq!(kinds[0], RewardType::Spin);
        assert_eq!(kinds[1], RewardType::LOLCoins);
        assert_eq!(kinds[2], RewardType::Blueprints);
        assert_eq!(kinds[5], RewardType::Spin);
        assert_eq!(kinds[30], RewardType::LOLCoins);
        let coins: u32 = (0..TIERS)
            .flat_map(free_rewards)
            .filter(|r| r.kind == RewardType::LOLCoins)
            .map(|r| r.amount)
            .sum();
        // 12 odd tiers that are not a fifth x 150 + the last 1000.
        assert_eq!(coins, 2800);
        // The 12 shard tiers go to the champions in turn: the first 11 to 11 different champions.
        let champs: Vec<_> = (0..TIERS)
            .flat_map(free_rewards)
            .filter_map(|r| r.product)
            .collect();
        assert_eq!(champs.len(), 12);
        let mut first: Vec<_> = champs[..11].to_vec();
        first.sort();
        first.dedup();
        assert_eq!(first.len(), 11);
        assert_eq!(champs[11], SHARD_CHAMPIONS[0]);
        let d = data();
        for c in SHARD_CHAMPIONS {
            assert!(d.abilities.champion(c).is_some(), "{c}");
        }
        assert_eq!(d.abilities.champions.len(), SHARD_CHAMPIONS.len());
    }
}
