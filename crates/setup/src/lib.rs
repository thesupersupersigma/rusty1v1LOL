//! The setup (Task 28): find the player's own copy of 1v1.LOL, then make the game's data (`data/`) and art
//! (`assets/`) from it in the player's data folder, the same way on Windows, macOS and Linux, without a terminal.
//!
//! The game's folder is only read, never written. Nothing is downloaded before [`start`] is called (the player
//! pressed Set up), and every download is pinned and SHA-256-checked ([`Estimate::downloads`] lists them first).
//! Used by the client's setup screens, by `rusty1v1 --setup <folder>` / `rusty1v1-server --setup <folder>`
//! ([`run_headless`]) and by `tools/gen-data.sh` (developers).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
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
    Found::NotFound
}

/// A folder the player picked: the game's folder, its `1v1_LOL_Data`, or a parent of the game's folder.
pub fn check(_picked: &Path) -> Found {
    Found::NotFound
}

/// The player's own data folder: `%LOCALAPPDATA%\rusty1v1LOL` (Windows), `~/Library/Application
/// Support/rusty1v1LOL` (macOS), `$XDG_DATA_HOME/rusty1v1LOL` or `~/.local/share/rusty1v1LOL` (Linux).
pub fn player_dir() -> Option<PathBuf> {
    None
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
    pub fn load(_dir: &Path) -> Saved {
        Saved::default()
    }
    pub fn save(&self, _dir: &Path) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether `dir` (a player data folder) holds `data/` (and `assets/`, with `art`) made by this [`FORMAT`]
/// (its [`Saved::format`]).
pub fn ready(_dir: &Path, _art: bool) -> bool {
    false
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
    pub downloads: Vec<Download>,
}

/// The estimate for this computer, or why the setup cannot run here (e.g. no tool builds for this OS and CPU).
pub fn estimate(_art: bool) -> Result<Estimate, String> {
    Err("not built yet".into())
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
    /// Keep `work` afterwards (the player ticked the box); else it is deleted when the setup is done.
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
}

impl Running {
    /// Every event since the last call.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
    /// Stops the running step (and its child processes); a [`Event::Cancelled`] follows.
    pub fn cancel(&self) {}
}

/// Starts the setup on its own thread.
pub fn start(_options: Options) -> Running {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(Event::Failed(Failure {
        plain: "not built yet".into(),
        details: String::new(),
    }));
    Running { events: rx }
}

/// `--setup <folder>`: the same steps, printing progress lines; `Err` says why it stopped.
pub fn run_headless(_options: Options) -> Result<(), String> {
    Err("not built yet".into())
}
