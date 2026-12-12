//! The battle pass (Task 17, Part B2, `docs/port/backend.md` §11): `BattlePassManager`, its seasons and tiers,
//! battle-pass XP (`RewardType.BPExp`) and the free track's rewards, earned only (nothing premium is sold).
//!
//! XP comes from the game server's results (`on_result`, the original's `updateProgressAndStats` with
//! `ShouldUpdateBattlePass`) and from rewards (`add_xp`, through `wallet::grant`: the quests' XP); a client only
//! claims the tiers the server says it reached (`POST /me/battle-pass/claim`, `battlePass/claimReward`). Seasons are
//! calendar months, UTC (**inferred**, `FirebaseBattlePassData.start_date`/`end_date` were remote); a new season starts
//! at 0 XP and the last one's reached, unclaimed rewards are paid then (`BPEndOfSeasonManager.ClaimPreviousSeasonsRewards`).
use crate::quests::{first_of_month, month_of, DAY};
use crate::{db, error, json, parse, wallet, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::battle_pass::{
    free_rewards, match_xp, max_xp, tier_of, tier_xp, BattlePass, BattlePassClaim, Tier, TIERS,
};
use rusty1v1_protocol::api::PlayerResult;
use serde::{Deserialize, Serialize};

/// This feature's tables (names `0601_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0601_battle_pass",
    "CREATE TABLE battle_pass (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- battle_pass::State as JSON (BattlePassSeason); XP is written by the game server and rewards only.
        state   TEXT NOT NULL
    );",
)];

/// The player's `BattlePassSeason` of the current season, as stored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// The month (`year * 12 + month - 1`, `quests::month_of`); 0: never stored.
    season: i64,
    xp: u32,
    /// `ClaimedRewards`: the free track's tiers.
    claimed: Vec<usize>,
}

impl State {
    /// The tiers reached and not claimed (`EarnedRewards` minus `ClaimedRewards`).
    fn unclaimed(&self) -> Vec<usize> {
        (0..=tier_of(self.xp))
            .filter(|t| !self.claimed.contains(t))
            .collect()
    }

    /// `BattlepassItem.CanClaim` for every tier asked, checked here: reached, not claimed, asked once. All or
    /// nothing; the rewards to pay.
    fn claim(&mut self, c: &BattlePassClaim) -> Result<Vec<usize>, String> {
        let open = self.unclaimed();
        for (i, t) in c.tiers.iter().enumerate() {
            if !open.contains(t) || c.tiers[..i].contains(t) {
                return Err(format!("tier {t} is not claimable"));
            }
        }
        self.claimed.extend(&c.tiers);
        Ok(c.tiers.clone())
    }

    fn view(&self, now: u64) -> BattlePass {
        let (y, m) = (self.season.div_euclid(12), self.season.rem_euclid(12) + 1);
        let reached = tier_of(self.xp);
        BattlePass {
            season: format!("{y:04}-{m:02}"),
            now,
            ends: first_of_month(self.season + 1) * DAY,
            xp: self.xp,
            tiers: (0..TIERS)
                .map(|t| Tier {
                    xp: tier_xp(t),
                    rewards: free_rewards(t),
                    earned: t <= reached,
                    claimed: self.claimed.contains(&t),
                })
                .collect(),
        }
    }
}

fn load(tx: &Transaction, account: u64) -> rusqlite::Result<State> {
    let text: Option<String> = tx
        .query_row(
            "SELECT state FROM battle_pass WHERE account = ?1",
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
        "INSERT INTO battle_pass (account, state) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET state = excluded.state",
        params![account, serde_json::to_string(s).expect("serializes")],
    )
    .map(drop)
}

/// The player's state in this season: a new season pays what the last one left unclaimed and starts over.
fn current(tx: &Transaction, account: u64, now: u64) -> rusqlite::Result<State> {
    let mut s = load(tx, account)?;
    let season = month_of(now / DAY);
    if s.season != season {
        if s.season != 0 {
            let left: Vec<_> = s.unclaimed().into_iter().flat_map(free_rewards).collect();
            wallet::grant(tx, account, &left)?;
        }
        s = State {
            season,
            ..State::default()
        };
    }
    Ok(s)
}

