//! `maps/practice.ron` from the NormalMap scene (`docs/map/modes.md` §8.1).
//!
//! The Task 01 dumps hold only spawn *positions* and no colliders, so this reads the
//! original scene YAML too (transforms, GameObjects, colliders). Its path comes from the
//! `scene` field of `RE/modes/scene_components/Maps__NormalMap.jsonl`, relative to the
//! project root (`<re>/../..`), i.e. `ignored/ripped/unity/AssetRipper_export_*/
//! ExportedProject/Assets/Scenes/Maps/NormalMap.unity`. Same logic as
//! `tools/scripts/modes_scene_extract.py` / `building_nonbuildable_boxes.py`.
use crate::util::{read_csv, ron};
use crate::{Output, Res};
use glam::{DQuat, DVec3, Quat, Vec3};
use rusty1v1_data::coords;
use rusty1v1_data::files;
use rusty1v1_data::map::*;
use std::collections::HashMap;
use std::path::Path;

const SCENE: &str = "Maps/NormalMap";
/// `docs/map/modes.md` §8.1: the shipped Practice mode loads NormalMap.
const MODE: &str = "Practice";
/// Player ground-check mask + player layers + NonBuildable (`docs/map/player.md`, `building.md`).
const LAYERS: &[&str] = &[
    "Default",
    "BuildingCulling",
    "Player",
    "Wall",
    "Ramp",
    "Floor",
    "Roof",
    "Ground",
    "OurPlayer",
    "NonBuildable",
    "BotPlayer",
];
/// AimTrainer `BotController`s used as Practice dummies: the static ring of `Moving Bots (2)` on the
/// ground (`_isStaticBot` 1, no `_path`, animator off, not one-hit), skipping `Bot` at (60,0,50),
/// which sits under the second single spawn point.
const DUMMIES: &[&str] = &[
    "Map/Props/Moving Bots (2)/Bot (1)/PolyPlayer",
    "Map/Props/Moving Bots (2)/Bot (4)/PolyPlayer",
    "Map/Props/Moving Bots (2)/Bot (7)/PolyPlayer",
    "Map/Props/Moving Bots (2)/Bot (3)/PolyPlayer",
    "Map/Props/Moving Bots (2)/Bot (6)/PolyPlayer",
];

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    // Map component refs (Transform fileIDs) and the scene file.
    let jsonl = re.join("modes/scene_components/Maps__NormalMap.jsonl");
    let text = std::fs::read_to_string(&jsonl).map_err(|e| format!("{}: {e}", jsonl.display()))?;
    let map = text
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .find(|v| v.as_ref().is_ok_and(|v| v["class"] == "Map"))
        .ok_or_else(|| format!("{}: no Map component", jsonl.display()))??;
    let fid = |k: &str| -> Res<i64> {
        map["fields"][k]["fileID"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("{}: Map.{k} has no fileID", jsonl.display()).into())
    };
    let scene_rel = map["scene"].as_str().ok_or("Map line has no scene")?;
    let s = Scene::read(&re.join("../..").join(scene_rel))?;

    // Cross-check: Practice really loads this scene.
    let modes = read_csv(&re.join("modes/modes_decoded.csv"))?;
    let practice = modes
        .rows
        .iter()
        .find(|r| r.str("ModeName").is_ok_and(|n| n == MODE))
        .ok_or("no Practice mode")?;
    if practice.str("ScenePool")? != "NormalMap:1" {
        return Err(format!(
            "{MODE} ScenePool is {:?}, expected NormalMap:1",
            practice.str("ScenePool")?
        )
        .into());
    }

    let points = |parent: i64| -> Res<Vec<SpawnPoint>> {
        s.children(parent)?
            .iter()
            .map(|&c| -> Res<SpawnPoint> {
                let (p, q, _) = s.world(c)?;
                Ok(SpawnPoint {
                    name: s.name(c)?.to_owned(),
                    position: bevy_pos(p),
                    rotation: bevy_rot(q),
                })
            })
            .collect()
    };
    let spawns = SpawnSets {
        single: points(fid("_singleSpawnPoints")?)?,
        ffa: points(fid("_ffaSpawnPoints")?)?,
        teams: s
            .children(fid("_teamSpawnPoints")?)?
            .iter()
            .map(|&t| -> Res<SpawnTeam> {
                Ok(SpawnTeam {
                    name: s.name(t)?.to_owned(),
                    points: points(t)?,
                })
            })
            .collect::<Res<_>>()?,
    };

    // Colliders active at load, split into ground / non-buildable / other.
    let layer_rows = read_csv(&re.join("player/layers.csv"))?;
    let mut layer_name = HashMap::new();
    for r in &layer_rows.rows {
        layer_name.insert(r.i32("index")?, r.str("name")?.to_owned());
    }
    let (mut ground, mut non_buildable, mut colliders) = (Vec::new(), Vec::new(), Vec::new());
    for c in &s.colliders {
        if !c.enabled || !s.active(c.go)? {
            continue;
        }
        let path = s.path(c.go)?;
        let Some((center, size)) = c.box_shape else {
            return Err(format!(
                "active non-box collider (class {}) at {path}: extend MapLayout",
                c.class
            )
            .into());
        };
        let go = &s.gos[&c.go];
        let (p, q, scl) = s.world(s.go_tr[&c.go])?;
        let b = BoxCollider {
            layer: layer_name
                .get(&go.layer)
                .ok_or_else(|| format!("{path}: unknown layer {}", go.layer))?
                .clone(),
            tag: go.tag.clone(),
            is_trigger: c.trigger,
            center: bevy_pos(p + q * (scl * center)),
            half_extents: round_v((scl * size).abs() / 2.0).as_vec3(),
            rotation: bevy_rot(q),
            path,
        };
        let ground_go = (p, q, scl);
        match b.layer.as_str() {
            "Ground" => ground.push((b, ground_go)),
            "NonBuildable" => non_buildable.push(b),
            _ => colliders.push(b),
        }
    }
    let [(collider, (gp, gq, gs))]: [_; 1] = ground
        .try_into()
        .map_err(|g: Vec<_>| format!("{SCENE}: expected 1 Ground collider, found {}", g.len()))?;
    non_buildable.sort_by(|a, b| a.path.cmp(&b.path));
    colliders.sort_by(|a, b| a.path.cmp(&b.path));

    // Cross-check against Task 01's non-buildable dump.
    let nb_rows = read_csv(&re.join("building/nonbuildable_boxes.csv"))?;
    let nb_csv = nb_rows
        .rows
        .iter()
        .filter(|r| r.str("scene").is_ok_and(|s| s == SCENE))
        .count();
    if nb_csv != non_buildable.len() {
        return Err(format!(
            "{SCENE}: {} NonBuildable boxes in scene vs {nb_csv} in nonbuildable_boxes.csv",
            non_buildable.len()
        )
        .into());
    }

    // Layer table: the fixed set plus every layer a kept collider uses.
    let mut keep: Vec<&str> = LAYERS.to_vec();
    keep.extend(
        std::iter::once(&collider)
            .chain(&non_buildable)
            .chain(&colliders)
            .map(|b| b.layer.as_str()),
    );
    let mut layers = Vec::new();
    for r in &layer_rows.rows {
        let name = r.str("name")?;
        if keep.contains(&name) {
            let with = r
                .str("collides_with")?
                .split(';')
                .filter(|o| keep.contains(o))
                .map(str::to_owned)
                .collect();
            layers.push(Layer {
                index: r.parse("index")?,
                name: name.to_owned(),
                collides_with: with,
            });
        }
    }
    layers.sort_by_key(|l| l.index);

    // Dummies from AimTrainer (world positions already composed by modes_practice_targets.py).
    let objs = read_csv(&re.join("modes/offline_scene_objects.csv"))?;
    let dummies = DUMMIES
        .iter()
        .map(|&src| -> Res<Dummy> {
            let r = objs
                .rows
                .iter()
                .find(|r| {
                    r.str("scene").is_ok_and(|s| s == "AimTrainer")
                        && r.str("path").is_ok_and(|p| p == src)
                })
                .ok_or_else(|| format!("offline_scene_objects.csv: no AimTrainer {src}"))?;
            if !r.str("flags")?.contains("static=1") || !r.str("flags")?.contains("animator=0") {
                return Err(format!(
                    "AimTrainer {src} is not a static dummy: {}",
                    r.str("flags")?
                )
                .into());
            }
            let p = Vec3::new(r.f32("x")?, r.f32("y")?, r.f32("z")?);
            let flags = r.str("flags")?;
            let flag = |k: &str| -> Res<&str> {
                let pre = format!("{k}=");
                Ok(flags
                    .split(' ')
                    .find_map(|f| f.strip_prefix(pre.as_str()))
                    .ok_or_else(|| format!("{src}: no flag {k} in {flags:?}"))?)
            };
            // `respawn=1/5s` = `_shouldRespawn` / delay; `respawn=0/..` = never.
            let respawn = flag("respawn")?;
            let respawn_delay = match respawn.split_once('/') {
                Some(("1", s)) => Some(s.trim_end_matches('s').parse::<f32>()?),
                Some(("0", _)) => None,
                _ => return Err(format!("{src}: bad respawn flag {respawn:?}").into()),
            };
            let die_in_one_hit = flag("oneHit")? == "1";
            Ok(Dummy {
                source: src.to_owned(),
                position: clean_v(coords::pos(p)),
                respawn_delay,
                die_in_one_hit,
            })
        })
        .collect::<Res<_>>()?;

    let walkable_y = collider.center.y + collider.half_extents.y;
    let layout = MapLayout {
        scene: SCENE.to_owned(),
        mode: MODE.to_owned(),
        ground: Ground {
            position: bevy_pos(gp),
            rotation: bevy_rot(gq),
            scale: round_v(gs).as_vec3(),
            collider,
            walkable_y,
        },
        spawns,
        non_buildable,
        layers,
        colliders,
        dummies,
    };
    layout.validate()?;
    Ok(vec![Output {
        rel: files::PRACTICE_MAP,
        text: ron(&layout)?,
    }])
}

