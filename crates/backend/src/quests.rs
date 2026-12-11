//! Daily and seasonal quests (Task 14 Part C.2), the original's challenges (`DEC/ChallengesManager.cs`,
//! `docs/port/backend.md` §9): which are active (from the clock, the same for everyone, as the original's
//! `challenges/getChallengesData` was), progress from the game server's match results only (`on_result`), claims
//! of what the server counts as complete. Rewards are battle-pass XP, paid on a claim (`wallet::grant`, Task 17).
use crate::{db, error, json, parse, wallet, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::quests::{Quest, QuestClaim, QuestType, Quests};
use rusty1v1_protocol::api::wallet::{Reward, RewardType};
use rusty1v1_protocol::api::{MatchResult, PlayerResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0201_quests",
    "CREATE TABLE quests (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- quests::State as JSON (UserChallenges); progress is written by the game server only.
        state   TEXT NOT NULL
    );",
)];

/// A quest's definition (`ChallengeData`).
struct Def {
    id: &'static str,
    kind: QuestType,
    mode: Option<&'static str>,
    target: u32,
    xp: u32,
}

const fn def(id: &'static str, kind: QuestType, target: u32, xp: u32) -> Def {
    Def {
        id,
        kind,
        mode: None,
        target,
        xp,
    }
}

const fn in_mode(d: Def, mode: &'static str) -> Def {
    Def {
        mode: Some(mode),
        ..d
    }
}

use QuestType::*;

// The original's quest lists are remote data (`challenges/getChallengesData`, not on disk), so these are
// (inferred): the kinds a match result shows, ids numbered as the original's, XP made up.
// shortcut: a Rust table, not a data file; move it to RON if anyone wants to edit quests.
const DAILY: &[Def] = &[
    def("1", PlayMatch, 3, 100),
    def("2", WinGame, 1, 150),
    def("3", DefeatEnemies, 5, 100),
    def("4", PlayMatch, 5, 150),
    def("5", WinGame, 3, 250),
    def("6", DefeatEnemies, 15, 200),
    in_mode(def("7", PlayMatch, 2, 150), "BoxFight_1v1"),
];
const SEASONAL: &[Def] = &[
    def("101", FinishDailyChallenges, 10, 1000),
    def("102", WinGame, 25, 1000),
    def("103", DefeatEnemies, 100, 1000),
    def("104", PlayMatch, 50, 1000),
    in_mode(def("105", WinGame, 5, 500), "1v1_Clash"),
    in_mode(def("106", DefeatEnemies, 25, 500), "BattleRoyale"),
];
/// The daily quests a day has: the scene's three `QuestItem`s (`DailyItems` #2745).
const DAILY_COUNT: usize = 3;
/// `StreakBonusDaysCount` is remote; this is `ChallengesStreakBonusDisplay.DEFAULT_TARGET_PROGRESS_VALUE`.
const STREAK_DAYS: u32 = 5;
/// (inferred) the daily bonus's XP.
const DAILY_BONUS_XP: u32 = 300;
/// `daily_rotation_hour` is remote; (inferred) 0, midnight UTC (the stub's value too).
pub(crate) const DAY: u64 = 86_400;

/// The day's daily quests: the same for everyone (the original's definitions came without a login),
/// (inferred) rotating through the list three at a time.
fn daily_defs(day: u64) -> impl Iterator<Item = &'static Def> {
    (0..DAILY_COUNT).map(move |i| &DAILY[(day as usize * DAILY_COUNT + i) % DAILY.len()])
}

/// `Challenge.IsModeConditionMet` (`DEC/Challenge.cs:161-176`).
fn mode_met(mode: &ModeInfo, condition: &str) -> bool {
    match &mode.challenge_id {
        Some(c) if condition.ends_with("Solo") => *c == mode.mode_name,
        Some(c) if condition.ends_with("Duos") => format!("{c}_Duos") == mode.mode_name,
        Some(c) => c == condition,
        None => mode.mode_name == condition,
    }
}

/// `UserChallengeData`: points and claimed.
type Progress = BTreeMap<String, (u32, bool)>;

/// `UserChallenges`, as stored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// The day (since 1970-01-01) of `daily`, and the month (`year * 12 + month - 1`) of `seasonal`.
    day: u64,
    month: i64,
    daily: Progress,
    seasonal: Progress,
    daily_bonus: bool,
    streak: u32,
    last_bonus_day: Option<u64>,
    streak_bonus: bool,
}

