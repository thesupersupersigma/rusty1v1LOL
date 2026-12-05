//! building.ron from `ignored/re/building/` (pieces, piece_options, edit_patterns,
//! intersection_points, constants CSVs + prefab_<piece>.json for option transforms).
use crate::prefab;
use crate::util::{export, read_csv, ron, yaml_value, Row, Table};
use crate::{Output, Res};
use glam::{Quat, Vec3};
use rusty1v1_data::building::*;
use rusty1v1_data::coords;
use std::path::Path;

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let dir = re.join("building");
    let consts = read_csv(&dir.join("constants.csv"))?;
    let pieces = read_csv(&dir.join("pieces.csv"))?;
    let options = read_csv(&dir.join("piece_options.csv"))?;
    let patterns = read_csv(&dir.join("edit_patterns.csv"))?;
    let points = read_csv(&dir.join("intersection_points.csv"))?;

    let c = |name: &str| -> Res<&Row> {
        consts
            .rows
            .iter()
            .find(|r| r.str("name").is_ok_and(|n| n == name))
            .ok_or_else(|| format!("{}: no constant {name:?}", consts.path.display()).into())
    };
    let num = |name: &str| -> Res<f32> { c(name)?.f32("value") };
    // "a / b / c s" style cells
    let parts = |name: &str| -> Res<Vec<f32>> {
        c(name)?
            .str("value")?
            .split('/')
            .map(|s| {
                Ok(s.trim()
                    .trim_end_matches(" s")
                    .parse::<f32>()
                    .map_err(|e| format!("constant {name:?}: {e}"))?)
            })
            .collect()
    };

    let size_x = num("sizeX (grid step in x,z)")?;
    let size_y = num("sizeY (grid step / storey height)")?;
    let size_xy = num("sizeXY")?;
    let nb_radius = size_xy / 3.0;
    let nb_csv = num("nonBuildableAreaOverlapThreshold")?;
    check((nb_radius - nb_csv).abs() < 1e-4, || {
        format!("sizeXY/3 = {nb_radius} but constants.csv says {nb_csv}")
    })?;
    let probe = parts("collision radius default / non-edge probe radius (m)")?;
    let tbb_row = c("PlayerBuildingManager.timeBetweenBuilds (s)")?;
    // code default is only given in the notes column: "... (code default 0.1)"
    let tbb_default: f32 = tbb_row
        .str("kind/notes")?
        .split_once("code default ")
        .and_then(|(_, s)| s.split(')').next())
        .ok_or("timeBetweenBuilds: no code default in notes")?
        .parse()?;
    let pickup = parts("pickup pickUpOnTouch / delay / anim")?;
    let alpha = parts("min / max health alpha")?;
    let part_delay = parts("BuildingPart collider activate delay / no-touch time (s)")?;
    check(
        probe.len() == 2 && pickup.len() == 3 && alpha.len() == 2 && part_delay.len() == 2,
        || "constants.csv: unexpected '/' list length".into(),
    )?;

    let constants = BuildingConstants {
        size_x,
        size_y,
        size_xy,
        non_buildable_overlap_radius: nb_radius,
        neighbor_probe_radius_edges: probe[0],
        neighbor_probe_radius: probe[1],
        time_between_builds_serialized: tbb_row.f32("value")?,
        time_between_builds_code_default: tbb_default,
        // Serialized wins over the field initializer; the ACTk hiddenValue (bytes 2/3 swapped, then xor
        // currentCryptoKey, PolyPlayer.prefab:3677) decodes to 0.01 too. Runtime use still (inferred).
        time_between_builds_used: BuildRateSource::Serialized,
        collapse_delay: num("PlayerBuildingManager.neighborsTimeToDie (s)")?,
        preview_slide_time: num("PlayerBuildingManager.animationDuration (s)")?,
        controller_edit_delay: num("PlayerBuildingManager.controllerEditDelay (s)")?,
        ray_cast_max_distance: num("PlayerBuildingManager.rayCastMaxDistance (m)")?,
        place_failed_toast_interval: num("TIME_BETWEEN_ERRORS (toast throttle, s)")?,
        initial_health_fraction: num("initial building health percentage")?,
        initial_health_regen_duration: num("initial health regen duration (s)")?,
        initial_health_regen_interval: num("initial health regen interval (s)")?,
        default_material: c("default build material id")?.str("value")?.to_owned(),
        hp_multiplier: num("HPMultiplier default")?,
        prefab_building_ammo: c("BuildingAmmo default (ObscuredInt fakeValue)")?.i32("value")?,
        material_pickup_amount: c("Building pickup default amount (prefab)")?.i32("value")?,
        material_pickup_on_touch: pickup[0] != 0.0,
        material_pickup_delay: pickup[1],
        material_pickup_animation_time: pickup[2],
        destroy_fade_time: num("destroy animation delay (s)")?,
        health_alpha_min: alpha[0],
        health_alpha_max: alpha[1],
        collider_activate_delay: part_delay[0],
        collider_no_touch_time: part_delay[1],
    };

    let lrow = consts
        .rows
        .iter()
        .find(|r| {
            r.str("name")
                .is_ok_and(|n| n.starts_with("building tags/layers:"))
        })
        .ok_or("constants.csv: no layer row")?;
    let lnames: Vec<&str> = lrow
        .str("name")?
        .split_once(':')
        .ok_or("layer row")?
        .1
        .split(',')
        .map(str::trim)
        .collect();
    let lidx: Vec<&str> = lrow.str("value")?.split(',').collect();
    check(lnames.len() == lidx.len(), || {
        "constants.csv: layer names/indices length differ".into()
    })?;
    let mut layers = lnames
        .iter()
        .zip(&lidx)
        .map(|(n, i)| {
            Ok(Layer {
                name: n.to_string(),
                index: i.trim().parse()?,
            })
        })
        .collect::<Res<Vec<_>>>()?;
    layers.sort_by_key(|l| l.index);

    let ammo_per_build = c("AMMO_PER_BUILD (materials per placed piece)")?.i32("value")?;
    let health_default = c("material health Default (level 1)")?.i32("value")?;
    let health_golden = c("material health Golden (level 1)")?.i32("value")?;
    let factor = |n: &str| num(&format!("{n}MaxDistance factor"));

    let mut out = Vec::new();
    for r in &pieces.rows {
        let name = r.str("piece")?.to_owned();
        let at = |what: &str| format!("{}:{} {name}: {what}", pieces.path.display(), r.line);
        let rule = r
            .str("grid_center_y_rule")?
            .strip_prefix("y = 3.5*k")
            .ok_or_else(|| at("grid_center_y_rule"))?
            .trim();
        let grid_y_offset = match rule.strip_prefix('+') {
            Some(s) => s.split_whitespace().next().unwrap_or("").parse()?,
            None => 0.0,
        };
        let layer_txt = r.str("layer")?;
        let layer = layer_txt
            .rsplit_once('(')
            .and_then(|(_, s)| s.split_once(')'))
            .ok_or_else(|| at("layer"))?
            .0
            .parse()?;
        let nodes = prefab_nodes(&dir, &name)?;
        let yaml = export(re).join(format!("Assets/Resources/{name}.prefab"));
        let reposition_up = match yaml_value(&yaml, "CheckDistanceUp")?.as_str() {
            "0" => false,
            "1" => true,
            v => return Err(at(&format!("CheckDistanceUp {v}")).into()),
        };
        // `re/../..`: the mesh paths in the dump are relative to the project root.
        let project = re.join("../..");
        let piece_opts = piece_options(&project, &yaml, &nodes, &name, &options, &points)?;
        let (mask_slots, bits_per_slot, edit_patterns) =
            edit_table(&name, r.parse("edit_tiles")?, &patterns, &piece_opts)?;
        let p = BuildPieceDef {
            building_type: BuildingType::from_unity(r.i32("BuildingType_enum")?),
            mesh: r.str("full_option_mesh")?.to_owned(),
            size: Vec3::new(r.f32("size_x_m")?, r.f32("size_y_m")?, r.f32("size_z_m")?),
            grid_y_offset,
            layer,
            health_default: r.i32("health_default_material")?,
            health_golden: r.i32("health_golden_material")?,
            cost: r.i32("cost_materials_per_place")?,
            place_max_dist_factor: r.f32("place_max_dist_factor (x sizeXY=4.25)")?,
            edit_max_dist_factor: r.f32("edit_max_dist_factor (x sizeXY=4.25)")?,
            edit_tiles: r.parse("edit_tiles")?,
            reposition_up,
            edit_box: prefab::edit_box(&nodes)?,
            mask_slots,
            bits_per_slot,
            options: piece_opts,
            edit_patterns,
            name: name.clone(),
        };
        // cross-checks between pieces.csv and constants.csv
        check(
            r.f32("grid_step_xz_m (sizeX)")? == size_x && r.f32("grid_step_y_m (sizeY)")? == size_y,
            || at("grid step != constants"),
        )?;
        check(p.cost == ammo_per_build, || at("cost != AMMO_PER_BUILD"))?;
        check(
            p.health_default == health_default && p.health_golden == health_golden,
            || at("health != material health"),
        )?;
        check(
            r.parse::<usize>("option_count (edit shapes)")? == p.options.len(),
            || at("option_count != piece_options.csv rows"),
        )?;
        // roof places with the floor range, edits with its own (PlayerBuildingManager.IsCloseToBuilding)
        let (place_f, edit_f) = match p.name.as_str() {
            "Roof" => (factor("floor")?, factor("roof")?),
            n => (factor(&n.to_lowercase())?, factor(&n.to_lowercase())?),
        };
        check(
            p.place_max_dist_factor == place_f && p.edit_max_dist_factor == edit_f,
            || at("distance factor != constants"),
        )?;
        out.push(p);
    }

    let file = BuildingFile {
        constants,
        layers,
        pieces: out,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: rusty1v1_data::files::BUILDING,
        text: ron(&file)?,
    }])
}

