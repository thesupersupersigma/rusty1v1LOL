//! Leaderboards (Task 17, Part B3, `docs/port/backend.md` §12): `LeaderboardsManager`'s boards, from our database.
//!
//! The original's boards belonged to timed events (remote config `Leaderboards`: `events` with dates, `leaderboards`
//! with filters, sizes and placement rewards; points kept by JustPlay's server). Ours are all-time boards of what the
//! game server already writes: trophies (`progression`), victories and eliminations (`accounts.stats`). A small table
//! holds each account's three numbers, kept up to date by triggers on the tables they come from, so a board is an
//! index walk, not a scan of every account's JSON.
use crate::{error, json, Account, Backend, Reply, Request};
use rusqlite::{params, Connection};
use rusty1v1_protocol::api::leaderboards::{Board, Category, Leaderboards, Placement, TOP};

/// This feature's tables (names `0901_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0901_leaderboards",
    "CREATE TABLE leaderboard (
        account   INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- Copies of progression's trophies and the stats' victories (all modes) and total kills; written only by
        -- the triggers below (the game server's writes).
        trophies  INTEGER NOT NULL DEFAULT 0,
        victories INTEGER NOT NULL DEFAULT 0,
        kills     INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX leaderboard_trophies ON leaderboard (trophies DESC, account);
    CREATE INDEX leaderboard_victories ON leaderboard (victories DESC, account);
    CREATE INDEX leaderboard_kills ON leaderboard (kills DESC, account);
    INSERT INTO leaderboard (account, trophies, victories, kills)
        SELECT a.id,
               COALESCE((SELECT json_extract(p.data, '$.trophies') FROM progression p WHERE p.account = a.id), 0),
               COALESCE((SELECT SUM(value) FROM json_each(a.stats, '$.victories')), 0),
               COALESCE(json_extract(a.stats, '$.total_kills'), 0)
        FROM accounts a;
    CREATE TRIGGER leaderboard_stats AFTER UPDATE OF stats ON accounts BEGIN
        INSERT INTO leaderboard (account, victories, kills) VALUES (
            NEW.id,
            COALESCE((SELECT SUM(value) FROM json_each(NEW.stats, '$.victories')), 0),
            COALESCE(json_extract(NEW.stats, '$.total_kills'), 0))
        ON CONFLICT (account) DO UPDATE SET victories = excluded.victories, kills = excluded.kills;
    END;
    CREATE TRIGGER leaderboard_trophies_new AFTER INSERT ON progression BEGIN
        INSERT INTO leaderboard (account, trophies)
            VALUES (NEW.account, COALESCE(json_extract(NEW.data, '$.trophies'), 0))
        ON CONFLICT (account) DO UPDATE SET trophies = excluded.trophies;
    END;
    CREATE TRIGGER leaderboard_trophies AFTER UPDATE OF data ON progression BEGIN
        INSERT INTO leaderboard (account, trophies)
            VALUES (NEW.account, COALESCE(json_extract(NEW.data, '$.trophies'), 0))
        ON CONFLICT (account) DO UPDATE SET trophies = excluded.trophies;
    END;",
)];

/// **(inferred)** The boards (the original's were remote config): its two category kinds, `Main` with a tab of its
/// own and `Sub` under a parent tab. (column, id, name, title, description, category, parent).
type BoardDef = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Category,
    Option<&'static str>,
);
const BOARDS: &[BoardDef] = &[
    (
        "trophies",
        "trophies",
        "Trophies",
        "Trophy Leaders",
        "The most trophies on the rank road",
        Category::Main,
        None,
    ),
    (
        "victories",
        "victories",
        "Victories",
        "Most Victories",
        "Wins in the modes that count",
        Category::Sub,
        Some("Stats"),
    ),
    (
        "kills",
        "kills",
        "Eliminations",
        "Most Eliminations",
        "Players eliminated in the modes that count",
        Category::Sub,
        Some("Stats"),
    ),
];

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    match (req.method, req.path) {
        ("GET", "/leaderboards") => Some(match boards(&b.db(), me.id) {
            Ok(l) => json(200, &l),
            Err(e) => error(500, &e.to_string()),
        }),
        (_, "/leaderboards") => Some(error(405, "leaderboards are written by the game server")),
        _ => None,
    }
}