impl State {
    /// A new day clears the daily quests and the bonus, a new month the seasonal ones (`SeasonalDropDays` is
    /// remote; none means once a month, `GetChallengesResetTime`). (inferred) A streak ends on a day without
    /// the daily bonus, and starts over once its bonus was claimed.
    fn roll(&mut self, now: u64) {
        let day = now / DAY;
        if self.day != day {
            if self.streak_bonus || self.last_bonus_day.is_none_or(|d| d + 1 < day) {
                self.streak = 0;
                self.streak_bonus = false;
            }
            self.day = day;
            self.daily.clear();
            self.daily_bonus = false;
        }
        let month = month_of(day);
        if self.month != month {
            self.month = month;
            self.seasonal.clear();
        }
    }

    /// `ChallengesManager.OnLocalPlayerGameOver` for the kinds a result shows: a win, a match played to the
    /// end, the eliminations; each capped at its target (`Challenge.Progress`). A daily quest finished by this
    /// match counts towards `FinishDailyChallenges` (`EventOccurred`).
    fn progress(&mut self, mode: &ModeInfo, r: &PlayerResult) {
        let points = |d: &Def| {
            if d.mode.is_some_and(|m| !mode_met(mode, m)) {
                return 0;
            }
            match d.kind {
                WinGame => (r.result == MatchResult::Win) as u32,
                PlayMatch => !r.left as u32,
                DefeatEnemies => r.kills,
                FinishDailyChallenges => 0,
            }
        };
        let mut finished = 0;
        for d in daily_defs(self.day) {
            if add(&mut self.daily, d, points(d)) {
                finished += 1;
            }
        }
        for d in SEASONAL {
            let n = if d.kind == FinishDailyChallenges {
                finished
            } else {
                points(d)
            };
            add(&mut self.seasonal, d, n);
        }
    }

    /// `ChallengesScreenManager.ClaimChallenge` / `ClaimDailyBonus` / `ClaimStreakBonus`, checked here: only what
    /// is complete and not yet claimed. All or nothing.
    fn claim(&mut self, c: &QuestClaim) -> Result<(), String> {
        let mut s = self.clone();
        let today: Vec<_> = daily_defs(s.day).collect();
        for id in &c.daily {
            take(&mut s.daily, &today, id)?;
        }
        let seasonal: Vec<_> = SEASONAL.iter().collect();
        for id in &c.seasonal {
            take(&mut s.seasonal, &seasonal, id)?;
        }
        let all_claimed = today.iter().all(|d| s.daily.get(d.id).is_some_and(|p| p.1));
        if c.daily_bonus {
            if s.daily_bonus || !all_claimed {
                return Err("the daily bonus is not claimable".into());
            }
            // The original's client counted the streak up with the bonus (`ClaimDailyBonus`).
            s.daily_bonus = true;
            s.streak += 1;
            s.last_bonus_day = Some(s.day);
        }
        if c.streak_bonus {
            if s.streak_bonus || s.streak < STREAK_DAYS {
                return Err("the streak bonus is not claimable".into());
            }
            s.streak_bonus = true;
        }
        *self = s;
        Ok(())
    }

    /// The battle-pass XP of a claim (checked by [`State::claim`]): each quest's and the daily bonus's.
    fn xp_of(&self, c: &QuestClaim) -> u32 {
        let of = |defs: &mut dyn Iterator<Item = &Def>, ids: &[String]| -> u32 {
            defs.filter(|d| ids.iter().any(|i| i == d.id))
                .map(|d| d.xp)
                .sum()
        };
        of(&mut daily_defs(self.day), &c.daily)
            + of(&mut SEASONAL.iter(), &c.seasonal)
            + if c.daily_bonus { DAILY_BONUS_XP } else { 0 }
    }

