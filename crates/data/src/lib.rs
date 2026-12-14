//! Typed game data for rusty1v1LOL.
//!
//! Every table lives in a human-editable RON file under `data/original/`
//! (regenerated from `ignored/re/**` by `cargo run -p datagen`). Load a file with
//! [`io::load`], check it with its `validate()`, write it back with [`io::to_ron`]
//! (the one formatting used everywhere, so output is byte-stable).
//! Source of truth for every value: `docs/map/*` (Task 01).
#![forbid(unsafe_code)]

pub mod animator;
pub mod bots;
pub mod building;
pub mod combat;
pub mod coords;
pub mod curve;
pub mod error;
pub mod hit_poses;
pub mod input;
pub mod io;
pub mod locker;
pub mod map;
pub mod modes;
pub mod player;
pub mod progression;
pub mod props;
pub mod rewards;
pub mod skins;
pub mod training;
pub mod ui;
pub mod zombies;

use error::ensure;
pub use error::DataError;

use std::path::Path;

/// File names inside the data directory, relative to it (`data/original/`).
pub mod files {
    pub const MODES: &str = "modes.ron";
    pub const WEAPONS: &str = "weapons.ron";
    pub const ARMOR: &str = "armor.ron";
    pub const ABILITIES: &str = "abilities.ron";
    pub const BUILDING: &str = "building.ron";
    pub const PLAYER: &str = "player.ron";
    pub const INPUT_ACTIONS: &str = "input_actions.ron";
    pub const PRACTICE_MAP: &str = "maps/practice.ron";
    /// The player's Animator graph (`sim::animator`; the client draws with it too).
    pub const ANIMATOR: &str = "animator.ron";
    /// The bones under the hit colliders in every clip of that graph (Task 23, `sim::rig`).
    pub const HIT_POSES: &str = "hit_poses.ron";
    /// The player skins (ids and numbers; the art is not data).
    pub const SKINS: &str = "skins.ron";
    /// The bots' difficulty tables (Task 12).
    pub const BOTS: &str = "bots.ron";
    /// The locker's pickaxes, emotes and stickers (Task 13; ids and numbers, the art is not data).
    pub const LOCKER: &str = "locker.ron";
    /// The offline training scenes' targets and tutorials (Task 12).
    pub const TRAINING: &str = "training.ron";
    /// The Zombies modes' waves and zombies (Task 12; read by `sim::zombies`, not part of
    /// [`DataPack`](crate::DataPack)).
    pub const ZOMBIES: &str = "zombies.ron";
    /// Explosions, projectile prefabs, explosive props and moving platforms (Task 13; read by
    /// `sim::projectile`, not part of [`DataPack`](crate::DataPack)).
    pub const PROPS: &str = "props.ron";
    /// Client-only: the original's menu, HUD and result-screen layouts. Not part of
    /// [`DataPack`](crate::DataPack) (the server never draws).
    pub const UI: &str = "ui.ron";
    /// Trophies and the rank road (Task 14; embedded by `rusty1v1_protocol::api::progression`).
    pub const PROGRESSION: &str = "progression.ron";
    /// What players earn (Task 18; every value inferred, so hand-written under `data/inferred/`, not generated;
    /// embedded by `rusty1v1_protocol::api::rewards`).
    pub const REWARDS: &str = "rewards.ron";
    /// The other playable map scenes (`docs/port/modes-plan.md` §3), `maps/<Scene>.ron`.
    pub const MAPS: [&str; 23] = [
        "maps/NormalMapZone.ron",
        "maps/Custom1v1Map.ron",
        "maps/BoxFight.ron",
        "maps/BoxFight_Teams.ron",
        "maps/BoxFight_Big.ron",
        "maps/Cubes.ron",
        "maps/BR_City.ron",
        "maps/BR_Western.ron",
        "maps/BR_Dragons_Island.ron",
        "maps/Mini_BR_City.ron",
        "maps/BR_Practice_City.ron",
        "maps/Clash_City.ron",
        "maps/Clash_Western.ron",
        "maps/Zombies.ron",
        "maps/LOLBall_Arena.ron",
        "maps/LOLBall_City.ron",
        "maps/LOLBall_Western.ron",
        "maps/Farm.ron",
        "maps/CityMap.ron",
        "maps/AimTrainer.ron",
        "maps/WeaponTestOffline.ron",
        "maps/ShortTutorial.ron",
        "maps/LongTutorial.ron",
    ];
    /// Every file [`DataPack`](crate::DataPack) loads but the maps.
    pub const TABLES: [&str; 17] = [
        MODES,
        WEAPONS,
        ARMOR,
        ABILITIES,
        BUILDING,
        PLAYER,
        INPUT_ACTIONS,
        PRACTICE_MAP,
        ANIMATOR,
        HIT_POSES,
        SKINS,
        BOTS,
        TRAINING,
        LOCKER,
        ZOMBIES,
        PROPS,
        PROGRESSION,
    ];
    /// Every file [`DataPack`](crate::DataPack) loads.
    pub fn all() -> impl Iterator<Item = &'static str> {
        MAPS.into_iter().chain(TABLES)
    }
}

