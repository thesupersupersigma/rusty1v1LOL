//! `maps/practice.ron` from the NormalMap scene (`docs/map/modes.md` §8.1), and `maps/<Scene>.ron`
//! for the other playable scenes ([`MAPS`], `docs/port/modes-plan.md` §3).
//!
//! The Task 01 dumps hold only spawn *positions* and no colliders, so this reads the
//! original scene YAML too (transforms, GameObjects, colliders). Its path comes from the
//! `scene` field of `RE/modes/scene_components/Maps__NormalMap.jsonl`, relative to the
//! project root (`<re>/../..`), i.e. `ignored/ripped/unity/AssetRipper_export_*/
//! ExportedProject/Assets/Scenes/Maps/NormalMap.unity`. Same logic as
//! `tools/scripts/modes_scene_extract.py` / `building_nonbuildable_boxes.py`.
use crate::scene::{self, MeshRef, Scene};
use crate::util::{read_csv, ron, Table};
use crate::{Output, Res};
use glam::{DQuat, DVec3, Quat, Vec3};
use rusty1v1_data::coords;
use rusty1v1_data::files;
use rusty1v1_data::map::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

/// The other scenes: (output file, scene components dump, scene as `nonbuildable_boxes.csv` names it).
pub(crate) const MAPS: &[(&str, &str, &str)] = &[
    (
        "maps/NormalMapZone.ron",
        "Maps__NormalMapZone",
        "Maps/NormalMapZone",
    ),
    (
        "maps/Custom1v1Map.ron",
        "Maps__Custom1v1Map",
        "Maps/Custom1v1Map",
    ),
    ("maps/BoxFight.ron", "Maps__BoxFight", "Maps/BoxFight"),
    (
        "maps/BoxFight_Teams.ron",
        "Maps__BoxFight_Teams",
        "Maps/BoxFight_Teams",
    ),
    (
        "maps/BoxFight_Big.ron",
        "Maps__BoxFight_Big",
        "Maps/BoxFight_Big",
    ),
    ("maps/Cubes.ron", "ZoneWars__Cubes", "Maps/ZoneWars/Cubes"),
    (
        "maps/BR_City.ron",
        "Battle_Royale__BR_City",
        "Maps/Battle_Royale/BR_City",
    ),
    (
        "maps/BR_Western.ron",
        "Battle_Royale__BR_Western",
        "Maps/Battle_Royale/BR_Western",
    ),
    (
        "maps/BR_Dragons_Island.ron",
        "Battle_Royale__BR_Dragons_Island",
        "Maps/Battle_Royale/BR_Dragons_Island",
    ),
    (
        "maps/Mini_BR_City.ron",
        "Battle_Royale__Mini_BR_City",
        "Maps/Battle_Royale/Mini_BR_City",
    ),
    (
        "maps/BR_Practice_City.ron",
        "Battle_Royale__BR_Practice_City",
        "Maps/Battle_Royale/BR_Practice_City",
    ),
    (
        "maps/Clash_City.ron",
        "1v1_Clash__Clash_City",
        "Maps/1v1_Clash/Clash_City",
    ),
    (
        "maps/Clash_Western.ron",
        "1v1_Clash__Clash_Western",
        "Maps/1v1_Clash/Clash_Western",
    ),
    ("maps/Zombies.ron", "Maps__Zombies", "Maps/Zombies"),
    (
        "maps/LOLBall_Arena.ron",
        "LOL_Ball__LOLBall_Arena",
        "Maps/LOL_Ball/LOLBall_Arena",
    ),
    (
        "maps/LOLBall_City.ron",
        "LOL_Ball__LOLBall_City",
        "Maps/LOL_Ball/LOLBall_City",
    ),
    (
        "maps/LOLBall_Western.ron",
        "LOL_Ball__LOLBall_Western",
        "Maps/LOL_Ball/LOLBall_Western",
    ),
    ("maps/Farm.ron", "Maps__Farm", "Maps/Farm"),
    (
        "maps/CityMap.ron",
        "ZoneWars__CityMap",
        "Maps/ZoneWars/CityMap",
    ),
    (
        "maps/AimTrainer.ron",
        "Offline__AimTrainer",
        "Maps/Offline/AimTrainer",
    ),
    (
        "maps/WeaponTestOffline.ron",
        "Offline__WeaponTestOffline",
        "Maps/Offline/WeaponTestOffline",
    ),
    (
        "maps/ShortTutorial.ron",
        "Other__ShortTutorial",
        "Other/ShortTutorial",
    ),
    (
        "maps/LongTutorial.ron",
        "Other__LongTutorial",
        "Other/LongTutorial",
    ),
];

/// Unity's built-in meshes by fileID (`Library/unity default resources`).
fn builtin_mesh(id: i64) -> Res<&'static str> {
    Ok(match id {
        10202 => "Cube",
        10206 => "Cylinder",
        10207 => "Sphere",
        10208 => "Capsule",
        10209 => "Plane",
        10210 => "Quad",
        _ => return Err(format!("unknown built-in mesh fileID {id}").into()),
    })
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let mut out = vec![practice(re)?];
    let modes = read_csv(&re.join("modes/modes_decoded.csv"))?;
    let guids = Guids::index(&crate::util::export(re).join("Assets"))?;
    for &(file, dump, scene) in MAPS {
        let m = extract(re, dump, scene, &modes, &guids).map_err(|e| format!("{scene}: {e}"))?;
        m.layout.validate()?;
        out.push(Output {
            rel: file,
            text: ron(&m.layout)?,
        });
    }
    Ok(out)
}

/// Asset paths by guid (from the `.meta` files) under `Mesh/`, `Material/` and `Texture2D/`.
struct Guids(HashMap<String, PathBuf>);

impl Guids {
    fn index(assets: &Path) -> Res<Self> {
        let mut map = HashMap::new();
        for dir in ["Mesh", "Material", "Texture2D", "Shader", "GameObject"] {
            let d = assets.join(dir);
            for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
                let path = e?.path();
                let Some(asset) = path.to_str().and_then(|p| p.strip_suffix(".meta")) else {
                    continue;
                };
                let text = std::fs::read_to_string(&path)?;
                if let Some(g) = text.lines().find_map(|l| l.strip_prefix("guid: ")) {
                    map.insert(g.trim().to_owned(), PathBuf::from(asset));
                }
            }
        }
        Ok(Self(map))
    }

    fn get(&self, guid: &str) -> Res<&Path> {
        self.0
            .get(guid)
            .map(PathBuf::as_path)
            .ok_or_else(|| format!("no asset with guid {guid}").into())
    }
}

