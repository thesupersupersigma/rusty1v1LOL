//! What a player earned (Task 17, `docs/port/backend.md` §10): one row per account, written by the game server
//! ([`on_result`]), by the features' claims through [`grant`], and by a champion upgrade, which spends what was
//! earned (`POST /me/champions/upgrade`). `GET /me/wallet` reads it. Earned only: nothing here is bought.
use crate::{error, json, parse, Account, Backend, Reply, Request};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use rusty1v1_protocol::api::wallet::{match_rewards, ChampionUpgrade, Reward, RewardType, Wallet};
use rusty1v1_protocol::api::PlayerResult;
use std::collections::BTreeMap;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0501_wallet",
    "CREATE TABLE wallet (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- api::wallet::Wallet as JSON; written by the game server, the features' claims and upgrades only.
        data    TEXT NOT NULL
    );",
)];

pub fn load(db: &Connection, account: u64) -> rusqlite::Result<Wallet> {
    let text: Option<String> = db
        .query_row(
            "SELECT data FROM wallet WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

pub fn save(db: &Connection, account: u64, w: &Wallet) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO wallet (account, data) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET data = excluded.data",
        params![account, serde_json::to_string(w).expect("serializes")],
    )
    .map(drop)
}

/// Gives `rewards` to `account` in the caller's transaction: currencies, shards and spins into the wallet,
/// battle-pass XP to `battle_pass`, event XP to `events`; products, unlocks and ads change nothing (everything is
/// unlocked, there are no ads). Every feature pays its rewards through here.
pub fn grant(tx: &Transaction, account: u64, rewards: &[Reward]) -> rusqlite::Result<()> {
    let mut w = load(tx, account)?;
    w.add(rewards);
    save(tx, account, &w)?;
    for r in rewards {
        match r.kind {
            RewardType::BPExp => crate::battle_pass::add_xp(tx, account, r.amount)?,
            RewardType::EventXP => crate::events::add_xp(tx, account, r.amount)?,
            _ => {}
        }
    }
    Ok(())
}

/// Each champion's level for `account` (absent: 0), what the lobby plays it at; empty when unreadable.
pub fn levels(b: &Backend, account: u64) -> BTreeMap<String, u8> {
    load(&b.db(), account).map_or_else(|_| BTreeMap::new(), |w| w.levels)
}

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    match (req.method, req.path) {
        ("GET", "/me/wallet") => Some(match load(&b.db(), me.id) {
            Ok(w) => json(200, &w),
            Err(e) => error(500, &e.to_string()),
        }),
        (_, "/me/wallet") => Some(error(405, "the wallet is written by the game server")),
        ("POST", "/me/champions/upgrade") => Some(upgrade(b, me.id, req.body)),
        _ => None,
    }
}