fn check(cond: bool, msg: impl FnOnce() -> String) -> Res<()> {
    if cond {
        Ok(())
    } else {
        Err(msg().into())
    }
}

/// Snaps float noise (e.g. cos 90 deg) to 1e-6 and turns -0.0 into 0.0 so output stays tidy.
fn tidy(v: f32) -> f32 {
    (v * 1e6).round() / 1e6 + 0.0
}

/// `prefab_<piece>.json`: the prefab's nodes in depth-first order.
fn prefab_nodes(dir: &Path, piece: &str) -> Res<Vec<serde_json::Value>> {
    let path = dir.join(format!("prefab_{piece}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn piece_options(
    project: &Path,
    yaml: &Path,
    nodes: &[serde_json::Value],
    piece: &str,
    options: &Table,
    points: &Table,
) -> Res<Vec<PieceOption>> {
    // Depth-1 nodes are the root's children in m_Children order, so an option's position among
    // them is BuildingShapeState.ChildIndex.
    let children: Vec<(usize, &serde_json::Value)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n["depth"] == 1)
        .collect();
    let vec3 = |v: &serde_json::Value, k: &str| -> Res<Vec3> {
        let a = v[k]
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| format!("prefab_{piece}.json: {k} not a 3-array"))?;
        let f = |i: usize| {
            a[i].as_f64()
                .map(|x| x as f32)
                .ok_or_else(|| format!("prefab_{piece}.json: {k}[{i}] not a number"))
        };
        Ok(Vec3::new(f(0)?, f(1)?, f(2)?))
    };

    let mut out = Vec::new();
    for r in options
        .rows
        .iter()
        .filter(|r| r.str("piece").is_ok_and(|p| p == piece))
    {
        let at = |what: &str| format!("{}:{}: {what}", options.path.display(), r.line);
        let index: usize = r.parse("option_index (BuildingShapeState.ChildIndex)")?;
        check(index == out.len(), || at("option_index not sequential"))?;
        let name = r.str("option_name")?.to_owned();
        let &(start, node) = children
            .get(index)
            .filter(|(_, n)| n["name"] == name.as_str())
            .ok_or_else(|| {
                at(&format!(
                    "child {index} of prefab_{piece}.json is not {name:?}"
                ))
            })?;
        check(
            vec3(node, "local_scale")?.abs_diff_eq(Vec3::ONE, 1e-5),
            || at("authored option scale is not 1"),
        )?;
        // prefab_*.json eulers are X-Y-Z aerospace (building_prefab_dump.py euler(): q = qz*qy*qx), not Unity's ZXY.
        let e = vec3(node, "local_euler")?;
        let q = coords::rot(Quat::from_euler(
            glam::EulerRot::ZYX,
            e.z.to_radians(),
            e.y.to_radians(),
            e.x.to_radians(),
        ));
        let size: Vec<f32> = r
            .str("mesh_size_xyz_m")?
            .split('x')
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        check(size.len() == 3, || at("mesh_size_xyz_m"))?;
        let (mut mesh_colliders, mut box_colliders) = (0, 0);
        for part in r.str("colliders_under_option")?.split(';') {
            let (n, kind) = part
                .split_once('x')
                .ok_or_else(|| at("colliders_under_option"))?;
            match kind {
                "MeshCollider" => mesh_colliders += n.parse::<u8>()?,
                "BoxCollider" => box_colliders += n.parse::<u8>()?,
                k => return Err(at(&format!("unknown collider {k}")).into()),
            }
        }
        let mut ips = Vec::new();
        for p in points.rows.iter().filter(|p| {
            p.str("piece").is_ok_and(|s| s == piece)
                && p.parse::<usize>("option_index").is_ok_and(|i| i == index)
        }) {
            let pat = |what: &str| format!("{}:{}: {what}", points.path.display(), p.line);
            check(p.str("option_name")? == name, || {
                pat("option_name differs from piece_options.csv")
            })?;
            check(p.parse::<usize>("point_index")? == ips.len(), || {
                pat("point_index not sequential")
            })?;
            let v = coords::pos(Vec3::new(p.f32("x")?, p.f32("y")?, p.f32("z")?));
            ips.push(IntersectionPoint {
                pos: v + Vec3::ZERO,
                is_edge: p.bool("is_edge")?,
            }); // + 0 drops -0.0
        }
        let kind = match r.str("kind")? {
            "BuildingOption" => OptionKind::Building,
            "DoorOption" => OptionKind::Door,
            k => return Err(at(&format!("unknown option kind {k}")).into()),
        };
        let swing = match kind {
            OptionKind::Door => Some(yaml_value(yaml, "rotateAngle")?.parse()?),
            OptionKind::Building => None,
        };
        let solid = prefab::option_colliders(project, nodes, start, swing)?;
        check(solid.counts == (mesh_colliders, box_colliders), || {
            at(&format!(
                "prefab has {:?} mesh/box colliders, piece_options.csv {:?}",
                solid.counts,
                (mesh_colliders, box_colliders)
            ))
        })?;
        out.push(PieceOption {
            kind,
            colliders: solid.colliders,
            door: solid.door,
            mesh: r.str("mesh")?.to_owned(),
            mesh_size: Vec3::new(size[0], size[1], size[2]),
            mesh_colliders,
            box_colliders,
            local_pos: coords::pos(vec3(node, "local_pos")?) + Vec3::ZERO,
            local_rot: Quat::from_xyzw(tidy(q.x), tidy(q.y), tidy(q.z), tidy(q.w)),
            intersection_points: ips,
            name,
        });
    }
    check(!out.is_empty(), || {
        format!("{}: no options for {piece}", options.path.display())
    })?;
    Ok(out)
}