fn stem(p: &Path) -> Res<String> {
    Ok(p.file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("{}: no file name", p.display()))?
        .to_owned())
}

/// A material: its shader's name, `_BaseColor` (else `_Color`), `_BaseMap` (else `_MainTex`) texture with
/// `m_Scale`/`m_Offset`, its emission texture, and the floats and colours of [`MATERIAL_FLOATS`] /
/// [`MATERIAL_COLORS`].
fn material(path: &Path, guids: &Guids) -> Res<MapMaterial> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Saved properties are a list (`- _BaseMap:`, serializedVersion 2) or a map (version 3).
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim().trim_start_matches("- "))
        .collect();
    let rgba = |v: &str| -> Res<[f32; 4]> {
        let c = crate::scene::flow(v)?;
        Ok(["r", "g", "b", "a"].map(|k| c.get(k).copied().unwrap_or(1.0) as f32))
    };
    let color = ["_BaseColor:", "_Color:"]
        .iter()
        .find_map(|k| lines.iter().find_map(|l| l.strip_prefix(k)))
        .map(rgba)
        .transpose()?
        .unwrap_or([1.0; 4]);
    let texture_of = |key: &str| -> Res<Option<(String, [f32; 4])>> {
        let Some(i) = lines.iter().position(|l| *l == key) else {
            return Ok(None);
        };
        let tex = lines.get(i + 1).and_then(|l| l.strip_prefix("m_Texture:"));
        let Some(g) = tex.and_then(crate::scene::guid) else {
            return Ok(None);
        };
        let xy = |l: Option<&&str>, k: &str| -> Res<[f32; 2]> {
            let v = l
                .and_then(|l| l.strip_prefix(k))
                .ok_or_else(|| format!("{}: no {k} after {key}", path.display()))?;
            let f = crate::scene::flow(v)?;
            Ok([f["x"] as f32, f["y"] as f32])
        };
        let [sx, sy] = xy(lines.get(i + 2), "m_Scale:")?;
        let [ox, oy] = xy(lines.get(i + 3), "m_Offset:")?;
        Ok(Some((stem(guids.get(&g)?)?, [sx, sy, ox, oy])))
    };
    let base = match texture_of("_BaseMap:")? {
        Some(t) => Some(t),
        None => texture_of("_MainTex:")?,
    };
    let emission = match texture_of("_Emission:")? {
        Some(t) => Some(t),
        None => texture_of("_EmissionMap:")?,
    };
    let shader = lines
        .iter()
        .find_map(|l| l.strip_prefix("m_Shader:"))
        .and_then(crate::scene::guid)
        .and_then(|g| guids.get(&g).ok())
        .map(stem)
        .transpose()?
        .map(|s| {
            // AssetRipper numbers the copies of a shader (`BasicToonShader_0`).
            let base = s.trim_end_matches(|c: char| c.is_ascii_digit());
            match base.strip_suffix('_') {
                Some(b) if base.len() < s.len() => b.to_owned(),
                _ => s,
            }
        })
        .unwrap_or_else(|| "builtin".to_owned());
    let value = |k: &str| {
        let key = format!("{k}:");
        lines.iter().find_map(|l| l.strip_prefix(key.as_str()))
    };
    let mut floats = std::collections::BTreeMap::new();
    for &k in MATERIAL_FLOATS {
        if let Some(v) = value(k).and_then(|v| v.trim().parse::<f32>().ok()) {
            floats.insert(k.to_owned(), v);
        }
    }
    let mut colors = std::collections::BTreeMap::new();
    for &k in MATERIAL_COLORS {
        if let Some(v) = value(k) {
            colors.insert(k.to_owned(), rgba(v)?);
        }
    }
    Ok(MapMaterial {
        name: stem(path)?,
        shader,
        color,
        texture_st: base.as_ref().map_or([1.0, 1.0, 0.0, 0.0], |b| b.1),
        texture: base.map(|b| b.0),
        emission_texture: emission.map(|e| e.0),
        floats,
        colors,
    })
}

/// What every scene gives: the layout (no dummies, ground only where asked) and its ground's
/// transform.
struct Extracted {
    layout: MapLayout,
}

/// The `Map`/`ZoneCircle` component lines of a scene dump, and the scene file.
fn components(re: &Path, dump: &str) -> Res<(serde_json::Value, Option<serde_json::Value>)> {
    let (map, zone, _) = components_all(re, dump)?;
    Ok((map, zone))
}

/// [`components`] and the `GameManager`.
#[allow(clippy::type_complexity)]
fn components_all(
    re: &Path,
    dump: &str,
) -> Res<(
    serde_json::Value,
    Option<serde_json::Value>,
    serde_json::Value,
)> {
    let jsonl = re.join(format!("modes/scene_components/{dump}.jsonl"));
    let text = std::fs::read_to_string(&jsonl).map_err(|e| format!("{}: {e}", jsonl.display()))?;
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let map = lines
        .iter()
        .find(|v| v["class"] == "Map")
        .cloned()
        .ok_or_else(|| format!("{}: no Map component", jsonl.display()))?;
    let zone = lines.iter().find(|v| v["class"] == "ZoneCircle").cloned();
    let gm = lines
        .iter()
        .find(|v| v["class"] == "Assets.Scripts.GameManager")
        .cloned()
        .ok_or_else(|| format!("{}: no GameManager", jsonl.display()))?;
    Ok((map, zone, gm))
}

fn num_field(v: &serde_json::Value, k: &str) -> Res<f32> {
    v["fields"][k]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{}.{k} is not a number", v["class"]).into())
}

