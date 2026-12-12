//! Trophies and the rank road (Task 14 Part C.1, `docs/port/backend.md` §9.1): one row per account, written only by
//! the game server's [`on_result`]; `GET /me/progression` reads it. There are no rewards to claim (the original's road
//! rewards were loot boxes, coins, tokens and equipment/mode unlocks: none exists here), so no claim endpoint.
use crate::{json, Account, Backend, Reply, Request};
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::progression::{table, Progression};
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0101_progression",
    "CREATE TABLE progression (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- api::progression::Progression as JSON; written by the game server only (on_result).
        data    TEXT NOT NULL
    );",
)];

pub(crate) fn load(db: &rusqlite::Connection, account: u64) -> rusqlite::Result<Progression> {
    let text: Option<String> = db
        .query_row(
            "SELECT data FROM progression WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

/// The account's trophies, its matchmaking rating (`GameModeConnector.GetUserRating`); 0 when unreadable.
pub fn trophies(b: &Backend, account: u64) -> i32 {
    load(&b.db(), account).map_or(0, |p| p.trophies)
}

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    if req.path != "/me/progression" {
        return None;
    }
    Some(match (req.method, load(&b.db(), me.id)) {
        ("GET", Ok(p)) => json(200, &p),
        ("GET", Err(e)) => crate::error(500, &e.to_string()),
        _ => crate::error(405, "progression is written by the game server"),
    })
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(tx: &Transaction, mode: &ModeInfo, r: &PlayerResult) -> rusqlite::Result<()> {
    let mut p = load(tx, r.account)?;
    p.apply(table(), mode, r);
    tx.execute(
        "INSERT INTO progression (account, data) VALUES (?1, ?2)
         ON CONFLICT (account) DO UPDATE SET data = excluded.data",
        params![r.account, serde_json::to_string(&p).expect("serializes")],
    )
    .map(drop)
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, dev, guest};
    use rusty1v1_protocol::api::{MatchResult, PlayerResult};

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn only_the_game_server_moves_trophies() {
        let b = dev("progression");
        let t = guest(&b);
        let (s, p) = call(&b, &t, "GET", "/me/progression", "");
        assert_eq!((s, p["trophies"].as_i64()), (200, Some(0)));
        // A client cannot write it: not here, not through its profile.
        let fake = r#"{"trophies":9999,"highest":9999,"ratings":{"OneVsOne":9999}}"#;
        assert_eq!(call(&b, &t, "PUT", "/me/progression", fake).0, 405);
        assert_eq!(call(&b, &t, "POST", "/me/progression", fake).0, 405);
        assert_eq!(call(&b, &t, "PUT", "/me/profile", fake).0, 200);
        assert_eq!(call(&b, &t, "GET", "/me/progression", "").1["trophies"], 0);
        assert_eq!(
            call(&b, &t, "GET", "/me/progression", "").1["ratings"],
            serde_json::json!({})
        );
        assert_eq!(
            super::trophies(&b, 0),
            0,
            "the matchmaking rating of nobody"
        );
        assert_eq!(call(&b, "", "GET", "/me/progression", "").0, 401);
        // The game server's record: a Showdown win with 3 kills.
        let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
        let won = PlayerResult {
            account: id,
            result: MatchResult::Win,
            kills: 3,
            deaths: 0,
            placement: 1,
            places: 10,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: String::new(),
        };
        let d = crate::tests::data();
        b.record(
            d.modes.mode("Showdown").unwrap(),
            std::slice::from_ref(&won),
        )
        .unwrap();
        // A mode that does not count changes nothing.
        b.record(d.modes.mode("Showdown_Custom").unwrap(), &[won])
            .unwrap();
        let p = call(&b, &t, "GET", "/me/progression", "").1;
        let win = rusty1v1_protocol::api::progression::table().xp_per_rank[0].1[0];
        assert_eq!(p["trophies"], win + 3, "{p}");
        assert_eq!(p["highest"], win + 3);
        assert_eq!(
            super::trophies(&b, id),
            win + 3,
            "what the lobby matches by"
        );
    }
}
