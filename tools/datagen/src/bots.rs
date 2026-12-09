//! `bots.ron` from the three `BotDifficultySettings` assets (`docs/map/modes.md` §9) and each Battle Royale
//! scene's `BotsManager` (`RE/modes/bots.md` §2, `docs/port/modes-bots.md`).
use crate::scene::Scene;
use crate::util::{export, ron};
use crate::{Output, Res};
use rusty1v1_data::bots::{BotDifficulty, BotInit, BotLoadout, BotsFile, BotsManager};
use rusty1v1_data::coords;
use rusty1v1_data::files;
use serde_json::Value;
use std::path::Path;

/// Scene dumps with a `BotsManager` among the extracted maps (`Mini_BR_City` has none).
const SCENES: &[&str] = &[
    "Battle_Royale__BR_City",
    "Battle_Royale__BR_Western",
    "Battle_Royale__BR_Dragons_Island",
    "Battle_Royale__BR_Practice_City",
];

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
    let managers = SCENES
        .iter()
        .map(|d| manager(re, d).map_err(|e| format!("{d}: {e}").into()))
        .collect::<Res<Vec<_>>>()?;
    let nicknames = nicknames(&export(re).join("Assets/Resources/NicknamesGenerator.asset"))?;
    Ok(vec![Output {
        rel: files::BOTS,
        text: ron(&BotsFile {
            difficulties,
            managers,
            nicknames,
        })?,
    }])
}

/// `NicknamesGenerator._nicknames` (the serialized list, `DEC/NicknamesGenerator.cs:12-13`): one `  - name` line
/// each, YAML single quotes when a name ends in a space (`'Atomic '`).
fn nicknames(path: &Path) -> Res<Vec<String>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let names: Vec<String> = text
        .lines()
        .skip_while(|l| l.trim() != "_nicknames:")
        .skip(1)
        .map_while(|l| l.strip_prefix("  - "))
        .map(
            |n| match n.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')) {
                Some(q) => q.replace("''", "'"),
                None => n.to_owned(),
            },
        )
        .collect();
    if names.is_empty() {
        return Err(format!("{}: no _nicknames", path.display()).into());
    }
    Ok(names)
}

fn manager(re: &Path, dump: &str) -> Res<BotsManager> {
    let jsonl = re.join(format!("modes/scene_components/{dump}.jsonl"));
    let text = std::fs::read_to_string(&jsonl).map_err(|e| format!("{}: {e}", jsonl.display()))?;
    let lines: Vec<Value> = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let class = |c: &str| lines.iter().find(|v| v["class"] == c);
    let map = class("Map").ok_or("no Map")?;
    let bm = &class("JustPlay.Bots.BotsManager").ok_or("no BotsManager")?["fields"];
    let scene_rel = map["scene"].as_str().ok_or("Map line has no scene")?;
    let s = Scene::read(&re.join("../..").join(scene_rel))?;
    let scene = scene_rel
        .split("Assets/Scenes/")
        .nth(1)
        .and_then(|p| p.strip_suffix(".unity"))
        .ok_or("scene path")?
        .to_owned();

    let fid = |v: &Value| -> Res<i64> { Ok(v["fileID"].as_str().ok_or("fileID")?.parse()?) };
    let list = |v: &Value| v.as_array().map_or(&[][..], |a| a.as_slice()).to_vec();
    let strings = |v: &Value| -> Vec<String> {
        list(v)
            .iter()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect()
    };
    let num = |v: &Value| -> Res<f32> { Ok(v.as_str().ok_or("number")?.parse()?) };
    let pos = |t: i64| -> Res<glam::Vec3> {
        let p = s.world(t)?.0;
        Ok(coords::pos(((p * 1e4).round() / 1e4).as_vec3()))
    };
    // `NodePath.GetNodes`: `GetComponentsInChildren<Transform>()` without its own, depth first, active only.
    fn walk(s: &Scene, t: i64, out: &mut Vec<i64>) -> Res<()> {
        for &c in s.children(t)? {
            if s.active(s.tr(c)?.go)? {
                out.push(c);
                walk(s, c, out)?;
            }
        }
        Ok(())
    }
    let path = |v: &Value| -> Res<Vec<glam::Vec3>> {
        let go = *s.behaviours.get(&fid(v)?).ok_or("NodePath not found")?;
        let mut ts = Vec::new();
        walk(&s, s.go_tr[&go], &mut ts)?;
        ts.into_iter().map(pos).collect()
    };
    let bots = list(&bm["_botsInitializationData"])
        .iter()
        .map(|b| -> Res<BotInit> {
            Ok(BotInit {
                paths: list(&b["BotPaths"]).iter().map(path).collect::<Res<_>>()?,
                emotes: strings(&b["BotEmotesIds"]),
                weapons: strings(&b["BotWeaponsIds"]),
                skins: strings(&b["BotSkins"]),
            })
        })
        .collect::<Res<_>>()?;
    let ids = |v: &Value| -> Vec<String> {
        list(v)
            .iter()
            .filter_map(|x| x["ItemID"].as_str().map(str::to_owned))
            .collect()
    };
    let loadouts = list(&bm["_botsLoadoutData"]["_keyValues"])
        .iter()
        .map(|kv| -> Res<BotLoadout> {
            Ok(BotLoadout {
                min_power_score: kv["_key"].as_str().ok_or("key")?.parse()?,
                weapons: ids(&kv["_value"]["WeaponPool"]),
                armors: ids(&kv["_value"]["ArmorPool"]),
            })
        })
        .collect::<Res<_>>()?;
    Ok(BotsManager {
        scene,
        default_difficulty: bm["_defaultBotsDifficulty"]
            .as_str()
            .ok_or("_defaultBotsDifficulty")?
            .parse()?,
        spawn_points: list(&bm["_spawnPoint"])
            .iter()
            .map(|v| pos(fid(v)?))
            .collect::<Res<_>>()?,
        bots,
        loadouts,
        loadout_level_mult: num(&bm["_loadoutLevelMult"])?,
        loadout_min_level: num(&bm["_loadoutMinLevel"])? as i32,
        loadout_max_level: num(&bm["_loadoutMaxLevel"])? as i32,
    })
}
