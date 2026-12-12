//! Daily spins (Task 17, Part B2, `docs/port/backend.md` §11): `DailySpins`, the original's schedule and wheel,
//! paying earned rewards through `wallet::grant`; spins are counted in the wallet (`Wallet::spins`).
//!
//! `GET /me/spins` is `dailySpins/getDailySpinData`; `POST /me/spins/spin` is `dailySpins/consumeSpin` while a free
//! spin is left, then `lootBox/claimSpins` for the earned ones. The server alone picks where the wheel stops: a
//! SplitMix64 of the account, its spin count and the clock, never anything a client sends.
use crate::{db, error, json, wallet, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_protocol::api::spins::{max_daily_spins, pick, wheel, Daily, SpinResult, Spins};

/// This feature's tables (names `0701_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0701_spins",
    "CREATE TABLE spins (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- api::spins::Daily as JSON (DailySpinUserData); written by the server only.
        state   TEXT NOT NULL
    );",
)];

fn load(tx: &Transaction, account: u64) -> rusqlite::Result<Daily> {
    let text: Option<String> = tx
        .query_row(
            "SELECT state FROM spins WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

fn save(tx: &Transaction, account: u64, d: &Daily) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO spins (account, state) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET state = excluded.state",
        params![account, serde_json::to_string(d).expect("serializes")],
    )
    .map(drop)
}

/// SplitMix64 (Steele, Lea, Flood 2014).
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn view(tx: &Transaction, account: u64, d: &Daily, now: u64) -> rusqlite::Result<Spins> {
    Ok(Spins {
        free_left: d.left,
        free_max: max_daily_spins(),
        earned: wallet::load(tx, account)?.spins,
        now,
        next_free: d.next(),
        wheel: wheel(),
    })
}

/// One spin: a free one if left (`FreeSpinsHandler`), else an earned one (`InventorySpinsClaimer`); the reward
/// paid. `Ok(None)`: no spin to make.
fn spin(tx: &Transaction, account: u64, now: u64) -> rusqlite::Result<Option<SpinResult>> {
    let mut d = load(tx, account)?;
    d.refresh(now);
    if d.left > 0 {
        d.left -= 1;
        d.last_used = Some(now);
    } else {
        let mut w = wallet::load(tx, account)?;
        if w.spins == 0 {
            return Ok(None);
        }
        w.spins -= 1;
        wallet::save(tx, account, &w)?;
    }
    let seed = mix(account ^ mix(d.count ^ mix(now)));
    d.count += 1;
    let (slice, reward) = pick(&wheel(), seed, mix(seed));
    wallet::grant(tx, account, std::slice::from_ref(&reward))?;
    save(tx, account, &d)?;
    Ok(Some(SpinResult {
        slice,
        reward,
        spins: view(tx, account, &d, now)?,
    }))
}

/// Answers the requests that are this feature's (`None`: not ours): `GET /me/spins`, `POST /me/spins/spin`.
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    let spinning = match (req.method, req.path) {
        ("GET", "/me/spins") => false,
        ("POST", "/me/spins/spin") => true,
        (_, "/me/spins" | "/me/spins/spin") => return Some(error(405, "spins are the server's")),
        _ => return None,
    };
    Some(answer(b, me.id, spinning, db::now()))
}

