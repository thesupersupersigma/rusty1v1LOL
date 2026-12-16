//! Our backend (`docs/port/backend.md`, brainstorm 1.26): accounts, profiles and the stats the game server writes,
//! in one SQLite file, answered as JSON under `/api/v1` on the game server's own port. Synchronous like the
//! server (a thread per connection, one database connection behind a lock: a handful of friends, not a fleet).
//!
//! Who is asking: by default a guest token kept on the device (`POST /guest`; the token is also the player's recovery
//! code); on a deployment gated by Cloudflare Access, Access's signed JWT ([`access`]). Nothing a client sends changes stats or progression:
//! those are written by [`Backend::record`], which only the game server calls.
#![forbid(unsafe_code)]

pub mod access;
pub mod admin;
pub mod battle_pass;
pub mod boxes;
pub mod champion_skins;
pub mod db;
pub mod events;
pub mod leaderboards;
pub mod limit;
pub mod names;
pub mod news;
pub mod oauth;
#[doc(hidden)]
pub mod oauth_mock;
pub mod progression;
pub mod quests;
pub mod rating;
pub mod social;
pub mod spins;
pub mod wallet;

use rusqlite::{params, Connection, OptionalExtension};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::{
    self, ApiError, Cosmetics, Guest, Me, NameChange, PlayerResult, ProfileUpdate, Stats,
};
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// How the backend is set up (`rusty1v1-server --db ... [--access-team ...] [--guests]`).
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// The SQLite file (made with its folder if missing).
    pub db: PathBuf,
    /// Cloudflare Access in front of the server: accounts from its JWT.
    pub access: Option<access::Config>,
    /// Device guests: `POST /api/v1/guest` makes an account and a token for the device (the server's default
    /// without Access).
    pub guests: bool,
    /// The original's word list for names (`ProfanityHandler._profanityText`), read at start; none: no filter.
    pub profanity: Option<PathBuf>,
    /// Sign in with Google, Discord, GitHub (`oauth.rs`, from the environment); needs guests (device tokens).
    pub oauth: Option<oauth::Config>,
}

/// A signed-in player, as the game server needs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: u64,
    /// `None` until the player chose a name.
    pub name: Option<String>,
}

/// An answer: HTTP status and JSON body.
pub type Reply = (u16, String);

/// One API request, as the HTTP layer hands it over.
pub struct Request<'a> {
    pub method: &'a str,
    /// The path after [`api::PREFIX`], e.g. `/me`.
    pub path: &'a str,
    pub query: &'a str,
    /// A request header by lowercase name (`""` when absent).
    pub header: &'a dyn Fn(&str) -> String,
    pub body: &'a [u8],
}

pub struct Backend {
    db: Mutex<Connection>,
    access: Option<access::Verifier>,
    guests: bool,
    names: names::Filter,
    /// API requests per account (the menus poll `/social` every 2 s).
    per_account: limit::Limiter,
    /// New recovery codes per account (`POST /me/recovery`, §3): 3 at once, then 3 a day.
    recoveries: limit::Limiter,
    /// The sign-in providers that are on (`docs/port/backend.md` §3b).
    oauth: Option<oauth::OAuth>,
    data: DataPack,
}

pub fn json<T: serde::Serialize>(status: u16, v: &T) -> Reply {
    (
        status,
        serde_json::to_string(v).expect("API values always serialize"),
    )
}

pub fn error(status: u16, why: &str) -> Reply {
    json(
        status,
        &ApiError {
            error: why.to_owned(),
        },
    )
}

pub fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Reply> {
    serde_json::from_slice(body).map_err(|e| error(400, &format!("bad JSON: {e}")))
}

