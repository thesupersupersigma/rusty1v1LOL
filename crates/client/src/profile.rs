//! The player's profile: what the original keeps on its servers (`ServerUser`: nickname, equipped skin,
//! `Settings`, `GeneralData.Stats`) plus what it keeps in `PlayerPrefs` (the last mode, the settings),
//! kept locally until there is a backend (`docs/port/ui.md` §7): a RON file in the user's config
//! folder natively, `localStorage` in the browser. A backend replaces [`Store`].
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `SettingsPanel`'s PC settings with their defaults (`DEC/SettingsPanel.cs:360-390`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Mouse sensitivity slider, x and y (0.28).
    pub sensitivity: [f32; 2],
    /// `ZoomedInMultiplier` (aiming) and `SniperZoomedInMultiplier` (through a scope), 1 each.
    pub aim: f32,
    pub sniper_aim: f32,
    pub invert_y: bool,
    pub auto_open_doors: bool,
    pub edit_on_release: bool,
    pub reset_edit_without_confirm: bool,
    pub scroll_wheel_reset: bool,
    pub show_fps: bool,
    pub streamer_mode: bool,
    /// Game sounds (1) and music (0.5).
    pub sfx_volume: f32,
    pub music_volume: f32,
    /// The colour slider (0.6).
    pub color: f32,
    /// Quality level: High (2) on Steam, so natively; Low (0, no shadows) in the browser build
    /// (`_webQualitySettings.Init(PlatformManager.IsSteam ? 2 : 0)`, `DEC/SettingsPanel.cs:373`).
    pub quality: u8,
    /// FPS limit, an index of `SettingsPanel.FpsArray` (30, 60, 120, 144, 300): 144 on Steam
    /// (`Utils.CheckDefaultFPS`, `Justplay/Utils/Utils.cs:328-339`).
    pub fps_limit: usize,
    /// The player's key bindings by action pole (`input::pole`, `15+`) to a Rewired element name, `""`
    /// for none; the original's for the others (`RebindManager`, saved by Rewired's user data store).
    pub bindings: BTreeMap<String, String>,
    /// The Controller tab (`ControllerSettings`).
    pub pad: PadSettings,
}

/// `ControllerSettings`' web settings with their defaults (`DEC/ControllerSettings.cs:150-161`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PadSettings {
    /// `ControllerSensitivity` (0.35) and `ControllerAimSensitivity` (0.28), shown as percents.
    pub sensitivity: f32,
    pub aim: f32,
    /// `ControllerSensitivityBuildMultiplier`, `...EditMultiplier`, `...YAxisMultiplier` (1 each).
    pub build: f32,
    pub edit: f32,
    pub y_axis: f32,
    /// `ResetEditWithoutConfirm`, `LookAcceleration`, `AutoAim` (aim assist), `EditOnRelease`: all on.
    pub reset_edit_without_confirm: bool,
    pub look_acceleration: bool,
    pub auto_aim: bool,
    pub edit_on_release: bool,
    /// `ControllerSettings.AimAssistSettings.UseLegacyAimAssist` (Task 20): the "magnetic" aim assist instead of
    /// the follower. Off, as the original's code has it (its remote config could turn it on); no screen sets it.
    pub legacy_aim_assist: bool,
    /// The player's gamepad bindings by `pad::pole` (`0:2+`: map category, action, pole) to a Rewired
    /// element name, `""` for none; the original's for the others.
    pub bindings: BTreeMap<String, String>,
}

