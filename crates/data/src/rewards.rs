//! `data/inferred/rewards.ron`: the numbers of what players earn (Task 17, `docs/port/backend.md` §9.2, §10-§12):
//! a match's coins and shards, the battle pass's tiers, XP and free track, the daily spin and its wheel, the weekly
//! event's XP and tiers, the quests. The original's were remote config (`LootBoxesDataV2`, `BattlePassV4`,
//! `DailySpinsConfig`, `LootBoxesGachaV2`, `ProgressionEventsConfigV2`, `ChallengesV2`): only their shapes are in the
//! client, no values (`docs/port/backend.md` "Real values (Task 18)"). So every value here is **(inferred)** and meant
//! to be tuned: the file is written by hand (no datagen source), embedded by `rusty1v1_protocol::api::rewards`.
//! Also the reward types (`JustPlay.Rewards`) and the quest kinds, shared with the protocol's JSON.
use crate::error::ensure;
use crate::DataError;
use serde::{Deserialize, Serialize};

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

/// `ChallengeType` (`DEC/ChallengeType.cs`): the kinds a match's result shows the game server (the others need
/// what only the original's client counted: damage, builds, potions, time, spins, ads...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestType {
    WinGame,
    DefeatEnemies,
    PlayMatch,
    FinishDailyChallenges,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardsFile {
    pub match_rewards: MatchRewards,
    pub battle_pass: BattlePassRules,
    pub spins: SpinRules,
    pub event: EventRules,
    pub quests: QuestRules,
}

/// What a decided match pays a signed-in player, by result (the original's end-of-match loot box,
/// `lootBox/earnEndOfMatchRewards`, whose contents were `LootBoxesDataV2`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchRewards {
    pub win: ResultRewards,
    pub tie: ResultRewards,
    pub loss: ResultRewards,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ResultRewards {
    /// LOL coins.
    pub coins: u32,
    /// Shards of the champion played.
    pub shards: u32,
}

/// `BattlePassData.battle_pass` (`placement_xp`, `tiers`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattlePassRules {
    /// `placement_xp`: `[0]` a win, then by placement scaled to the mode's size (`ModeInfo.GetModeBattlePassXP`).
    pub placement_xp: Vec<u32>,
    /// `tiers`, tier 0 first: the XP each needs and its free reward (`free_rewards`).
    pub tiers: Vec<PassTier>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassTier {
    pub xp: u32,
    pub free: Vec<Reward>,
}

/// `DailySpinsConfigModel` and the wheel (its `Product`'s loot-box content).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpinRules {
    /// `max_daily_spins`.
    pub max_daily_spins: u32,
    /// `hours_to_refresh`: the free spins come back this long after the last one was used.
    pub hours_to_refresh: u64,
    pub wheel: Vec<Slice>,
}

/// One slice of the wheel (`LootBoxPoolContentData` + its chance, `ChanceItemView`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    /// Shards (`Blueprints`) without a champion go to one the server picks at random.
    pub reward: Reward,
    /// Out of the wheel's total.
    pub weight: u32,
}

/// The weekly progression event's numbers (`ProgressionEventData.actions[].xp`, `tiers`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventRules {
    /// `PlayMatch`, a match played to its end.
    pub play_xp: u32,
    /// `PlayMatch` with `MatchResult` = `Win`.
    pub win_xp: u32,
    /// `Eliminate`, per kill.
    pub kill_xp: u32,
    /// `PlayMatch` with `Champion` = the week's.
    pub champion_xp: u32,
    pub tiers: Vec<EventTier>,
}

/// `EventTier`: reached at `xp`; its rewards are paid by a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventTier {
    pub xp: u32,
    pub rewards: Vec<Reward>,
}

/// `ChallengesV2` and the quest lists (`challenges/getChallengesData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestRules {
    /// Rotating three a day through the list.
    pub daily: Vec<QuestDef>,
    pub seasonal: Vec<QuestDef>,
    /// `daily_bonus_rewards`: battle-pass XP.
    pub daily_bonus_xp: u32,
}

/// `ChallengeData`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestDef {
    /// A number, as the original's (`SortSeasonalChallenges` parses them).
    pub id: String,
    pub kind: QuestType,
    /// `ChallengeConditionType.Mode`: a mode name or a mode's `ChallengeID`; `None`: any mode.
    #[serde(default)]
    pub mode: Option<String>,
    pub target: u32,
    /// Battle-pass XP (`RewardType.BPExp`).
    pub xp: u32,
}

/// The scene's three daily `QuestItem`s (`DailyItems` #2745): a day shows this many.
pub const DAILY_QUESTS: usize = 3;

impl RewardsFile {
    pub fn validate(&self) -> Result<(), DataError> {
        let named = |what: &str, r: &[Reward]| {
            ensure(
                r.iter()
                    .all(|r| r.kind != RewardType::Blueprints || r.product.is_some()),
                || format!("rewards: {what}: shards need a champion (`product`)"),
            )
        };
        // `GetModeBattlePassXP` indexes `[max(.., 2) - 1]`: two entries at least.
        ensure(self.battle_pass.placement_xp.len() >= 2, || {
            "rewards: battle_pass.placement_xp needs 2 entries or more".into()
        })?;
        let t = &self.battle_pass.tiers;
        ensure(t.first().is_some_and(|t| t.xp == 0), || {
            "rewards: battle pass tier 0 must need 0 XP".into()
        })?;
        for (i, w) in t.windows(2).enumerate() {
            ensure(w[0].xp < w[1].xp, || {
                format!("rewards: battle pass tier {} not above tier {i}", i + 1)
            })?;
        }
        for (i, tier) in t.iter().enumerate() {
            named(&format!("battle pass tier {i}"), &tier.free)?;
        }
        let s = &self.spins;
        ensure(s.hours_to_refresh > 0, || {
            "rewards: spins.hours_to_refresh must be above 0".into()
        })?;
        ensure(s.wheel.iter().any(|s| s.weight > 0), || {
            "rewards: the wheel needs a slice with weight".into()
        })?;
        let e = &self.event.tiers;
        ensure(e.first().is_some_and(|t| t.xp > 0), || {
            "rewards: event tier 0 must need XP".into()
        })?;
        for (i, w) in e.windows(2).enumerate() {
            ensure(w[0].xp < w[1].xp, || {
                format!("rewards: event tier {} not above tier {i}", i + 1)
            })?;
        }
        for (i, tier) in e.iter().enumerate() {
            named(&format!("event tier {i}"), &tier.rewards)?;
        }
        let q = &self.quests;
        ensure(q.daily.len() >= DAILY_QUESTS, || {
            format!("rewards: quests.daily needs {DAILY_QUESTS} quests or more")
        })?;
        let all: Vec<_> = q.daily.iter().chain(&q.seasonal).collect();
        for (i, d) in all.iter().enumerate() {
            ensure(d.target > 0, || {
                format!("rewards: quest {} has target 0", d.id)
            })?;
            ensure(all[..i].iter().all(|o| o.id != d.id), || {
                format!("rewards: quest id {} twice", d.id)
            })?;
        }
        Ok(())
    }
}
