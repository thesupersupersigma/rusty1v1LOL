//! Progression events (Task 17, Part B3, `docs/port/backend.md` §12): `ProgressionEventsManager`, event XP
//! (`RewardType.EventXP`) and tiers, as far as the original's data allows.
//!
//! The event is `api::events::current` (one each week, **(inferred)**: the original's were remote config). The
//! original's client counted XP and reported it (`progressionEvents/updateProgress`); here the game server counts it
//! from each counted match (`on_result`, `api::events::match_xp`) and rewards add to it (`add_xp`). A client may only
//! claim a tier the server says is reached and not claimed (`progressionEvents/claimTier`), paid by `wallet::grant`.
use crate::{db, error, json, parse, wallet, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::events::{current, match_xp, Event, EventClaim};
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables (names `0801_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0801_events",
    "CREATE TABLE events (
        account    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        -- `UserProgressionEvents.Events[event].Occurences[occurrence]`: XP and the claimed tiers (a JSON list of
        -- indices); written by the game server and by claims of reached tiers only.
        event      TEXT NOT NULL,
        occurrence TEXT NOT NULL,
        xp         INTEGER NOT NULL DEFAULT 0,
        claimed    TEXT NOT NULL DEFAULT '[]',
        PRIMARY KEY (account, event, occurrence)
    );",
)];

/// The event at `now` with `account`'s progress in it.
fn load(tx: &Transaction, account: u64, now: u64) -> rusqlite::Result<Event> {
    let mut e = current(now);
    let row: Option<(u32, String)> = tx
        .query_row(
            "SELECT xp, claimed FROM events WHERE account = ?1 AND event = ?2 AND occurrence = ?3",
            params![account, e.id, e.occurrence],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((xp, claimed)) = row {
        e.xp = xp;
        e.claimed = serde_json::from_str(&claimed).unwrap_or_default();
    }
    Ok(e)
}

fn save(tx: &Transaction, account: u64, e: &Event) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO events (account, event, occurrence, xp, claimed) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (account, event, occurrence) DO UPDATE SET xp = excluded.xp, claimed = excluded.claimed",
        params![
            account,
            e.id,
            e.occurrence,
            e.xp,
            serde_json::to_string(&e.claimed).expect("serializes")
        ],
    )
    .map(drop)
}

/// `amount` event XP, capped at the last tier (**(inferred)**, `OnPurchasedEventXP`'s `Math.Min(xp, MaxXP)`).
fn gain(tx: &Transaction, account: u64, amount: u32, now: u64) -> rusqlite::Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let mut e = load(tx, account, now)?;
    e.xp = e.xp.saturating_add(amount).min(e.max_xp());
    save(tx, account, &e)
}

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    match (req.method, req.path) {
        ("GET", "/me/events") => Some(answer(b, me.id, None)),
        (_, "/me/events") => Some(error(405, "event progress is written by the game server")),
        ("POST", "/me/events/claim") => Some(match parse::<EventClaim>(req.body) {
            Ok(c) => answer(b, me.id, Some(c)),
            Err(e) => e,
        }),
        _ => None,
    }
}

/// The player's event, after `claim` if one is asked for: `409` unless its tier is reached and not claimed in the
/// running occurrence (`ProgressionEventScreen.OnTierClaimed`); the tier's rewards are paid in the same transaction.
fn answer(b: &Backend, account: u64, claim: Option<EventClaim>) -> Reply {
    let now = db::now();
    let mut db = b.db();
    let r = (|| -> rusqlite::Result<Result<Event, Reply>> {
        let tx = db.transaction()?;
        let mut e = load(&tx, account, now)?;
        if let Some(c) = claim {
            if c.occurrence != e.occurrence || !e.claimable(c.tier) {
                return Ok(Err(error(409, "that tier is not claimable")));
            }
            e.claimed.push(c.tier);
            save(&tx, account, &e)?;
            wallet::grant(&tx, account, &e.tiers[c.tier].rewards)?;
        }
        tx.commit()?;
        Ok(Ok(e))
    })();
    match r {
        Ok(Ok(e)) => json(200, &e),
        Ok(Err(reply)) => reply,
        Err(e) => error(500, &e.to_string()),
    }
}

/// `amount` event XP for `account`, from a reward (`wallet::grant`), in the caller's transaction.
pub fn add_xp(tx: &Transaction, account: u64, amount: u32) -> rusqlite::Result<()> {
    gain(tx, account, amount, db::now())
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(tx: &Transaction, mode: &ModeInfo, r: &PlayerResult) -> rusqlite::Result<()> {
    let now = db::now();
    let e = load(tx, r.account, now)?;
    gain(tx, r.account, match_xp(&e, mode, r), now)
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, data, dev, guest};
    use rusty1v1_protocol::api::events::{current, Event, CHAMPIONS};
    use rusty1v1_protocol::api::{MatchResult, PlayerResult};

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_weekly_champions_are_the_datas() {
        let d = data();
        assert_eq!(CHAMPIONS.len(), d.abilities.champions.len());
        for (id, name) in CHAMPIONS {
            let c = d.abilities.champion(id).map(|c| c.1.asset.as_str());
            assert_eq!(c, Some(*name), "{id}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn matches_earn_xp_and_only_reached_tiers_are_claimed_once() {
        let b = dev("events");
        let t = guest(&b);
        let get = |t: &str| -> Event {
            let (s, v) = call(&b, t, "GET", "/me/events", "");
            assert_eq!(s, 200, "{v}");
            serde_json::from_value(v).unwrap()
        };
        let e = get(&t);
        assert_eq!((e.xp, e.claimed.len()), (0, 0));
        assert_eq!(e.occurrence, current(crate::db::now()).occurrence);
        let claim = |tier: usize, occ: &str| {
            let body = format!(r#"{{"occurrence":"{occ}","tier":{tier}}}"#);
            call(&b, &t, "POST", "/me/events/claim", &body)
        };
        // Nothing reached: no claim; a client cannot write its XP.
        assert_eq!(claim(0, &e.occurrence).0, 409);
        assert_eq!(call(&b, &t, "PUT", "/me/events", r#"{"xp":1500}"#).0, 405);
        assert_eq!(call(&b, &t, "POST", "/me/events/claim", "{").0, 400);
        assert_eq!(get(&t).xp, 0);

        // The game server: a 1v1_Competitive win with 2 kills as another champion: 10 + 20 + 2 × 5 = 40.
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let mode = data().modes.mode("1v1_Competitive").unwrap().clone();
        let mut r = PlayerResult {
            account: id,
            result: MatchResult::Win,
            kills: 2,
            deaths: 0,
            placement: 1,
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: "nobody".into(),
        };
        b.record(&mode, std::slice::from_ref(&r)).unwrap();
        assert_eq!(get(&t).xp, 40);
        assert_eq!(claim(0, &e.occurrence).0, 409, "40 < 50");
        // A loss with the week's champion, no kills: 10 + 15 = 25 → 65, tier 1 (50) reached.
        r.result = MatchResult::Loss;
        r.kills = 0;
        r.champion = e.actions[3].conditions[0].value.clone();
        b.record(&mode, &[r.clone()]).unwrap();
        let before = call(&b, &t, "GET", "/me/wallet", "").1["coins"]
            .as_u64()
            .unwrap();
        assert_eq!(claim(1, &e.occurrence).0, 409, "tier 2 needs 125");
        assert_eq!(claim(0, "week-1").0, 409, "not the running occurrence");
        let (s, v) = claim(0, &e.occurrence);
        assert_eq!(s, 200, "{v}");
        let after: Event = serde_json::from_value(v).unwrap();
        assert_eq!((after.xp, after.claimed.clone()), (65, vec![0]));
        // Paid once: tier 1 is 100 coins.
        let coins = call(&b, &t, "GET", "/me/wallet", "").1["coins"]
            .as_u64()
            .unwrap();
        assert_eq!(coins, before + 100);
        assert_eq!(claim(0, &e.occurrence).0, 409, "claimed already");
        let coins2 = call(&b, &t, "GET", "/me/wallet", "").1["coins"]
            .as_u64()
            .unwrap();
        assert_eq!(coins2, coins);
        // A mode that does not count earns nothing (`Backend::record` skips it).
        let custom = data().modes.mode("1v1").unwrap().clone();
        b.record(&custom, &[r]).unwrap();
        assert_eq!(get(&t).xp, 65);
        assert_eq!(call(&b, "", "GET", "/me/events", "").0, 401);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn reward_xp_is_capped_at_the_last_tier() {
        let b = dev("events-cap");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let mut db = b.db();
        let tx = db.transaction().unwrap();
        super::add_xp(&tx, id, 1000).unwrap();
        super::add_xp(&tx, id, 1000).unwrap();
        tx.commit().unwrap();
        drop(db);
        let (_, v) = call(&b, &t, "GET", "/me/events", "");
        // 1000 + 1000 = 2000, capped at the last tier's 1500.
        assert_eq!(v["xp"], 1500);
    }
}