    fn view(&self, now: u64) -> Quests {
        let list = |defs: &mut dyn Iterator<Item = &Def>, p: &Progress| {
            defs.map(|d| {
                let (points, claimed) = p.get(d.id).copied().unwrap_or_default();
                Quest {
                    id: d.id.into(),
                    kind: d.kind,
                    mode: d.mode.map(Into::into),
                    points_to_complete: d.target,
                    points,
                    claimed,
                    xp: d.xp,
                }
            })
            .collect()
        };
        Quests {
            daily: list(&mut daily_defs(self.day), &self.daily),
            seasonal: list(&mut SEASONAL.iter(), &self.seasonal),
            daily_bonus_claimed: self.daily_bonus,
            daily_bonus_xp: DAILY_BONUS_XP,
            streak: self.streak,
            streak_days: STREAK_DAYS,
            streak_bonus_claimed: self.streak_bonus,
            now,
            daily_reset: (self.day + 1) * DAY,
            seasonal_reset: first_of_month(self.month + 1) * DAY,
        }
    }
}

/// Adds `n` points to `d` (capped, not after a claim); whether that finished it.
fn add(p: &mut Progress, d: &Def, n: u32) -> bool {
    let e = p.entry(d.id.to_owned()).or_default();
    let before = e.0;
    if !e.1 {
        e.0 = (e.0 + n).min(d.target);
    }
    before < d.target && e.0 >= d.target
}

fn take(p: &mut Progress, defs: &[&Def], id: &str) -> Result<(), String> {
    let d = defs
        .iter()
        .find(|d| d.id == id)
        .ok_or_else(|| format!("quest {id:?} is not active"))?;
    match p.get_mut(id) {
        Some(e) if e.0 >= d.target && !e.1 => {
            e.1 = true;
            Ok(())
        }
        _ => Err(format!("quest {id:?} is not claimable")),
    }
}

/// `year * 12 + month - 1` of a day since 1970-01-01 (Howard Hinnant's `civil_from_days`).
pub(crate) fn month_of(day: u64) -> i64 {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    y * 12 + m - 1
}

/// The day (since 1970-01-01) a month (as [`month_of`]) starts (`days_from_civil`).
pub(crate) fn first_of_month(month: i64) -> u64 {
    let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as u64
}

fn load(tx: &Transaction, account: u64) -> rusqlite::Result<State> {
    let text: Option<String> = tx
        .query_row(
            "SELECT state FROM quests WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

fn save(tx: &Transaction, account: u64, s: &State) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO quests (account, state) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET state = excluded.state",
        params![account, serde_json::to_string(s).expect("serializes")],
    )
    .map(drop)
}

/// Answers the requests that are this feature's (`None`: not ours): `GET /me/quests`, `POST /me/quests/claim`.
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    let claim = match (req.method, req.path) {
        ("GET", "/me/quests") => None,
        ("POST", "/me/quests/claim") => match parse::<QuestClaim>(req.body) {
            Ok(c) => Some(c),
            Err(e) => return Some(e),
        },
        _ => return None,
    };
    Some(answer(b, me.id, claim.as_ref(), db::now()))
}