/// Positions are composed in f64 and rounded to 0.1 mm so f32 noise (34.999996) does not reach the RON.
fn round_v(v: DVec3) -> DVec3 {
    (v * 1e4).round() / 1e4
}

/// `-0.0` -> `0.0` (Unity writes `-0`; the mirror makes more), purely cosmetic.
fn clean_v(v: Vec3) -> Vec3 {
    v + Vec3::ZERO
}

fn bevy_pos(p: DVec3) -> Vec3 {
    clean_v(coords::pos(round_v(p).as_vec3()))
}

fn bevy_rot(q: DQuat) -> Quat {
    Quat::from_array(coords::rot(q.as_quat()).to_array().map(|c| c + 0.0))
}

struct Go {
    name: String,
    layer: i32,
    tag: String,
    active: bool,
}

struct Tr {
    go: i64,
    father: i64,
    children: Vec<i64>,
    pos: DVec3,
    rot: DQuat,
    scale: DVec3,
}

struct Col {
    class: u32,
    go: i64,
    enabled: bool,
    trigger: bool,
    /// BoxCollider (m_Center, m_Size); None for mesh/sphere/capsule.
    box_shape: Option<(DVec3, DVec3)>,
}

/// One YAML document: (class, fileID, top-level `m_*` keys, `m_Children` fileIDs).
type Doc<'a> = (u32, i64, HashMap<&'a str, &'a str>, Vec<i64>);

