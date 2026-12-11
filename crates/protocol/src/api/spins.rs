//! Daily spins (Task 17 B2, `docs/port/backend.md` §11): the original's free daily spin (`DEC/DailySpins/`,
//! `DailySpinsConfigModel`, `DailySpinUserData`) and the spins earned as rewards (`Wallet::spins`, the original's
//! `Inventory.Spins` opened with `lootBox/claimSpins`). The JSON of `/api/v1/me/spins` and the rules; the server
//! alone picks a spin's result. The rewarded-video spins (`max_rv`, `dailySpins/consumeRv`) are ads: left out.
//!
//! The original's wheel was a loot box's content (`DailySpinsConfigModel.Product` → `LootBoxesGachaV2`) and its
//! schedule remote config (the stub's is empty): the values here are **(inferred)**.
use super::battle_pass::SHARD_CHAMPIONS;
use super::wallet::{Reward, RewardType};
use serde::{Deserialize, Serialize};

/// `DailySpinsConfigModel.MaxDailySpins` **(inferred)**: one free spin.
pub const MAX_DAILY_SPINS: u32 = 1;
/// `DailySpinsConfigModel.HoursToRefresh` **(inferred)**: a day after the last spin.
pub const HOURS_TO_REFRESH: u64 = 24;

/// One slice of the wheel (`LootBoxPoolContentData` + its chance, `ChanceItemView`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    /// Shards (`Blueprints`) without a champion go to one the server picks at random.
    pub reward: Reward,
    /// Out of [`total_weight`].
    pub weight: u32,
}

/// The wheel **(inferred)**: LOL coins, LOL tokens, champion shards and another spin, rarer as they get bigger.
pub fn wheel() -> Vec<Slice> {
    let s = |kind, amount, weight| Slice {
        reward: Reward::new(kind, amount),
        weight,
    };
    vec![
        s(RewardType::LOLCoins, 100, 30),
        s(RewardType::LOLCoins, 250, 15),
        s(RewardType::LOLCoins, 1000, 2),
        s(RewardType::LOLTokens, 10, 10),
        s(RewardType::LOLTokens, 50, 3),
        s(RewardType::Blueprints, 20, 25),
        s(RewardType::Blueprints, 50, 10),
        s(RewardType::Spin, 1, 5),
    ]
}

pub fn total_weight(w: &[Slice]) -> u32 {
    w.iter().map(|s| s.weight).sum()
}

/// The slice a random number `r` lands on (`r` in `0..total_weight`), and the reward it pays: a shards slice's
/// champion comes from the high bits of `r2`.
pub fn pick(w: &[Slice], r: u64, r2: u64) -> (usize, Reward) {
    let mut left = (r % u64::from(total_weight(w).max(1))) as u32;
    let i = w
        .iter()
        .position(|s| {
            let hit = left < s.weight;
            left = left.saturating_sub(s.weight);
            hit
        })
        .unwrap_or(0);
    let mut reward = w[i].reward.clone();
    if reward.kind == RewardType::Blueprints && reward.product.is_none() {
        let c = (r2 >> 32) as usize % SHARD_CHAMPIONS.len();
        reward.product = Some(SHARD_CHAMPIONS[c].to_owned());
    }
    (i, reward)
}

/// `DailySpinUserData` as stored and shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    /// `SpinsLeft`: free spins left now. A new account has [`MAX_DAILY_SPINS`] (**inferred**: `LastTimeUsed` is
    /// null, the screen shows the free spins).
    pub left: u32,
    /// `LastTimeUsed` (Unix seconds).
    pub last_used: Option<u64>,
    /// Spins made, all kinds: the server's random numbers are seeded with it.
    pub count: u64,
    /// Whether `left` was set once (a new account starts full).
    pub started: bool,
}

impl Daily {
    /// The free spins come back `HoursToRefresh` after the last one was used (`DailySpinsController.StartTimer`
    /// counts down from `LastTimeUsed + HoursToRefresh`, then asks the server again).
    pub fn refresh(&mut self, now: u64) {
        if !self.started {
            (self.left, self.started) = (MAX_DAILY_SPINS, true);
        }
        if let Some(next) = self.next() {
            if now >= next {
                self.left = MAX_DAILY_SPINS;
            }
        }
    }

    /// When the free spins come back, while some are used.
    pub fn next(&self) -> Option<u64> {
        (self.left < MAX_DAILY_SPINS).then_some(self.last_used? + HOURS_TO_REFRESH * 3600)
    }
}

/// `GET /api/v1/me/spins` (`dailySpins/getDailySpinData`) and part of a spin's answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spins {
    /// `SpinsLeft` / `MaxSpins`.
    pub free_left: u32,
    pub free_max: u32,
    /// Spins earned as rewards, used once the free ones are (`Wallet::spins`).
    pub earned: u64,
    /// Unix seconds: the server's clock, and when the free spins come back (`None`: none used).
    pub now: u64,
    pub next_free: Option<u64>,
    pub wheel: Vec<Slice>,
}

impl Spins {
    /// Spins that can be made now.
    pub fn available(&self) -> u64 {
        u64::from(self.free_left) + self.earned
    }
}

/// `POST /api/v1/me/spins/spin` (`dailySpins/consumeSpin`, `lootBox/claimSpins`): no body; a free spin if one is
/// left, else an earned one; `409` without any. The answer: where the wheel stopped, what it paid, the new state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpinResult {
    pub slice: usize,
    pub reward: Reward,
    pub spins: Spins,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_pays_by_weight() {
        let w = wheel();
        assert_eq!(total_weight(&w), 100);
        // r 0..29: the first slice; 30..44 the second; 45, 46 the third; 99 the last.
        assert_eq!(pick(&w, 0, 0).0, 0);
        assert_eq!(pick(&w, 29, 0).0, 0);
        assert_eq!(pick(&w, 30, 0).0, 1);
        assert_eq!(pick(&w, 46, 0).0, 2);
        assert_eq!(pick(&w, 47, 0).0, 3);
        assert_eq!(pick(&w, 99, 0).0, 7);
        assert_eq!(pick(&w, 100, 0).0, 0, "wraps");
        // Shards (r 60..84) go to a champion from `r2`'s high bits: 3 → the fourth.
        let (i, r) = pick(&w, 60, 3 << 32);
        assert_eq!((i, r.amount), (5, 20));
        assert_eq!(r.product.as_deref(), Some(SHARD_CHAMPIONS[3]));
        assert_eq!(pick(&w, 0, 0).1.product, None);
    }

    #[test]
    fn free_spins_come_back_a_day_after_the_last() {
        let mut d = Daily::default();
        d.refresh(1000);
        assert_eq!(d.left, 1, "a new account starts with its free spin");
        d.left = 0;
        d.last_used = Some(1000);
        // 24 h = 86 400 s after the last spin.
        assert_eq!(d.next(), Some(87_400));
        d.refresh(87_399);
        assert_eq!(d.left, 0);
        d.refresh(87_400);
        assert_eq!((d.left, d.next()), (1, None));
        // Started: a refresh never fills it before its time.
        d.left = 0;
        d.last_used = Some(90_000);
        d.refresh(90_001);
        assert_eq!(d.left, 0);
    }
}
