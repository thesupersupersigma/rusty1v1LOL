//! What a player has earned (Task 17, `docs/port/backend.md` §10): LOL coins, LOL tokens, each champion's shards and
//! level, spins; the original's rewards (`JustPlay.Rewards.Reward`); what a match earns; a champion's upgrade. Shared by
//! the game server (which writes it) and the client (which shows it). **Earned only** (brainstorm 1.26, 1.30): nothing
//! here is bought, and nothing a player has is ever locked by it.
//!
//! The original's user document kept these in `GeneralData` (`HardCurrency` = LOL coins, `LoLTokens`), `Champions`
//! (`UserChampions.OwnedChampions[id].Level`, `ChampionShards`) and `Inventory.Spins` (`DEC/ServerUser.cs`,
//! `docs/map/backend.md` §8-§9); its server wrote them. Here the game server does, and the only things a client may
//! ask for are spending what it earned (a champion upgrade) and the features' claims.
use super::{MatchResult, PlayerResult};
use rusty1v1_data::combat::{ChampionDef, UpgradeCost};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `UserChampions.IsChampionAtMaxLevel` / `GetChampionLevel`'s clamp (`DEC/UserChampions.cs:79-85, 117-124`).
pub const MAX_LEVEL: u8 = 10;

/// `JustPlay.Rewards.RewardType` (`DEC/RewardType.cs`), in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewardType {
    /// Battle-pass XP (`battle_pass`).
    BPExp,
    /// LOL coins (`CurrencyType.LC`, `GeneralData.HardCurrency`).
    LOLCoins,
    /// A product: a skin, pickaxe, emote... Everything is unlocked here, so it is shown, never granted.
    Product,
    /// LOL tokens (`CurrencyType.LT`, `GeneralData.LoLTokens`).
    LOLTokens,
    /// Free spins of the daily spin (`spins`).
    FreeSpins,
    /// One spin (`spins`).
    Spin,
    /// Ads are off here: nothing.
    RemoveAds,
    /// An upgradeable product's blueprints: a champion's shards when `product` is a champion id
    /// (`LootBoxRewardItem`: `ChampionProductData` → `ChampionShardsIcon`).
    Blueprints,
    /// Unlocks: nothing is locked here, nothing to do.
    EquipmentUnlock,
    ModeUnlock,
    Equipment,
    /// A progression event's XP (`events`).
    EventXP,
}

/// `JustPlay.Rewards.Reward {RewardType, Amount, ProductID}` (the analytics fields `RewardInfo`, `TransactionID` left).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reward {
    pub kind: RewardType,
    pub amount: u32,
    /// `ProductID`: the champion of `Blueprints`, the item of `Product`; `None` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
}

impl Reward {
    pub fn new(kind: RewardType, amount: u32) -> Self {
        Self {
            kind,
            amount,
            product: None,
        }
    }

    /// `amount` shards of `champion`.
    pub fn shards(champion: &str, amount: u32) -> Self {
        Self {
            kind: RewardType::Blueprints,
            amount,
            product: Some(champion.to_owned()),
        }
    }
}

/// `GET /api/v1/me/wallet`: written by the game server and the features' claims only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wallet {
    /// LOL coins (`GeneralData.HardCurrency`).
    pub coins: u64,
    /// LOL tokens (`GeneralData.LoLTokens`).
    pub tokens: u64,
    /// `UserChampions.ChampionShards`: champion id → shards.
    pub shards: BTreeMap<String, u64>,
    /// `UserChampions.OwnedChampions[id].Level`: champion id → level (absent: 0, `GetChampionLevel`). Every champion
    /// is owned (brainstorm 1.26), so there is no separate owned list.
    pub levels: BTreeMap<String, u8>,
    /// Spins of the daily spin not yet used (`Inventory.Spins`).
    pub spins: u64,
}

impl Wallet {
    /// `UserChampions.GetChampionLevel`: 0 when never upgraded, clamped to [`MAX_LEVEL`].
    pub fn level(&self, champion: &str) -> u8 {
        self.levels
            .get(champion)
            .copied()
            .unwrap_or(0)
            .min(MAX_LEVEL)
    }