/// The parts of a Unity scene YAML this generator needs, by fileID.
struct Scene {
    gos: HashMap<i64, Go>,
    trs: HashMap<i64, Tr>,
    go_tr: HashMap<i64, i64>,
    colliders: Vec<Col>,
}

impl Scene {
    /// One streaming pass over `--- !u!<class> &<fileID>` documents; only top-level `  m_*` keys.
    fn read(path: &Path) -> Res<Scene> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut s = Scene {
            gos: HashMap::new(),
            trs: HashMap::new(),
            go_tr: HashMap::new(),
            colliders: Vec::new(),
        };
        let mut docs: Vec<Doc> = Vec::new();
        let mut in_children = false;
        for line in text.lines() {
            if let Some(h) = line.strip_prefix("--- !u!") {
                if h.ends_with("stripped") || h.starts_with("1001 ") {
                    return Err(format!(
                        "{}: prefab instances are not supported ({line})",
                        path.display()
                    )
                    .into());
                }
                let (class, id) = h
                    .split_once(" &")
                    .ok_or_else(|| format!("bad header {line:?}"))?;
                docs.push((
                    class.parse()?,
                    id.trim().parse()?,
                    HashMap::new(),
                    Vec::new(),
                ));
                in_children = false;
            } else if let Some((_, _, keys, kids)) = docs.last_mut() {
                if in_children && line.starts_with("  - ") {
                    kids.push(file_id(line)?);
                } else if let Some((k, v)) = line
                    .strip_prefix("  ")
                    .filter(|l| l.starts_with("m_"))
                    .and_then(|l| l.split_once(':'))
                {
                    in_children = k == "m_Children";
                    keys.insert(k, v.trim());
                }
            }
        }
        for (class, id, k, kids) in docs {
            let get = |key: &str| {
                k.get(key)
                    .copied()
                    .ok_or_else(|| format!("{}: &{id} has no {key}", path.display()))
            };
            match class {
                1 => {
                    let go = Go {
                        name: get("m_Name")?.to_owned(),
                        layer: get("m_Layer")?.parse()?,
                        tag: get("m_TagString")?.to_owned(),
                        active: get("m_IsActive")? == "1",
                    };
                    s.gos.insert(id, go);
                }
                // Transform / RectTransform (UI parents matter for active-in-hierarchy and paths).
                4 | 224 => {
                    let (r, p, sc) = (
                        flow(get("m_LocalRotation")?)?,
                        flow(get("m_LocalPosition")?)?,
                        flow(get("m_LocalScale")?)?,
                    );
                    let tr = Tr {
                        go: file_id(get("m_GameObject")?)?,
                        father: file_id(get("m_Father")?)?,
                        children: kids,
                        pos: DVec3::new(p["x"], p["y"], p["z"]),
                        rot: DQuat::from_xyzw(r["x"], r["y"], r["z"], r["w"]),
                        scale: DVec3::new(sc["x"], sc["y"], sc["z"]),
                    };
                    s.go_tr.insert(tr.go, id);
                    s.trs.insert(id, tr);
                }
                // MeshCollider, BoxCollider, SphereCollider, CapsuleCollider.
                64 | 65 | 135 | 136 => {
                    let box_shape = if class == 65 {
                        let (c, z) = (flow(get("m_Center")?)?, flow(get("m_Size")?)?);
                        Some((
                            DVec3::new(c["x"], c["y"], c["z"]),
                            DVec3::new(z["x"], z["y"], z["z"]),
                        ))
                    } else {
                        None
                    };
                    s.colliders.push(Col {
                        class,
                        go: file_id(get("m_GameObject")?)?,
                        enabled: get("m_Enabled")? == "1",
                        trigger: get("m_IsTrigger")? == "1",
                        box_shape,
                    });
                }
                _ => {}
            }
        }
        Ok(s)
    }

    fn tr(&self, t: i64) -> Res<&Tr> {
        self.trs
            .get(&t)
            .ok_or_else(|| format!("dangling Transform &{t}").into())
    }

    fn name(&self, t: i64) -> Res<&str> {
        let go = self.tr(t)?.go;
        Ok(&self
            .gos
            .get(&go)
            .ok_or_else(|| format!("dangling GameObject &{go}"))?
            .name)
    }

    fn children(&self, t: i64) -> Res<&[i64]> {
        Ok(&self.tr(t)?.children)
    }

    /// World (position, rotation, lossy scale) in Unity space: Unity's own parent chain composition.
    fn world(&self, t: i64) -> Res<(DVec3, DQuat, DVec3)> {
        let tr = self.tr(t)?;
        if tr.father == 0 {
            return Ok((tr.pos, tr.rot, tr.scale));
        }
        let (pp, pq, ps) = self.world(tr.father)?;
        Ok((pp + pq * (ps * tr.pos), pq * tr.rot, ps * tr.scale))
    }

    /// `activeInHierarchy` of a GameObject.
    fn active(&self, go: i64) -> Res<bool> {
        let mut t = *self
            .go_tr
            .get(&go)
            .ok_or_else(|| format!("GameObject &{go} has no Transform"))?;
        loop {
            let tr = self.tr(t)?;
            if !self.gos.get(&tr.go).is_some_and(|g| g.active) {
                return Ok(false);
            }
            if tr.father == 0 {
                return Ok(true);
            }
            t = tr.father;
        }
    }

    fn path(&self, go: i64) -> Res<String> {
        let mut t = *self
            .go_tr
            .get(&go)
            .ok_or_else(|| format!("GameObject &{go} has no Transform"))?;
        let mut names = vec![self.name(t)?];
        while self.tr(t)?.father != 0 {
            t = self.tr(t)?.father;
            names.push(self.name(t)?);
        }
        names.reverse();
        Ok(names.join("/"))
    }
}

/// `{fileID: 123}` (possibly with `, guid: ...`) -> 123.
fn file_id(v: &str) -> Res<i64> {
    let rest = v
        .split("fileID:")
        .nth(1)
        .ok_or_else(|| format!("no fileID in {v:?}"))?;
    Ok(rest.split([',', '}']).next().unwrap_or("").trim().parse()?)
}

/// `{x: 1, y: -0, z: 2.5}` -> map of numbers.
fn flow(v: &str) -> Res<HashMap<&str, f64>> {
    let inner = v
        .trim()
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .ok_or_else(|| format!("not a flow map: {v:?}"))?;
    inner
        .split(',')
        .map(|kv| {
            let (k, n) = kv
                .split_once(':')
                .ok_or_else(|| format!("bad entry {kv:?} in {v:?}"))?;
            Ok((k.trim(), n.trim().parse()?))
        })
        .collect()
}