/// Answers the requests that are this feature's (`None`: not ours): `GET /me/battle-pass`,
/// `POST /me/battle-pass/claim`.
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    let claim = match (req.method, req.path) {
        ("GET", "/me/battle-pass") => None,
        ("POST", "/me/battle-pass/claim") => match parse::<BattlePassClaim>(req.body) {
            Ok(c) if c.tiers.len() > TIERS => return Some(error(400, "too many tiers")),
            Ok(c) => Some(c),
            Err(e) => return Some(e),
        },
        (_, "/me/battle-pass" | "/me/battle-pass/claim") => {
            return Some(error(405, "the battle pass is written by the game server"))
        }
        _ => return None,
    };
    Some(answer(b, me.id, claim.as_ref(), db::now()))
}

fn answer(b: &Backend, account: u64, claim: Option<&BattlePassClaim>, now: u64) -> Reply {
    let mut db = b.db();
    let r = (|| -> Result<BattlePass, Reply> {
        let e500 = |e: rusqlite::Error| error(500, &e.to_string());
        let tx = db.transaction().map_err(e500)?;
        let mut s = current(&tx, account, now).map_err(e500)?;
        if let Some(c) = claim {
            let tiers = s.claim(c).map_err(|e| error(409, &e))?;
            let rewards: Vec<_> = tiers.into_iter().flat_map(free_rewards).collect();
            wallet::grant(&tx, account, &rewards).map_err(e500)?;
        }
        save(&tx, account, &s).map_err(e500)?;
        tx.commit().map_err(e500)?;
        Ok(s.view(now))
    })();
    r.map_or_else(|e| e, |v| json(200, &v))
}

/// `amount` battle-pass XP for `account`, from a reward (`wallet::grant`), in the caller's transaction
/// (`BattlePassManager.AddBattlePassXP`, clamped to the last tier's: `ClampUserXP`).
pub fn add_xp(tx: &Transaction, account: u64, amount: u32) -> rusqlite::Result<()> {
    add_xp_at(tx, account, amount, db::now())
}

