//! `bots.ron`: the Battle Royale bots' difficulty tables (`EXP/MonoBehaviour/{Easy,Medium,Hard}BotDifficulty.asset`,
//! `BotDifficultySettings`, `docs/map/modes.md` §9) and each BR scene's `BotsManager` (`docs/port/modes-bots.md`).
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotsFile {
    /// Easy (1), Medium (2), Hard (3): `BotDifficulty` values.
    pub difficulties: Vec<BotDifficulty>,
    /// The `BotsManager` of each Battle Royale scene that has one (Mini_BR_City has none).
    #[serde(default)]
    pub managers: Vec<BotsManager>,
    /// `NicknamesGenerator._nicknames` (`EXP/Resources/NicknamesGenerator.asset`): the bots' names.
    #[serde(default)]
    pub nicknames: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotDifficulty {
    pub name: String,
    /// `BotDifficulty` enum value (`BotsManager._botsDifficulties` key).
    pub level: u8,
    /// `BotViewProperties`.
    pub max_view_distance: f32,
    pub horizontal_field_of_view: f32,
    pub vertical_field_of_view: f32,
    pub shooting_hit_chance: f32,
    pub melee_hit_chance: f32,
    pub target_detection_distance: f32,
    pub target_loss_distance: f32,
    pub shooting_start_distance: f32,
    pub rushing_target_speed: f32,
    pub shooting_player_speed: f32,
    pub min_shooting_distance: f32,
    pub exit_strafe_distance: f32,
    pub min_strafe_speed: f32,
    pub max_strafe_speed: f32,
    pub chance_to_shoot_back_at_opponent: f32,
}

/// `JustPlay.Bots.BotsManager`'s scene values (Bevy space).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotsManager {
    /// The scene, as `MapLayout::scene` (`Maps/Battle_Royale/BR_City`).
    pub scene: String,
    /// `_defaultBotsDifficulty` (the difficulty offline).
    pub default_difficulty: u8,
    /// `_spawnPoint`: where bot `i` appears.
    pub spawn_points: Vec<Vec3>,
    /// `_botsInitializationData`, by bot index.
    pub bots: Vec<BotInit>,
    /// `_botsLoadoutData` in the scene's key order: the first whose `min_power_score` the room's average
    /// power score reaches is used (`UsesLoadout` modes).
    pub loadouts: Vec<BotLoadout>,
    /// `_loadoutLevelMult`, `_loadoutMinLevel`, `_loadoutMaxLevel`.
    pub loadout_level_mult: f32,
    pub loadout_min_level: i32,
    pub loadout_max_level: i32,
}

/// `BotInitializationData`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotInit {
    /// `BotPaths`: each `NodePath`'s waypoints (`GetNodes`: its active descendants, depth first).
    pub paths: Vec<Vec<Vec3>>,
    /// `BotEmotesIds`.
    pub emotes: Vec<String>,
    /// `BotWeaponsIds` (modes without `UsesLoadout`).
    pub weapons: Vec<String>,
    /// `BotSkins`.
    pub skins: Vec<String>,
}

/// `BotLoadoutData` under its dictionary key.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotLoadout {
    pub min_power_score: i32,
    /// `WeaponPool` / `ArmorPool` item ids (their stored `ItemLevel` is overwritten by `GetLoadoutSlot`).
    pub weapons: Vec<String>,
    pub armors: Vec<String>,
}
