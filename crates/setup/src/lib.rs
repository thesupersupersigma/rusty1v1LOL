//! The setup (Task 28): find the player's own copy of 1v1.LOL, then make the game's data (`data/`) and art
//! (`assets/`) from it in the player's data folder, the same way on Windows, macOS and Linux, without a terminal.
//!
//! The game's folder is only read, never written. Nothing is downloaded before [`start`] is called (the player
//! pressed Set up), and every download is pinned and SHA-256-checked ([`Estimate::downloads`] lists them first).
//! Used by the client's setup screens, by `rusty1v1 --setup <folder>` / `rusty1v1-server --setup <folder>`
//! ([`run_headless`]) and by `tools/gen-data.sh` (developers).
#![forbid(unsafe_code)]

mod fetch;
mod find;
mod pack;
mod pins;
mod run;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Bump when the data or art the setup writes changes, so older folders count as out of date.
pub const FORMAT: u32 = 1;

/// The Unity version of the build the pipeline was made and checked with.
pub const UNITY: &str = "2022.3.53f1";

/// Where 1v1.LOL is: the folder that holds `1v1_LOL_Data/`.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Game(PathBuf),
    /// A 1v1.LOL, but a build the pipeline does not support: `found` is its Unity version (or what was read).
    WrongBuild {
        dir: PathBuf,
        found: String,
    },
    NotFound,
}

/// The remembered location if it still holds the game, else Steam's libraries (every OS).
pub fn find() -> Found {
    find::find()
}

/// A folder the player picked: the game's folder, its `1v1_LOL_Data`, or a parent of the game's folder.
pub fn check(picked: &Path) -> Found {
    find::check(picked)
}

/// The player's own data folder: `%LOCALAPPDATA%\rusty1v1LOL` (Windows), `~/Library/Application
/// Support/rusty1v1LOL` (macOS), `$XDG_DATA_HOME/rusty1v1LOL` or `~/.local/share/rusty1v1LOL` (Linux).
pub fn player_dir() -> Option<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME")
            .filter(|d| d.is_absolute())
            .or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    Some(base?.join("rusty1v1LOL"))
}

/// What the setup remembers (`<player dir>/setup.ron`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    /// The game's folder, found or picked.
    pub game: Option<PathBuf>,
    /// [`FORMAT`] of the files there, once a setup finished.
    pub format: Option<u32>,
}

impl Saved {
    /// What `<dir>/setup.ron` holds; nothing when it is missing or unreadable.
    pub fn load(dir: &Path) -> Saved {
        std::fs::read_to_string(dir.join("setup.ron"))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let text =
            ron::ser::to_string_pretty(self, Default::default()).map_err(std::io::Error::other)?;
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("setup.ron"), text + "\n")
    }
}

/// Whether `dir` (a player data folder) holds `data/` (and `assets/`, with `art`) made by this [`FORMAT`]
/// (its [`Saved::format`]).
pub fn ready(dir: &Path, art: bool) -> bool {
    Saved::load(dir).format == Some(FORMAT)
        && dir.join("data/modes.ron").is_file()
        && (!art || dir.join("assets/manifest.ron").is_file())
}

/// One thing the setup downloads, shown to the player before it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// In plain words, e.g. "Python 3.12 (runs the converters)".
    pub what: String,
    /// The host it comes from, e.g. "github.com".
    pub from: String,
    pub bytes: u64,
}

/// What a setup will take on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub minutes: u32,
    /// Disk space needed while it runs (the temporary files included).
    pub disk_bytes: u64,
    /// What the work folder holds at the end (the tools, the export, the tables): what [`Options::keep`] keeps.
    pub temp_bytes: u64,
    pub downloads: Vec<Download>,
}

