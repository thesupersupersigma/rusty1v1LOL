//! locker.ron (LockerFile): the pickaxes, emotes and stickers the build defines offline.
//!
//! * `EXP/Assets/Resources/LocalProductsData.asset`: `_emotes` (`LocalEmoteProductData`: `Id`, `ThumbnailAdress`,
//!   `Type`, `MainAnimationName`, `ScaleSize`) and `_weaponSkinsProducts` (`LocalWeaponSkinProductData`).
//! * `EXP/Assets/GameObject/Pickaxe_0.prefab`: `WeaponSkinManager._defaultSkinPack` and each `WeaponSkinPack`'s
//!   `_weaponSkinID` and node name.
//! * `EXP/Assets/Resources/GameProperties.asset` `_defaultOfflineEmotesNumber`; `EmotesData.asset`;
//!   `PolyPlayer.prefab`'s `InGameSticker` position.
//! * `<re>/addressables_catalog.csv`: the asset each thumbnail key names.
//! * The animator graph (`animator.ron`, generated first): how long each dance plays.
use crate::util::{export, read_csv, ron, yaml_value};
use crate::{Output, Res};
use rusty1v1_data::animator::AnimatorFile;
use rusty1v1_data::files;
use rusty1v1_data::locker::{Emote, EmoteKind, EmoteSettings, LockerFile, Pickaxe};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The wheel before the player changes it **(inferred**; the original's comes from the backend): the
/// first six dances and two stickers ("GG", "like").
const DEFAULT_WHEEL: [&str; 8] = [
    "lol.1v1.playeremotes.pack.1",
    "lol.1v1.playeremotes.pack.2",
    "lol.1v1.playeremotes.pack.3",
    "lol.1v1.playeremotes.pack.4",
    "lol.1v1.playeremotes.pack.5",
    "lol.1v1.playeremotes.pack.6",
    "lol.1v1.playerstickers.pack.16",
    "lol.1v1.playerstickers.pack.17",
];

/// One `- Id:` entry of a list in a Unity YAML file: its scalar fields and its `- x` sub-list items.
#[derive(Default)]
struct Entry {
    fields: HashMap<String, String>,
    list: Vec<String>,
}

impl Entry {
    fn get(&self, k: &str) -> Res<&str> {
        self.fields
            .get(k)
            .map(String::as_str)
            .ok_or_else(|| format!("no {k} in entry {:?}", self.fields.get("Id")).into())
    }
}

/// The entries of the list field `key` (two-space indented, as `LocalProductsData`'s are).
fn entries(text: &str, key: &str) -> Res<Vec<Entry>> {
    let head = format!("  {key}:");
    let mut lines = text.lines().skip_while(|l| *l != head);
    lines.next().ok_or_else(|| format!("no {key}"))?;
    let mut out: Vec<Entry> = Vec::new();
    for l in lines {
        if let Some(id) = l.strip_prefix("  - Id: ") {
            out.push(Entry::default());
            let e = out.last_mut().expect("just pushed");
            e.fields.insert("Id".into(), id.trim().to_owned());
        } else if let Some(item) = l.strip_prefix("    - ") {
            if let Some(e) = out.last_mut() {
                e.list.push(item.trim().to_owned());
            }
        } else if let Some(f) = l.strip_prefix("    ") {
            if let (Some(e), Some((k, v))) = (out.last_mut(), f.split_once(':')) {
                e.fields.insert(k.trim().to_owned(), v.trim().to_owned());
            }
        } else if !l.starts_with("  - ") {
            break; // the next field of the asset
        }
    }
    Ok(out)
}

/// A Unity YAML file split into its objects: file id → (class id, body).
fn objects(text: &str) -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    let mut cur: Option<(String, String, String)> = None;
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("--- !u!") {
            if let Some((id, class, body)) = cur.take() {
                out.insert(id, (class, body));
            }
            let (class, id) = rest.split_once(" &").unwrap_or((rest, ""));
            let id = id.split_whitespace().next().unwrap_or("");
            cur = Some((id.to_owned(), class.to_owned(), String::new()));
        } else if let Some((_, _, body)) = &mut cur {
            body.push_str(l);
            body.push('\n');
        }
    }
    if let Some((id, class, body)) = cur {
        out.insert(id, (class, body));
    }
    out
}