impl Default for PadSettings {
    fn default() -> Self {
        Self {
            sensitivity: 0.35,
            aim: 0.28,
            build: 1.0,
            edit: 1.0,
            y_axis: 1.0,
            reset_edit_without_confirm: true,
            look_acceleration: true,
            auto_aim: true,
            edit_on_release: true,
            legacy_aim_assist: false,
            bindings: BTreeMap::new(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sensitivity: [0.28, 0.28],
            aim: 1.0,
            sniper_aim: 1.0,
            invert_y: false,
            auto_open_doors: true,
            edit_on_release: true,
            reset_edit_without_confirm: true,
            scroll_wheel_reset: false,
            show_fps: false,
            streamer_mode: false,
            sfx_volume: 1.0,
            music_volume: 0.5,
            color: 0.6,
            quality: if cfg!(target_arch = "wasm32") { 0 } else { 2 },
            fps_limit: 3,
            bindings: BTreeMap::new(),
            pad: PadSettings::default(),
        }
    }
}

/// The original's result and stats rules live with the protocol: the game server counts with them too
/// (`rusty1v1_protocol::api`, `docs/port/backend.md`).
pub use rusty1v1_protocol::api::{MatchResult, Stats};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Resource)]
#[serde(default)]
pub struct Profile {
    /// The nickname; `None` until the player chose one (the name screen shows then).
    pub name: Option<String>,
    /// The equipped skin, an id of `skins.ron`; `None` is the starting default.
    pub skin: Option<String>,
    /// The equipped pickaxe, an id of `locker.ron`; `None` is the default (`EquippedWeaponSkins`).
    pub pickaxe: Option<String>,
    /// The champion played, an id of `abilities.ron` (`UserChampions.SelectedChampion`); `None` is the default
    /// (Quick, `GameProperties.DefaultChampion`). Task 16.
    pub champion: Option<String>,
    /// The skin equipped per champion, champion id → skin id (`ServerSkinsEntry.EquippedChampionSkins`; a champion
    /// without one wears its default skin, `GetEquippedChampionSkin`). Task 16, `champions.rs`.
    pub champion_skins: BTreeMap<String, String>,
    /// The emote wheel's slots, ids of `locker.ron` (`""`: empty); `None` is the default wheel
    /// (`ServerUser.Skins.EquippedEmotes`).
    pub emotes: Option<Vec<String>>,
    /// The selected mode (`ChangeModeButton.LAST_USED_MODE_KEY`).
    pub mode: String,
    /// The game server (web: set in the settings; empty = the page's host, port 9800).
    pub server: String,
    pub settings: Settings,
    pub stats: Stats,
    /// The team picked in the lobby's team dropdown (`CanSelectTeamInLobby` modes); `None` = not picked.
    pub team: Option<u8>,
    /// This device's guest token per backend (`/api/v1` address), on LAN servers with guest accounts
    /// (`account.rs`); behind Cloudflare Access there is none.
    pub guest_tokens: BTreeMap<String, String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: None,
            skin: None,
            pickaxe: None,
            champion: None,
            champion_skins: BTreeMap::new(),
            emotes: None,
            mode: DEFAULT_MODE.into(),
            server: String::new(),
            settings: Settings::default(),
            team: None,
            stats: Stats::default(),
            guest_tokens: BTreeMap::new(),
        }
    }
}

/// The mode selected on a first launch: the original's is `1v1_Clash` online and `Practice` offline
/// (`GameProperties.asset`); this port plays `1v1` online (`docs/port/ui.md` §3).
pub const DEFAULT_MODE: &str = "1v1";

/// Where a profile is kept.
pub trait Store: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, text: &str) -> Result<(), String>;
}

impl Profile {
    /// The stored profile, or a new one when there is none or it does not read (logged).
    pub fn load(store: &dyn Store) -> Self {
        let Some(text) = store.load() else {
            return Self::default();
        };
        ron::from_str(&text).unwrap_or_else(|e| {
            warn!("profile does not read ({e}); starting a new one");
            Self::default()
        })
    }

    pub fn save(&self, store: &dyn Store) {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new())
            .expect("a profile always serializes");
        if let Err(e) = store.save(&text) {
            warn!("profile not saved: {e}");
        }
    }
}

/// The store this build uses, as a resource.
#[derive(Resource)]
pub struct ProfileStore(pub Box<dyn Store>);

