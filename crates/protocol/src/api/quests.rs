//! The JSON shapes of daily/weekly quests (Task 14 Part C.2), under `/api/v1` (`docs/port/backend.md` §9): the
//! original's challenges (`DEC/ChallengesManager.cs`), daily and seasonal, with the player's progress. Progress is
//! written by the game server only; a client may only claim what the server already counts as complete.
use serde::{Deserialize, Serialize};

/// `ChallengeType` (`DEC/ChallengeType.cs`): the kinds a match's result shows the game server (the others need
/// what only the original's client counted: damage, builds, potions, time, spins, ads...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestType {
    WinGame,
    DefeatEnemies,
    PlayMatch,
    FinishDailyChallenges,
}

/// One quest and the player's progress (`ChallengeData` + `UserChallengeData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quest {
    /// A number, as the original's (`ChallengesScreenManager.SortSeasonalChallenges` parses them).
    pub id: String,
    pub kind: QuestType,
    /// `ChallengeConditionType.Mode`'s `ConditionObject` (a mode name or a mode's `ChallengeID`); `None`: any mode.
    pub mode: Option<String>,
    pub points_to_complete: u32,
    pub points: u32,
    pub claimed: bool,
    /// The battle-pass XP it gives (`RewardType.BPExp`), paid into the battle pass on a claim.
    pub xp: u32,
}

impl Quest {
    /// `Challenge.IsClaimable` (no premium quests here).
    pub fn claimable(&self) -> bool {
        self.points >= self.points_to_complete && !self.claimed
    }
}

/// `GET /api/v1/me/quests` and the answer to a claim: `UserChallenges` with the active definitions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Quests {
    pub daily: Vec<Quest>,
    pub seasonal: Vec<Quest>,
    pub daily_bonus_claimed: bool,
    /// The daily bonus's battle-pass XP (paid on its claim).
    pub daily_bonus_xp: u32,
    /// `CurrentStreak`: daily bonuses claimed on days in a row.
    pub streak: u32,
    /// `StreakBonusDaysCount`.
    pub streak_days: u32,
    pub streak_bonus_claimed: bool,
    /// Unix seconds: the server's clock, and when the daily and the seasonal quests change
    /// (`ChallengesManager.GetChallengesResetTime`).
    pub now: u64,
    pub daily_reset: u64,
    pub seasonal_reset: u64,
}

impl Quests {
    /// `UserChallenges.CanClaimDailyBonus`: every daily quest claimed.
    pub fn can_claim_daily_bonus(&self) -> bool {
        !self.daily_bonus_claimed && self.daily.iter().all(|q| q.claimed)
    }

    /// `UserChallenges.CanClaimStreakBonus`.
    pub fn can_claim_streak_bonus(&self) -> bool {
        !self.streak_bonus_claimed && self.streak >= self.streak_days
    }

    /// `ChallengesManager.GetNumOfClaimableRewards` (the daily count includes both bonuses).
    pub fn claimable(&self, daily: bool) -> usize {
        if daily {
            let n = self.daily.iter().filter(|q| q.claimable()).count();
            n + self.can_claim_daily_bonus() as usize + self.can_claim_streak_bonus() as usize
        } else {
            self.seasonal.iter().filter(|q| q.claimable()).count()
        }
    }
}

/// `POST /api/v1/me/quests/claim` (the original's `challenges/claimChallenges` form): what to claim. All or nothing:
/// `409` if any of it is not claimable now.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestClaim {
    pub daily: Vec<String>,
    pub seasonal: Vec<String>,
    pub daily_bonus: bool,
    pub streak_bonus: bool,
}