impl Backend {
    /// Opens (or makes) the database and brings it up to date.
    pub fn open(cfg: &Config, data: &DataPack) -> Result<Self, String> {
        if let Some(dir) = cfg.db.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let mut conn =
            Connection::open(&cfg.db).map_err(|e| format!("{}: {e}", cfg.db.display()))?;
        // The admin command (`admin.rs`) writes the same file from another process: wait for its lock, don't fail.
        conn.busy_timeout(admin::BUSY)
            .map_err(|e| format!("{}: {e}", cfg.db.display()))?;
        db::migrate(&mut conn).map_err(|e| format!("{}: {e}", cfg.db.display()))?;
        champion_skins::migrate(&mut conn, data)
            .map_err(|e| format!("{}: {e}", cfg.db.display()))?;
        let names = match &cfg.profanity {
            Some(p) => names::Filter::load(p)?,
            None => names::Filter::default(),
        };
        Ok(Self {
            db: Mutex::new(conn),
            access: cfg.access.clone().map(access::Verifier::new),
            guests: cfg.guests,
            names,
            per_account: limit::Limiter::new(5.0, 40.0),
            recoveries: limit::Limiter::new(3.0 / 86_400.0, 3.0),
            oauth: cfg
                .oauth
                .clone()
                .filter(|_| cfg.guests)
                .map(oauth::OAuth::new),
            data: data.clone(),
        })
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves a connection that is still fine to use.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the game needs a signed-in player (any way of signing in is set up).
    pub fn login_required(&self) -> bool {
        self.access.is_some() || self.guests
    }

    /// Who sent a request: Access's JWT header, else (guests) `Authorization: Bearer <token>` or `?token=`.
    /// `Ok(None)`: nobody (no credentials); `Err`: credentials that do not check out.
    pub fn identify(
        &self,
        header: &dyn Fn(&str) -> String,
        query: &str,
    ) -> Result<Option<Account>, String> {
        if let Some(v) = &self.access {
            let jwt = header("cf-access-jwt-assertion");
            if !jwt.is_empty() {
                let email = v.verify(&jwt, db::now())?;
                return self.login(&format!("access:{email}"), true).map(Some);
            }
        }
        if self.guests {
            if let Some(t) = bearer(header, query) {
                return self
                    .login(&guest_login(&t), false)
                    .map(Some)
                    .map_err(|_| "unknown guest token".to_owned());
            }
        }
        Ok(None)
    }

    /// The account of `login`, made on first sight when `create` (an Access identity's first visit). A guest token
    /// is the account's recovery code (`accounts.login`) or a device's own token (`logins`, `oauth.rs`).
    fn login(&self, login: &str, create: bool) -> Result<Account, String> {
        let db = self.db();
        if create {
            db.execute(
                "INSERT OR IGNORE INTO accounts (login, created) VALUES (?1, ?2)",
                params![login, db::now()],
            )
            .map_err(|e| e.to_string())?;
        }
        db.query_row(
            "SELECT id, name FROM accounts
             WHERE login = ?1 OR id = (SELECT account FROM logins WHERE key = ?2)",
            params![login, login.replacen("guest:", "device:", 1)],
            |r| {
                Ok(Account {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            },
        )
        .map_err(|e| e.to_string())
    }

    /// Answers one `/api/v1` request.
    pub fn handle(&self, req: &Request) -> Reply {
        if (req.method, req.path) == ("POST", "/guest") {
            return self.new_guest();
        }
        if let Some(r) = oauth::route_public(self, req) {
            return r;
        }
        let me = match self.identify(req.header, req.query) {
            Ok(Some(a)) => a,
            Ok(None) => return error(401, "not signed in"),
            Err(e) => return error(401, &e),
        };
        if !self.per_account.allow(&me.id.to_string()) {
            return error(429, "too many requests");
        }
        let r = match (req.method, req.path) {
            ("GET", "/me") => Ok(()),
            ("PUT", "/me/name") => {
                parse::<NameChange>(req.body).and_then(|c| self.rename(me.id, &c.name))
            }
            ("PUT", "/me/profile") => {
                parse::<ProfileUpdate>(req.body).and_then(|u| self.update(me.id, &u))
            }
            ("POST", "/me/import") => {
                parse::<ProfileUpdate>(req.body).and_then(|u| self.import(me.id, &u))
            }
            ("POST", "/me/recovery") => {
                return self.new_recovery(me.id, bearer(req.header, req.query))
            }
            ("DELETE", "/me") => return self.delete_account(me.id),
            // The features' own endpoints (Part C), each in its module.
            _ => {
                return oauth::route(self, &me, req)
                    .or_else(|| progression::route(self, &me, req))
                    .or_else(|| quests::route(self, &me, req))
                    .or_else(|| social::route(self, &me, req))
                    .or_else(|| wallet::route(self, &me, req))
                    .or_else(|| boxes::route(self, &me, req))
                    .or_else(|| battle_pass::route(self, &me, req))
                    .or_else(|| spins::route(self, &me, req))
                    .or_else(|| events::route(self, &me, req))
                    .or_else(|| leaderboards::route(self, &me, req))
                    .or_else(|| news::route(self, &me, req))
                    .unwrap_or_else(|| error(404, "no such endpoint"))
            }
        };
        match r.and_then(|()| self.me(me.id).map_err(|e| error(500, &e))) {
            Ok(mut m) => {
                m.own_token = bearer(req.header, req.query).is_some_and(|t| {
                    self.db()
                        .query_row(
                            "SELECT 1 FROM logins WHERE key = ?1",
                            [oauth::device_login(&t)],
                            |_| Ok(()),
                        )
                        .is_ok()
                });
                json(200, &m)
            }
            Err(e) => e,
        }
    }

    /// `POST /guest`: a new device guest and its token, 128 random bits in 26 lowercase base32 characters: short
    /// enough to write down, so the token is also the player's recovery code (`docs/port/backend.md` §3).
    /// The HTTP layer limits how often one address may call it.
    fn new_guest(&self) -> Reply {
        if !self.guests {
            return error(
                404,
                "guest accounts are off (this server signs in with Cloudflare Access)",
            );
        }
        let Some(token) = new_token() else {
            return error(500, "no randomness");
        };
        match self.db().execute(
            "INSERT INTO accounts (login, created) VALUES (?1, ?2)",
            params![guest_login(&token), db::now()],
        ) {
            Ok(_) => json(200, &Guest { token }),
            Err(e) => error(500, &e.to_string()),
        }
    }

    /// `POST /me/recovery`: a new token for this guest account, answered once; the old one (this device's token,
    /// which is also the recovery code) stops working at once, as the database keeps only the new one's hash.
    /// Limited per account here and per address in the HTTP layer (`docs/port/backend.md` §3, §3a).
    /// A device that signed in with a provider (its own token, `oauth.rs`) takes the new code as its token: its old
    /// one is dropped.
    fn new_recovery(&self, id: u64, caller: Option<String>) -> Reply {
        if !self.recoveries.allow(&id.to_string()) {
            return error(429, "too many new recovery codes today, try again tomorrow");
        }
        let Some(token) = new_token() else {
            return error(500, "no randomness");
        };
        let db = self.db();
        match db.execute(
            "UPDATE accounts SET login = ?1 WHERE id = ?2 AND login LIKE 'guest:%'",
            params![guest_login(&token), id],
        ) {
            Ok(1) => {
                if let Some(t) = caller {
                    let _ = db.execute(
                        "DELETE FROM logins WHERE key = ?1",
                        [oauth::device_login(&t)],
                    );
                }
                json(200, &Guest { token })
            }
            Ok(_) => error(400, "only a guest account has a recovery code"),
            Err(e) => error(500, &e.to_string()),
        }
    }

    /// `DELETE /me` (`docs/port/backend.md` §3b): the account and every row of it (each table's `ON DELETE CASCADE`:
    /// friends both ways, requests, party, quests, wallet, progression, rating, links, device tokens...), a party it
    /// led handed on or closed, as the admin command does. Its tokens stop working at once; a match it is in plays
    /// on and its result is not recorded (`record` skips accounts that are gone).
    fn delete_account(&self, id: u64) -> Reply {
        let mut db = self.db();
        let r = db.transaction().and_then(|tx| {
            tx.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
            social::tidy(&tx, db::now())?;
            tx.commit()
        });
        match r {
            Ok(()) => (200, "{}".into()),
            Err(e) => error(500, &e.to_string()),
        }
    }

    /// The account as `GET /me` shows it (`own_token` is the caller's: `handle` sets it).
    pub fn me(&self, id: u64) -> Result<Me, String> {
        let db = self.db();
        let row = db
            .query_row(
                "SELECT name, cosmetics, settings, stats, imported FROM accounts WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, bool>(4)?,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        let mut links: Vec<String> = db
            .prepare("SELECT key FROM logins WHERE account = ?1 AND key NOT LIKE 'device:%'")
            .and_then(|mut s| {
                s.query_map([id], |r| r.get::<_, String>(0))?
                    .map(|k| k.map(|k| k.split(':').next().unwrap_or("").to_owned()))
                    .collect()
            })
            .map_err(|e| e.to_string())?;
        links.sort_by_key(|l| oauth::PROVIDERS.iter().position(|p| p == l));
        links.dedup();
        Ok(Me {
            id,
            links,
            own_token: false,
            name: row.0,
            cosmetics: serde_json::from_str(&row.1).unwrap_or_default(),
            settings: serde_json::from_str(&row.2).unwrap_or_default(),
            stats: serde_json::from_str(&row.3).unwrap_or_default(),
            imported: row.4,
        })
    }

    /// `PUT /me/name`: cleaned and filtered as the original's name field does, and unique.
    fn rename(&self, id: u64, name: &str) -> Result<(), Reply> {
        let name = self.names.check(name).map_err(|e| error(400, &e))?;
        let taken = self.db().execute(
            "UPDATE accounts SET name = ?1 WHERE id = ?2",
            params![name, id],
        );
        match taken {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(error(409, "that name is taken"))
            }
            Err(e) => Err(error(500, &e.to_string())),
        }
    }

    /// `PUT /me/profile`: what the player wears and their settings. A name here is ignored (`/me/name`), and so
    /// is anything else: stats are not the client's to send.
    fn update(&self, id: u64, u: &ProfileUpdate) -> Result<(), Reply> {
        let c = self.cosmetics(&u.cosmetics).map_err(|e| error(400, &e))?;
        self.db()
            .execute(
                "UPDATE accounts SET cosmetics = ?1, settings = ?2 WHERE id = ?3",
                params![
                    serde_json::to_string(&c).expect("serializes"),
                    u.settings.to_string(),
                    id
                ],
            )
            .map(drop)
            .map_err(|e| error(500, &e.to_string()))
    }

    /// `POST /me/import`: the device's local profile, once (the first login). Its name is taken if free and
    /// allowed; otherwise the name screen asks.
    fn import(&self, id: u64, u: &ProfileUpdate) -> Result<(), Reply> {
        if self.me(id).map_err(|e| error(500, &e))?.imported {
            return Err(error(409, "already imported"));
        }
        self.update(id, u)?;
        if let Some(n) = &u.name {
            let _ = self.rename(id, n);
        }
        self.db()
            .execute("UPDATE accounts SET imported = 1 WHERE id = ?1", [id])
            .map(drop)
            .map_err(|e| error(500, &e.to_string()))
    }

    /// Cosmetics with every id checked against the data (`skins.ron`, `locker.ron`, `abilities.ron`; unknown: refused);
    /// all are unlocked (brainstorm 1.26), so a known id is enough; then brought under the champion-skin rule.
    fn cosmetics(&self, c: &Cosmetics) -> Result<Cosmetics, String> {
        let known = |ok: bool, id: &str| {
            if ok {
                Ok(())
            } else {
                Err(format!("unknown item {id:?}"))
            }
        };
        if let Some(s) = &c.skin {
            known(self.data.skins.find(s).is_some(), s)?;
        }
        if let Some(p) = &c.pickaxe {
            known(self.data.locker.pickaxe(p).is_some(), p)?;
        }
        for e in c.emotes.iter().flatten().filter(|e| !e.is_empty()) {
            known(self.data.locker.emote(e).is_some(), e)?;
        }
        // Champions: every one is unlocked at the top level (`docs/port/abilities.md` §2), so a known id is enough.
        let champion = |id: &str| known(self.data.abilities.champion(id).is_some(), id);
        if let Some(ch) = &c.champion {
            champion(ch)?;
        }
        for (ch, s) in c.champion_skins.iter().flatten() {
            champion(ch)?;
            known(self.data.skins.find(s).is_some(), s)?;
        }
        // A champion wears only its own skins (Task 17, `api::champion_skins`): what is kept follows the rule, as
        // the migration does for older accounts (an old client's skin of another champion plays that champion).
        let mut c = c.clone();
        api::champion_skins::fix(&self.data.abilities, &self.data.skins, &mut c);
        Ok(c)
    }

    /// The game server's end of a match (`GameManager.PostGameUpdates` → `GeneralDataModel.UpdateLocalStats`):
    /// counted only for modes that count (`api::counts`). Never reachable from a client's request.
    /// An account's hidden MMR (`rating.rs`; the defaults before its first counted match). Never sent to a client.
    pub fn mmr(&self, account: u64) -> Result<rating::Mmr, String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(|e| e.to_string())?;
        rating::load(&tx, account).map_err(|e| e.to_string())
    }

    pub fn record(&self, mode: &ModeInfo, results: &[PlayerResult]) -> Result<(), String> {
        if !api::counts(mode) {
            return Ok(());
        }
        let mut db = self.db();
        let tx = db.transaction().map_err(|e| e.to_string())?;
        for r in results {
            let text: Option<String> = tx
                .query_row(
                    "SELECT stats FROM accounts WHERE id = ?1",
                    [r.account],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some(text) = text else { continue };
            let mut stats: Stats = serde_json::from_str(&text).unwrap_or_default();
            stats.update(r.result, &mode.mode_name, r.deaths, r.kills);
            tx.execute(
                "UPDATE accounts SET stats = ?1 WHERE id = ?2",
                params![
                    serde_json::to_string(&stats).expect("serializes"),
                    r.account
                ],
            )
            .map_err(|e| e.to_string())?;
            progression::on_result(&tx, mode, r).map_err(|e| e.to_string())?;
            quests::on_result(&tx, mode, r).map_err(|e| e.to_string())?;
            wallet::on_result(&tx, r).map_err(|e| e.to_string())?;
            battle_pass::on_result(&tx, mode, r).map_err(|e| e.to_string())?;
            events::on_result(&tx, mode, r).map_err(|e| e.to_string())?;
        }
        // The hidden MMR (`MmrHelper.UpdateMMR`), from everyone's before the match: accounts that exist only.
        let known: Vec<PlayerResult> = results
            .iter()
            .filter(|r| {
                tx.query_row("SELECT 1 FROM accounts WHERE id = ?1", [r.account], |_| {
                    Ok(())
                })
                .optional()
                .is_ok_and(|x| x.is_some())
            })
            .cloned()
            .collect();
        rating::on_match(&tx, &known).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
}

/// A new guest token: 128 random bits in 26 lowercase base32 characters (`None`: no randomness).
fn new_token() -> Option<String> {
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).ok()?;
    Some(data_encoding::BASE32_NOPAD.encode(&bytes).to_lowercase())
}

/// A guest's login key: the token's SHA-256, so the database never holds a usable token.
fn guest_login(token: &str) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    format!("guest:{}", data_encoding::HEXLOWER.encode(d.as_ref()))
}

/// A guest's token: `Authorization: Bearer`, else `?token=` (a WebSocket).
fn bearer(header: &dyn Fn(&str) -> String, query: &str) -> Option<String> {
    header("authorization")
        .strip_prefix("Bearer ")
        .map(str::to_owned)
        .or_else(|| query_value(query, "token"))
        .filter(|t| !t.is_empty())
}

/// `key`'s value in a query string (`a=1&token=x`); tokens are hex, so no decoding.
fn query_value(query: &str, key: &str) -> Option<String> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
