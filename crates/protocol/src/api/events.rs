//! Progression events (Task 17, `docs/port/backend.md` §12): the original's `ProgressionEventsManager`
//! (`DEC/Justplay/ProgressionEvents/`), its event (`ProgressionEventData`: dates, modes, actions with conditions and
//! XP, tiers with rewards) and a player's progress (`ProgressionEventModel`: XP, claimed tiers). The original's client
//! counted the XP and sent it (`progressionEvents/updateProgress`); here the game server counts what a match result
//! shows it ([`match_xp`]), and a client may only claim a tier the server says is reached.
//!
//! The event itself was remote config (`ProgressionEventsConfigV2`, `progressionEvents/getActiveEventConfig`), not on
//! disk: [`current`] is an **(inferred)** weekly event built with the original's types and rules.
use super::wallet::{Reward, RewardType};
use super::{MatchResult, PlayerResult};
use rusty1v1_data::modes::ModeInfo;
use serde::{Deserialize, Serialize};

/// `ProgressionEventActionType` (`DEC/Justplay/ProgressionEvents/ProgressionEventActionType.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionType {
    Headshot,
    Eliminate,
    PlayMatch,
    OpenSupplyCrate,
    OpenBox,
    CollectEnemyTag,
    CollectAllyTag,
    CollectAnyTag,
    UpgradeChampion,
    ChampionAbilityUsed,
}

/// `ProgressionEventConditionType` (`DEC/Justplay/ProgressionEvents/ProgressionEventConditionType.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionType {
    Weapon,
    WeaponType,
    Placement,
    TopPlacement,
    Score,
    MatchResult,
    OpenLootboxOfRarity,
    Champion,
    InParty,
    WinInParty,
}

/// `EventCondition`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub kind: ConditionType,
    pub value: String,
}

/// `ActionData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub kind: ActionType,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub xp: u32,
    /// `challenge_text`: the info tooltip's row.
    pub text: String,
}

/// `EventTier`: reached at `xp`; its rewards are paid by a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier {
    pub xp: u32,
    pub rewards: Vec<Reward>,
}

/// `ProgressionEventData` (the fields the port uses) and the player's `ProgressionEventModel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// `event_id`, `occurence_id` (one occurrence per week here).
    pub id: String,
    pub occurrence: String,
    /// `display_name`, `info_text`, `info_popup_header`.
    pub name: String,
    pub info: String,
    pub header: String,
    /// `start_date`, `end_date`: Unix seconds.
    pub start: u64,
    pub end: u64,
    /// `game_modes` (empty: every mode that counts, `api::counts`).
    #[serde(default)]
    pub modes: Vec<String>,
    pub actions: Vec<Action>,
    pub tiers: Vec<Tier>,
    /// The player's XP and the tiers (indices) they claimed.
    #[serde(default)]
    pub xp: u32,
    #[serde(default)]
    pub claimed: Vec<usize>,
    /// The server's clock when it answered (the countdowns, `ServerClock`).
    #[serde(default)]
    pub now: u64,
}

/// `POST /me/events/claim` (`progressionEvents/claimTier`: the event and the tier's index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventClaim {
    pub occurrence: String,
    pub tier: usize,
}

impl Event {
    /// `ProgressionEvent.MaxXP`: the last tier's.
    pub fn max_xp(&self) -> u32 {
        self.tiers.last().map_or(0, |t| t.xp)
    }

    /// `ProgressionEventData.IsActive`.
    pub fn is_active(&self, now: u64) -> bool {
        now >= self.start && now < self.end
    }

    /// `ProgressionEventScreen.IsTierRewardEarned` and not `IsRewardClaimed`.
    pub fn claimable(&self, tier: usize) -> bool {
        self.tiers.get(tier).is_some_and(|t| self.xp >= t.xp) && !self.claimed.contains(&tier)
    }

    /// Tiers reached and not claimed: the lobby button's notification (`ProgressionEventLobbyButton.InitNotification`,
    /// the server's `EarnedTiers`).
    pub fn claimable_count(&self) -> usize {
        (0..self.tiers.len()).filter(|&i| self.claimable(i)).count()
    }

    /// `ProgressionEvent.GetTierByXP`: the last tier reached (`None`: none yet).
    pub fn tier_at(&self, xp: u32) -> Option<usize> {
        self.tiers.iter().rposition(|t| t.xp <= xp)
    }
}

/// The champions of `Champions.asset` (`abilities.ron`), id and name, for the weekly champion action (the backend's
/// tests check they are the data's).
pub const CHAMPIONS: &[(&str, &str)] = &[
    ("lol.1v1.champions.caesar", "Caesar"),
    ("lol.1v1.champions.tron", "Electro"),
    ("lol.1v1.champions.fang", "Fang"),
    ("lol.1v1.champions.frosty", "Frosty"),
    ("lol.1v1.champions.jade", "Jade Dragon"),
    ("lol.1v1.champions.poseidon", "Poseidon"),
    ("lol.1v1.champions.magma", "Pyro"),
    ("lol.1v1.champions.quick", "Quick"),
    ("lol.1v1.champions.sentinel", "Sentinel"),
    ("lol.1v1.champions.shadow", "Shadow"),
    ("lol.1v1.champions.violet", "Violet"),
];