fn zone_def(z: &serde_json::Value) -> Res<ZoneDef> {
    let f = |k: &str| num_field(z, k);
    let v3 = |v: &serde_json::Value| -> Res<Vec3> {
        let n = |k: &str| -> Res<f64> {
            v[k].as_str()
                .or_else(|| v[k].as_f64().map(|_| ""))
                .and_then(|s| s.parse().ok())
                .or_else(|| v[k].as_f64())
                .ok_or_else(|| format!("zone: bad vector {v}").into())
        };
        Ok(bevy_pos(DVec3::new(n("x")?, n("y")?, n("z")?)))
    };
    let pos = z["world_pos"]
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or("zone: no world_pos")?;
    let p = |i: usize| pos[i].as_f64().ok_or("zone: bad world_pos");
    Ok(ZoneDef {
        center: bevy_pos(DVec3::new(p(0)?, p(1)?, p(2)?)),
        radius: f("_radius")?,
        // The `ZoneWall` prefab's trigger capsule (`docs/map/modes.md` §5).
        collider_radius: 0.995,
        tick_rate: f("_tickRate")?,
        tick_damage: f("_tickDamage")?,
        tick_damage_increment_per_wave: f("_tickDamageIncrementPerWave")?,
        is_speed_based: f("_isSpeedBased")? != 0.0,
        time_until_closing_starts: f("_timeUntilClosingStarts")?,
        time_to_shrink: f("_timeToShrink")?,
        time_between_shrinks: f("_timeBetweenShrinks")?,
        shrink_speed: f("_shrinkSpeed")?,
        shrink_percentage: f("_shrinkPercentage")?,
        is_zone_visible_on_start: f("_isZoneVisibleOnStart")? != 0.0,
        zone_fade_in_duration: f("_zoneFadeInDuration")?,
        fade_in_offset_time: f("_fadeInOffsetTime")?,
        minimum_radius: f("_minimumRadius")?,
        primary_target_point: v3(&z["fields"]["_primaryTargetPoint"])?,
        randomize_secondary_points: f("_randomizeSecondaryPoints")? != 0.0,
    })
}

/// A non-NormalMap scene: everything except a ground (its ground boxes stay in `colliders` and its
/// floor is a prop) and dummies. `mode`: the first mode whose scene pool has it.
fn extract(re: &Path, dump: &str, scene: &str, modes: &Table, guids: &Guids) -> Res<Extracted> {
    let (map, zone, gm) = components_all(re, dump)?;
    let bare = scene.rsplit('/').next().unwrap_or(scene);
    let mode = modes
        .rows
        .iter()
        .find(|r| {
            r.str("ScenePool")
                .is_ok_and(|p| p.split(';').any(|e| e.split(':').next() == Some(bare)))
        })
        .ok_or_else(|| format!("no mode plays {bare}"))?
        .str("ModeName")?
        .to_owned();
    let common = common(re, &map, scene)?;
    let s = &common.scene;
    let mut meshes = Vec::new();
    for c in &s.colliders {
        let Some(MeshRef::Asset(g)) = c.mesh.as_ref().filter(|_| c.enabled) else {
            continue;
        };
        if !s.active(c.go)? {
            continue;
        }
        let path = s.path(c.go)?;
        let (raw, tris) = crate::prefab::mesh_asset(guids.get(g)?)?;
        let (p, q, scl) = s.world(s.go_tr[&c.go])?;
        let mut vertices: Vec<Vec3> = raw.iter().map(|&v| bevy_pos(p + q * (scl * v))).collect();
        // The Z mirror flips the winding, and so does a mirroring scale.
        let mirrored = scl.x * scl.y * scl.z < 0.0;
        let mut triangles: Vec<[u32; 3]> = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| i as u32);
                if mirrored {
                    [a, b, c]
                } else {
                    [a, c, b]
                }
            })
            .collect();
        // `m_Convex`: PhysX collides with the hull of the vertices. A flat mesh has none: kept as it is.
        let hull = c
            .convex
            .then(|| crate::hull::hull(&vertices.iter().map(|v| v.as_dvec3()).collect::<Vec<_>>()))
            .flatten();
        let convex = hull.is_some();
        if let Some(h) = hull {
            let mut used: Vec<usize> = h.iter().flatten().copied().collect();
            used.sort_unstable();
            used.dedup();
            let at: HashMap<usize, u32> = used
                .iter()
                .enumerate()
                .map(|(k, &i)| (i, k as u32))
                .collect();
            triangles = h.iter().map(|t| t.map(|i| at[&i])).collect();
            vertices = used.iter().map(|&i| vertices[i]).collect();
        }
        let go = &s.gos[&c.go];
        meshes.push(MeshCollider {
            layer: common.layer_name(go.layer)?,
            tag: go.tag.clone(),
            is_trigger: c.trigger,
            vertices,
            triangles,
            convex,
            build: build_of(s, &common.build_roots, c.go)?,
            path,
        });
    }
    meshes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut props = Vec::new();
    let mut materials: Vec<MapMaterial> = Vec::new();
    let mut material_index: HashMap<String, u32> = HashMap::new();
    for r in &s.renderers {
        // A renderer whose filter names no mesh (fileID 0) draws nothing.
        let Some(mesh) = s.filters.get(&r.go).filter(|m| **m != MeshRef::Builtin(0)) else {
            continue;
        };
        let t = s.go_tr[&r.go];
        if !r.enabled || !s.active(r.go)? || common.ui(t)? || s.gos[&r.go].layer == ZONE_LAYER {
            continue;
        }
        // Moving things (crates, pickups, bots, balls) are drawn by their own code.
        if dynamic(&s.path(r.go)?) {
            continue;
        }
        let (p, q, scl) = s.world(t)?;
        let material = match r.materials.first() {
            Some(g) => Some(match material_index.get(g) {
                Some(&i) => i,
                None => {
                    materials.push(material(guids.get(g)?, guids)?);
                    let i = materials.len() as u32 - 1;
                    material_index.insert(g.clone(), i);
                    i
                }
            }),
            None => None,
        };
        props.push(Prop {
            path: s.path(r.go)?,
            mesh: match mesh {
                MeshRef::Builtin(id) => builtin_mesh(*id)?.to_owned(),
                MeshRef::Asset(g) => stem(guids.get(g)?)?,
            },
            // A batched mesh is already in world space.
            position: if r.batch.is_some() {
                Vec3::ZERO
            } else {
                bevy_pos(p)
            },
            rotation: if r.batch.is_some() {
                Quat::IDENTITY
            } else {
                bevy_rot(q)
            },
            scale: if r.batch.is_some() {
                Vec3::ONE
            } else {
                round_v(scl).as_vec3()
            },
            submeshes: r.batch,
            material,
            build: build_of(s, &common.build_roots, r.go)?,
        });
    }
    props.sort_by(|a, b| a.path.cmp(&b.path));
    let mut layout = common.layout;
    layout.mode = mode;
    layout
        .colliders
        .extend(common.ground.into_iter().map(|g| g.0));
    layout.colliders.sort_by(|a, b| a.path.cmp(&b.path));
    // Paths name things; siblings may share a name, so repeats get ` #2`, ` #3`...
    fn number<T>(v: &mut [T], path: impl Fn(&mut T) -> &mut String) {
        let mut seen: HashMap<String, u32> = HashMap::new();
        for x in v {
            let p = path(x);
            let n = seen.entry(p.clone()).or_default();
            *n += 1;
            if *n > 1 {
                *p = format!("{p} #{n}");
            }
        }
    }
    number(&mut layout.colliders, |b| &mut b.path);
    number(&mut layout.non_buildable, |b| &mut b.path);
    number(&mut meshes, |m| &mut m.path);
    number(&mut props, |p| &mut p.path);
    layout.meshes = meshes;
    // Materials in order of first use by the sorted props.
    let mut order: Vec<Option<u32>> = vec![None; materials.len()];
    let mut sorted = Vec::new();
    for p in &mut props {
        if let Some(m) = p.material {
            let i = *order[m as usize].get_or_insert_with(|| {
                sorted.push(materials[m as usize].clone());
                sorted.len() as u32 - 1
            });
            p.material = Some(i);
        }
    }
    layout.materials = sorted;
    layout.props = props;
    layout.zone = zone.as_ref().map(zone_def).transpose()?;
    layout.game_start_delay = Some(num_field(&gm, "_gameStartDelay")?);
    layout.glide_height = num_field(&map, "_glideStartingHeight").ok();
    let lines = scene_lines(re, dump)?;
    layout.loot = loot(re, &lines, s)?;
    layout.bot_graph = bot_graph(&lines, s)?;
    let scene_path = map["scene"].as_str().ok_or("Map line has no scene")?;
    layout.pickup_spawners = pickup_spawners(&re.join("../..").join(scene_path), s, guids)?;
    Ok(Extracted { layout })
}

