//! `bots.ron`: the Battle Royale bots' difficulty tables (`EXP/MonoBehaviour/{Easy,Medium,Hard}BotDifficulty.asset`,
//! `BotDifficultySettings`, `docs/map/modes.md` §9).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BotsFile {
    /// Easy (1), Medium (2), Hard (3): `BotDifficulty` values.
    pub difficulties: Vec<BotDifficulty>,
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