/// Every board for `me`: the top [`TOP`] named players with points (more first, then the older account), and
/// `me`'s place by the same order (`None` without points or a name).
pub fn boards(db: &Connection, me: u64) -> rusqlite::Result<Leaderboards> {
    let mut out = Vec::new();
    for &(col, id, name, title, description, category, parent) in BOARDS {
        let mut top = db.prepare_cached(&format!(
            "SELECT l.account, a.name, l.{col} FROM leaderboard l JOIN accounts a ON a.id = l.account
             WHERE l.{col} > 0 AND a.name IS NOT NULL ORDER BY l.{col} DESC, l.account LIMIT ?1"
        ))?;
        let top = top
            .query_map([TOP as i64], |r| {
                Ok(Placement {
                    me: r.get::<_, u64>(0)? == me,
                    name: r.get(1)?,
                    points: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (points, named): (u32, bool) = db.query_row(
            &format!(
                "SELECT COALESCE((SELECT {col} FROM leaderboard WHERE account = ?1), 0),
                            (SELECT name IS NOT NULL FROM accounts WHERE id = ?1)"
            ),
            [me],
            |r| Ok((r.get(0)?, r.get::<_, Option<bool>>(1)?.unwrap_or(false))),
        )?;
        let rank = if points > 0 && named {
            let ahead: u32 = db.query_row(
                &format!(
                    "SELECT COUNT(*) FROM leaderboard l JOIN accounts a ON a.id = l.account
                     WHERE a.name IS NOT NULL AND (l.{col} > ?1 OR (l.{col} = ?1 AND l.account < ?2))"
                ),
                params![points, me],
                |r| r.get(0),
            )?;
            Some(ahead + 1)
        } else {
            None
        };
        out.push(Board {
            id: id.into(),
            name: name.into(),
            title: title.into(),
            description: description.into(),
            category,
            parent: parent.map(str::to_owned),
            top,
            rank,
            points,
        });
    }
    Ok(Leaderboards { boards: out })
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, dev, guest};
    use rusty1v1_data::DataPack;
    use rusty1v1_protocol::api::leaderboards::Leaderboards;
    use rusty1v1_protocol::api::{MatchResult, PlayerResult};

    fn result(account: u64, result: MatchResult, kills: u32) -> PlayerResult {
        PlayerResult {
            account,
            result,
            kills,
            deaths: 0,
            placement: if result == MatchResult::Win { 1 } else { 2 },
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: String::new(),
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn boards_order_ties_and_my_own_place() {
        let b = dev("leaderboards");
        let data: DataPack = crate::tests::data();
        let mode = data.modes.mode("1v1_Competitive").unwrap().clone();
        let mut players = Vec::new();
        for name in ["Ann", "Bob", "Cy", "Dee"] {
            let t = guest(&b);
            call(
                &b,
                &t,
                "PUT",
                "/me/name",
                &format!(r#"{{"name":"{name}"}}"#),
            );
            let id = call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap();
            players.push((t, id));
        }
        let unnamed = guest(&b);
        let unnamed_id = call(&b, &unnamed, "GET", "/me", "").1["id"]
            .as_u64()
            .unwrap();
        let id = |i: usize| players[i].1;
        // Ann beats Bob twice (3 kills each), Cy beats Dee once (3 kills), the unnamed one wins once (9 kills).
        for _ in 0..2 {
            let r = [
                result(id(0), MatchResult::Win, 3),
                result(id(1), MatchResult::Loss, 1),
            ];
            b.record(&mode, &r).unwrap();
        }
        b.record(
            &mode,
            &[
                result(id(2), MatchResult::Win, 3),
                result(id(3), MatchResult::Loss, 0),
            ],
        )
        .unwrap();
        b.record(&mode, &[result(unnamed_id, MatchResult::Win, 9)])
            .unwrap();
        let get = |t: &str| -> Leaderboards {
            let (s, v) = call(&b, t, "GET", "/leaderboards", "");
            assert_eq!(s, 200, "{v}");
            serde_json::from_value(v).unwrap()
        };
        let l = get(&players[1].0);
        let board = |id: &str| l.boards.iter().find(|b| b.id == id).unwrap().clone();
        // Victories: Ann 2, Cy 1; Bob and Dee none (not listed); the unnamed account is never listed.
        let v = board("victories");
        let names: Vec<_> = v.top.iter().map(|p| (p.name.as_str(), p.points)).collect();
        assert_eq!(names, [("Ann", 2), ("Cy", 1)]);
        assert_eq!((v.rank, v.points), (None, 0), "Bob has no victories");
        // Eliminations: Ann 6, then Cy 3, then Bob 2 (the asker, flagged); Dee 0 is not listed.
        let k = board("kills");
        let names: Vec<_> = k
            .top
            .iter()
            .map(|p| (p.name.as_str(), p.points, p.me))
            .collect();
        assert_eq!(
            names,
            [("Ann", 6, false), ("Cy", 3, false), ("Bob", 2, true)]
        );
        assert_eq!((k.rank, k.points), (Some(3), 2));
        // Trophies: each named player's rank-road trophies (what `/me/progression` says the game server wrote), more
        // first, the older account first on a tie.
        let mut want: Vec<(String, u32, u64)> = ["Ann", "Bob", "Cy", "Dee"]
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let p = call(&b, &players[i].0, "GET", "/me/progression", "").1;
                (n.to_string(), p["trophies"].as_u64().unwrap() as u32, id(i))
            })
            .filter(|w| w.1 > 0)
            .collect();
        want.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        let t = board("trophies");
        let got: Vec<_> = t.top.iter().map(|p| (p.name.clone(), p.points)).collect();
        let want: Vec<_> = want.into_iter().map(|w| (w.0, w.1)).collect();
        assert!(!want.is_empty());
        assert_eq!(got, want);
        // A tie: give Dee as many eliminations as Cy (3); Cy's account is older, so Cy stays ahead.
        b.record(&mode, &[result(id(3), MatchResult::Loss, 3)])
            .unwrap();
        let l = get(&players[3].0);
        let k = l.boards.iter().find(|b| b.id == "kills").unwrap();
        let names: Vec<_> = k.top.iter().map(|p| (p.name.as_str(), p.points)).collect();
        assert_eq!(names, [("Ann", 6), ("Cy", 3), ("Dee", 3), ("Bob", 2)]);
        assert_eq!(k.rank, Some(3));
        // Names only: no ids or logins in the answer.
        let text = serde_json::to_string(&l).unwrap();
        assert!(!text.contains("guest:") && !text.contains("account"));
        // A client cannot write a board.
        assert_eq!(
            call(&b, &players[1].0, "POST", "/leaderboards", "{}").0,
            405
        );
        assert_eq!(call(&b, "", "GET", "/leaderboards", "").0, 401);
    }

    /// Not a check: fills a local database for the Task 17 screenshots (`RUSTY1V1_SEED_DB`, a server's `--db`, may be
    /// open in that server) through the game server's own record path: five named players and the account named
    /// `RUSTY1V1_SEED_ME` with matches, so the boards and the event have something to show.
    #[test]
    #[ignore]
    fn seed_a_screenshot_database() {
        let (Some(db), Some(me)) = (
            std::env::var_os("RUSTY1V1_SEED_DB"),
            std::env::var("RUSTY1V1_SEED_ME").ok(),
        ) else {
            return;
        };
        let cfg = crate::Config {
            db: db.into(),
            guests: true,
            ..Default::default()
        };
        let data = crate::tests::data();
        let b = crate::Backend::open(&cfg, &data).unwrap();
        let mode = data.modes.mode("1v1_Competitive").unwrap().clone();
        let me: u64 = b
            .db()
            .query_row("SELECT id FROM accounts WHERE name = ?1", [&me], |r| {
                r.get(0)
            })
            .unwrap();
        let week = rusty1v1_protocol::api::events::current(crate::db::now());
        let champion = week.actions[3].conditions[0].value.clone();
        let mut ids = Vec::new();
        for name in ["Nova", "Blaze", "Kite", "Ruby", "Zed"] {
            let t = guest(&b);
            call(
                &b,
                &t,
                "PUT",
                "/me/name",
                &format!(r#"{{"name":"{name}"}}"#),
            );
            ids.push(call(&b, &t, "GET", "/me", "").1["id"].as_u64().unwrap());
        }
        // (winner, loser, winner's kills, times): Nova strongest, Zed weakest; `me` wins 3 as the week's champion.
        let plan = [
            (0, 4, 4, 5),
            (1, 3, 3, 3),
            (2, 4, 2, 2),
            (0, 1, 5, 2),
            (3, 4, 1, 1),
        ];
        for (w, l, k, n) in plan {
            for _ in 0..n {
                b.record(
                    &mode,
                    &[
                        result(ids[w], MatchResult::Win, k),
                        result(ids[l], MatchResult::Loss, 1),
                    ],
                )
                .unwrap();
            }
        }
        for _ in 0..3 {
            let mut r = result(me, MatchResult::Win, 3);
            r.champion = champion.clone();
            b.record(&mode, &[r, result(ids[4], MatchResult::Loss, 0)])
                .unwrap();
        }
    }
}
