//! Colliders of the building prefabs: `prefab_<piece>.json` (flat node list with local
//! transforms and components) plus the collision mesh assets it names. Only what the placed
//! piece actually collides with: see [`option_colliders`].
use crate::Res;
use glam::{DMat3, DQuat, DVec3, Quat, Vec3};
use rusty1v1_data::building::{BoxShape, Collider, ColliderShape, DoorShape, MeshShape};
use rusty1v1_data::coords;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Layer `BuildingEdit`: collides with players, not with shots (`ProjectSettings/TagManager.asset`).
const BUILDING_EDIT: u64 = 27;

/// A node's local transform, Unity space.
#[derive(Clone, Copy)]
struct Xf {
    pos: DVec3,
    rot: DQuat,
    scale: DVec3,
}

fn vec3(v: &Value) -> Res<DVec3> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| format!("not a 3-array: {v}"))?;
    let f = |i: usize| a[i].as_f64().ok_or_else(|| format!("not a number in {v}"));
    Ok(DVec3::new(f(0)?, f(1)?, f(2)?))
}

fn xf(n: &Value) -> Res<Xf> {
    // prefab_*.json eulers are X-Y-Z aerospace (building_prefab_dump.py euler(): q = qz*qy*qx).
    let e = vec3(&n["local_euler"])?;
    Ok(Xf {
        pos: vec3(&n["local_pos"])?,
        rot: DQuat::from_euler(
            glam::EulerRot::ZYX,
            e.z.to_radians(),
            e.y.to_radians(),
            e.x.to_radians(),
        ),
        scale: vec3(&n["local_scale"])?,
    })
}

/// A point of the innermost node of `chain` (outermost first) in the space around the chain.
fn apply(chain: &[Xf], p: DVec3) -> DVec3 {
    chain
        .iter()
        .rev()
        .fold(p, |p, t| t.pos + t.rot * (t.scale * p))
}

/// Unity -> Bevy (mirror Z), rounded to 0.1 mm without `-0`.
fn bevy(p: DVec3) -> Vec3 {
    coords::pos(((p * 1e4).round() / 1e4).as_vec3()) + Vec3::ZERO
}

/// A `BoxCollider` (`center`, `size`) of the innermost node of `chain` as an oriented box.
fn cuboid(chain: &[Xf], center: DVec3, size: DVec3) -> Res<BoxShape> {
    let c = apply(chain, center);
    let axis = |d: DVec3| apply(chain, center + d) - c;
    let h = size / 2.0;
    let axes = [
        axis(DVec3::X * h.x),
        axis(DVec3::Y * h.y),
        axis(DVec3::Z * h.z),
    ];
    // Mirror Z into Bevy space, then make the frame right-handed (a box is symmetric).
    let m = |v: DVec3| DVec3::new(v.x, v.y, -v.z);
    let half = DVec3::new(axes[0].length(), axes[1].length(), axes[2].length());
    let [x, y, mut z] = axes.map(|a| m(a).normalize());
    if x.dot(y).abs() > 1e-3 || y.dot(z).abs() > 1e-3 || x.dot(z).abs() > 1e-3 {
        return Err(format!("sheared box: axes {x} {y} {z}").into());
    }
    if x.cross(y).dot(z) < 0.0 {
        z = -z;
    }
    let q = DQuat::from_mat3(&DMat3::from_cols(x, y, z)).as_quat();
    Ok(BoxShape {
        center: bevy(c),
        half_extents: ((half * 1e4).round() / 1e4).as_vec3(),
        rotation: Quat::from_array(q.to_array().map(|v| (v * 1e6).round() / 1e6 + 0.0)).normalize(),
    })
}

fn hex(s: &str) -> Res<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    (0..s.len() / 2)
        .map(|i| Ok(u8::from_str_radix(&s[2 * i..2 * i + 2], 16)?))
        .collect()
}

