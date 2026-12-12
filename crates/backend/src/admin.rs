//! `rusty1v1-server admin ...`: moderation on the host (`docs/port/deploy.md` §11), never over the network. It opens
//! the database file the running server uses and changes it the way the server's own requests would, each command
//! in one `BEGIN IMMEDIATE` transaction: SQLite's file lock keeps it and the server from writing at once, and both
//! wait up to [`BUSY`] for the other (the server's connection has the same timeout, `Backend::open`). The file is
//! never made, migrated or opened read-only: a missing file, a read-only mount, a database the server has not
//! brought up to date, or a lock still held after the wait all refuse with a message and change nothing.
use crate::{db, guest_login, names, new_token, social};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::path::Path;
use std::time::Duration;

/// How long a command (and the server) waits for the other's write to finish.
pub const BUSY: Duration = Duration::from_secs(5);

pub const USAGE: &str = "usage: rusty1v1-server admin [--db <file>] [--profanity <file>] <command>

  list-accounts            every account: id, display name, kind (guest/access), created
  delete-account <who>     delete an account and everything of it (friends, party, quests,
                           progression, rating); its device token stops working
  rename <who> <new name>  set a display name (cleaned and filtered like the Profile screen's,
                           and unique)
  reset-recovery <who>     a new recovery code for a guest account (printed once); the old
                           code and every device signed in with it stop working

<who> is a display name (any case) or #<id> from list-accounts (for accounts without a name).
--db defaults to RUSTY1V1_DB, --profanity to RUSTY1V1_PROFANITY (the server's settings), so in
the container: docker exec <container> /app/rusty1v1-server admin list-accounts";

/// Runs one admin command against the database at `path`; the answer to print.
pub fn run(path: &Path, profanity: Option<&Path>, args: &[String]) -> Result<String, String> {
    let mut conn = open(path, BUSY)?;
    let names = match profanity.filter(|p| p.is_file()) {
        Some(p) => names::Filter::load(p)?,
        None => names::Filter::default(),
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["list-accounts"] => list(&conn),
        ["delete-account", who] => write(&mut conn, |tx| delete(tx, who)),
        ["rename", who, new] => write(&mut conn, |tx| rename(tx, &names, who, new)),
        ["reset-recovery", who] => write(&mut conn, |tx| reset_recovery(tx, who)),
        _ => Err(USAGE.to_owned()),
    }
}

/// The server's existing, up-to-date database, read-write, waiting `busy` for a lock.
pub fn open(path: &Path, busy: Duration) -> Result<Connection, String> {
    let at = |e: rusqlite::Error| format!("{}: {e}", path.display());
    if !path.is_file() {
        return Err(format!("{}: no such database file", path.display()));
    }
    // No SQLITE_OPEN_CREATE: never make a file; a read-only mount fails here or at the first write.
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(at)?;
    conn.busy_timeout(busy).map_err(at)?;
    // Cascades (friends, party, quests...) need it on this connection too.
    conn.execute_batch("PRAGMA foreign_keys = ON").map_err(at)?;
    if conn.is_readonly(rusqlite::MAIN_DB).map_err(at)? {
        return Err(format!("{}: opened read-only, refusing", path.display()));
    }
    let applied: Vec<String> = conn
        .prepare("SELECT name FROM migrations")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| {
            format!(
                "{}: not the game's database ({e}); refusing",
                path.display()
            )
        })?;
    let missing: Vec<&str> = db::all()
        .into_iter()
        .flatten()
        .map(|m| m.0)
        .filter(|m| !applied.iter().any(|a| a == m))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{}: the server has not brought it up to date (missing {}); start this version's server once first",
            path.display(),
            missing.join(", ")
        ));
    }
    Ok(conn)
}

/// One command's changes in one `BEGIN IMMEDIATE` transaction: all or nothing.
fn write(
    conn: &mut Connection,
    f: impl FnOnce(&rusqlite::Transaction) -> Result<String, String>,
) -> Result<String, String> {
    let busy = |e: rusqlite::Error| match e {
        rusqlite::Error::SqliteFailure(f, _)
            if matches!(
                f.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            "the database is busy (the server is writing); nothing changed, try again".to_owned()
        }
        e => e.to_string(),
    };
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(busy)?;
    let out = f(&tx)?;
    tx.commit().map_err(busy)?;
    Ok(out)
}

