//! End-of-match loot boxes (Task 18, `docs/port/backend.md` §10.1): rules in `rusty1v1_protocol::api::boxes`. The game
//! server puts the box in a slot ([`on_result`], `lootBox/earnEndOfMatchRewards`); the player starts its timer
//! (`POST /me/boxes/unlock`, `lootBox/unlockLootBox`) and opens it when ready (`POST /me/boxes/open`,
//! `lootBox/openGachaLootBox`), which pays what the server put in it through `wallet::grant`. A client only names a
//! slot; what a box holds and when it is ready are the server's.
use crate::{db, error, json, parse, wallet, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_protocol::api::boxes::{Inventory, Opened, SlotRequest};
use rusty1v1_protocol::api::progression::{rank_at, table};
use rusty1v1_protocol::api::wallet::Reward;
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "1001_boxes",
    "CREATE TABLE boxes (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- api::boxes::Inventory as JSON; written by the server only.
        state   TEXT NOT NULL
    );",
)];

fn load(tx: &Transaction, account: u64) -> rusqlite::Result<Inventory> {
    let text: Option<String> = tx
        .query_row(
            "SELECT state FROM boxes WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    let mut inv: Inventory = text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    inv.normalize();
    Ok(inv)
}

fn save(tx: &Transaction, account: u64, inv: &Inventory) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO boxes (account, state) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET state = excluded.state",
        params![account, serde_json::to_string(inv).expect("serializes")],
    )
    .map(drop)
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`,
/// after the rank road's update): `rewards` (`api::wallet::match_rewards`) go into a box in the first empty slot, at
/// the player's rank; with every slot full there is no box. Returns whether a box was given.
pub fn on_result(
    tx: &Transaction,
    r: &PlayerResult,
    rewards: Vec<Reward>,
) -> rusqlite::Result<bool> {
    let level = rank_at(table(), crate::progression::load(tx, r.account)?.trophies) as u32;
    let mut inv = load(tx, r.account)?;
    let given = inv.earn(rewards, level).is_some();
    if given {
        save(tx, r.account, &inv)?;
    }
    Ok(given)
}

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    let action = match (req.method, req.path) {
        ("GET", "/me/boxes") => None,
        ("POST", "/me/boxes/unlock") => Some(false),
        ("POST", "/me/boxes/open") => Some(true),
        (_, "/me/boxes" | "/me/boxes/unlock" | "/me/boxes/open") => {
            return Some(error(405, "boxes are the server's"))
        }
        _ => return None,
    };
    let slot = match action.map(|_| parse::<SlotRequest>(req.body)).transpose() {
        Ok(s) => s.map(|s| s.slot),
        Err(e) => return Some(e),
    };
    Some(answer(b, me.id, action.zip(slot), db::now()))
}

/// `act`: `None` reads; `Some((open, slot))` unlocks or opens that slot.
fn answer(b: &Backend, account: u64, act: Option<(bool, usize)>, now: u64) -> Reply {
    let mut db = b.db();
    let r = (|| -> rusqlite::Result<Reply> {
        let tx = db.transaction()?;
        let mut inv = load(&tx, account)?;
        let reply = match act {
            None => json(200, &inv.view(now)),
            Some((false, slot)) => match inv.unlock(slot, now) {
                Ok(()) => {
                    save(&tx, account, &inv)?;
                    json(200, &inv.view(now))
                }
                Err(why) => return Ok(error(409, why)),
            },
            Some((true, slot)) => match inv.open(slot, now) {
                Ok(b) => {
                    save(&tx, account, &inv)?;
                    wallet::grant(&tx, account, &b.rewards)?;
                    json(
                        200,
                        &Opened {
                            rewards: b.rewards,
                            level: b.level,
                            boxes: inv.view(now),
                        },
                    )
                }
                Err(why) => return Ok(error(409, why)),
            },
        };
        tx.commit()?;
        Ok(reply)
    })();
    r.unwrap_or_else(|e| error(500, &e.to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::{call, dev, guest};
    use rusty1v1_protocol::api::boxes::{BoxState, Boxes, SLOTS, UNLOCK_SECS};
    use rusty1v1_protocol::api::wallet::RewardType;
    use rusty1v1_protocol::api::MatchResult;

    fn result(account: u64, result: MatchResult) -> PlayerResult {
        PlayerResult {
            account,
            result,
            kills: 0,
            deaths: 0,
            placement: 1,
            places: 10,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: "lol.1v1.champions.quick".into(),
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_match_gives_a_box_the_player_unlocks_then_opens() {
        let b = dev("boxes");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let (s, v) = call(&b, &t, "GET", "/me/boxes", "");
        assert_eq!(s, 200, "{v}");
        let empty: Boxes = serde_json::from_value(v).unwrap();
        assert_eq!(empty.slots, vec![None; SLOTS]);
        // Four Showdown wins through the game server's record: three boxes, the fourth finds every slot full.
        let showdown = b.data.modes.mode("Showdown").unwrap().clone();
        for _ in 0..4 {
            b.record(&showdown, &[result(id, MatchResult::Win)])
                .unwrap();
        }
        let v: Boxes = serde_json::from_value(call(&b, &t, "GET", "/me/boxes", "").1).unwrap();
        assert!(v
            .slots
            .iter()
            .all(|s| s.as_ref().is_some_and(|b| b.state == BoxState::Locked)));
        // Nothing was paid yet: the wallet is untouched until a box is opened.
        assert_eq!(call(&b, &t, "GET", "/me/wallet", "").1["coins"], 0);
        // A client names a slot only; it cannot open a box that is not ready, nor a slot that is not there.
        assert_eq!(
            call(&b, &t, "POST", "/me/boxes/open", r#"{"slot":0}"#).0,
            409
        );
        assert_eq!(
            call(&b, &t, "POST", "/me/boxes/unlock", r#"{"slot":9}"#).0,
            409
        );
        assert_eq!(call(&b, &t, "POST", "/me/boxes/unlock", "{").0, 400);
        assert_eq!(call(&b, &t, "PUT", "/me/boxes", "{}").0, 405);
        assert_eq!(call(&b, "", "GET", "/me/boxes", "").0, 401);
        let (s, v) = call(&b, &t, "POST", "/me/boxes/unlock", r#"{"slot":0}"#);
        assert_eq!(s, 200, "{v}");
        assert_eq!(
            call(&b, &t, "POST", "/me/boxes/unlock", r#"{"slot":1}"#).0,
            409
        );
        // Five hours later (the clock moved by the test): open, paid 50 coins + 15 Quick shards (a win).
        let mut db = b.db();
        let tx = db.transaction().unwrap();
        let mut inv = load(&tx, id).unwrap();
        let start = inv.slots[0].as_ref().unwrap().start.unwrap();
        inv.slots[0].as_mut().unwrap().start = Some(start - UNLOCK_SECS);
        save(&tx, id, &inv).unwrap();
        tx.commit().unwrap();
        drop(db);
        let (s, v) = call(
            &b,
            &t,
            "POST",
            "/me/boxes/open",
            r#"{"slot":0,"rewards":[]}"#,
        );
        assert_eq!(s, 200, "{v}");
        let o: Opened = serde_json::from_value(v).unwrap();
        assert_eq!(o.rewards[0], Reward::new(RewardType::LOLCoins, 50));
        assert_eq!(o.rewards[1], Reward::shards("lol.1v1.champions.quick", 15));
        assert_eq!(o.boxes.slots[0], None);
        let w = call(&b, &t, "GET", "/me/wallet", "").1;
        assert_eq!(w["coins"], 50);
        assert_eq!(w["shards"]["lol.1v1.champions.quick"], 15);
        assert_eq!(
            call(&b, &t, "POST", "/me/boxes/open", r#"{"slot":0}"#).0,
            409
        );
    }

    /// Opens every box of `account` as if its time were up, paying it (for tests of what matches earn).
    pub(crate) fn open_all(b: &Backend, account: u64) {
        let mut db = b.db();
        let tx = db.transaction().unwrap();
        let mut inv = load(&tx, account).unwrap();
        for slot in inv.slots.iter_mut() {
            if let Some(bx) = slot.take() {
                wallet::grant(&tx, account, &bx.rewards).unwrap();
            }
        }
        save(&tx, account, &inv).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_leaver_gets_no_box() {
        let b = dev("boxes_leaver");
        let t = guest(&b);
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let showdown = b.data.modes.mode("Showdown").unwrap().clone();
        let mut r = result(id, MatchResult::Loss);
        r.left = true;
        b.record(&showdown, &[r]).unwrap();
        let v: Boxes = serde_json::from_value(call(&b, &t, "GET", "/me/boxes", "").1).unwrap();
        assert_eq!(v.slots, vec![None; SLOTS]);
    }
}