    pub fn shards(&self, champion: &str) -> u64 {
        self.shards.get(champion).copied().unwrap_or(0)
    }

    /// Adds the currencies and shards of `rewards`; the kinds that belong to a feature (battle-pass XP, event XP) or
    /// to nothing here (products, unlocks, ads) are left to the caller. Saturating: nothing can wrap.
    pub fn add(&mut self, rewards: &[Reward]) {
        for r in rewards {
            let n = u64::from(r.amount);
            match r.kind {
                RewardType::LOLCoins => self.coins = self.coins.saturating_add(n),
                RewardType::LOLTokens => self.tokens = self.tokens.saturating_add(n),
                RewardType::FreeSpins | RewardType::Spin => {
                    self.spins = self.spins.saturating_add(n)
                }
                RewardType::Blueprints => {
                    if let Some(c) = &r.product {
                        let s = self.shards.entry(c.clone()).or_default();
                        *s = s.saturating_add(n);
                    }
                }
                _ => {}
            }
        }
    }

    /// `UserChampions.CanChampionBeUpgraded` (`DEC/UserChampions.cs:103-115`): below the top level, with the shards
    /// and coins of `UpgradeCosts[level]`. The cost, or why not.
    pub fn upgrade_cost(&self, champion: &ChampionDef) -> Result<UpgradeCost, String> {
        let level = self.level(&champion.id);
        if level >= MAX_LEVEL {
            return Err("this champion is at its top level".into());
        }
        let cost = champion
            .upgrade_costs
            .get(level as usize)
            .copied()
            .ok_or("this champion has no upgrade costs")?;
        if self.shards(&champion.id) < u64::from(cost.shards) {
            return Err(format!("needs {} shards", cost.shards));
        }
        if self.coins < u64::from(cost.coins) {
            return Err(format!("needs {} LOL coins", cost.coins));
        }
        Ok(cost)
    }

    /// `UserChampions.UpgradeChampion(id, 1)` (`DEC/UserChampions.cs:36-61`): one level up, the level's shards and
    /// coins spent (the original's server took the coins: `champions/upgrade`). The new level, or why not.
    pub fn upgrade(&mut self, champion: &ChampionDef) -> Result<u8, String> {
        let cost = self.upgrade_cost(champion)?;
        *self.shards.entry(champion.id.clone()).or_default() -= u64::from(cost.shards);
        self.coins -= u64::from(cost.coins);
        let l = self.levels.entry(champion.id.clone()).or_default();
        *l += 1;
        Ok(*l)
    }
}

/// `POST /api/v1/me/champions/upgrade`: the champion to upgrade (the Upgrade button, `ChampionUpgradeUI`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChampionUpgrade {
    pub champion: String,
}

/// LOL coins a match earns, by result **(inferred)**: the original's end-of-match rewards were loot boxes
/// (`lootBox/earnEndOfMatchRewards`, `GameManager.HandleEndOfMatchRewards`) whose contents were remote config
/// (`LootBoxesDataV2`, not on disk); a box's worth is paid at once here, no box to queue or unlock.
pub const MATCH_COINS: [(MatchResult, u32); 3] = [
    (MatchResult::Win, 50),
    (MatchResult::Tie, 30),
    (MatchResult::Loss, 20),
];

/// Shards of the champion played that a match earns, by result **(inferred)**, as [`MATCH_COINS`]: level 3 (the
/// passive) costs 25 + 50 + 100 = 175 shards and 300 + 600 + 1200 = 2100 coins, about 12 wins or 35 matches.
pub const MATCH_SHARDS: [(MatchResult, u32); 3] = [
    (MatchResult::Win, 15),
    (MatchResult::Tie, 8),
    (MatchResult::Loss, 5),
];