/// `name` (case-insensitive) or `#id` → (id, name).
fn find(tx: &Connection, who: &str) -> Result<(u64, Option<String>), String> {
    let row = match who.strip_prefix('#').map(str::parse::<u64>) {
        Some(Ok(id)) => tx.query_row("SELECT id, name FROM accounts WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        }),
        Some(Err(_)) => return Err(format!("{who:?}: #<id> needs a number")),
        None => tx.query_row(
            "SELECT id, name FROM accounts WHERE name = ?1 COLLATE NOCASE",
            [who],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ),
    };
    row.optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no account {who:?} (see list-accounts)"))
}

fn label(id: u64, name: &Option<String>) -> String {
    match name {
        Some(n) => format!("{n:?} (#{id})"),
        None => format!("#{id} (no name)"),
    }
}

fn list(conn: &Connection) -> Result<String, String> {
    let mut s = conn
        .prepare("SELECT id, name, login, created FROM accounts ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = s
        .query_map([], |r| {
            let login: String = r.get(2)?;
            Ok(format!(
                "{:>6}  {:<21}  {:<6}  {}",
                r.get::<_, u64>(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "-".into()),
                // The kind only: the login key (a token's hash or an email) is never printed.
                login.split(':').next().unwrap_or(""),
                day(r.get(3)?),
            ))
        })
        .and_then(|r| r.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{:>6}  {:<21}  {:<6}  created (UTC)\n{}\n{} accounts",
        "id",
        "name",
        "kind",
        rows.join("\n"),
        rows.len()
    ))
}

fn delete(tx: &rusqlite::Transaction, who: &str) -> Result<String, String> {
    let (id, name) = find(tx, who)?;
    tx.execute("DELETE FROM accounts WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    // A party it led gets its next member as leader, or closes (the server's own tidy-up).
    social::tidy(tx, db::now()).map_err(|e| e.to_string())?;
    Ok(format!("deleted {}", label(id, &name)))
}

fn rename(
    tx: &rusqlite::Transaction,
    names: &names::Filter,
    who: &str,
    new: &str,
) -> Result<String, String> {
    let (id, old) = find(tx, who)?;
    let new = names.check(new)?;
    match tx.execute(
        "UPDATE accounts SET name = ?1 WHERE id = ?2",
        params![new, id],
    ) {
        Ok(_) => Ok(format!("renamed {} to {new:?}", label(id, &old))),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            Err(format!("{new:?} is taken"))
        }
        Err(e) => Err(e.to_string()),
    }
}

fn reset_recovery(tx: &rusqlite::Transaction, who: &str) -> Result<String, String> {
    let (id, name) = find(tx, who)?;
    let token = new_token().ok_or("no randomness")?;
    let n = tx
        .execute(
            "UPDATE accounts SET login = ?1 WHERE id = ?2 AND login LIKE 'guest:%'",
            params![guest_login(&token), id],
        )
        .map_err(|e| e.to_string())?;
    if n != 1 {
        return Err(format!(
            "{} is not a guest account: it has no recovery code",
            label(id, &name)
        ));
    }
    let code: Vec<String> = token
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect();
    Ok(format!(
        "new recovery code for {}: {}\n(shown once; the old code stops working now)",
        label(id, &name),
        code.join("-")
    ))
}

/// Unix seconds → `YYYY-MM-DD` (UTC), for the list (days since 1970 → civil date, Howard Hinnant's algorithm).
fn day(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{call, dev, temp_db};

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    /// A backend on a fresh file with two named guests: (backend, file, their tokens).
    fn setup(name: &str) -> (crate::Backend, std::path::PathBuf, Vec<String>) {
        let b = dev(name);
        // `dev`'s file (`temp_db` would delete it).
        let db = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-backend")
            .join(format!("{name}.sqlite"));
        let mut tokens = Vec::new();
        for n in ["Alpha", "Bravo"] {
            let t = call(&b, "", "POST", "/guest", "").1["token"]
                .as_str()
                .unwrap()
                .to_owned();
            let body = format!("{{\"name\":\"{n}\"}}");
            assert_eq!(call(&b, &t, "PUT", "/me/name", &body).0, 200);
            tokens.push(t);
        }
        (b, db, tokens)
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn admin_lists_renames_resets_and_deletes_while_the_server_has_the_file_open() {
        let (b, db, t) = setup("admin");
        let list = run(&db, None, &args(&["list-accounts"])).unwrap();
        assert!(list.contains("Alpha") && list.contains("Bravo") && list.contains("guest"));
        assert!(list.ends_with("2 accounts"), "{list}");
        assert!(!list.contains(&guest_login(&t[0])[6..]), "no login keys");

        // Rename: cleaned like the Profile screen, unique; any case finds the account; the server sees it at once.
        let r = run(&db, None, &args(&["rename", "alpha", "  Charlie "])).unwrap();
        assert!(r.contains("\"Charlie\""), "{r}");
        let e = run(&db, None, &args(&["rename", "Charlie", "bravo"])).unwrap_err();
        assert!(e.contains("taken"), "{e}");
        assert_eq!(call(&b, &t[0], "GET", "/me", "").1["name"], "Charlie");

        // A new recovery code: the old token is refused, the printed one signs in to the same account.
        let r = run(&db, None, &args(&["reset-recovery", "Charlie"])).unwrap();
        let code = r
            .split(": ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .replace('-', "");
        assert_eq!(call(&b, &t[0], "GET", "/me", "").0, 401);
        assert_eq!(call(&b, &code, "GET", "/me", "").1["name"], "Charlie");

        // Delete, by #id: its rows go with it (quests), its token stops working, the other account stays.
        assert_eq!(call(&b, &code, "GET", "/me/quests", "").0, 200);
        let id = list
            .lines()
            .find(|l| l.contains("Alpha"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        let r = run(&db, None, &args(&["delete-account", &format!("#{id}")])).unwrap();
        assert!(r.starts_with("deleted \"Charlie\""), "{r}");
        assert_eq!(call(&b, &code, "GET", "/me", "").0, 401);
        let quests: u64 = open(&db, BUSY)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM quests", [], |r| r.get(0))
            .unwrap();
        assert_eq!(quests, 0, "cascaded");
        assert_eq!(call(&b, &t[1], "GET", "/me", "").0, 200);
        let e = run(&db, None, &args(&["delete-account", "Charlie"])).unwrap_err();
        assert!(e.contains("no account"), "{e}");
        assert!(run(&db, None, &args(&["bogus"]))
            .unwrap_err()
            .starts_with("usage"));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn admin_refuses_what_it_cannot_do_safely() {
        // No file: refused, and never made.
        let none = temp_db("admin-none");
        let e = run(&none, None, &args(&["list-accounts"])).unwrap_err();
        assert!(e.contains("no such"), "{e}");
        assert!(!none.exists());
        // Not the game's database.
        let other = temp_db("admin-other");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE x (y)")
            .unwrap();
        let e = run(&other, None, &args(&["list-accounts"])).unwrap_err();
        assert!(e.contains("not the game's"), "{e}");

        // The server (another connection) holds the write lock past the wait: refused, nothing changed.
        let (_b, db, _) = setup("admin-busy");
        let mut holder = Connection::open(&db).unwrap();
        let tx = holder
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute("UPDATE accounts SET created = created", [])
            .unwrap();
        let mut conn = open(&db, Duration::from_millis(100)).unwrap();
        let e = write(&mut conn, |tx| delete(tx, "Alpha")).unwrap_err();
        assert!(e.contains("busy"), "{e}");
        tx.rollback().unwrap();
        assert!(run(&db, None, &args(&["list-accounts"]))
            .unwrap()
            .contains("Alpha"));
    }

    #[test]
    fn days_are_utc_dates() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(951_782_400), "2000-02-29");
        assert_eq!(day(1_796_947_200), "2026-12-11");
    }
}