const WEEK: u64 = 7 * 86_400;
/// 1970-01-05 00:00 UTC, the first Monday after the epoch: weeks run Monday to Monday, UTC.
const FIRST_MONDAY: u64 = 4 * 86_400;

/// **(inferred)** The event of the week holding `now` (the original's were remote config): "Weekly Event", every
/// mode that counts, Monday 00:00 UTC to the next; XP for playing, winning, eliminating and playing the week's
/// champion (`ConditionType::Champion`, the champions in turn); ten tiers of LOL coins and tokens, the original's
/// reward types (`ProgressionEventItemDisplay`: `_lolCoinsSprite`, `_gemsSprite`).
pub fn current(now: u64) -> Event {
    let week = now.saturating_sub(FIRST_MONDAY) / WEEK;
    let start = FIRST_MONDAY + week * WEEK;
    let (champion, champion_name) = CHAMPIONS[week as usize % CHAMPIONS.len()];
    let action = |kind, conditions, xp, text: String| Action {
        kind,
        conditions,
        xp,
        text,
    };
    let cond = |kind, value: &str| Condition {
        kind,
        value: value.to_owned(),
    };
    let coins = |n| Reward::new(RewardType::LOLCoins, n);
    let tokens = |n| Reward::new(RewardType::LOLTokens, n);
    let tier = |xp, rewards| Tier { xp, rewards };
    Event {
        id: "weekly".into(),
        occurrence: format!("week-{week}"),
        name: "Weekly Event".into(),
        info: "Play matches to earn event points and unlock rewards!".into(),
        header: "How to earn points".into(),
        start,
        end: start + WEEK,
        modes: Vec::new(),
        actions: vec![
            action(ActionType::PlayMatch, vec![], 10, "Play a match".into()),
            action(
                ActionType::PlayMatch,
                vec![cond(ConditionType::MatchResult, "Win")],
                20,
                "Win a match".into(),
            ),
            action(
                ActionType::Eliminate,
                vec![],
                5,
                "Eliminate a player".into(),
            ),
            action(
                ActionType::PlayMatch,
                vec![cond(ConditionType::Champion, champion)],
                15,
                format!("Play a match as {champion_name}"),
            ),
        ],
        tiers: vec![
            tier(50, vec![coins(100)]),
            tier(125, vec![coins(150)]),
            tier(225, vec![tokens(10)]),
            tier(350, vec![coins(250)]),
            tier(500, vec![coins(300)]),
            tier(675, vec![tokens(20)]),
            tier(875, vec![coins(400)]),
            tier(1100, vec![coins(500)]),
            tier(1300, vec![tokens(30)]),
            tier(1500, vec![coins(1000), tokens(50)]),
        ],
        xp: 0,
        claimed: Vec::new(),
        now,
    }
}

/// `IsActionConditionMet` for what a match result shows the server. The weapon conditions (no per-kill weapon in a
/// result), `OpenLootboxOfRarity` (no boxes) and the party ones (no party in a result) are never met here.
fn met(c: &Condition, mode: &ModeInfo, r: &PlayerResult) -> bool {
    let n = || c.value.parse::<u32>().ok();
    match c.kind {
        ConditionType::Placement => n() == Some(r.placement),
        ConditionType::TopPlacement => n().is_some_and(|v| r.placement <= v),
        // `MatchScore` of a score-based mode: the kills (`GameScoreManager`'s score in the modes we have).
        ConditionType::Score => mode.is_score_based && n().is_some_and(|v| r.kills >= v),
        ConditionType::MatchResult => {
            let name = match r.result {
                MatchResult::None => "None",
                MatchResult::Win => "Win",
                MatchResult::Loss => "Loss",
                MatchResult::Tie => "Tie",
            };
            c.value == name
        }
        ConditionType::Champion => r.champion == c.value,
        ConditionType::Weapon
        | ConditionType::WeaponType
        | ConditionType::OpenLootboxOfRarity
        | ConditionType::InParty
        | ConditionType::WinInParty => false,
    }
}

