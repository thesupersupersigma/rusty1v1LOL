//! skins.ron (SkinsFile) from `<re>/skins/inventory.json` (`tools/scripts/extract_skins.py`): the 27
//! skins of `LocalProductsData._skinPackProducts`, which pack and body part each is, how its skeleton
//! compares with the baked character's, and the starting default skin of `GameProperties`.
use crate::util::ron;
use crate::{Output, Res};
use rusty1v1_data::files;
use rusty1v1_data::skins::{Rarity, Rig, Skin, SkinsFile};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Inventory {
    starting_default_skins: Vec<String>,
    skins: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    name: String,
    pack: String,
    label: String,
    body: String,
    thumbnail: String,
    rarity: Option<String>,
    rig: String,
    ground_offset: f32,
    extras: Vec<String>,
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let path = re.join("skins/inventory.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let inv: Inventory =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut skins = Vec::new();
    for r in inv.skins {
        let at = |what: &str| format!("{}: skin {:?}: {what}", path.display(), r.id);
        let rarity = match r.rarity.as_deref() {
            None => None,
            Some("Mythic") => Some(Rarity::Mythic),
            Some(other) => return Err(at(&format!("rarity {other:?}")).into()),
        };
        let rig = match r.rig.as_str() {
            "exact" => Rig::Exact,
            "proportions" => Rig::Proportions,
            other => return Err(at(&format!("rig {other:?}")).into()),
        };
        skins.push(Skin {
            id: r.id,
            name: r.name,
            pack: r.pack,
            label: r.label,
            body: r.body,
            thumbnail: r.thumbnail,
            rarity,
            rig,
            ground_offset: r.ground_offset,
            extras: r.extras,
        });
    }
    let [default] = inv.starting_default_skins.as_slice() else {
        return Err(format!("{}: expected one starting default skin", path.display()).into());
    };
    let file = SkinsFile {
        default: default.clone(),
        skins,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::SKINS,
        text: ron(&file)?,
    }])
}