/// Positions and triangles of a Unity `Mesh` asset (uncompressed, 16-bit indices, float
/// positions in the first channel).
pub(crate) fn mesh_asset(path: &Path) -> Res<(Vec<DVec3>, Vec<[usize; 3]>)> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let err = |what: &str| format!("{}: {what}", path.display());
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let all = |key: &str| -> Vec<&str> {
        lines
            .iter()
            .filter_map(|l| l.trim_start_matches("- ").strip_prefix(key))
            .map(str::trim)
            .collect()
    };
    let one = |key: &str| -> Res<&str> {
        match all(key)[..] {
            [v] => Ok(v),
            _ => Err(err(&format!("expected one {key}")).into()),
        }
    };
    let nums = |key: &str| -> Res<Vec<usize>> { all(key).iter().map(|v| Ok(v.parse()?)).collect() };
    if one("m_IndexFormat:")? != "0" || one("m_MeshCompression:")? != "0" {
        return Err(err("expected 16-bit indices and no compression").into());
    }
    let indices = hex(one("m_IndexBuffer:")?)?;
    let data = hex(one("_typelessdata:")?)?;
    let count: usize = one("m_VertexCount:")?.parse()?;
    // `m_IndexFormat` 1: 32-bit indices.
    let wide = lines
        .iter()
        .find_map(|l| l.strip_prefix("m_IndexFormat:"))
        .is_some_and(|v| v.trim() == "1");
    // The vertex channels, `(stream, offset, format, dimension)` each; the first is the position.
    let from = lines.iter().position(|l| *l == "m_Channels:");
    let to = lines.iter().position(|l| l.starts_with("m_DataSize:"));
    let block = from
        .zip(to)
        .and_then(|(a, b)| lines.get(a + 1..b))
        .ok_or_else(|| err("no vertex channels"))?;
    let mut channels = Vec::new();
    for c in block.chunks(4) {
        let get = |i: usize, key: &str| -> Res<usize> {
            let l = c.get(i).map(|l| l.trim_start_matches("- "));
            let v = l.and_then(|l| l.strip_prefix(key));
            Ok(v.ok_or_else(|| err(&format!("channel without {key}")))?
                .trim()
                .parse()?)
        };
        channels.push((
            get(0, "stream:")?,
            get(1, "offset:")?,
            get(2, "format:")?,
            get(3, "dimension:")?,
        ));
    }
    if channels.first() != Some(&(0, 0, 0, 3)) {
        return Err(err("first channel is not a float3 position").into());
    }
    // Only the positions are read: stream 0 comes first in the data, its stride is set by its channels.
    // `VertexAttributeFormat` sizes: Float32, Float16, UNorm8, SNorm8, UNorm16, SNorm16, UInt8, SInt8,
    // UInt16, SInt16, UInt32, SInt32; the dimension's high bits are flags (Unity 2022).
    const SIZES: [usize; 12] = [4, 2, 1, 1, 2, 2, 1, 1, 2, 2, 4, 4];
    let mut stride = 0;
    for &(stream, offset, format, dimension) in channels.iter().filter(|c| c.3 > 0) {
        let size = *SIZES
            .get(format)
            .ok_or_else(|| err("unknown vertex format"))?;
        if stream == 0 {
            stride = stride.max(offset + size * (dimension & 0xF));
        }
    }
    if stride * count > data.len() {
        return Err(err(&format!("{} bytes, {count} x {stride}", data.len())).into());
    }
    let float = |at: usize| {
        f64::from(f32::from_le_bytes(
            data[at..at + 4].try_into().expect("4 bytes"),
        ))
    };
    let vertices = (0..count)
        .map(|i| {
            DVec3::new(
                float(i * stride),
                float(i * stride + 4),
                float(i * stride + 8),
            )
        })
        .collect();
    let mut triangles = Vec::new();
    for (((first, n), topology), base) in nums("firstByte:")?
        .into_iter()
        .zip(nums("indexCount:")?)
        .zip(nums("topology:")?)
        .zip(nums("baseVertex:")?)
    {
        if topology != 0 {
            return Err(err("submesh is not triangles").into());
        }
        let at = |k: usize| {
            if wide {
                u32::from_le_bytes(
                    indices[first + 4 * k..first + 4 * k + 4]
                        .try_into()
                        .expect("4 bytes"),
                ) as usize
                    + base
            } else {
                usize::from(u16::from_le_bytes(
                    indices[first + 2 * k..first + 2 * k + 2]
                        .try_into()
                        .expect("2 bytes"),
                )) + base
            }
        };
        triangles.extend((0..n / 3).map(|t| [at(3 * t), at(3 * t + 1), at(3 * t + 2)]));
    }
    Ok((vertices, triangles))
}

/// A `MeshCollider` of the innermost node of `chain`, vertices welded, wound counter-clockwise
/// seen from outside in Bevy space. A mesh that is just an axis-aligned box becomes one.
fn mesh(project: &Path, m: &Value, chain: &[Xf]) -> Res<ColliderShape> {
    let name = m["name"].as_str().ok_or("mesh without name")?;
    let file = m["file"].as_str().ok_or("mesh without file")?;
    let (raw, tris) = mesh_asset(&project.join(file))?;
    // The Z mirror flips the winding, and so does every mirrored scale on the way up.
    let mirrored = chain
        .iter()
        .map(|t| t.scale.x * t.scale.y * t.scale.z)
        .product::<f64>()
        < 0.0;
    let mut vertices: Vec<Vec3> = Vec::new();
    let mut index = HashMap::new();
    let remap: Vec<usize> = raw
        .iter()
        .map(|&p| {
            let v = bevy(apply(chain, p));
            *index
                .entry(v.to_array().map(f32::to_bits))
                .or_insert_with(|| {
                    vertices.push(v);
                    vertices.len() - 1
                })
        })
        .collect();
    let mut triangles = Vec::new();
    let mut volume = 0.0;
    for t in tris {
        let [a, b, c] = t.map(|i| remap[i]);
        let (b, c) = if mirrored { (b, c) } else { (c, b) };
        let (p, q, r) = (vertices[a], vertices[b], vertices[c]);
        if (q - p).cross(r - p).length() < 1e-6 {
            continue; // welded away
        }
        volume += p.dot(q.cross(r)) / 6.0;
        triangles.push([u16::try_from(a)?, u16::try_from(b)?, u16::try_from(c)?]);
    }
    if volume <= 0.0 {
        return Err(format!("{name}: inward-facing mesh (volume {volume})").into());
    }
    let (lo, hi) = vertices
        .iter()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    let corners = vertices
        .iter()
        .all(|v| (0..3).all(|i| (v[i] - lo[i]).abs() < 2e-3 || (v[i] - hi[i]).abs() < 2e-3));
    if vertices.len() == 8 && triangles.len() == 12 && corners {
        return Ok(ColliderShape::Cuboid(BoxShape {
            center: (lo + hi) / 2.0,
            half_extents: (hi - lo) / 2.0,
            rotation: Quat::IDENTITY,
        }));
    }
    Ok(ColliderShape::Mesh(MeshShape {
        name: name.to_owned(),
        vertices,
        triangles,
    }))
}

