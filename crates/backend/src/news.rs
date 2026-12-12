//! News (Task 17, Part B3, `docs/port/backend.md` §12): the lobby's news banners, from a local file Super edits.
//!
//! The original's banners were remote config (`FirebaseGeneralConfigData.MainMenuSettings`: `ShowBanner`, `Banners`,
//! `DEC/NewsBannerController.cs`). Here they are `news.json` in the database's folder (`/data/news.json` in the
//! container, `docs/port/deploy.md` §12), read again whenever it changes. A missing file is no news; a file that is
//! too big, not JSON or over a limit (`api::news::News::check`) is logged once and is no news too; the server keeps
//! running either way. `GET /news` (signed in, like every endpoint but `POST /guest`) answers it.
use crate::{error, json, Account, Backend, Reply, Request};
use rusty1v1_protocol::api::news::News;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// This feature's tables (names `1001_...` upwards), applied after the core ones; never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[];

/// The file's name, beside the database.
pub const FILE: &str = "news.json";
/// Bigger files are not read (six banners of short texts are a few KiB).
pub const MAX_BYTES: u64 = 64 * 1024;

/// The last file read: its path and modification time (`None`: missing) and what it said.
type Cache = Option<(PathBuf, Option<SystemTime>, News)>;
static LAST: Mutex<Cache> = Mutex::new(None);

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, _me: &Account, req: &Request) -> Option<Reply> {
    match (req.method, req.path) {
        ("GET", "/news") => {
            let db = b.db().path().map(PathBuf::from);
            Some(json(200, &db.map(|p| news(&p)).unwrap_or_default()))
        }
        (_, "/news") => Some(error(405, "the news are read-only")),
        _ => None,
    }
}

/// The news for the database at `db` (`news.json` beside it), read again when the file changed.
pub fn news(db: &Path) -> News {
    let path = db.with_file_name(FILE);
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, m, n)) = last.as_ref() {
        if *p == path && *m == modified {
            return n.clone();
        }
    }
    let n = match read(&path) {
        Ok(n) => {
            if modified.is_some() {
                eprintln!(
                    "level=info event=news banners={} file={:?}",
                    n.banners.len(),
                    path
                );
            }
            n
        }
        Err(e) => {
            eprintln!(
                "level=warn event=news file={path:?} error={e:?} (no news until it is fixed)"
            );
            News::default()
        }
    };
    *last = Some((path, modified, n.clone()));
    n
}

/// The file checked; a missing one is no news.
fn read(path: &Path) -> Result<News, String> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(News::default()),
        Err(e) => return Err(e.to_string()),
    };
    let mut text = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, MAX_BYTES + 1), &mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_BYTES {
        return Err(format!("over {MAX_BYTES} bytes"));
    }
    serde_json::from_slice::<News>(&text)
        .map_err(|e| e.to_string())?
        .check()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_protocol::api::news::{Banner, MAX_BANNERS};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rusty1v1-news-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_good_file_is_read_and_changes_are_seen() {
        let d = dir("good");
        let db = d.join("x.sqlite");
        assert_eq!(news(&db), News::default(), "no file: no news");
        let body = r#"{"show_banner": true, "banners": [
            {"id": "news.1v1.arena", "message": "Arena is back"},
            {"id": "super.welcome", "title": "Welcome!", "screen": "ChooseMode"}]}"#;
        std::fs::write(d.join(FILE), body).unwrap();
        let n = news(&db);
        assert!(n.show_banner);
        assert_eq!(n.banners.len(), 2);
        assert_eq!(n.banners[1].title, "Welcome!");
        // A change shows (another modification time; set it, file systems keep whole seconds at times).
        std::fs::write(d.join(FILE), r#"{"show_banner": false}"#).unwrap();
        let f = std::fs::File::options()
            .write(true)
            .open(d.join(FILE))
            .unwrap();
        f.set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(news(&db), News::default());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_bad_file_is_no_news_and_no_crash() {
        let d = dir("bad");
        let db = d.join("x.sqlite");
        let cases: Vec<(String, &str)> = vec![
            ("not json".into(), "not JSON"),
            (r#"{"banners": [{"message": "no id"}]}"#.into(), "no id"),
            (r#"{"banners": [{"id": ""}]}"#.into(), "empty id"),
            (
                format!(
                    r#"{{"banners": [{{"id": "a", "message": "{}"}}]}}"#,
                    "m".repeat(121)
                ),
                "long message",
            ),
            (
                format!(
                    r#"{{"banners": [{{"id": "a", "title": "{}"}}]}}"#,
                    "t".repeat(61)
                ),
                "long title",
            ),
            (
                format!(r#"{{"banners": [{{"id": "{}"}}]}}"#, "i".repeat(65)),
                "long id",
            ),
            (
                r#"{"banners": [{"id": "a", "screen": "Casino"}]}"#.into(),
                "unknown screen",
            ),
            (
                r#"{"banners": [{"id": "a", "link": "http://x"}]}"#.into(),
                "unknown field",
            ),
            (
                r#"{"banners": [{"id": "a\u0007"}]}"#.into(),
                "control character",
            ),
            (
                format!(
                    r#"{{"banners": [{{"id": "a", "message": "{}"}}]}}"#,
                    " ".repeat(70_000)
                ),
                "too big",
            ),
        ];
        for (i, (body, why)) in cases.iter().enumerate() {
            std::fs::write(d.join(FILE), body).unwrap();
            let f = std::fs::File::options()
                .write(true)
                .open(d.join(FILE))
                .unwrap();
            f.set_modified(
                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i as u64),
            )
            .unwrap();
            assert_eq!(news(&db), News::default(), "{why}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn get_news_answers_the_file_and_nothing_writes_it() {
        let b = crate::tests::dev("news/api");
        let t = crate::tests::guest(&b);
        let dir = crate::tests::temp_db("news/api").with_file_name(FILE);
        std::fs::write(
            &dir,
            r#"{"show_banner": true, "banners": [{"id": "news.1v1.pcVersion"}]}"#,
        )
        .unwrap();
        let (s, v) = crate::tests::call(&b, &t, "GET", "/news", "");
        assert_eq!(
            (s, v["banners"][0]["id"].as_str()),
            (200, Some("news.1v1.pcVersion"))
        );
        assert_eq!(crate::tests::call(&b, &t, "PUT", "/news", "{}").0, 405);
        assert_eq!(crate::tests::call(&b, "", "GET", "/news", "").0, 401);
        std::fs::remove_file(dir).unwrap();
    }

    #[test]
    fn more_banners_than_the_lobby_has_are_cut_to_six() {
        let n = News {
            show_banner: true,
            banners: (0..9)
                .map(|i| Banner {
                    id: format!("b{i}"),
                    ..Default::default()
                })
                .collect(),
        };
        let n = n.check().unwrap();
        assert_eq!(n.banners.len(), MAX_BANNERS);
        assert_eq!(n.banners[5].id, "b5");
    }
}