/// The estimate for this computer, or why the setup cannot run here (e.g. no tool builds for this OS and CPU).
pub fn estimate(art: bool) -> Result<Estimate, String> {
    let pins = run::pins()?;
    let steps = run::steps(pins, art);
    let mut downloads: Vec<Download> = Vec::new();
    for p in pins {
        let what = match p.kind {
            pins::Kind::Python => format!("Python {} (runs the converters)", pins::PYTHON),
            pins::Kind::Dotnet => format!(".NET runtime {} (reads the game's code)", pins::DOTNET),
            pins::Kind::AssetRipper => {
                format!("AssetRipper {} (reads the game's files)", pins::ASSETRIPPER)
            }
            pins::Kind::Package => {
                "UnityPy and the packages it needs (read the game's files)".to_owned()
            }
        };
        match downloads.iter_mut().find(|d| d.what == what) {
            Some(d) => d.bytes += p.bytes,
            None => downloads.push(Download {
                from: p.url.split('/').nth(2).unwrap_or_default().to_owned(),
                what,
                bytes: p.bytes,
            }),
        }
    }
    Ok(Estimate {
        minutes: steps.iter().map(|s| s.minutes).sum::<f32>().ceil() as u32,
        disk_bytes: steps.iter().map(|s| s.bytes).sum(),
        // The data and the art leave the work folder; the downloaded archives are deleted once unpacked.
        temp_bytes: steps
            .iter()
            .filter(|s| !matches!(s.id, "data" | "art" | "sounds"))
            .map(|s| s.bytes)
            .sum::<u64>()
            - pins.iter().map(|p| p.bytes).sum::<u64>(),
        downloads,
    })
}

#[derive(Clone, Debug)]
pub struct Options {
    /// The game's folder (only read).
    pub game: PathBuf,
    /// Where the data files go (`<player dir>/data`, or a server's `--data`).
    pub data: PathBuf,
    /// Where the art and sounds go (`<player dir>/assets`); `None` for a server, which needs only data.
    pub assets: Option<PathBuf>,
    /// The temporary folder: downloaded tools, the export, the tables (`<player dir>/setup-temp`).
    pub work: PathBuf,
    /// Keep `work` afterwards (the player ticked the box); else it is deleted when the setup is done. With `assets`
    /// (the client), [`Saved`] is written into the parent of `data` (the player dir) when the setup is done.
    pub keep: bool,
    /// Redo every step, even those a run before finished.
    pub fresh: bool,
}

/// A step in plain words and where the whole setup is.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// 0 to 1 for the whole setup.
    pub fraction: f32,
    /// e.g. "Reading the game's files".
    pub step: String,
    pub elapsed: Duration,
    pub remaining: Option<Duration>,
}

/// Why it stopped: plain words first, then the technical log.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// e.g. "Not enough disk space: free 3 GB on drive C: and press Try again".
    pub plain: String,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress(Progress),
    /// A line of the technical log.
    Line(String),
    Done,
    Failed(Failure),
    Cancelled,
}

/// A setup running on its own thread; the window polls it every frame.
pub struct Running {
    events: std::sync::mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Every event since the last call.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
    /// Stops the running step (and its child processes); a [`Event::Cancelled`] follows. Dropping a `Running`
    /// cancels and waits for that, so the tools (processes of their own) never outlive the game.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the setup on its own thread.
pub fn start(options: Options) -> Running {
    start_with(options, None)
}

/// Unpacks a zip of finished files ([`save_zip`]) into the player folder `dir`, checked first; `game`: the player's
/// own 1v1.LOL. When anything is wrong with it, the files that were there stay.
pub fn load_zip(zip: PathBuf, dir: PathBuf, game: PathBuf) -> Running {
    spawn(move |tx, cancel| {
        let mut job = pack::Job::new(tx, cancel);
        run::ended(pack::load(&zip, &dir, &game, &mut job))
    })
}

/// Writes the finished files of the player folder `dir` into the zip `to`.
pub fn save_zip(dir: PathBuf, to: PathBuf) -> Running {
    spawn(move |tx, cancel| {
        let mut job = pack::Job::new(tx, cancel);
        run::ended(pack::save(&dir, &to, &mut job))
    })
}

fn start_with(options: Options, dev: Option<run::Dev>) -> Running {
    spawn(move |tx, cancel| run::Runner::new(options, dev, tx, cancel).run())
}

/// Runs `job` on its own thread; what it returns is the last event.
fn spawn(
    job: impl FnOnce(std::sync::mpsc::Sender<Event>, Arc<AtomicBool>) -> Event + Send + 'static,
) -> Running {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let thread = std::thread::spawn(move || {
        let end = tx.clone();
        let event = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(tx, flag)))
            .unwrap_or_else(|_| {
                Event::Failed(Failure {
                    plain: "The setup stopped: press Try again".into(),
                    details: "the setup's thread panicked".into(),
                })
            });
        let _ = end.send(event);
    });
    Running {
        events: rx,
        cancel,
        thread: Some(thread),
    }
}