/// The event XP a match earns (`ActionOccured` on `OnLocalPlayerGameOver` and `OnPlayerDied`): `PlayMatch` once
/// unless the player left (`HasLeftMidGame`), `Eliminate` per kill; only in the event's modes and while below its
/// last tier; the total capped there (**(inferred)** from `OnPurchasedEventXP`'s `Math.Min(xp, MaxXP)`).
pub fn match_xp(e: &Event, mode: &ModeInfo, r: &PlayerResult) -> u32 {
    if !e.modes.is_empty() && !e.modes.contains(&mode.mode_name) || e.xp >= e.max_xp() {
        return 0;
    }
    let gained: u32 = e
        .actions
        .iter()
        .filter(|a| a.conditions.iter().all(|c| met(c, mode, r)))
        .map(|a| match a.kind {
            ActionType::PlayMatch if !r.left => a.xp,
            ActionType::Eliminate => a.xp.saturating_mul(r.kills),
            _ => 0,
        })
        .fold(0, u32::saturating_add);
    gained.min(e.max_xp() - e.xp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `1v1_Competitive` (not score based), from the data.
    fn mode() -> ModeInfo {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/original");
        let data = rusty1v1_data::DataPack::load_dir(std::path::Path::new(dir)).unwrap();
        let m = data.modes.mode("1v1_Competitive").unwrap().clone();
        assert!(!m.is_score_based);
        m
    }

    fn result(result: MatchResult, kills: u32, champion: &str) -> PlayerResult {
        PlayerResult {
            account: 1,
            result,
            kills,
            deaths: 0,
            placement: 1,
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: champion.into(),
        }
    }

    #[test]
    fn weeks_run_monday_to_monday_and_rotate_the_champion() {
        // 2026-12-11 12:00 UTC is a Friday, day 20798 since the epoch; its week began Monday 2026-12-07 = day 20794.
        let now = 20_798 * 86_400 + 12 * 3600;
        let e = current(now);
        assert_eq!(e.start, 20_794 * 86_400);
        assert_eq!(e.end, e.start + WEEK);
        assert!(e.is_active(now) && !e.is_active(e.end));
        // Week (20794 - 4) / 7 = 2970; 2970 % 11 = 0 → Caesar, the next week Electro.
        assert_eq!(e.occurrence, "week-2970");
        assert_eq!(e.actions[3].conditions[0].value, "lol.1v1.champions.caesar");
        assert_eq!(current(e.end).occurrence, "week-2971");
        assert_eq!(current(e.end).actions[3].text, "Play a match as Electro");
        assert_eq!(current(e.end - 1).occurrence, "week-2970");
        assert_eq!(e.max_xp(), 1500);
    }

    #[test]
    fn a_match_earns_the_original_actions_xp() {
        let mode = mode();
        let mut e = current(0);
        let champ = e.actions[3].conditions[0].value.clone();
        // A win with 3 kills as another champion: play 10 + win 20 + 3 × 5 = 45.
        assert_eq!(match_xp(&e, &mode, &result(MatchResult::Win, 3, "x")), 45);
        // A loss with the week's champion and no kills: play 10 + champion 15 = 25.
        assert_eq!(
            match_xp(&e, &mode, &result(MatchResult::Loss, 0, &champ)),
            25
        );
        // A leaver: no PlayMatch actions, the kills still count (`OnPlayerDied` came first): 2 × 5 = 10.
        let mut left = result(MatchResult::Loss, 2, &champ);
        left.left = true;
        assert_eq!(match_xp(&e, &mode, &left), 10);
        // 1480 of 1500: capped at 20; at the top nothing.
        e.xp = 1480;
        assert_eq!(match_xp(&e, &mode, &result(MatchResult::Win, 3, "x")), 20);
        e.xp = 1500;
        assert_eq!(match_xp(&e, &mode, &result(MatchResult::Win, 3, "x")), 0);
        // Not one of the event's modes.
        let mut e = current(0);
        e.modes = vec!["Showdown".into()];
        assert_eq!(match_xp(&e, &mode, &result(MatchResult::Win, 3, "x")), 0);
    }

    #[test]
    fn conditions_like_is_action_condition_met() {
        let mut mode = mode();
        let mut r = result(MatchResult::Tie, 4, "c");
        r.placement = 3;
        let c = |kind, v: &str| Condition {
            kind,
            value: v.into(),
        };
        assert!(met(&c(ConditionType::Placement, "3"), &mode, &r));
        assert!(!met(&c(ConditionType::Placement, "2"), &mode, &r));
        assert!(met(&c(ConditionType::TopPlacement, "3"), &mode, &r));
        assert!(!met(&c(ConditionType::TopPlacement, "2"), &mode, &r));
        assert!(met(&c(ConditionType::MatchResult, "Tie"), &mode, &r));
        assert!(
            !met(&c(ConditionType::Score, "4"), &mode, &r),
            "not score based"
        );
        mode.is_score_based = true;
        assert!(met(&c(ConditionType::Score, "4"), &mode, &r));
        assert!(!met(&c(ConditionType::Score, "5"), &mode, &r));
        assert!(met(&c(ConditionType::Champion, "c"), &mode, &r));
        assert!(!met(&c(ConditionType::Weapon, "x"), &mode, &r));
        assert!(!met(&c(ConditionType::InParty, ""), &mode, &r));
    }

    #[test]
    fn claimable_tiers_are_reached_and_not_claimed() {
        let mut e = current(0);
        e.xp = 130;
        e.claimed = vec![0];
        assert!(!e.claimable(0), "claimed");
        assert!(e.claimable(1), "125 <= 130");
        assert!(!e.claimable(2), "225 > 130");
        assert!(!e.claimable(99));
        assert_eq!(e.claimable_count(), 1);
        assert_eq!(e.tier_at(130), Some(1));
        assert_eq!(e.tier_at(10), None);
    }
}