/// The Upgrade button (`ChampionUpgradeUI` → `champions/upgrade`): one level, paid with that level's shards and
/// coins (`UserChampions.UpgradeChampion`). `400` unknown champion, `409` not enough or at the top.
fn upgrade(b: &Backend, account: u64, body: &[u8]) -> Reply {
    let u = match parse::<ChampionUpgrade>(body) {
        Ok(u) => u,
        Err(e) => return e,
    };
    let Some((_, champion)) = b.data.abilities.champion(&u.champion) else {
        return error(400, &format!("unknown champion {:?}", u.champion));
    };
    let mut db = b.db();
    let r = (|| {
        let tx = db.transaction()?;
        let mut w = load(&tx, account)?;
        let out = w.upgrade(champion).map(|_| w.clone());
        if out.is_ok() {
            save(&tx, account, &w)?;
            tx.commit()?;
        }
        Ok::<_, rusqlite::Error>(out)
    })();
    match r {
        Ok(Ok(w)) => json(200, &w),
        Ok(Err(why)) => error(409, &why),
        Err(e) => error(500, &e.to_string()),
    }
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`):
/// the end-of-match rewards (`api::wallet::match_rewards`) in a loot box (`GameManager.HandleEndOfMatchRewards` →
/// `lootBox/earnEndOfMatchRewards`), paid when the player opens it (`crate::boxes`).
pub fn on_result(tx: &Transaction, r: &PlayerResult) -> rusqlite::Result<()> {
    crate::boxes::on_result(tx, r, match_rewards(r)).map(drop)
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, data, dev, guest};
    use rusty1v1_protocol::api::{MatchResult, PlayerResult};

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn matches_earn_and_upgrades_spend_only_through_the_server() {
        let b = dev("wallet");
        let t = guest(&b);
        let (s, w) = call(&b, &t, "GET", "/me/wallet", "");
        assert_eq!((s, w["coins"].as_u64()), (200, Some(0)));
        // A client cannot write it.
        let fake = r#"{"coins":99999,"levels":{"lol.1v1.champions.quick":10}}"#;
        assert_eq!(call(&b, &t, "PUT", "/me/wallet", fake).0, 405);
        assert_eq!(call(&b, &t, "PUT", "/me/profile", fake).0, 200);
        assert_eq!(call(&b, &t, "GET", "/me/wallet", "").1["coins"], 0);
        let up = r#"{"champion":"lol.1v1.champions.quick"}"#;
        assert_eq!(call(&b, &t, "POST", "/me/champions/upgrade", up).0, 409);
        assert_eq!(
            call(
                &b,
                &t,
                "POST",
                "/me/champions/upgrade",
                r#"{"champion":"nobody"}"#
            )
            .0,
            400
        );
        assert_eq!(call(&b, &t, "POST", "/me/champions/upgrade", "{").0, 400);
        assert_eq!(call(&b, "", "GET", "/me/wallet", "").0, 401);

        // The game server's record: 2 Showdown wins as Quick (2 x 50 coins, 2 x 15 shards).
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let won = PlayerResult {
            account: id,
            result: MatchResult::Win,
            kills: 0,
            deaths: 0,
            placement: 1,
            places: 10,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: "lol.1v1.champions.quick".into(),
        };
        let d = data();
        let showdown = d.modes.mode("Showdown").unwrap();
        b.record(showdown, &[won.clone(), won.clone()]).unwrap();
        // The wins' boxes, opened (Task 18: a match's rewards come in a box, `crate::boxes`).
        crate::boxes::tests::open_all(&b, id);
        // A mode that does not count earns nothing.
        b.record(
            d.modes.mode("Showdown_Custom").unwrap(),
            std::slice::from_ref(&won),
        )
        .unwrap();
        let w = call(&b, &t, "GET", "/me/wallet", "").1;
        assert_eq!(w["coins"], 100, "{w}");
        assert_eq!(w["shards"]["lol.1v1.champions.quick"], 30);
        // Level 1 costs 25 shards and 300 coins: 100 coins are not enough.
        let (s, e) = call(&b, &t, "POST", "/me/champions/upgrade", up);
        assert_eq!(s, 409);
        assert!(
            e["error"].as_str().unwrap().contains("300 LOL coins"),
            "{e}"
        );
        // 4 more wins (two at a time: 3 box slots): 300 coins, 90 shards; the upgrade leaves 0 coins, 65 shards.
        b.record(showdown, &[won.clone(), won.clone()]).unwrap();
        crate::boxes::tests::open_all(&b, id);
        b.record(showdown, &[won.clone(), won]).unwrap();
        crate::boxes::tests::open_all(&b, id);
        let (s, w) = call(&b, &t, "POST", "/me/champions/upgrade", up);
        assert_eq!(s, 200, "{w}");
        assert_eq!(w["levels"]["lol.1v1.champions.quick"], 1);
        assert_eq!(
            (
                w["coins"].as_u64(),
                w["shards"]["lol.1v1.champions.quick"].as_u64()
            ),
            (Some(0), Some(65))
        );
        assert_eq!(
            super::levels(&b, id).get("lol.1v1.champions.quick"),
            Some(&1)
        );
        assert!(super::levels(&b, 0).is_empty());
    }
}