/// Native: `$XDG_CONFIG_HOME/rusty1v1LOL/profile.ron` (else `~/.config/...`; `%APPDATA%` on Windows).
#[cfg(not(target_arch = "wasm32"))]
pub struct FileStore(pub std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl FileStore {
    pub fn default_path() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(std::path::PathBuf::from))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config"))
            })?;
        Some(base.join("rusty1v1LOL").join("profile.ron"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Store for FileStore {
    fn load(&self) -> Option<String> {
        std::fs::read_to_string(&self.0).ok()
    }

    fn save(&self, text: &str) -> Result<(), String> {
        if let Some(dir) = self.0.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&self.0, text).map_err(|e| format!("{}: {e}", self.0.display()))
    }
}

/// Web: `localStorage["rusty1v1LOL.profile"]`.
#[cfg(target_arch = "wasm32")]
pub struct WebStore;

#[cfg(target_arch = "wasm32")]
const WEB_KEY: &str = "rusty1v1LOL.profile";

#[cfg(target_arch = "wasm32")]
impl Store for WebStore {
    fn load(&self) -> Option<String> {
        web_sys::window()?
            .local_storage()
            .ok()??
            .get_item(WEB_KEY)
            .ok()?
    }

    fn save(&self, text: &str) -> Result<(), String> {
        web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or("no localStorage")?
            .set_item(WEB_KEY, text)
            .map_err(|e| format!("{e:?}"))
    }
}

/// Nothing kept (a run that must not touch the player's profile: `--screenshot`, `--script`).
pub struct MemoryStore(pub std::sync::Mutex<Option<String>>);

impl Store for MemoryStore {
    fn load(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }

    fn save(&self, text: &str) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = Some(text.to_owned());
        Ok(())
    }
}

/// The store for this run: the real one, or memory for unattended runs.
pub fn store(unattended: bool) -> ProfileStore {
    if unattended {
        return ProfileStore(Box::new(MemoryStore(Default::default())));
    }
    #[cfg(target_arch = "wasm32")]
    {
        ProfileStore(Box::new(WebStore))
    }
    #[cfg(not(target_arch = "wasm32"))]
    match FileStore::default_path() {
        Some(p) => ProfileStore(Box::new(FileStore(p))),
        None => ProfileStore(Box::new(MemoryStore(Default::default()))),
    }
}

/// Saves the profile whenever it changed.
fn save(profile: Res<Profile>, store: Res<ProfileStore>) {
    if profile.is_changed() && !profile.is_added() {
        profile.save(store.0.as_ref());
    }
}

pub struct ProfilePlugin;

impl Plugin for ProfilePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Last,
            save.run_if(resource_exists::<Profile>)
                .run_if(resource_exists::<ProfileStore>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_count_like_the_original() {
        let mut s = Stats::default();
        s.update(MatchResult::Win, "1v1", 0, 1);
        s.update(MatchResult::Win, "1v1", 0, 1);
        assert_eq!((s.consecutive_wins, s.victories["1v1"]), (2, 2));
        s.update(MatchResult::Tie, "1v1", 0, 0);
        assert_eq!(s.consecutive_wins, 0, "a tie ends the streak");
        assert!(!s.defeats.contains_key("1v1"), "a tie is no defeat");
        s.update(MatchResult::Loss, "1v1", 1, 0);
        assert_eq!(
            (s.total_kills, s.total_deaths, s.total_games_played),
            (2, 1, 4)
        );
        assert_eq!(s.victories_in(&["1v1", "Practice"]), 2);
    }

    #[test]
    fn a_profile_survives_its_store() {
        let store = MemoryStore(Default::default());
        assert_eq!(
            Profile::load(&store),
            Profile::default(),
            "nothing kept yet"
        );
        let mut p = Profile {
            name: Some("Super".into()),
            skin: Some("lol.1v1.playerskins.pack.quick.cyber".into()),
            ..Profile::default()
        };
        p.settings.sensitivity = [0.5, 0.4];
        p.settings.bindings.insert("0+".into(), "J".into());
        p.settings.bindings.insert("20+".into(), String::new());
        p.stats.update(MatchResult::Win, "1v1", 0, 1);
        p.save(&store);
        assert_eq!(Profile::load(&store), p);
        // An unreadable profile is a new one, and older files without new fields still read.
        *store.0.lock().unwrap() = Some("garbage".into());
        assert_eq!(Profile::load(&store), Profile::default());
        *store.0.lock().unwrap() = Some("(name: Some(\"Old\"))".into());
        let old = Profile::load(&store);
        assert_eq!(
            (old.name.as_deref(), old.settings.sensitivity),
            (Some("Old"), [0.28, 0.28])
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_file_store_writes_its_folder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/test-profile-{}", std::process::id()));
        let store = FileStore(dir.join("sub/profile.ron"));
        let p = Profile {
            mode: "Practice".into(),
            ..Profile::default()
        };
        p.save(&store);
        assert_eq!(Profile::load(&store), p);
        let _ = std::fs::remove_dir_all(dir);
    }
}
