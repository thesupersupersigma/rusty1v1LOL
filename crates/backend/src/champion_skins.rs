//! Champions wear only their own skins (Task 17, `rusty1v1_protocol::api::champion_skins`, `docs/port/backend.md`
//! §5): the named migration that brings the accounts of v0.16.0 (when any skin was worn with any champion) under the
//! rule, once, in its own transaction, recorded in `migrations` like the SQL ones (`db.rs`). It needs the game data
//! (which skin is which champion's), so it is code, run by `Backend::open` after the SQL migrations. Never edit it
//! once released: a change is a new one.
use rusqlite::{params, Connection};
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::{champion_skins, Cosmetics};

pub const MIGRATION: &str = "0601_champion_skins";

/// Rewrites every account's `cosmetics` with [`champion_skins::fix`] (a skin of another champion: that champion is
/// played, in that skin; `champion_skins` keeps only each champion's own). Cosmetics that do not read stay as they
/// are (`me` reads them as the defaults).
pub fn migrate(conn: &mut Connection, data: &DataPack) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let done: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM migrations WHERE name = ?1)",
        [MIGRATION],
        |r| r.get(0),
    )?;
    if !done {
        let rows: Vec<(u64, String)> = tx
            .prepare("SELECT id, cosmetics FROM accounts")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (id, text) in rows {
            let Ok(mut c) = serde_json::from_str::<Cosmetics>(&text) else {
                continue;
            };
            if champion_skins::fix(&data.abilities, &data.skins, &mut c) {
                tx.execute(
                    "UPDATE accounts SET cosmetics = ?1 WHERE id = ?2",
                    params![serde_json::to_string(&c).expect("serializes"), id],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO migrations (name, applied) VALUES (?1, ?2)",
            params![MIGRATION, crate::db::now()],
        )?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, data, guest, temp_db};
    use crate::{Backend, Config};
    use rusqlite::{params, Connection};

    /// A v0.16.0 database: the accounts table and its migrations as they were, three hand-made accounts.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn old_accounts_keep_a_look_the_rule_allows() {
        let db = temp_db("champion_skins");
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        {
            let mut conn = Connection::open(&db).unwrap();
            // Everything v0.16.0 had: every migration but this one.
            crate::db::migrate(&mut conn).unwrap();
            for (id, cosmetics) in [
                // Quick played (unset) in the Ninja from the locker.
                (1, r#"{"skin":"lol.1v1.playerskins.pack.69"}"#),
                // Violet played in Quick's Cyber; a Quick skin kept for Fang.
                (
                    2,
                    r#"{"skin":"lol.1v1.playerskins.pack.quick.cyber","champion":"lol.1v1.champions.violet","champion_skins":{"lol.1v1.champions.violet":"lol.1v1.playerskins.pack.violet.dark","lol.1v1.champions.fang":"lol.1v1.playerskins.pack.quick.red"}}"#,
                ),
                // Already valid, and one that does not read: both untouched.
                (
                    3,
                    r#"{"skin":"lol.1v1.playerskins.pack.violet.dark","champion":"lol.1v1.champions.violet"}"#,
                ),
                (4, "not json"),
            ] {
                conn.execute(
                    "INSERT INTO accounts (id, login, created, cosmetics) VALUES (?1, ?2, 0, ?3)",
                    params![id, format!("guest:{id}"), cosmetics],
                )
                .unwrap();
            }
        }
        let cfg = Config {
            db: db.clone(),
            guests: true,
            ..Config::default()
        };
        let b = Backend::open(&cfg, &data()).unwrap();
        let c = |id: u64| serde_json::to_value(b.me(id).unwrap().cosmetics).unwrap();
        assert_eq!(c(1)["champion"], "lol.1v1.champions.shadow");
        assert_eq!(c(1)["skin"], "lol.1v1.playerskins.pack.69");
        assert_eq!(
            c(1)["champion_skins"]["lol.1v1.champions.shadow"],
            "lol.1v1.playerskins.pack.69"
        );
        assert_eq!(c(2)["champion"], "lol.1v1.champions.quick");
        assert_eq!(c(2)["skin"], "lol.1v1.playerskins.pack.quick.cyber");
        assert_eq!(
            c(2)["champion_skins"],
            serde_json::json!({
                "lol.1v1.champions.quick": "lol.1v1.playerskins.pack.quick.cyber",
                "lol.1v1.champions.violet": "lol.1v1.playerskins.pack.violet.dark",
            })
        );
        assert_eq!(c(3)["skin"], "lol.1v1.playerskins.pack.violet.dark");
        let raw: String = b
            .db()
            .query_row("SELECT cosmetics FROM accounts WHERE id = 4", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(raw, "not json");
        // Once only: a look changed afterwards is not touched again when the server starts.
        b.db()
            .execute(
                "UPDATE accounts SET cosmetics = '{\"skin\":\"Default\"}' WHERE id = 3",
                [],
            )
            .unwrap();
        drop(b);
        let b = Backend::open(&cfg, &data()).unwrap();
        assert_eq!(
            serde_json::to_value(b.me(3).unwrap().cosmetics).unwrap()["skin"],
            "Default"
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn a_profile_update_keeps_the_rule() {
        let b = crate::tests::dev("champion_skins_put");
        let t = guest(&b);
        // An old client: Quick played in Violet's Dark Violet, a Quick skin kept for Fang.
        let (s, v) = call(
            &b,
            &t,
            "PUT",
            "/me/profile",
            r#"{"cosmetics":{"skin":"lol.1v1.playerskins.pack.violet.dark","champion_skins":{"lol.1v1.champions.fang":"lol.1v1.playerskins.pack.quick.red"}}}"#,
        );
        assert_eq!(s, 200, "{v}");
        let (_, me) = call(&b, &t, "GET", "/me", "");
        assert_eq!(me["cosmetics"]["champion"], "lol.1v1.champions.violet");
        assert_eq!(
            me["cosmetics"]["skin"],
            "lol.1v1.playerskins.pack.violet.dark"
        );
        assert_eq!(
            me["cosmetics"]["champion_skins"],
            serde_json::json!({"lol.1v1.champions.violet": "lol.1v1.playerskins.pack.violet.dark"})
        );
        // Unknown ids are still refused.
        let (s, _) = call(
            &b,
            &t,
            "PUT",
            "/me/profile",
            r#"{"cosmetics":{"champion_skins":{"lol.1v1.champions.fang":"nope"}}}"#,
        );
        assert_eq!(s, 400);
    }
}