/// What a decided match earns a signed-in player (`GameManager.PostGameUpdates` → `HandleEndOfMatchRewards`): only for
/// modes that count (the caller checks `api::counts`, as `PostGameUpdates` returns before it), nothing for a leaver
/// **(inferred)**: as the rank road gives a leaver nothing positive. Shards go to the champion played.
pub fn match_rewards(r: &PlayerResult) -> Vec<Reward> {
    if r.left {
        return Vec::new();
    }
    let pick = |t: &[(MatchResult, u32); 3]| {
        t.iter()
            .find(|(m, _)| *m == r.result)
            .map_or(0, |(_, n)| *n)
    };
    let mut out = vec![Reward::new(RewardType::LOLCoins, pick(&MATCH_COINS))];
    if !r.champion.is_empty() {
        out.push(Reward::shards(&r.champion, pick(&MATCH_SHARDS)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick() -> ChampionDef {
        ChampionDef {
            asset: "Quick".into(),
            id: "lol.1v1.champions.quick".into(),
            active: None,
            passive: None,
            ultimate: None,
            base_power_score: 0,
            power_score_increase_per_level: 0,
            upgrade_costs: [25, 50, 100, 250, 500, 1000, 2000, 4000, 5000, 8000, 0]
                .iter()
                .zip([
                    300, 600, 1200, 3000, 6000, 12000, 24000, 48000, 60000, 100000, 0,
                ])
                .map(|(&shards, coins)| UpgradeCost { shards, coins })
                .collect(),
        }
    }

    #[test]
    fn an_upgrade_spends_the_levels_cost_like_the_original() {
        let q = quick();
        let mut w = Wallet::default();
        assert_eq!(w.level(&q.id), 0);
        assert!(w.upgrade(&q).unwrap_err().contains("25 shards"));
        w.add(&[
            Reward::shards(&q.id, 30),
            Reward::new(RewardType::LOLCoins, 299),
        ]);
        assert!(w.upgrade(&q).unwrap_err().contains("300 LOL coins"));
        w.add(&[Reward::new(RewardType::LOLCoins, 1)]);
        // 30 - 25 = 5 shards, 300 - 300 = 0 coins left.
        assert_eq!(w.upgrade(&q), Ok(1));
        assert_eq!((w.shards(&q.id), w.coins), (5, 0));
        // To the top: the sum of the rest, then nothing more.
        w.add(&[
            Reward::shards(&q.id, 21_000),
            Reward::new(RewardType::LOLCoins, 260_000),
        ]);
        for l in 2..=10 {
            assert_eq!(w.upgrade(&q), Ok(l));
        }
        // 5 + 21000 - (50+100+250+500+1000+2000+4000+5000+8000 = 20900) = 105.
        assert_eq!(w.shards(&q.id), 105);
        // 260000 - (600+1200+3000+6000+12000+24000+48000+60000+100000 = 254800) = 5200.
        assert_eq!(w.coins, 5200);
        assert!(w.upgrade(&q).unwrap_err().contains("top level"));
        assert_eq!(w.level(&q.id), MAX_LEVEL);
    }

    #[test]
    fn a_match_earns_coins_and_the_played_champions_shards() {
        let mut r = PlayerResult {
            account: 1,
            result: MatchResult::Win,
            kills: 0,
            deaths: 0,
            placement: 1,
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: "lol.1v1.champions.tron".into(),
        };
        let mut w = Wallet::default();
        w.add(&match_rewards(&r));
        assert_eq!((w.coins, w.shards("lol.1v1.champions.tron")), (50, 15));
        r.result = MatchResult::Loss;
        w.add(&match_rewards(&r));
        assert_eq!((w.coins, w.shards("lol.1v1.champions.tron")), (70, 20));
        r.left = true;
        assert!(match_rewards(&r).is_empty(), "a leaver earns nothing");
        // Unlocks, products and ads change nothing; spins add up; nothing wraps.
        w.add(&[
            Reward::new(RewardType::ModeUnlock, 5),
            Reward::new(RewardType::Spin, 2),
            Reward::new(RewardType::FreeSpins, 1),
        ]);
        assert_eq!((w.coins, w.spins), (70, 3));
        w.coins = u64::MAX;
        w.add(&[Reward::new(RewardType::LOLCoins, 1)]);
        assert_eq!(w.coins, u64::MAX);
    }
}