/// Every table of a data directory, loaded and typed.
#[derive(Debug, Clone, PartialEq)]
pub struct DataPack {
    pub modes: modes::ModesFile,
    pub weapons: combat::WeaponsFile,
    pub armor: combat::ArmorFile,
    pub abilities: combat::AbilitiesFile,
    pub building: building::BuildingFile,
    pub player: player::PlayerFile,
    pub input_actions: input::InputActionsFile,
    pub practice_map: map::MapLayout,
    /// The other maps ([`files::MAPS`]), in that order.
    pub maps: Vec<map::MapLayout>,
    /// The player's Animator: what the client draws and where the sim's hit colliders stand.
    pub animator: animator::AnimatorFile,
    pub hit_poses: std::sync::Arc<hit_poses::HitPosesFile>,
    /// The player skins: drawing only, but the server checks the id a player asks for.
    pub skins: skins::SkinsFile,
    pub bots: bots::BotsFile,
    pub training: training::TrainingFile,
    /// Pickaxes, emotes and stickers: the server checks the ids, the sim times the emotes.
    pub locker: locker::LockerFile,
    pub zombies: zombies::ZombiesFile,
    pub props: props::PropsFile,
    pub progression: progression::ProgressionFile,
}

/// The tables that code without a [`DataPack`] in hand reads (the sim's bots, training scenes, props and zombies,
/// the backend's rank road): those of the pack the program loaded ([`DataPack::share`]).
#[derive(Debug, Clone)]
pub struct Shared {
    pub bots: bots::BotsFile,
    pub training: training::TrainingFile,
    pub zombies: zombies::ZombiesFile,
    pub props: props::PropsFile,
    pub progression: progression::ProgressionFile,
}

static SHARED: std::sync::OnceLock<Shared> = std::sync::OnceLock::new();

/// The shared tables. A program that never called [`DataPack::share`] (tests, tools) gets the source tree's
/// `data/original`; without one it stops and says how to make it.
pub fn shared() -> &'static Shared {
    fn parse<T: serde::de::DeserializeOwned>(name: &str) -> T {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/original")
            .join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{}: {e}. Make the game data with tools/gen-data.sh (docs/port/datapack.md)",
                path.display()
            )
        });
        io::from_ron(&text, Path::new(name)).unwrap_or_else(|e| panic!("{e}"))
    }
    SHARED.get_or_init(|| Shared {
        bots: parse(files::BOTS),
        training: parse(files::TRAINING),
        zombies: parse(files::ZOMBIES),
        props: parse(files::PROPS),
        progression: parse(files::PROGRESSION),
    })
}

impl DataPack {
    /// Loads every file of `dir` (e.g. `data/original`). Does not validate.
    pub fn load_dir(dir: &Path) -> Result<Self, DataError> {
        Self::load_with(|name| {
            let path = dir.join(name);
            std::fs::read_to_string(&path).map_err(|source| DataError::Io { path, source })
        })
    }

    /// Builds the pack from file texts, for callers without a file system (the web client):
    /// `read` gets each name in [`files::ALL`]. Does not validate.
    pub fn load_with(
        mut read: impl FnMut(&str) -> Result<String, DataError>,
    ) -> Result<Self, DataError> {
        fn parse<T: serde::de::DeserializeOwned>(
            read: &mut impl FnMut(&str) -> Result<String, DataError>,
            name: &str,
        ) -> Result<T, DataError> {
            io::from_ron(&read(name)?, Path::new(name))
        }
        let r = &mut read;
        Ok(Self {
            modes: parse(r, files::MODES)?,
            weapons: parse(r, files::WEAPONS)?,
            armor: parse(r, files::ARMOR)?,
            abilities: parse(r, files::ABILITIES)?,
            building: parse(r, files::BUILDING)?,
            player: parse(r, files::PLAYER)?,
            input_actions: parse(r, files::INPUT_ACTIONS)?,
            practice_map: parse(r, files::PRACTICE_MAP)?,
            maps: files::MAPS
                .iter()
                .map(|f| parse(r, f))
                .collect::<Result<_, _>>()?,
            animator: parse(r, files::ANIMATOR)?,
            hit_poses: std::sync::Arc::new(parse(r, files::HIT_POSES)?),
            skins: parse(r, files::SKINS)?,
            bots: parse(r, files::BOTS)?,
            training: parse(r, files::TRAINING)?,
            locker: parse(r, files::LOCKER)?,
            zombies: parse(r, files::ZOMBIES)?,
            props: parse(r, files::PROPS)?,
            progression: parse(r, files::PROGRESSION)?,
        })
    }