fn field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    let head = format!("  {key}:");
    body.lines()
        .find_map(|l| l.strip_prefix(head.as_str()))
        .map(str::trim)
}

/// `{fileID: N}` → `N`.
fn file_id(v: &str) -> Option<&str> {
    v.trim()
        .strip_prefix("{fileID: ")?
        .split(['}', ','])
        .next()
        .map(str::trim)
}

/// The pickaxe prefab: (default skin id, skin id → node name).
fn pickaxe_nodes(prefab: &Path) -> Res<(String, BTreeMap<String, String>)> {
    let text = std::fs::read_to_string(prefab).map_err(|e| format!("{}: {e}", prefab.display()))?;
    let objs = objects(&text);
    let name_of = |go: &str| {
        objs.get(go)
            .and_then(|(_, b)| field(b, "m_Name"))
            .map(str::to_owned)
    };
    let mut nodes = BTreeMap::new();
    let mut default_pack = None;
    for (id, (class, body)) in &objs {
        if class != "114" {
            continue;
        }
        if let Some(skin) = field(body, "_weaponSkinID") {
            let go = field(body, "m_GameObject").and_then(file_id).unwrap_or("");
            let name = name_of(go).ok_or_else(|| format!("pack {id}: no node"))?;
            nodes.insert(id.clone(), (skin.to_owned(), name));
        }
        if let Some(d) = field(body, "_defaultSkinPack").and_then(file_id) {
            default_pack = Some(d.to_owned());
        }
    }
    let default = default_pack
        .and_then(|d| nodes.get(&d))
        .map(|(skin, _)| skin.clone())
        .ok_or_else(|| format!("{}: no _defaultSkinPack", prefab.display()))?;
    Ok((default, nodes.into_values().collect()))
}

/// `{r: .., g: .., b: .., a: ..}` → `[r, g, b, a]`.
fn color(v: &str) -> Res<[f32; 4]> {
    let mut out = [0.0; 4];
    for (i, k) in ["r:", "g:", "b:", "a:"].iter().enumerate() {
        let at = v.find(k).ok_or_else(|| format!("colour {v:?}"))?;
        let rest = &v[at + k.len()..];
        out[i] = rest.split([',', '}']).next().unwrap_or("").trim().parse()?;
    }
    Ok(out)
}

/// `{x: .., y: .., z: ..}` → `[x, y, z]`.
fn vec3(v: &str) -> Res<[f32; 3]> {
    let mut out = [0.0; 3];
    for (i, k) in ["x:", "y:", "z:"].iter().enumerate() {
        let at = v.find(k).ok_or_else(|| format!("vector {v:?}"))?;
        let rest = &v[at + k.len()..];
        out[i] = rest.split([',', '}']).next().unwrap_or("").trim().parse()?;
    }
    Ok(out)
}

/// How long a dance plays: from its state, each state's clip length / speed × exit time, following the
/// condition-less exit transitions until one returns to `Default` (the layer's exit).
fn dance_duration(anim: &AnimatorFile, layer: &str, state: &str) -> Res<f32> {
    let m = &anim
        .layer(layer)
        .ok_or_else(|| format!("animator: no layer {layer}"))?
        .machine;
    let mut total = 0.0;
    let mut at = state.to_owned();
    for _ in 0..4 {
        let s = m
            .state(&at)
            .ok_or_else(|| format!("animator: no state {at:?} in {layer}"))?;
        let clip = s
            .motion
            .as_ref()
            .and_then(|mo| mo.clips().first().copied())
            .and_then(|c| anim.clip(c))
            .ok_or_else(|| format!("animator: state {at:?} has no clip"))?;
        let exit = s
            .transitions
            .iter()
            .find(|t| t.conditions.is_empty() && t.exit_time.is_some())
            .ok_or_else(|| format!("animator: state {at:?} never exits"))?;
        total += clip.length / s.speed * exit.exit_time.unwrap_or(1.0);
        let next = &exit.to.first().ok_or("transition without target")?.state;
        if *next == m.default_state {
            return Ok(total);
        }
        at = next.clone();
    }
    Err(format!("animator: {state:?} chains too long").into())
}

