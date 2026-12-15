//! progression.ron (ProgressionFile): the rank divisions of `Resources/LocalRanksData.asset`, the rank ids of the
//! `Rank names` string table, the legacy rating steps of `Resources/RatingSettings.asset`, and the **(inferred)**
//! road thresholds and trophies per placement (the original's were remote config, `RankRoadV3` and
//! `RankXPGainPerGameMode`, not on disk: `docs/port/backend.md` §9.1).
use crate::scene::flow;
use crate::util::export;
use crate::{Output, Res};
use rusty1v1_data::progression::{Division, ProgressionFile, RatingLevel, Tier};
use std::collections::HashMap;
use std::path::Path;

/// Trophies from which each rank of the `Rank names` table holds, in its order **(inferred)**.
const THRESHOLDS: [i32; 19] = [
    0, 25, 50, 100, 150, 200, 300, 400, 500, 650, 800, 1000, 1200, 1500, 1800, 2100, 2500, 3000,
    3500,
];

/// Trophies by placement step (`RankRoadManager.GetModeRankXPGain`; index 0 is a win) per division
/// **(inferred)**: the low divisions lose nothing.
fn xp_of(division: &str) -> Vec<i32> {
    match division {
        "UNRANKED" | "BRONZE" => vec![20, 10, 5, 0, 0],
        "SILVER" | "GOLD" => vec![20, 5, 0, -5, -5],
        _ => vec![20, 0, -5, -10, -10],
    }
}

fn read(path: &Path) -> Res<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

/// Sprite GUID -> sprite name, from the export's sprite metas.
pub(crate) fn sprite_names(exp: &Path) -> Res<HashMap<String, String>> {
    let mut by_guid = HashMap::new();
    let dir = exp.join("Assets/Sprite");
    for f in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = f?.path();
        let Some(stem) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".asset.meta"))
        else {
            continue;
        };
        if let Some(g) = read(&p)?.lines().find_map(|l| l.strip_prefix("guid: ")) {
            by_guid.insert(g.trim().to_owned(), stem.to_owned());
        }
    }
    Ok(by_guid)
}

fn color(v: &str) -> Res<[f32; 4]> {
    let m = flow(v)?;
    Ok(["r", "g", "b", "a"].map(|k| m.get(k).copied().unwrap_or(0.0) as f32))
}

/// `LocalRanksData._ranksData`.
fn divisions(exp: &Path) -> Res<Vec<Division>> {
    let path = exp.join("Assets/Resources/LocalRanksData.asset");
    let sprites = sprite_names(exp)?;
    let mut out: Vec<Division> = Vec::new();
    for line in read(&path)?.lines() {
        let t = line.trim();
        if let Some(id) = t.strip_prefix("- Id: ") {
            out.push(Division {
                id: id.trim().to_owned(),
                sprite: String::new(),
                bg_color: [0.0; 4],
                rank_color: [0.0; 4],
            });
        } else if let Some(d) = out.last_mut() {
            if let Some(s) = t.strip_prefix("Sprite: ") {
                let guid = s.split("guid: ").nth(1).and_then(|g| g.split(',').next());
                d.sprite = guid
                    .and_then(|g| sprites.get(g.trim()))
                    .cloned()
                    .ok_or_else(|| format!("{}: no sprite for {}", path.display(), d.id))?;
            } else if let Some(c) = t.strip_prefix("BGColor: ") {
                d.bg_color = color(c)?;
            } else if let Some(c) = t.strip_prefix("RankColor: ") {
                d.rank_color = color(c)?;
            }
        }
    }
    Ok(out)
}

/// The rank sprites, for `ui.ron`'s sprite list (the code puts them in at run time).
pub fn sprites(re: &Path) -> Res<Vec<String>> {
    Ok(divisions(&export(re))?
        .into_iter()
        .map(|d| d.sprite)
        .collect())
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let exp = export(re);
    let names = exp.join(
        "Assets/Libraries/Unity Localization/Table Collections/Rank names/Rank names Shared Data.asset",
    );
    let ids: Vec<String> = read(&names)?
        .lines()
        .filter_map(|l| l.trim().strip_prefix("m_Key: "))
        .map(str::to_owned)
        .collect();
    if ids.len() != THRESHOLDS.len() {
        return Err(format!("{}: {} ranks, expected 19", names.display(), ids.len()).into());
    }
    // `rank_bronze_1` -> `BRONZE`, the `LocalRanksData` id.
    let division = |id: &str| id.split('_').nth(1).unwrap_or("").to_uppercase();
    let tiers: Vec<Tier> = ids
        .iter()
        .zip(THRESHOLDS)
        .map(|(id, xp)| Tier {
            xp,
            rank_id: id.clone(),
            division: division(id),
        })
        .collect();
    let mut rating = Vec::new();
    for line in read(&exp.join("Assets/Resources/RatingSettings.asset"))?.lines() {
        let t = line.trim();
        let v = |k: &str| t.strip_prefix(k).map(|n| n.trim().parse::<i32>());
        if let Some(r) = v("- Rating:") {
            rating.push(RatingLevel {
                rating: r?,
                reward: 0,
                punish: 0,
            });
        } else if let (Some(r), Some(l)) = (v("Reward:"), rating.last_mut()) {
            l.reward = r?;
        } else if let (Some(p), Some(l)) = (v("Punish:"), rating.last_mut()) {
            l.punish = p?;
        }
    }
    let file = ProgressionFile {
        divisions: divisions(&exp)?,
        xp_per_rank: tiers
            .iter()
            .map(|t| (t.rank_id.clone(), xp_of(&t.division)))
            .collect(),
        tiers,
        rating,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: rusty1v1_data::files::PROGRESSION,
        text: rusty1v1_data::io::to_ron(&file)?,
    }])
}