/// `--setup <folder>`: the same steps, printing progress lines; `Err` says why it stopped. Ctrl-C cancels.
pub fn run_headless(options: Options) -> Result<(), String> {
    wait(start(options))
}

/// `tools/gen-data.sh`: a developer's run in the repository `root` (data to `data/original/`, art to
/// `ignored/assets/`, the work in `ignored/`), with Python, the packages and AssetRipper downloaded like a player's
/// and the .NET programs built with the developer's .NET SDK.
#[doc(hidden)]
pub fn run_dev(root: &Path, game: &Path, bake: Option<PathBuf>, fresh: bool) -> Result<(), String> {
    let options = Options {
        game: game.to_path_buf(),
        data: root.join("data/original"),
        assets: Some(root.join("ignored/assets")),
        work: root.to_path_buf(),
        keep: true,
        fresh,
    };
    wait(start_with(options, Some(run::Dev { bake })))
}

/// Prints a job's progress lines until it ends; `Err` says why it stopped. Ctrl-C cancels.
pub fn wait(running: Running) -> Result<(), String> {
    let cancel = running.cancel.clone();
    // Fails when the program has a handler already: then Ctrl-C ends it without stopping the tools.
    let _ = ctrlc::set_handler(move || cancel.store(true, Ordering::Relaxed));
    let (mut step, mut shown) = (String::new(), 0);
    loop {
        for event in running.poll() {
            match event {
                Event::Progress(p) => {
                    let percent = (p.fraction * 100.0) as u32;
                    if p.step != step || percent >= shown + 5 {
                        let left = p.remaining.map_or(String::new(), |r| {
                            format!(", about {} min left", r.as_secs().div_ceil(60))
                        });
                        println!("[{percent:3}%] {}{left}", p.step);
                        step = p.step;
                        shown = percent - percent % 5;
                    }
                }
                Event::Line(_) => {}
                Event::Done => {
                    println!("[100%] done");
                    return Ok(());
                }
                Event::Failed(f) => return Err(format!("{}\n\n{}", f.plain, f.details)),
                Event::Cancelled => return Err("cancelled".into()),
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_ready() {
        let dir = std::env::temp_dir().join(format!("rusty1v1-setup-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Saved::load(&dir), Saved::default());
        assert!(!ready(&dir, false));
        let saved = Saved {
            game: Some(PathBuf::from("/games/1v1.LOL")),
            format: Some(FORMAT),
        };
        saved.save(&dir).unwrap();
        assert_eq!(Saved::load(&dir), saved);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/modes.ron"), "()").unwrap();
        assert!(ready(&dir, false) && !ready(&dir, true));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/manifest.ron"), "[]").unwrap();
        assert!(ready(&dir, true));
        Saved {
            format: Some(FORMAT - 1),
            ..saved
        }
        .save(&dir)
        .unwrap();
        assert!(!ready(&dir, true), "an older format is out of date");
        std::fs::write(dir.join("setup.ron"), "not ron").unwrap();
        assert_eq!(Saved::load(&dir), Saved::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn estimate_here() {
        if let Ok(e) = estimate(true) {
            assert!(
                e.downloads.len() == 4
                    && e.downloads
                        .iter()
                        .all(|d| d.bytes > 0 && !d.from.is_empty())
            );
            assert!(e.minutes > estimate(false).unwrap().minutes);
            assert!(e.temp_bytes > 6_000_000_000 && e.temp_bytes < e.disk_bytes);
        }
    }
}