/// "gg_sticker" → "Gg", "200 IQ Brain sticker" → "200 IQ Brain", "Pickaxe_Sci_fi_hammer_01" → "Sci fi hammer",
/// "Pickaxe_Shops_CandyCane_01" → "CandyCane" **(inferred**: the names are the backend's).
fn display_name(raw: &str) -> String {
    let mut s = raw.replace('_', " ");
    for cut in [" sticker", " Sticker", " 01", " 001"] {
        if let Some(t) = s.strip_suffix(cut) {
            s = t.to_owned();
        }
    }
    for cut in ["Pickaxe ", "Shops ", "pirates "] {
        if let Some(t) = s.strip_prefix(cut) {
            s = t.to_owned();
        }
    }
    let s = s.trim();
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

pub fn generate(re: &Path, anim: &AnimatorFile) -> Res<Vec<Output>> {
    let exp = export(re).join("Assets");
    let products = exp.join("Resources/LocalProductsData.asset");
    let text =
        std::fs::read_to_string(&products).map_err(|e| format!("{}: {e}", products.display()))?;
    // Thumbnail keys → asset paths (`Sprite` entries of the catalog).
    let mut where_is: HashMap<String, String> = HashMap::new();
    for row in read_csv(&re.join("addressables_catalog.csv"))?.rows {
        if row.str("resource_type")? != "UnityEngine.Sprite" {
            continue;
        }
        let path = row.str("internal_id")?.to_owned();
        for k in row.str("keys")?.split('|') {
            where_is.entry(k.to_owned()).or_insert_with(|| path.clone());
        }
    }
    let thumb_path = |key: &str| -> Res<String> {
        where_is
            .get(key)
            .cloned()
            .ok_or_else(|| format!("addressables_catalog.csv: no sprite {key:?}").into())
    };

    let emotes_data = exp.join("Resources/EmotesData.asset");
    let ed = |k: &str| yaml_value(&emotes_data, k);
    let layer: u8 = ed("_emotesAnimationLayer")?.parse()?;
    let layer_name = anim
        .layers
        .get(usize::from(layer))
        .map(|l| l.name.clone())
        .ok_or("animator: no emotes layer")?;
    let sticker_time: f32 = ed("_stickerDisplayTime")?.parse()?;
    // `_scaleValues`: ScaleSize → ScaleValue, in the asset's order.
    let ed_text = std::fs::read_to_string(&emotes_data)?;
    let scales: Vec<f32> = ed_text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("ScaleValue:"))
        .map(|v| v.trim().parse())
        .collect::<Result<_, _>>()?;

    let mut emotes = Vec::new();
    for e in entries(&text, "_emotes")? {
        let id = e.get("Id")?.to_owned();
        let kind = match e.get("Type")? {
            "0" => EmoteKind::Dance,
            "1" => EmoteKind::Sticker,
            t => return Err(format!("emote {id}: Type {t}").into()),
        };
        let state = e.get("MainAnimationName")?.to_owned();
        let thumbnail = e.get("ThumbnailAdress")?.to_owned();
        let size: usize = e.get("ScaleSize")?.parse()?;
        let (name, duration) = match kind {
            EmoteKind::Dance => (state.clone(), dance_duration(anim, &layer_name, &state)?),
            EmoteKind::Sticker => (display_name(&thumbnail), sticker_time),
        };
        emotes.push(Emote {
            thumbnail_path: thumb_path(&thumbnail)?,
            id,
            name,
            kind,
            state,
            thumbnail,
            scale: *scales.get(size).ok_or("ScaleSize out of _scaleValues")?,
            duration,
        });
    }

    let (default_pickaxe, nodes) = pickaxe_nodes(&exp.join("GameObject/Pickaxe_0.prefab"))?;
    let node_of: HashMap<_, _> = nodes.into_iter().collect();
    let mut pickaxes = Vec::new();
    for w in entries(&text, "_weaponSkinsProducts")? {
        let id = w.get("Id")?;
        let thumbnail = w.get("ThumbnailAdress")?;
        // A skin of the pickaxe prefab with a locker picture; `melee.pickaxe.test` (the bat
        // `GameProperties._defaultWeapons` names) has none, so it is not listed **(inferred)**.
        let Some(node) = node_of.get(id).filter(|_| !thumbnail.is_empty()) else {
            continue;
        };
        pickaxes.push(Pickaxe {
            id: id.to_owned(),
            name: display_name(node),
            node: node.clone(),
            thumbnail: thumbnail.to_owned(),
            thumbnail_path: thumb_path(thumbnail)?,
        });
    }

    let props = exp.join("Resources/GameProperties.asset");
    let wheel_slots: u8 = yaml_value(&props, "_defaultOfflineEmotesNumber")?.parse()?;
    // `PolyPlayer/InGameSticker`'s transform (`EmoteManager._inGameSticker`).
    let player = exp.join("GameObject/PolyPlayer.prefab");
    let ptext = std::fs::read_to_string(&player)?;
    let pobjs = objects(&ptext);
    let sticker_go = pobjs
        .values()
        .filter(|(c, _)| c == "1")
        .find(|(_, b)| field(b, "m_Name") == Some("InGameSticker"))
        .and_then(|(_, b)| {
            pobjs.iter().find(|(id, (c, _))| {
                c == "4" && b.contains(&format!("component: {{fileID: {id}}}"))
            })
        })
        .ok_or("PolyPlayer.prefab: no InGameSticker transform")?;
    let sticker_offset = vec3(field(&sticker_go.1 .1, "m_LocalPosition").unwrap_or(""))?;

    let file = LockerFile {
        default_pickaxe,
        pickaxes,
        emotes,
        wheel_slots,
        default_wheel: DEFAULT_WHEEL.iter().map(|s| s.to_string()).collect(),
        settings: EmoteSettings {
            normal_color: color(&ed("_normalColor")?)?,
            selected_color: color(&ed("_selectedColor")?)?,
            animation_layer: layer,
            sticker_display_time: sticker_time,
            option_scale_on_click: ed("_wheelOptionScaleOnClick")?.parse()?,
            option_time_before_pressed: ed("_wheelOptionTimeBeforePressed")?.parse()?,
            stop_trigger: ed("_stopEmoteTrigger")?,
            sticker_offset,
        },
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::LOCKER,
        text: ron(&file)?,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_assets() {
        assert_eq!(display_name("gg_sticker"), "Gg");
        assert_eq!(display_name("200 IQ Brain sticker"), "200 IQ Brain");
        assert_eq!(display_name("Pickaxe_Sci_fi_hammer_01"), "Sci fi hammer");
        assert_eq!(display_name("Controller_Pickaxe"), "Controller Pickaxe");
        assert_eq!(
            display_name("Pickaxe_pirates_chicken_leg_01"),
            "Chicken leg"
        );
        assert_eq!(file_id("{fileID: 114, guid: x}"), Some("114"));
        assert_eq!(
            color("{r: 0.5, g: 1, b: 0, a: 1}").unwrap(),
            [0.5, 1.0, 0.0, 1.0]
        );
    }
}