fn answer(b: &Backend, account: u64, spinning: bool, now: u64) -> Reply {
    let mut db = b.db();
    let r = (|| -> rusqlite::Result<Result<Reply, Reply>> {
        let tx = db.transaction()?;
        let out = if spinning {
            match spin(&tx, account, now)? {
                Some(r) => Ok(json(200, &r)),
                None => Err(error(409, "no spins left")),
            }
        } else {
            let mut d = load(&tx, account)?;
            d.refresh(now);
            save(&tx, account, &d)?;
            Ok(json(200, &view(&tx, account, &d, now)?))
        };
        if out.is_ok() {
            tx.commit()?;
        }
        Ok(out)
    })();
    match r {
        Ok(Ok(r) | Err(r)) => r,
        Err(e) => error(500, &e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{call, dev, guest};
    use rusty1v1_protocol::api::wallet::{Reward, RewardType, Wallet};

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_free_spin_a_day_then_earned_ones_paid_into_the_wallet() {
        let b = dev("spins");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let mut db = b.db();
        let tx = db.transaction().unwrap();
        let day0 = 20_796 * 86_400;
        // The first spin is the free one; then none until 24 h later.
        let r = spin(&tx, id, day0).unwrap().unwrap();
        assert_eq!(
            (r.spins.free_left, r.spins.next_free),
            (0, Some(day0 + 86_400))
        );
        let mut paid = Wallet::default();
        paid.add(std::slice::from_ref(&r.reward));
        // (If the wheel paid a spin, it is set aside: no earned spins here.)
        let mut w = wallet::load(&tx, id).unwrap();
        w.spins = 0;
        wallet::save(&tx, id, &w).unwrap();
        assert!(spin(&tx, id, day0 + 86_399).unwrap().is_none());
        // Two earned spins (a battle-pass tier, a wheel slice) are used before the free one comes back.
        wallet::grant(&tx, id, &[Reward::new(RewardType::Spin, 2)]).unwrap();
        let spins_before = wallet::load(&tx, id).unwrap().spins;
        let r2 = spin(&tx, id, day0 + 10).unwrap().unwrap();
        paid.add(std::slice::from_ref(&r2.reward));
        // One earned spin used, plus one if the wheel paid a spin.
        let again = u64::from(r2.reward.kind == RewardType::Spin);
        assert_eq!(r2.spins.earned, spins_before - 1 + again);
        let r3 = spin(&tx, id, day0 + 86_400).unwrap().unwrap();
        assert_eq!(r3.spins.free_left, 0, "the free one, back after a day");
        paid.add(std::slice::from_ref(&r3.reward));
        // The wallet holds what the wheel paid (and the spins granted, minus the earned one used).
        let w = wallet::load(&tx, id).unwrap();
        assert_eq!((w.coins, w.tokens), (paid.coins, paid.tokens));
        assert_eq!(w.shards, paid.shards);
        // The seed moves with the spin count.
        assert_eq!(load(&tx, id).unwrap().count, 3);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_api_spins_for_the_server_only() {
        let b = dev("spins_api");
        let t = guest(&b);
        let (s, v) = call(&b, &t, "GET", "/me/spins", "");
        assert_eq!(s, 200, "{v}");
        let sp: Spins = serde_json::from_value(v).unwrap();
        assert_eq!((sp.free_left, sp.earned, sp.available()), (1, 0, 1));
        assert_eq!(sp.wheel.len(), 8);
        // A client cannot pick a result or write its spins: the body is ignored, the state is the server's.
        let (s, v) = call(&b, &t, "POST", "/me/spins/spin", r#"{"slice":2}"#);
        assert_eq!(s, 200, "{v}");
        let r: SpinResult = serde_json::from_value(v).unwrap();
        assert_eq!(r.spins.free_left, 0);
        assert_eq!(
            call(&b, &t, "PUT", "/me/spins", r#"{"free_left":9}"#).0,
            405
        );
        let left = r.spins.earned;
        for _ in 0..left {
            assert_eq!(call(&b, &t, "POST", "/me/spins/spin", "").0, 200);
        }
        // Every spin used (a wheel spin slice may have added some: spin until none are left).
        while call(&b, &t, "GET", "/me/spins", "").1["earned"] != 0 {
            assert_eq!(call(&b, &t, "POST", "/me/spins/spin", "").0, 200);
        }
        assert_eq!(call(&b, &t, "POST", "/me/spins/spin", "").0, 409);
        assert_eq!(call(&b, "", "GET", "/me/spins", "").0, 401);
    }
}