fn answer(b: &Backend, account: u64, claim: Option<&QuestClaim>, now: u64) -> Reply {
    let mut db = b.db();
    let r = (|| -> Result<Quests, Reply> {
        let tx = db.transaction().map_err(|e| error(500, &e.to_string()))?;
        let mut s = load(&tx, account).map_err(|e| error(500, &e.to_string()))?;
        s.roll(now);
        if let Some(c) = claim {
            s.claim(c).map_err(|e| error(409, &e))?;
            // `RewardType.BPExp`: the claimed quests' XP into the battle pass.
            let xp = Reward::new(RewardType::BPExp, s.xp_of(c));
            wallet::grant(&tx, account, &[xp]).map_err(|e| error(500, &e.to_string()))?;
        }
        save(&tx, account, &s).map_err(|e| error(500, &e.to_string()))?;
        tx.commit().map_err(|e| error(500, &e.to_string()))?;
        Ok(s.view(now))
    })();
    r.map_or_else(|e| e, |q| json(200, &q))
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
/// The original's `ModeInfo.ShouldUpdateChallenges` also counted online Zombies and Race matches; `record` only
/// calls this for modes that count for stats.
pub fn on_result(tx: &Transaction, mode: &ModeInfo, r: &PlayerResult) -> rusqlite::Result<()> {
    let mut s = load(tx, r.account)?;
    s.roll(db::now());
    s.progress(mode, r);
    save(tx, r.account, &s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{call, data, dev, guest};

    fn result(account: u64, result: MatchResult, kills: u32, left: bool) -> PlayerResult {
        PlayerResult {
            account,
            result,
            kills,
            deaths: 0,
            placement: 1,
            places: 2,
            team_kills: 0,
            left,
            timed_out: false,
            champion: String::new(),
        }
    }

    #[test]
    fn months_and_days() {
        // 2026-12-09 is day 20_796; December 2026; January 2027 starts on day 20_819.
        let day = 20_796;
        assert_eq!(month_of(day), 2026 * 12 + 11);
        assert_eq!(first_of_month(month_of(day)), 20_788);
        assert_eq!(first_of_month(month_of(day) + 1), 20_819);
        assert_eq!(month_of(0), 1970 * 12);
        assert_eq!(first_of_month(1970 * 12), 0);
        let mut s = State::default();
        s.roll(day * DAY + 5);
        let v = s.view(day * DAY + 5);
        assert_eq!(
            (v.daily_reset, v.seasonal_reset),
            ((day + 1) * DAY, 20_819 * DAY)
        );
        assert_eq!(v.daily.len(), DAILY_COUNT);
        assert_eq!(v.seasonal.len(), SEASONAL.len());
        // Every day has its own three; the list comes round again after a week.
        let ids = |d| daily_defs(d).map(|d| d.id).collect::<Vec<_>>();
        assert_ne!(ids(day), ids(day + 1));
        assert_eq!(ids(day), ids(day + DAILY.len() as u64));
    }

    #[test]
    fn mode_conditions_follow_the_challenge_ids() {
        let d = data();
        let m = |n| d.modes.mode(n).unwrap();
        assert!(mode_met(m("BoxFight_1v1"), "BoxFight_1v1"));
        assert!(!mode_met(m("BoxFight_Big"), "BoxFight_1v1"));
        // `1v1_Clash_Box` has the challenge id `1v1_Clash`; `GrandBattleRoyale` has `BattleRoyale`.
        assert!(mode_met(m("1v1_Clash_Box"), "1v1_Clash"));
        assert!(mode_met(m("GrandBattleRoyale"), "BattleRoyale"));
        assert!(!mode_met(m("BattleRoyale"), "1v1_Clash"));
    }

    #[test]
    fn progress_counts_wins_matches_and_kills_and_claims_only_what_is_done() {
        let d = data();
        let mode = d.modes.mode("BoxFight_1v1").unwrap();
        let now = 20_796 * DAY;
        let mut s = State::default();
        s.roll(now);
        for _ in 0..3 {
            s.progress(mode, &result(1, MatchResult::Win, 7, false));
        }
        // A leaver lost and did not play the match to its end; their kills count.
        s.progress(mode, &result(1, MatchResult::Loss, 1, true));
        let v = s.view(now);
        let seasonal = |id: &str| v.seasonal.iter().find(|q| q.id == id).unwrap();
        assert_eq!(seasonal("102").points, 3, "wins");
        assert_eq!(seasonal("104").points, 3, "matches played");
        assert_eq!(seasonal("103").points, 22, "eliminations");
        assert_eq!(seasonal("105").points, 0, "not a Clash mode");
        assert_eq!(seasonal("101").points, 3, "every daily of the day finished");
        assert!(v.daily.iter().all(|q| q.claimable()), "{:?}", v.daily);
        // Kills over the target are capped.
        assert!(v.daily.iter().all(|q| q.points <= q.points_to_complete));
        // Not finished, unknown, not today's: refused, and nothing changes.
        let before = s.clone();
        let no = |s: &mut State, c: QuestClaim| assert!(s.claim(&c).is_err(), "{c:?}");
        no(
            &mut s,
            QuestClaim {
                seasonal: vec!["102".into()],
                ..Default::default()
            },
        );
        no(
            &mut s,
            QuestClaim {
                daily: vec!["999".into()],
                ..Default::default()
            },
        );
        no(
            &mut s,
            QuestClaim {
                daily_bonus: true,
                ..Default::default()
            },
        );
        no(
            &mut s,
            QuestClaim {
                streak_bonus: true,
                ..Default::default()
            },
        );
        assert_eq!(s, before);
        // The dailies, then the bonus they unlock (in one claim); not twice.
        let all = QuestClaim {
            daily: v.daily.iter().map(|q| q.id.clone()).collect(),
            daily_bonus: true,
            ..Default::default()
        };
        s.claim(&all).unwrap();
        no(&mut s, all);
        let v = s.view(now);
        assert!(v.daily.iter().all(|q| q.claimed) && v.daily_bonus_claimed);
        assert_eq!(v.streak, 1);
        // A claimed quest gets no more points.
        s.progress(mode, &result(1, MatchResult::Win, 7, false));
        assert_eq!(
            s.daily,
            before
                .daily
                .iter()
                .map(|(k, v)| (k.clone(), (v.0, true)))
                .collect()
        );
    }

    #[test]
    fn days_reset_the_dailies_and_the_streak_needs_days_in_a_row() {
        let d = data();
        let mode = d.modes.mode("BoxFight_1v1").unwrap();
        let mut s = State::default();
        let mut day = 20_796;
        let finish_day = |s: &mut State, day: u64| {
            s.roll(day * DAY + 100);
            for _ in 0..5 {
                s.progress(mode, &result(1, MatchResult::Win, 15, false));
            }
            let ids = daily_defs(day).map(|d| d.id.to_owned()).collect();
            s.claim(&QuestClaim {
                daily: ids,
                daily_bonus: true,
                ..Default::default()
            })
            .unwrap();
        };
        for _ in 0..STREAK_DAYS {
            finish_day(&mut s, day);
            day += 1;
        }
        assert_eq!(s.streak, STREAK_DAYS);
        s.claim(&QuestClaim {
            streak_bonus: true,
            ..Default::default()
        })
        .unwrap();
        // The next day starts a new streak; a missed day ends one.
        finish_day(&mut s, day);
        assert_eq!((s.streak, s.streak_bonus), (1, false));
        finish_day(&mut s, day + 2);
        assert_eq!(s.streak, 1);
        // A new day: new dailies with no progress, the bonus claimable again later.
        s.roll((day + 3) * DAY);
        let v = s.view((day + 3) * DAY);
        assert!(v.daily.iter().all(|q| q.points == 0 && !q.claimed) && !v.daily_bonus_claimed);
        // A new month clears the seasonal quests.
        assert!(s.seasonal.values().any(|p| p.0 > 0));
        s.roll(first_of_month(s.month + 1) * DAY);
        assert!(s.seasonal.is_empty());
    }

    #[test]
    fn the_api_shows_progress_from_the_game_server_and_refuses_early_claims() {
        let b = dev("quests");
        let t = guest(&b);
        let (s, v) = call(&b, &t, "GET", "/me/quests", "");
        assert_eq!(s, 200, "{v}");
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let q: Quests = serde_json::from_value(v).unwrap();
        assert!(q.seasonal.iter().all(|q| q.points == 0));
        // A client cannot claim what is not done, nor send progress.
        let (s, _) = call(
            &b,
            &t,
            "POST",
            "/me/quests/claim",
            r#"{"seasonal":["104"]}"#,
        );
        assert_eq!(s, 409);
        assert_eq!(
            call(&b, &t, "PUT", "/me/quests", r#"{"seasonal":[]}"#).0,
            404
        );
        assert_eq!(call(&b, "", "GET", "/me/quests", "").0, 401);
        // The game server's results do count, for modes that count.
        let d = data();
        b.record(
            d.modes.mode("1v1").unwrap(),
            &[result(id, MatchResult::Win, 3, false)],
        )
        .unwrap();
        let won = result(id, MatchResult::Win, 3, false);
        b.record(d.modes.mode("BoxFight_1v1").unwrap(), &[won])
            .unwrap();
        let q: Quests = serde_json::from_value(call(&b, &t, "GET", "/me/quests", "").1).unwrap();
        let points = |id: &str| q.seasonal.iter().find(|q| q.id == id).unwrap().points;
        assert_eq!((points("102"), points("103"), points("104")), (1, 3, 1));
        // A finished daily can be claimed.
        if let Some(done) = q.daily.iter().find(|q| q.claimable()) {
            let body = format!(r#"{{"daily":["{}"]}}"#, done.id);
            let (s, v) = call(&b, &t, "POST", "/me/quests/claim", &body);
            assert_eq!(s, 200, "{v}");
            assert_eq!(call(&b, &t, "POST", "/me/quests/claim", &body).0, 409);
        }
    }
}