    /// Makes this pack's tables the [`shared`] ones; the server and the client call it once, after loading. A
    /// second call, or one after [`shared`] was first read, changes nothing.
    pub fn share(&self) {
        let _ = SHARED.set(Shared {
            bots: self.bots.clone(),
            training: self.training.clone(),
            zombies: self.zombies.clone(),
            props: self.props.clone(),
            progression: self.progression.clone(),
        });
    }

    /// Validates every table on its own, then the references between tables.
    pub fn validate(&self) -> Result<(), DataError> {
        self.modes.validate()?;
        self.weapons.validate()?;
        self.armor.validate()?;
        self.abilities.validate()?;
        self.building.validate()?;
        self.player.validate()?;
        self.input_actions.validate()?;
        self.practice_map.validate()?;
        for m in &self.maps {
            m.validate()?;
        }
        self.animator.validate()?;
        self.hit_poses.validate()?;
        self.skins.validate()?;
        self.locker.validate()?;
        self.validate_cross()
    }

    /// Cross-file rules. Every weapon reference is a full weapon `id` (`lol.1v1.weapons.*`),
    /// never an asset name: the shipped `WeaponStatsDatabase` and `ModesProperties` only use ids.
    fn validate_cross(&self) -> Result<(), DataError> {
        let (m, w, l) = (&self.modes, &self.weapons, &self.modes.loadout);
        let lists = [
            ("loadout.default_loadout", &l.default_loadout),
            ("loadout.default_kit", &l.default_kit),
        ];
        let per_mode = m
            .modes
            .iter()
            .map(|x| (x.mode_name.as_str(), &x.starting_weapons));
        for (what, ids) in lists.into_iter().chain(per_mode) {
            for id in ids.iter() {
                ensure(w.by_id(id).is_some(), || {
                    format!("modes {what}: weapon {id:?} is not an id in weapons.ron")
                })?;
            }
        }
        ensure(w.by_id(&l.loadout_melee_weapon).is_some(), || {
            format!(
                "modes loadout.loadout_melee_weapon {:?} is not an id in weapons.ron",
                l.loadout_melee_weapon
            )
        })?;
        // Both files read the same WeaponStatsDatabase fields; an edit to one must reach the other.
        ensure(
            l.default_kit == w.starting_weapons
                && l.default_loadout == w.default_loadout
                && l.loadout_melee_weapon == w.loadout_melee_weapon,
            || "modes.loadout and weapons.ron disagree on the WeaponStatsDatabase lists".into(),
        )?;
        ensure(
            m.min_respawn_time == self.player.health.min_respawn_time,
            || {
                format!(
                    "modes.min_respawn_time {} != player.health.min_respawn_time {}",
                    m.min_respawn_time, self.player.health.min_respawn_time
                )
            },
        )?;

        for map in std::iter::once(&self.practice_map).chain(&self.maps) {
            self.validate_map(map)?;
        }
        // The bots' emotes (`BotsManager._botsInitializationData[i].BotEmotesIds`) play from `locker.ron`.
        for b in self.bots.managers.iter().flat_map(|m| &m.bots) {
            for id in &b.emotes {
                ensure(self.locker.emote(id).is_some(), || {
                    format!("bots: emote {id:?} is not in locker.ron")
                })?;
            }
        }
        Ok(())
    }

    /// The layout of a scene (`ScenePool` names: `NormalMap`, `BoxFight`...), if it is in the pack.
    pub fn map(&self, scene: &str) -> Option<&map::MapLayout> {
        std::iter::once(&self.practice_map)
            .chain(&self.maps)
            .find(|m| m.scene.rsplit('/').next() == Some(scene))
    }

    fn validate_map(&self, map: &map::MapLayout) -> Result<(), DataError> {
        let m = &self.modes;
        let mode = m.mode(&map.mode).ok_or_else(|| {
            DataError::Invalid(format!("maps: mode {:?} not in modes.ron", map.mode))
        })?;
        // The map keeps the scene path (`Maps/NormalMap`), ScenePool the bare scene name.
        let scene = map.scene.rsplit('/').next().unwrap_or_default();
        ensure(mode.scene_pool.iter().any(|s| s.scene == scene), || {
            format!(
                "maps: scene {:?} not in the scene_pool of mode {:?}",
                map.scene, map.mode
            )
        })?;
        // Unity has one layer table; a layer both files name must have the same index.
        for ml in &map.layers {
            if let Some(bl) = self.building.layers.iter().find(|b| b.name == ml.name) {
                ensure(bl.index == ml.index, || {
                    format!(
                        "layer {:?}: index {} in maps vs {} in building.ron",
                        ml.name, ml.index, bl.index
                    )
                })?;
            }
        }
        ensure(
            map.non_buildable
                .iter()
                .all(|b| b.layer == building::NON_BUILDABLE_LAYER),
            || {
                format!(
                    "maps: non_buildable volume not on layer {}",
                    building::NON_BUILDABLE_LAYER
                )
            },
        )
    }
}