/// The active, enabled `PickupableSpawner`s of the scene (script fileID 1516420007, `RE/script_guids.csv`),
/// read from its YAML, with their prefab's `RestorativePickup` percentages.
fn pickup_spawners(path: &Path, s: &Scene, guids: &Guids) -> Res<Vec<PickupSpawnerDef>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for doc in text.split("\n--- ") {
        if !doc.contains("m_Script: {fileID: 1516420007, guid: 9df183ffaacd11bd1b4053c4bb2066d3") {
            continue;
        }
        let field = |k: &str| -> Res<&str> {
            let key = format!("  {k}:");
            doc.lines()
                .find_map(|l| l.strip_prefix(key.as_str()))
                .map(str::trim)
                .ok_or_else(|| format!("PickupableSpawner without {k}").into())
        };
        let id = |k: &str| -> Res<i64> { Ok(scene::flow(field(k)?)?["fileID"] as i64) };
        let go = id("m_GameObject")?;
        if field("m_Enabled")? != "1" || !s.active(go)? {
            continue;
        }
        let prefab =
            guids.get(&scene::guid(field("_pickupablePrefab")?).ok_or("no prefab guid")?)?;
        let ptext =
            std::fs::read_to_string(prefab).map_err(|e| format!("{}: {e}", prefab.display()))?;
        let percent = |k: &str| -> Res<f32> {
            let key = format!("{k}:");
            Ok(ptext
                .lines()
                .find_map(|l| l.trim().strip_prefix(key.as_str()))
                .map_or(Ok(0.0), |v| v.trim().parse())?)
        };
        let (p, _, _) = s.world(id("_pickupablePosition")?)?;
        out.push(PickupSpawnerDef {
            path: s.path(go)?,
            prefab: stem(prefab)?,
            position: bevy_pos(p),
            respawn_time: field("_respawnTime")?.parse()?,
            health_percent: percent("_healthHealPercentage")?,
            armor_percent: percent("_armorHealPercentage")?,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Every component line of a scene dump.
fn scene_lines(re: &Path, dump: &str) -> Res<Vec<serde_json::Value>> {
    let jsonl = re.join(format!("modes/scene_components/{dump}.jsonl"));
    let text = std::fs::read_to_string(&jsonl).map_err(|e| format!("{}: {e}", jsonl.display()))?;
    Ok(text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?)
}

fn fnum(v: &serde_json::Value) -> Res<f32> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("not a number: {v}").into())
}

fn pools(v: &serde_json::Value) -> Res<Vec<WeaponPool>> {
    v.as_array()
        .map_or(&[][..], |a| a.as_slice())
        .iter()
        .map(|p| -> Res<WeaponPool> {
            Ok(WeaponPool {
                drop_rate: fnum(&p["DropRate"])?,
                weapons: p["WeaponPool"]
                    .as_array()
                    .map_or(&[][..], |a| a.as_slice())
                    .iter()
                    .filter_map(|w| w.as_str())
                    .map(|w| w.trim_start_matches("lol.1v1.weapons.").to_owned())
                    .collect(),
            })
        })
        .collect()
}

/// The GameObject at `path` (first of equal paths), its world transform, and its children's colliders.
fn go_at(s: &Scene, path: &str) -> Res<i64> {
    let mut found = None;
    for &go in s.gos.keys() {
        if s.path(go).is_ok_and(|p| p == path) {
            found = Some(found.map_or(go, |f: i64| f.min(go)));
        }
    }
    found.ok_or_else(|| format!("no GameObject at {path}").into())
}

/// World radii of the sphere colliders on `go` and below it, smallest first.
fn spheres_under(s: &Scene, go: i64) -> Res<Vec<f32>> {
    let root = s.path(go)?;
    let mut out = Vec::new();
    for c in &s.colliders {
        if c.class != 135 || !c.enabled {
            continue;
        }
        let p = s.path(c.go)?;
        if p == root || p.starts_with(&format!("{root}/")) {
            let (_, _, scl) = s.world(s.go_tr[&c.go])?;
            let r = c.round_shape.map_or(0.0, |r| r.1) * scl.abs().max_element();
            out.push(((r * 1e4).round() / 1e4) as f32);
        }
    }
    out.sort_by(f32::total_cmp);
    Ok(out)
}

/// `WeaponPickupRandomizer`, `WeaponPickup`s and `SupplyCrate`s of the scene (`docs/map/modes.md` §6).
fn loot(re: &Path, lines: &[serde_json::Value], s: &Scene) -> Res<Option<Loot>> {
    let of = |class: &'static str| lines.iter().filter(move |v| v["class"] == class);
    let weapon_pools = of("WeaponPickupRandomizer")
        .next()
        .map(|r| pools(&r["fields"]["_possibleWeapons"]))
        .transpose()?
        .unwrap_or_default();
    // A placed weapon (`_defaultWeapon`) only counts without a randomizer, which overrides it (the BR maps).
    let ids = if weapon_pools.is_empty() {
        weapon_ids(re)?
    } else {
        HashMap::new()
    };
    let mut weapon_pickups = Vec::new();
    for w in of("WeaponPickup") {
        let path = w["path"].as_str().ok_or("pickup without path")?.to_owned();
        let go = go_at(s, &path)?;
        if !s.active(go)? {
            continue;
        }
        let (p, q, _) = s.world(s.go_tr[&go])?;
        let f = &w["fields"];
        // `_defaultWeapon`: a `WeaponBaseData` asset; its `Id`.
        let weapon = f["_defaultWeapon"]["guid"]
            .as_str()
            .and_then(|g| ids.get(g))
            .map(|id| id.trim_start_matches("lol.1v1.weapons.").to_owned());
        weapon_pickups.push(WeaponPickupDef {
            position: bevy_pos(p),
            rotation: bevy_rot(q),
            weapon,
            level: fnum(&f["_defaultLevel"]).unwrap_or(1.0) as i32,
            pick_up_on_touch: f["_pickUpOnTouch"] == "1",
            pickup_delay: fnum(&f["_pickupDelay"])?,
            radius: spheres_under(s, go)?.last().copied().unwrap_or(0.0),
            path,
        });
    }
    weapon_pickups.sort_by(|a, b| a.path.cmp(&b.path));
    let mut crates = Vec::new();
    for c in of("SupplyCrate") {
        let path = c["path"].as_str().ok_or("crate without path")?.to_owned();
        let go = go_at(s, &path)?;
        if !s.active(go)? {
            continue;
        }
        let (p, q, _) = s.world(s.go_tr[&go])?;
        let f = &c["fields"];
        let n = |k: &str| fnum(&f[k]);
        let range = |a: &str, b: &str| -> Res<[i32; 2]> { Ok([n(a)? as i32, n(b)? as i32]) };
        let radii = spheres_under(s, go)?;
        let d = &f["_dropForce"];
        crates.push(CrateDef {
            position: bevy_pos(p),
            rotation: bevy_rot(q),
            open_radius: radii.first().copied().unwrap_or(0.0),
            proximity_radius: radii.last().copied().unwrap_or(0.0),
            time_to_open: n("_timeToOpen")?,
            time_until_drops: n("_timeUntilCrateDropsSpawn")?,
            delay_despawn: n("_delayDespawnOpenedCrate")?,
            drop_force: Vec3::new(fnum(&d["x"])?, fnum(&d["y"])?, fnum(&d["z"])?),
            weapon_pool: pools(&f["_weaponPool"])?,
            restoratives: f["_restorativeItemPool"]
                .as_array()
                .map_or(&[][..], |a| a.as_slice())
                .iter()
                .filter_map(|w| w.as_str())
                .map(|w| w.trim_start_matches("lol.1v1.weapons.").to_owned())
                .collect(),
            weapons: range("_minWeaponsToSpawn", "_maxWeaponsToSpawn")?,
            restorative_count: range("_minRestorativesToSpawn", "_maxRestorativesToSpawn")?,
            ammo_chance: n("_weaponAmmoDropChance")?,
            ammo_count: range(
                "_minWeaponAmmoPickupsToSpawn",
                "_maxWeaponAmmoPickupsToSpawn",
            )?,
            materials_chance: n("_buildingAmmoDropChance")?,
            materials_count: range(
                "_minBuildingAmmoPickupsToSpawn",
                "_maxBuildingAmmoPickupsToSpawn",
            )?,
            materials_amount: n("_buildingAmmoToDrop")? as i32,
            power_cube_chance: n("_powerCubeDropChance")?,
            power_cube_count: range("_minPowerCubePickupsToSpawn", "_maxPowerCubePickupsToSpawn")?,
            path,
        });
    }
    crates.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(
        (!weapon_pools.is_empty() || !weapon_pickups.is_empty() || !crates.is_empty()).then_some(
            Loot {
                weapon_pools,
                weapon_pickups,
                crates,
            },
        ),
    )
}

/// Weapon ids (`Id:` of the `WeaponBaseData` assets in `MonoBehaviour/`) by asset guid.
fn weapon_ids(re: &Path) -> Res<HashMap<String, String>> {
    let dir = crate::util::export(re).join("Assets/MonoBehaviour");
    let mut out = HashMap::new();
    for e in std::fs::read_dir(&dir)? {
        let path = e?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("asset") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let Some(id) = text
            .lines()
            .find_map(|l| l.strip_prefix("  Id: "))
            .filter(|id| id.starts_with("lol.1v1.weapons."))
        else {
            continue;
        };
        let meta = std::fs::read_to_string(path.with_extension("asset.meta"))?;
        if let Some(g) = meta.lines().find_map(|l| l.strip_prefix("guid: ")) {
            out.insert(g.trim().to_owned(), id.trim().to_owned());
        }
    }
    Ok(out)
}

/// `JustPlay.Bots.Graph`: its nodes (`_nodes`, the `Node` scripts) at their GameObjects' world positions, and
/// each node's `_connections`.
fn bot_graph(lines: &[serde_json::Value], s: &Scene) -> Res<Option<BotGraph>> {
    let Some(graph) = lines.iter().find(|v| v["class"] == "Graph") else {
        return Ok(None);
    };
    let refs = |v: &serde_json::Value| -> Vec<i64> {
        v.as_array()
            .map_or(&[][..], |a| a.as_slice())
            .iter()
            .filter_map(|r| r["fileID"].as_str()?.parse().ok())
            .collect()
    };
    let ids = refs(&graph["fields"]["_nodes"]);
    // Node scripts by GameObject, for their connections.
    let by_go: HashMap<i64, &serde_json::Value> = lines
        .iter()
        .filter(|v| v["class"] == "Node")
        .filter_map(|v| {
            Some((
                v["fields"]["m_GameObject"]["fileID"]
                    .as_str()?
                    .parse()
                    .ok()?,
                v,
            ))
        })
        .collect();
    let gos: Vec<i64> = ids
        .iter()
        .filter_map(|id| s.behaviours.get(id).copied())
        .collect();
    let index: HashMap<i64, u32> = gos
        .iter()
        .enumerate()
        .map(|(i, &g)| (g, i as u32))
        .collect();
    let mut nodes = Vec::new();
    for &go in &gos {
        let (p, _, _) = s.world(s.go_tr[&go])?;
        let links = by_go
            .get(&go)
            .map(|v| refs(&v["fields"]["_connections"]))
            .unwrap_or_default()
            .iter()
            .filter_map(|c| s.behaviours.get(c).and_then(|g| index.get(g)).copied())
            .collect();
        nodes.push(BotNode {
            name: s.name(s.go_tr[&go])?.to_owned(),
            position: bevy_pos(p),
            links,
        });
    }
    Ok((!nodes.is_empty()).then_some(BotGraph { nodes }))
}

/// Colliders of moving things, which their own code places: players, bots and zombies, the dummies' rigs,
/// supply crates, pickups, balls.
fn dynamic(path: &str) -> bool {
    const ROOTS: &[&str] = &[
        "PolyPlayer",
        "SupplyCrate",
        "WeaponPickup",
        "Pickupable",
        "LOLBallFieldBall",
        "SoccerBall",
        "KickableBall",
        "BattleRoyaleBot",
        "Zombie",
    ];
    path.split('/')
        .any(|part| ROOTS.iter().any(|r| part.starts_with(r)))
}

/// The `Zone` layer (23): the zone wall's trigger and renderer, drawn and tested by the zone code.
const ZONE_LAYER: i32 = 23;

/// What NormalMap and the other scenes share: bounds, spawn sets, layers, box colliders.
struct Common {
    scene: Scene,
    layout: MapLayout,
    /// Boxes on layer `Ground`, with their GameObject's world transform.
    ground: Vec<(BoxCollider, (DVec3, DQuat, DVec3))>,
    layer_names: HashMap<i32, String>,
    /// The GameObject of each kept scene build, to its index in `layout.scene_builds`.
    build_roots: HashMap<i64, u32>,
}

/// The scene build a GameObject belongs to: its nearest ancestor (or itself) in `roots`.
fn build_of(s: &Scene, roots: &HashMap<i64, u32>, go: i64) -> Res<Option<u32>> {
    let mut t = s.go_tr[&go];
    loop {
        let tr = s.tr(t)?;
        if let Some(&i) = roots.get(&tr.go) {
            return Ok(Some(i));
        }
        if tr.father == 0 {
            return Ok(None);
        }
        t = tr.father;
    }
}

/// `BuildingNetworkController.InitializeSceneBuildings` (`BuildingNetworkController.cs:312`): the
/// controller's `_sceneBuildings`, in order, those with `IsSceneBuilding` (and active at load: an inactive
/// one has nothing to collide or draw), at `GetGridSnappedPosition` (rounded to the millimetre, `:403`).
fn scene_builds(s: &Scene) -> Res<(Vec<SceneBuild>, HashMap<i64, u32>)> {
    let (mut out, mut roots) = (Vec::new(), HashMap::new());
    for id in &s.scene_buildings {
        let Some(b) = s.buildings.get(id) else {
            continue;
        };
        let f = |k: &str| -> Res<&str> {
            b.fields
                .get(k)
                .map(String::as_str)
                .ok_or_else(|| format!("scene building &{id} has no {k}").into())
        };
        if f("IsSceneBuilding")? != "1" || !s.active(b.go)? {
            continue;
        }
        let (p, q, _) = s.world(s.go_tr[&b.go])?;
        let snapped = DVec3::from_array((p * 1000.0).to_array().map(f64::round_ties_even)) / 1000.0;
        roots.insert(b.go, out.len() as u32);
        out.push(SceneBuild {
            path: s.path(b.go)?,
            kind: rusty1v1_data::building::BuildingType::from_unity(f("BuildingType")?.parse()?),
            position: bevy_pos(snapped),
            rotation: bevy_rot(q),
            max_health: f("MaxHealth")?.parse()?,
            material: f("AmountOfMaterialInBuilding")?.parse()?,
            is_prop: f("IsProp")? == "1",
            drops_materials: f("DropsBuildingMaterialsOnHit")? == "1",
        });
    }
    Ok((out, roots))
}

impl Common {
    fn layer_name(&self, layer: i32) -> Res<String> {
        self.layer_names
            .get(&layer)
            .cloned()
            .ok_or_else(|| format!("unknown layer {layer}").into())
    }

    /// Whether a Transform is UI (under a RectTransform root).
    fn ui(&self, mut t: i64) -> Res<bool> {
        loop {
            let tr = self.scene.tr(t)?;
            if tr.rect {
                return Ok(true);
            }
            if tr.father == 0 {
                return Ok(false);
            }
            t = tr.father;
        }
    }
}

/// NormalMap: the Practice layout.
fn practice(re: &Path) -> Res<Output> {
    let (map, _) = components(re, "Maps__NormalMap")?;
    let mut c = common(re, &map, SCENE)?;
    let ground = std::mem::take(&mut c.ground);
    let [(collider, (gp, gq, gs))]: [_; 1] = ground
        .try_into()
        .map_err(|g: Vec<_>| format!("{SCENE}: expected 1 Ground collider, found {}", g.len()))?;
    finish_practice(re, c.layout, collider, gp, gq, gs)
}

fn common(re: &Path, map: &serde_json::Value, scene_label: &str) -> Res<Common> {
    let what = || format!("{scene_label}: Map");
    let fid = |k: &str| -> Res<i64> {
        map["fields"][k]["fileID"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("{}.{k} has no fileID", what()).into())
    };
    let num = |k: &str| num_field(map, k);
    // `Map.cs` boundary fields; mirroring Z swaps which end is the minimum.
    let corner = |end: &str| -> Res<Vec3> {
        Ok(coords::pos(Vec3::new(
            num(&format!("_map{end}X"))?,
            num(&format!("_map{end}Y"))?,
            num(&format!("_map{end}Z"))?,
        )))
    };
    let (a, b) = (corner("Min")?, corner("Max")?);
    let bounds = Bounds {
        min: clean_v(a.min(b)),
        max: clean_v(a.max(b)),
    };
    let scene_rel = map["scene"].as_str().ok_or("Map line has no scene")?;
    let s = Scene::read(&re.join("../..").join(scene_rel))?;

    // A spawn set the scene leaves unset (fileID 0: the tutorials have only single points) is empty.
    let points = |parent: i64| -> Res<Vec<SpawnPoint>> {
        if parent == 0 {
            return Ok(Vec::new());
        }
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
    // A team parent whose children are points, not team groups (Cubes points all three sets at one
    // parent), has no teams.
    let team_parent = fid("_teamSpawnPoints")?;
    let grouped = team_parent != 0
        && s.children(team_parent)?
            .iter()
            .all(|&t| s.children(t).is_ok_and(|c| !c.is_empty()));
    let spawns = SpawnSets {
        single: points(fid("_singleSpawnPoints")?)?,
        ffa: points(fid("_ffaSpawnPoints")?)?,
        teams: if grouped {
            s.children(team_parent)?
                .iter()
                .map(|&t| -> Res<SpawnTeam> {
                    Ok(SpawnTeam {
                        name: s.name(t)?.to_owned(),
                        points: points(t)?,
                    })
                })
                .collect::<Res<_>>()?
        } else {
            Vec::new()
        },
    };

    // Colliders active at load, split into ground / non-buildable / other. The zone's trigger is
    // the zone code's (`ZONE_LAYER`); mesh colliders are read by `extract`.
    let layer_rows = read_csv(&re.join("player/layers.csv"))?;
    let mut layer_names = HashMap::new();
    for r in &layer_rows.rows {
        layer_names.insert(r.i32("index")?, r.str("name")?.to_owned());
    }
    let (builds, build_roots) = scene_builds(&s)?;
    let (mut ground, mut non_buildable, mut colliders) = (Vec::new(), Vec::new(), Vec::new());
    let mut capsules = Vec::new();
    for c in &s.colliders {
        if !c.enabled || !s.active(c.go)? || s.gos[&c.go].layer == ZONE_LAYER || c.mesh.is_some() {
            continue;
        }
        let path = s.path(c.go)?;
        let go = &s.gos[&c.go];
        // A crate's no-build box stays (inferred: it goes away with the opened crate in the original).
        if dynamic(&path)
            && layer_names
                .get(&go.layer)
                .is_none_or(|l| l != "NonBuildable")
        {
            continue;
        }
        let (p, q, scl) = s.world(s.go_tr[&c.go])?;
        let Some((center, size)) = c.box_shape else {
            let (centre, radius, height, dir) = c
                .round_shape
                .ok_or_else(|| format!("collider class {} at {path}", c.class))?;
            // Unity scales a capsule's radius by the larger of the two other axes and its height by its
            // own axis (`CapsuleCollider`); a sphere's radius by the largest axis.
            let s3 = scl.abs();
            let (axis, r_scale, h_scale) = match dir {
                0 => (DVec3::X, s3.y.max(s3.z), s3.x),
                2 => (DVec3::Z, s3.x.max(s3.y), s3.z),
                _ => (DVec3::Y, s3.x.max(s3.z), s3.y),
            };
            let (r, half) = if c.class == 135 {
                (radius * s3.max_element(), 0.0)
            } else {
                let r = radius * r_scale;
                (r, (height * h_scale / 2.0 - r).max(0.0))
            };
            let mid = p + q * (scl * centre);
            let off = q * axis * half;
            capsules.push(CapsuleCollider {
                layer: layer_names
                    .get(&go.layer)
                    .ok_or_else(|| format!("{path}: unknown layer {}", go.layer))?
                    .clone(),
                tag: go.tag.clone(),
                is_trigger: c.trigger,
                a: bevy_pos(mid - off),
                b: bevy_pos(mid + off),
                radius: ((r * 1e4).round() / 1e4) as f32,
                build: build_of(&s, &build_roots, c.go)?,
                path,
            });
            continue;
        };
        let b = BoxCollider {
            layer: layer_names
                .get(&go.layer)
                .ok_or_else(|| format!("{path}: unknown layer {}", go.layer))?
                .clone(),
            tag: go.tag.clone(),
            is_trigger: c.trigger,
            center: bevy_pos(p + q * (scl * center)),
            half_extents: round_v((scl * size).abs() / 2.0).as_vec3(),
            rotation: bevy_rot(q),
            build: build_of(&s, &build_roots, c.go)?,
            path,
        };
        match b.layer.as_str() {
            "Ground" => ground.push((b, (p, q, scl))),
            "NonBuildable" => non_buildable.push(b),
            _ => colliders.push(b),
        }
    }
    non_buildable.sort_by(|a, b| a.path.cmp(&b.path));
    colliders.sort_by(|a, b| a.path.cmp(&b.path));
    capsules.sort_by(|a, b| a.path.cmp(&b.path));
    ground.sort_by(|a, b| a.0.path.cmp(&b.0.path));

    // Cross-check against Task 01's non-buildable dump.
    let nb_rows = read_csv(&re.join("building/nonbuildable_boxes.csv"))?;
    let nb_csv = nb_rows
        .rows
        .iter()
        .filter(|r| r.str("scene").is_ok_and(|s| s == scene_label))
        .count();
    // Task 01's dump counts inactive boxes too (the tutorials' crate box, inactive at load).
    let nb_all = s
        .colliders
        .iter()
        .filter(|c| c.box_shape.is_some())
        .filter(|c| {
            layer_names
                .get(&s.gos[&c.go].layer)
                .is_some_and(|l| l == "NonBuildable")
        })
        .count();
    if nb_csv != non_buildable.len() && nb_csv != nb_all {
        return Err(format!(
            "{scene_label}: {} NonBuildable boxes in scene vs {nb_csv} in nonbuildable_boxes.csv",
            non_buildable.len()
        )
        .into());
    }

    // Layer table: the fixed set plus every layer a kept collider uses.
    let mut keep: Vec<&str> = LAYERS.to_vec();
    keep.extend(
        ground
            .iter()
            .map(|g| &g.0)
            .chain(&non_buildable)
            .chain(&colliders)
            .map(|b| b.layer.as_str()),
    );
    keep.extend(capsules.iter().map(|c| c.layer.as_str()));
    for c in &s.colliders {
        if c.mesh.is_some() && c.enabled && s.active(c.go)? {
            if let Some(n) = layer_names.get(&s.gos[&c.go].layer) {
                keep.push(n);
            }
        }
    }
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

    let layout = MapLayout {
        scene: scene_label.to_owned(),
        mode: String::new(),
        ground: None,
        bounds,
        spawns,
        non_buildable,
        layers,
        colliders,
        dummies: Vec::new(),
        meshes: Vec::new(),
        spawn_height: num("_spawnHeight")?,
        spawn_edge_offset: num("_spawnEdgeOffset")?,
        game_start_delay: None,
        zone: None,
        props: Vec::new(),
        materials: Vec::new(),
        capsules,
        glide_height: None,
        loot: None,
        bot_graph: None,
        pickup_spawners: Vec::new(),
        scene_builds: builds,
        render: Some(render(re, scene_label)?),
    };
    Ok(Common {
        scene: s,
        layout,
        ground,
        layer_names,
        build_roots,
    })
}

fn finish_practice(
    re: &Path,
    mut layout: MapLayout,
    collider: BoxCollider,
    gp: DVec3,
    gq: DQuat,
    gs: DVec3,
) -> Res<Output> {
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
    layout.mode = MODE.to_owned();
    layout.ground = Some(Ground {
        position: bevy_pos(gp),
        rotation: bevy_rot(gq),
        scale: round_v(gs).as_vec3(),
        collider,
        walkable_y,
    });
    layout.dummies = dummies;
    layout.validate()?;
    Ok(Output {
        rel: files::PRACTICE_MAP,
        text: ron(&layout)?,
    })
}

/// The scene's light and sky (Task 20): `RE/render/scenes.json` (`tools/scripts/render_tables.py`, from the
/// build's level files) and the High quality's shadow numbers (`EXP/MonoBehaviour/UniversalRP-HighQuality.asset`,
/// which `QualitySettings._qualities` gives to `Quality.High`).
fn render(re: &Path, scene: &str) -> Res<SceneRender> {
    let path = re.join("render/scenes.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let all: serde_json::Value = serde_json::from_str(&text)?;
    let s = &all[scene];
    let what = |k: &str| format!("{}: {scene}.{k}", path.display());
    let num = |v: &serde_json::Value, k: &str| -> Res<f32> {
        Ok(v[k].as_f64().ok_or_else(|| what(k))? as f32)
    };
    let list = |v: &serde_json::Value, k: &str| -> Res<Vec<f32>> {
        v[k].as_array()
            .ok_or_else(|| what(k))?
            .iter()
            .map(|x| Ok(x.as_f64().ok_or_else(|| what(k))? as f32))
            .collect()
    };
    // Nothing here draws fog; no playable scene has it on, and a new one must not lose it silently.
    if s["fog"].as_bool().ok_or_else(|| what("fog"))? {
        return Err(format!("{scene}: fog is on, which the port does not draw").into());
    }
    // `RenderSettings`' final ambient probe (linear): the baked one for a skybox ambient, the colour for a flat one.
    let ambient = match s["ambient_mode"].as_i64() {
        Some(0) => {
            let k = num(s, "ambient_intensity")?;
            list(s, "ambient_probe")?.iter().map(|v| v * k).collect()
        }
        Some(3) => {
            let c = list(s, "ambient_sky")?;
            let mut sh = vec![0.0; 27];
            for (i, v) in c.iter().enumerate() {
                // The sRGB curve, exactly (Unity's `GammaToLinearSpaceExact`).
                sh[i * 9] = if *v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                };
            }
            sh
        }
        m => return Err(format!("{scene}: ambient mode {m:?} is not ported").into()),
    };
    let lights = s["lights"].as_array().ok_or_else(|| what("lights"))?;
    let sun = match &lights[..] {
        [] => None,
        [l] => {
            let (c, q) = (list(l, "color")?, list(l, "rotation")?);
            let urp =
                crate::util::export(re).join("Assets/MonoBehaviour/UniversalRP-HighQuality.asset");
            let asset = |k: &str| -> Res<f32> { Ok(crate::util::yaml_value(&urp, k)?.parse()?) };
            let kind = l["shadows"].as_i64().ok_or_else(|| what("shadows"))?;
            Some(Sun {
                color: [c[0], c[1], c[2]],
                intensity: num(l, "intensity")?,
                rotation: coords::rot(Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()),
                shadows: if kind == 0 {
                    None
                } else {
                    Some(SunShadows {
                        strength: num(l, "shadow_strength")?,
                        soft: kind == 2,
                        distance: asset("m_ShadowDistance")?,
                        cascades: asset("m_ShadowCascadeCount")? as u32,
                        cascade_split: asset("m_Cascade2Split")?,
                        cascade_border: asset("m_CascadeBorder")?,
                        resolution: asset("m_MainLightShadowmapResolution")? as u32,
                        depth_bias: asset("m_ShadowDepthBias")?,
                        normal_bias: asset("m_ShadowNormalBias")?,
                    })
                },
            })
        }
        more => return Err(format!("{scene}: {} directional lights", more.len()).into()),
    };
    Ok(SceneRender {
        ambient,
        sun,
        sky: s["sky"].as_str().map(str::to_owned),
    })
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