fn add_xp_at(tx: &Transaction, account: u64, amount: u32, now: u64) -> rusqlite::Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let mut s = current(tx, account, now)?;
    s.xp = s.xp.saturating_add(amount).min(max_xp());
    save(tx, account, &s)
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`):
/// its XP (`api::battle_pass::match_xp`; the original's `ShouldUpdateBattlePass` is the FTUE lock, never on here).
pub fn on_result(tx: &Transaction, mode: &ModeInfo, r: &PlayerResult) -> rusqlite::Result<()> {
    add_xp(tx, r.account, match_xp(mode, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{call, data, dev, guest};
    use rusty1v1_protocol::api::MatchResult;

    fn won(account: u64) -> PlayerResult {
        PlayerResult {
            account,
            result: MatchResult::Win,
            kills: 1,
            deaths: 0,
            placement: 1,
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: "lol.1v1.champions.quick".into(),
        }
    }

    #[test]
    fn claims_only_reached_tiers_once_and_all_or_nothing() {
        let mut s = State {
            season: 2026 * 12 + 11,
            xp: 2500,
            claimed: vec![],
        };
        // 2500 XP: tiers 0, 1, 2 reached.
        assert_eq!(s.unclaimed(), [0, 1, 2]);
        let before = s.clone();
        for bad in [vec![3], vec![0, 3], vec![1, 1], vec![99]] {
            assert!(s.claim(&BattlePassClaim { tiers: bad }).is_err());
            assert_eq!(s, before, "nothing changes");
        }
        assert_eq!(
            s.claim(&BattlePassClaim { tiers: vec![2, 0] }),
            Ok(vec![2, 0])
        );
        assert!(
            s.claim(&BattlePassClaim { tiers: vec![0] }).is_err(),
            "once"
        );
        assert_eq!(s.unclaimed(), [1]);
        let v = s.view(0);
        assert_eq!(v.claimable(), 1);
        assert_eq!(v.tier(), 2);
        assert!(v.tiers[0].claimed && v.tiers[1].claimable() && !v.tiers[3].earned);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_new_season_pays_what_was_left_and_starts_over() {
        let b = dev("bp_seasons");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        // 2026-12-09 and 2027-01-02 (day 20_820).
        let (dec, jan) = (20_796 * DAY, 20_820 * DAY);
        let mut db = b.db();
        let tx = db.transaction().unwrap();
        // 1500 XP in December: tiers 0 (a spin) and 1 (150 coins) reached; then past the end, clamped.
        add_xp_at(&tx, id, 1500, dec).unwrap();
        assert_eq!(current(&tx, id, dec).unwrap().xp, 1500);
        add_xp_at(&tx, id, 1_000_000, dec).unwrap();
        assert_eq!(current(&tx, id, dec).unwrap().xp, max_xp());
        let mut s = current(&tx, id, dec).unwrap();
        s.xp = 1500;
        s.claimed = vec![0];
        save(&tx, id, &s).unwrap();
        // January: tier 1's 150 coins paid, 0 XP, nothing claimed.
        let s = current(&tx, id, jan).unwrap();
        assert_eq!((s.season, s.xp, s.claimed.len()), (2027 * 12, 0, 0));
        assert_eq!(wallet::load(&tx, id).unwrap().coins, 150);
        assert_eq!(s.view(jan).season, "2027-01");
        assert_eq!(s.view(jan).ends, 20_850 * DAY, "February 1st");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn xp_from_the_game_server_and_quests_and_claims_pay_into_the_wallet() {
        let b = dev("battle_pass");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let (s, v) = call(&b, &t, "GET", "/me/battle-pass", "");
        assert_eq!(s, 200, "{v}");
        let bp: BattlePass = serde_json::from_value(v).unwrap();
        assert_eq!((bp.xp, bp.tiers.len(), bp.claimable()), (0, TIERS, 1));
        // A client cannot write XP or claim what it has not reached.
        let fake = r#"{"xp":30000}"#;
        assert_eq!(call(&b, &t, "PUT", "/me/battle-pass", fake).0, 405);
        assert_eq!(call(&b, &t, "POST", "/me/battle-pass", fake).0, 405);
        let claim = |tiers: &str| call(&b, &t, "POST", "/me/battle-pass/claim", tiers);
        assert_eq!(claim(r#"{"tiers":[1]}"#).0, 409);
        assert_eq!(
            claim(r#"{"tiers":[0],"premium":true}"#).0,
            200,
            "extra fields ignored"
        );
        assert_eq!(claim(r#"{"tiers":[0]}"#).0, 409, "once");
        assert_eq!(claim("{").0, 400);
        let many = format!(r#"{{"tiers":{:?}}}"#, vec![0; 40]);
        assert_eq!(claim(&many).0, 400);
        assert_eq!(call(&b, "", "GET", "/me/battle-pass", "").0, 401);
        // Tier 0 paid a spin.
        assert_eq!(call(&b, &t, "GET", "/me/wallet", "").1["spins"], 1);

        // The game server: 7 Showdown wins at 150 XP = 1050 XP → tier 1. A mode that does not count: nothing.
        let d = data();
        let showdown = d.modes.mode("Showdown").unwrap();
        b.record(showdown, &vec![won(id); 7]).unwrap();
        b.record(d.modes.mode("Showdown_Custom").unwrap(), &[won(id)])
            .unwrap();
        let bp: BattlePass =
            serde_json::from_value(call(&b, &t, "GET", "/me/battle-pass", "").1).unwrap();
        assert_eq!((bp.xp, bp.tier(), bp.claimable()), (1050, 1, 1));
        // Quests pay their XP: the 7 wins finished today's dailies of the kinds a win shows; claim what is done.
        let q = call(&b, &t, "GET", "/me/quests", "").1;
        let done: Vec<_> = q["daily"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|q| q["points"] == q["points_to_complete"])
            .map(|q| {
                (
                    q["id"].as_str().unwrap().to_owned(),
                    q["xp"].as_u64().unwrap(),
                )
            })
            .collect();
        let ids: Vec<_> = done.iter().map(|d| d.0.clone()).collect();
        let body = serde_json::json!({ "daily": ids }).to_string();
        assert_eq!(call(&b, &t, "POST", "/me/quests/claim", &body).0, 200);
        let xp: u64 = done.iter().map(|d| d.1).sum();
        let bp: BattlePass =
            serde_json::from_value(call(&b, &t, "GET", "/me/battle-pass", "").1).unwrap();
        assert_eq!(u64::from(bp.xp), 1050 + xp);
        // Tier 1: 150 coins (the wins' coins wait in their loot boxes, `crate::boxes`).
        let (s, v) = claim(r#"{"tiers":[1]}"#);
        assert_eq!(s, 200, "{v}");
        assert!(v["tiers"][1]["claimed"].as_bool().unwrap());
        assert_eq!(call(&b, &t, "GET", "/me/wallet", "").1["coins"], 150);
    }
}
