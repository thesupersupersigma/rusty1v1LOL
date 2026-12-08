//! `bots.ron` from the three `BotDifficultySettings` assets (`docs/map/modes.md` §9).
use crate::util::{export, ron};
use crate::{Output, Res};
use rusty1v1_data::bots::{BotDifficulty, BotsFile};
use rusty1v1_data::files;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let dir = export(re).join("Assets/MonoBehaviour");
    let mut difficulties = Vec::new();
    for (level, name) in [(1, "Easy"), (2, "Medium"), (3, "Hard")] {
        let path = dir.join(format!("{name}BotDifficulty.asset"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let f = |k: &str| -> Res<f32> {
            let key = format!("{k}:");
            text.lines()
                .find_map(|l| l.trim().strip_prefix(key.as_str()))
                .ok_or_else(|| format!("{}: no {k}", path.display()))?
                .trim()
                .parse::<f32>()
                .map_err(|e| format!("{}: {k}: {e}", path.display()).into())
        };
        difficulties.push(BotDifficulty {
            name: name.to_owned(),
            level,
            max_view_distance: f("MaxViewDistance")?,
            horizontal_field_of_view: f("HorizontalFieldOfViewAngle")?,
            vertical_field_of_view: f("VerticalFieldOfViewAngle")?,
            shooting_hit_chance: f("ShootingHitChance")?,
            melee_hit_chance: f("MeleeHitChance")?,
            target_detection_distance: f("TargetDetectionDistance")?,
            target_loss_distance: f("TargetLossDistance")?,
            shooting_start_distance: f("ShootingStartDistance")?,
            rushing_target_speed: f("RushingTargetSpeed")?,
            shooting_player_speed: f("ShootingPlayerSpeed")?,
            min_shooting_distance: f("MinShootingDistance")?,
            exit_strafe_distance: f("ExitStrafeDistance")?,
            min_strafe_speed: f("MinStrafeSpeed")?,
            max_strafe_speed: f("MaxStrafeSpeed")?,
            chance_to_shoot_back_at_opponent: f("ChanceToShootBackAtOpponent")?,
        });
    }
    Ok(vec![Output {
        rel: files::BOTS,
        text: ron(&BotsFile { difficulties })?,
    }])
}