/// Returns (mask_slots, bits_per_slot, patterns sorted by mask). Re-encodes every row's
/// `tiles_kept_in_mask` and checks it against `mask_dec` and `mask_bin`.
fn edit_table(
    piece: &str,
    edit_tiles: u32,
    t: &Table,
    opts: &[PieceOption],
) -> Res<(Vec<String>, u8, Vec<EditPattern>)> {
    let rows: Vec<&Row> = t
        .rows
        .iter()
        .filter(|r| r.str("piece").is_ok_and(|p| p == piece))
        .collect();
    let first = rows
        .first()
        .ok_or_else(|| format!("{}: no rows for {piece}", t.path.display()))?;
    let arrows = first.str("tiles_kept_in_mask")?.contains('=');
    let slots: Vec<String> = if arrows {
        // ramp: every row lists all four arrow slots as name=value, in mask order
        first
            .str("tiles_kept_in_mask")?
            .split(';')
            .map(|s| s.split('=').next().unwrap_or("").to_owned())
            .collect()
    } else {
        // tile pieces: the all-solid row lists every tile, in mask order (tile 0 = MSB)
        let full = (1u32 << edit_tiles) - 1;
        let r = rows
            .iter()
            .find(|r| r.parse::<u32>("mask_dec").is_ok_and(|m| m == full))
            .ok_or_else(|| format!("{}: {piece} has no full mask {full}", t.path.display()))?;
        r.str("tiles_kept_in_mask")?
            .split(';')
            .map(str::to_owned)
            .collect()
    };
    let bits: u32 = if arrows { 3 } else { 1 };
    let n = slots.len() as u32;

    let mut out = Vec::new();
    for r in rows {
        let at = |what: &str| format!("{}:{}: {what}", t.path.display(), r.line);
        let mask: u32 = r.parse("mask_dec")?;
        check(u32::from_str_radix(r.str("mask_bin")?, 2)? == mask, || {
            at("mask_bin != mask_dec")
        })?;
        let mut enc = 0u32;
        for (i, item) in r.str("tiles_kept_in_mask")?.split(';').enumerate() {
            let (name, v) = if arrows {
                let (name, v) = item
                    .split_once('=')
                    .ok_or_else(|| at("arrow tile without '='"))?;
                check(slots.get(i).is_some_and(|s| s == name), || {
                    at("arrow slot order differs")
                })?;
                let v = match v {
                    "off" => 0,
                    "LEFT" => 1,
                    "RIGHT" => 2,
                    "UP" => 3,
                    "DOWN" => 4,
                    v => return Err(at(&format!("unknown arrow {v}")).into()),
                };
                (name, v)
            } else {
                (item, 1)
            };
            let slot = slots
                .iter()
                .position(|s| s == name)
                .ok_or_else(|| at(&format!("unknown tile {name}")))? as u32;
            enc |= v << (bits * (n - 1 - slot));
        }
        check(enc == mask, || {
            at(&format!("tiles_kept_in_mask encodes {enc}, not {mask}"))
        })?;
        let option: u8 = r.parse("option_index")?;
        check(
            opts.get(option as usize)
                .is_some_and(|o| o.name == r.str("option_name").unwrap_or("")),
            || at("option_index/name do not match piece_options.csv"),
        )?;
        let s: Vec<f32> = r
            .str("scale_xyz")?
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        check(s.len() == 3, || at("scale_xyz"))?;
        out.push(EditPattern {
            mask,
            option,
            rotation_y_deg: 0.0 - r.f32("rotation_y_deg")?, // Unity yaw +t -> Bevy -t
            scale: Vec3::new(s[0], s[1], s[2]),
        });
    }
    out.sort_by_key(|e| e.mask);
    Ok((slots, bits as u8, out))
}