/// What one shape option collides with, and its collider counts (mesh, box) for the cross-check
/// against `piece_options.csv`.
pub struct OptionColliders {
    pub colliders: Vec<Collider>,
    pub door: Option<DoorShape>,
    pub counts: (u8, u8),
}

/// The solid colliders under the option node `nodes[at]`, in its space. Colliders disabled in the
/// prefab are enabled when the piece is placed (`BuildingPart.EnableColliders`), so `enabled` is
/// not looked at; triggers are left out, as are the zero-thickness `InsideCollider` stuck
/// detectors that sit just inside the surfaces. `swing`: the option is a door with that
/// `rotateAngle`.
pub fn option_colliders(
    project: &Path,
    nodes: &[Value],
    at: usize,
    swing: Option<f32>,
) -> Res<OptionColliders> {
    let depth = |n: &Value| n["depth"].as_u64().unwrap_or(0);
    let mut chain: Vec<Xf> = Vec::new();
    let mut names: Vec<(&str, bool)> = Vec::new();
    let mut out = OptionColliders {
        colliders: Vec::new(),
        door: None,
        counts: (0, 0),
    };
    let (mut panel, mut pivot) = (None, None);
    for n in nodes[at + 1..].iter().take_while(|n| depth(n) > 1) {
        let level = depth(n) as usize - 2;
        chain.truncate(level);
        names.truncate(level);
        chain.push(xf(n)?);
        let name = n["name"].as_str().ok_or("node without name")?;
        names.push((name, n["active"].as_bool().unwrap_or(false)));
        let path = names.iter().map(|n| n.0).collect::<Vec<_>>().join("/");
        let active = names.iter().all(|n| n.1);
        if path == "Door/Pivot" {
            pivot = Some(bevy(apply(&chain, DVec3::ZERO)));
        }
        for c in n["components"]
            .as_array()
            .ok_or("node without components")?
        {
            let kind = c["c"].as_str().unwrap_or("");
            match kind {
                "MeshCollider" => out.counts.0 += 1,
                "BoxCollider" => out.counts.1 += 1,
                _ => continue,
            }
            if !active
                || c["trigger"].as_bool() != Some(false)
                || name.starts_with("InsideCollider")
            {
                continue;
            }
            if path == "Door/TouchDoor" {
                panel = Some(cuboid(&chain, vec3(&c["center"])?, vec3(&c["size"])?)?);
                continue;
            }
            let shape = if kind == "BoxCollider" {
                ColliderShape::Cuboid(cuboid(&chain, vec3(&c["center"])?, vec3(&c["size"])?)?)
            } else {
                mesh(project, &c["mesh"], &chain)?
            };
            out.colliders.push(Collider {
                blocks_shots: n["layer"].as_u64() != Some(BUILDING_EDIT),
                path: path.clone(),
                shape,
            });
        }
    }
    if let Some(swing_deg) = swing {
        out.door = Some(DoorShape {
            panel: panel.ok_or("door option without a Door/TouchDoor box")?,
            pivot: pivot.ok_or("door option without a Door/Pivot")?,
            swing_deg,
        });
    }
    Ok(out)
}

/// The root's own box on layer `BuildingEdit` (wall `Collider`, floor `EditCollider`).
pub fn edit_box(nodes: &[Value]) -> Res<Option<BoxShape>> {
    let mut found = None;
    for n in nodes
        .iter()
        .filter(|n| n["depth"] == 1 && n["layer"].as_u64() == Some(BUILDING_EDIT))
    {
        for c in n["components"]
            .as_array()
            .ok_or("node without components")?
        {
            if c["c"] == "BoxCollider" {
                let b = cuboid(&[xf(n)?], vec3(&c["center"])?, vec3(&c["size"])?)?;
                if found.replace(b).is_some() {
                    return Err("two root edit boxes".into());
                }
            }
        }
    }
    Ok(found)
}
