//! `zombies.ron` from `ZombiesModeManager` (scene dump `RE/modes/scene_components/Maps__Zombies.jsonl`, its
//! spawn centres' transforms in `EXP/Scenes/Maps/Zombies.unity`) and the two zombie prefabs
//! (`EXP/Resources/{BasicZombie,FastZombie}.prefab`): `docs/map/modes.md` §7.3, §9.
use crate::scene::Scene;
use crate::util::{export, ron};
use crate::{Output, Res};
use rusty1v1_data::coords;
use rusty1v1_data::files;
use rusty1v1_data::zombies::{SpawningPoint, Wave, ZombieType, ZombiesFile};
use serde_json::Value;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let dump = re.join("modes/scene_components/Maps__Zombies.jsonl");
    let text = std::fs::read_to_string(&dump).map_err(|e| format!("{}: {e}", dump.display()))?;
    let line: Value = text
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .find(|v| v["class"] == "ZombiesModeManager")
        .ok_or("no ZombiesModeManager in the Zombies scene")?;
    let f = &line["fields"];
    let num = |v: &Value| -> Res<f32> {
        Ok(v.as_str()
            .ok_or_else(|| format!("not a number: {v}"))?
            .parse()?)
    };
    let list = |k: &str| -> Res<&Vec<Value>> {
        f[k].as_array()
            .ok_or_else(|| format!("ZombiesModeManager.{k} is not a list").into())
    };
    let scene_rel = line["scene"].as_str().ok_or("no scene path")?;
    let s = Scene::read(&re.join("../..").join(scene_rel))?;
    let waves = list("_waves")?
        .iter()
        .map(|w| {
            Ok(Wave {
                time_between_spawnings: num(&w["TimeBetweenSpawnings"])?,
                length: num(&w["Length"])?,
            })
        })
        .collect::<Res<_>>()?;
    let spawning_centers = list("_spawningCenters")?
        .iter()
        .map(|c| {
            let id: i64 = c["CenterPosition"]["fileID"]
                .as_str()
                .ok_or("no CenterPosition")?
                .parse()?;
            let (p, _, _) = s.world(id)?;
            let p = coords::pos(((p * 1e4).round() / 1e4).as_vec3());
            Ok(SpawningPoint {
                position: p + glam::Vec3::ZERO,
                radius: num(&c["Radius"])?,
            })
        })
        .collect::<Res<_>>()?;
    // The `_zombieTypes` prefabs by guid (`Resources/*.prefab.meta`).
    let resources = export(re).join("Assets/Resources");
    let zombie_types = list("_zombieTypes")?
        .iter()
        .map(|z| {
            let guid = z["Prefab"]["guid"].as_str().ok_or("no prefab guid")?;
            let prefab = ["BasicZombie", "FastZombie"]
                .into_iter()
                .find(|n| {
                    std::fs::read_to_string(resources.join(format!("{n}.prefab.meta")))
                        .is_ok_and(|m| m.contains(&format!("guid: {guid}")))
                })
                .ok_or_else(|| format!("zombie prefab {guid} not found"))?;
            zombie(&resources, prefab, num(&z["AppearanceFactor"])?)
        })
        .collect::<Res<_>>()?;
    let file = ZombiesFile {
        waves,
        waves_break_time: num(&f["_wavesBreakTime"])?,
        web_spawn_time_factor: num(&f["_webSpawnTimeFactor"])?,
        spawning_centers,
        zombie_types,
    };
    Ok(vec![Output {
        rel: files::ZOMBIES,
        text: ron(&file)?,
    }])
}

/// One zombie prefab: the `BotController` block (the document with `initalSleepTime`), `alwaysWalk`
/// and the starting `ItemID`s.
fn zombie(dir: &Path, prefab: &str, appearance_factor: f32) -> Res<ZombieType> {
    let path = dir.join(format!("{prefab}.prefab"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc = text
        .split("\n--- ")
        .find(|d| d.contains("\n  initalSleepTime:"))
        .ok_or_else(|| format!("{}: no BotController", path.display()))?;
    let key = |src: &str, k: &str| -> Res<String> {
        let head = format!("  {k}:");
        src.lines()
            .find_map(|l| l.strip_prefix(head.as_str()))
            .map(|v| v.trim().to_owned())
            .ok_or_else(|| format!("{}: no {k}", path.display()).into())
    };
    let n = |k: &str| -> Res<f32> { Ok(key(doc, k)?.parse()?) };
    let b = |src: &str, k: &str| -> Res<bool> { Ok(key(src, k)? == "1") };
    let items = |marker: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut lines = doc.lines().skip_while(|l| !l.starts_with(marker)).skip(1);
        while let Some(v) = lines.next().and_then(|l| l.strip_prefix("  - ")) {
            out.push(v.trim().to_owned());
        }
        out
    };
    let weapons = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- ItemID:"))
        .map(|v| v.trim().to_owned())
        .collect();
    Ok(ZombieType {
        prefab: prefab.to_owned(),
        appearance_factor,
        always_walk: b(&text, "alwaysWalk")?,
        skins: items("  _skinIdsOptions:"),
        weapons,
        initial_sleep_time: n("initalSleepTime")?,
        rotation_speed: n("_rotationSpeed")?,
        search_distance: n("_searchDistance")?,
        max_navigation_distance: n("_maxNavigationDistance")?,
        should_wander: b(doc, "_shouldWander")?,
        is_sprinting: b(doc, "_isSprinting")?,
        shooting_distance: n("_shootingDistance")?,
        shooting_offset: n("_shootingOffset")?,
    })
}
