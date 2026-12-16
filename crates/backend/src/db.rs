//! The database: one SQLite file (`--db`), brought up to date at start by named migrations, each applied once
//! and recorded in `migrations`. A migration is never edited once released: a change is a new one. Backups are
//! copies of the file (`docs/port/backend.md`).
use rusqlite::Connection;

/// The core tables (Task 14, Part B). Features add theirs in their own lists, applied after these.
pub const CORE: &[(&str, &str)] = &[(
    "0001_accounts",
    "CREATE TABLE accounts (
        id        INTEGER PRIMARY KEY,
        -- 'access:<email>' (Cloudflare Access) or 'guest:<SHA-256 of the device's token>' (dev mode); never shown.
        login     TEXT NOT NULL UNIQUE,
        name      TEXT UNIQUE COLLATE NOCASE,
        created   INTEGER NOT NULL,
        imported  INTEGER NOT NULL DEFAULT 0,
        cosmetics TEXT NOT NULL DEFAULT '{}',
        settings  TEXT NOT NULL DEFAULT 'null',
        -- api::Stats as JSON; written by the game server only (Backend::record).
        stats     TEXT NOT NULL DEFAULT '{}'
    );",
)];

/// Every migration list, in order.
pub fn all() -> Vec<&'static [(&'static str, &'static str)]> {
    vec![
        CORE,
        crate::progression::MIGRATIONS,
        crate::quests::MIGRATIONS,
        crate::social::MIGRATIONS,
        crate::rating::MIGRATIONS,
        crate::wallet::MIGRATIONS,
        crate::battle_pass::MIGRATIONS,
        crate::spins::MIGRATIONS,
        crate::events::MIGRATIONS,
        crate::leaderboards::MIGRATIONS,
        crate::news::MIGRATIONS,
        crate::boxes::MIGRATIONS,
        crate::oauth::MIGRATIONS,
    ]
}

/// Applies the migrations the file has not had, each in its own transaction.
pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS migrations (name TEXT PRIMARY KEY, applied INTEGER NOT NULL);",
    )?;
    for (name, sql) in all().into_iter().flatten() {
        let tx = conn.transaction()?;
        let done: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM migrations WHERE name = ?1)",
            [name],
            |r| r.get(0),
        )?;
        if !done {
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO migrations (name, applied) VALUES (?1, ?2)",
                rusqlite::params![name, now()],
            )?;
        }
        tx.commit()?;
    }
    Ok(())
}

/// Unix seconds.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
