//! Reads a bake output (format 1, `docs/port/character.md`) and checks everything the converter
//! relies on: the files come from another machine. Values stay in Unity space.

use glam::Quat;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

const FORMAT_VERSION: u32 = 1;
/// Far past the game's longest clip (19 s); keeps a damaged file from asking for endless keys.
const MAX_SECONDS: f32 = 600.0;

#[derive(Deserialize)]
struct BakeFile {
    format_version: u32,
    unity_version: String,
    fps: u32,
    character: String,
    player_scale: [f32; 3],
    nodes: Vec<Node>,
    materials: Vec<MaterialInfo>,
    meshes: Vec<MeshInfo>,
    clips: Vec<ClipInfo>,
}

#[derive(Deserialize)]
pub struct Node {
    pub name: String,
    /// Index of the parent, which comes earlier in the list; -1 for node 0.
    pub parent: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Deserialize)]
struct MaterialInfo {
    name: String,
    base_color: [f32; 4],
    base_texture: String,
    alpha_blend: bool,
    /// Skins only: the Unity shader and every number of the material (`tools/scripts/extract_skins.py`).
    #[serde(default)]
    shader: String,
    #[serde(default)]
    props: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct MeshInfo {
    name: String,
    skinned: bool,
    node: i32,
    vertex_count: usize,
    positions: String,
    normals: String,
    tangents: String,
    uvs: String,
    joints: Vec<usize>,
    bind_poses: String,
    bone_indices: String,
    bone_weights: String,
    submeshes: Vec<SubMeshInfo>,
}

#[derive(Deserialize)]
struct SubMeshInfo {
    material: usize,
    index_count: usize,
    indices: String,
}

#[derive(Deserialize)]
struct ClipInfo {
    name: String,
    r#loop: bool,
    frames: usize,
    data: String,
}

pub struct Character {
    pub name: String,
    pub unity_version: String,
    pub fps: u32,
    pub scale: [f32; 3],
    pub nodes: Vec<Node>,
    pub materials: Vec<Material>,
    pub meshes: Vec<Mesh>,
    pub clips: Vec<Clip>,
}

pub struct Material {
    pub name: String,
    pub base_color: [f32; 4],
    /// File name and contents of the base colour texture.
    pub texture: Option<(String, Vec<u8>)>,
    pub alpha_blend: bool,
    /// The Unity shader and the material's numbers, kept as glTF `extras` for the client's toon shading.
    pub shader: String,
    pub props: serde_json::Map<String, serde_json::Value>,
}

pub struct Mesh {
    pub name: String,
    /// The node a static mesh is attached to; skinned meshes have none.
    pub node: Option<usize>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Option<Vec<[f32; 4]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub skin: Option<Skin>,
    /// Material index and triangle indices.
    pub submeshes: Vec<(usize, Vec<u32>)>,
}

pub struct Skin {
    /// Node indices, in the order the vertices refer to them.
    pub joints: Vec<usize>,
    /// Row-major, mesh space to bone space.
    pub bind_poses: Vec<[f32; 16]>,
    pub bones: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

pub struct Clip {
    pub name: String,
    pub looping: bool,
    pub times: Vec<f32>,
    /// Frame by frame, one pose per node.
    pub poses: Vec<Pose>,
    /// Position of the rig (root motion) in each frame.
    pub root: Vec<[f32; 3]>,
}

impl Clip {
    pub fn pose(&self, frame: usize, node: usize) -> Pose {
        self.poses[frame * (self.poses.len() / self.times.len()) + node]
    }

    /// The furthest the root track gets from the origin.
    pub fn root_distance(&self) -> f32 {
        self.root
            .iter()
            .map(|p| glam::Vec3::from_array(*p).length())
            .fold(0.0, f32::max)
    }

    /// The clip sampled every `1 / fps` seconds, plus its last instant.
    pub fn resample(&mut self, fps: f32) {
        let last = self.times.len() - 1;
        let (start, end) = (self.times[0], self.times[last]);
        let mut times: Vec<f32> = (0..)
            .map(|k| start + k as f32 / fps)
            .take_while(|&t| t < end - 1e-4)
            .collect();
        times.push(end);
        let nodes = self.poses.len() / self.times.len();
        let (mut poses, mut root) = (Vec::new(), Vec::new());
        for &t in &times {
            let next = self.times.partition_point(|&x| x <= t).min(last);
            let prev = next.saturating_sub(1);
            let span = self.times[next] - self.times[prev];
            let a = if span > 0.0 {
                ((t - self.times[prev]) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mix = |x: [f32; 3], y: [f32; 3]| -> [f32; 3] {
                std::array::from_fn(|i| x[i] + (y[i] - x[i]) * a)
            };
            for n in 0..nodes {
                let (x, y) = (self.pose(prev, n), self.pose(next, n));
                let q = |r: [f32; 4]| Quat::from_array(r).normalize();
                poses.push(Pose {
                    position: mix(x.position, y.position),
                    rotation: q(x.rotation).slerp(q(y.rotation), a).to_array(),
                    scale: mix(x.scale, y.scale),
                });
            }
            root.push(mix(self.root[prev], self.root[next]));
        }
        (self.times, self.poses, self.root) = (times, poses, root);
    }
}

/// A file named in `character.json`, which must stay inside the bake folder.
fn file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    if name.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("{name:?} is not a plain relative path"));
    }
    Ok(dir.join(path))
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(file(dir, name)?).map_err(|e| format!("{name}: {e}"))
}

/// A binary array of exactly `rows` rows of `N` little-endian values of `SIZE` bytes.
fn array<T, const N: usize, const SIZE: usize>(
    dir: &Path,
    name: &str,
    rows: usize,
    value: fn([u8; SIZE]) -> T,
) -> Result<Vec<[T; N]>, String> {
    let data = read(dir, name)?;
    if rows.checked_mul(N * SIZE) != Some(data.len()) {
        return Err(format!(
            "{name}: {} bytes, expected {rows} x {N} x {SIZE}",
            data.len()
        ));
    }
    Ok(data
        .chunks_exact(N * SIZE)
        .map(|row| std::array::from_fn(|i| value(row[i * SIZE..][..SIZE].try_into().unwrap())))
        .collect())
}

fn floats<const N: usize>(dir: &Path, name: &str, rows: usize) -> Result<Vec<[f32; N]>, String> {
    let out = array(dir, name, rows, f32::from_le_bytes)?;
    if out.iter().flatten().any(|v: &f32| !v.is_finite()) {
        return Err(format!("{name}: contains a non-finite number"));
    }
    Ok(out)
}

fn mesh(dir: &Path, m: MeshInfo, nodes: usize, materials: usize) -> Result<Mesh, String> {
    let (name, count) = (m.name, m.vertex_count);
    let bad = |what: String| Err(format!("mesh {name}: {what}"));
    if count == 0 || u32::try_from(count).is_err() || m.submeshes.is_empty() {
        return bad("no vertices or no submeshes".into());
    }
    let optional = |file: &str| (!file.is_empty()).then(|| file.to_owned());
    let positions = floats(dir, &m.positions, count)?;
    let normals = floats(dir, &m.normals, count)?;
    let tangents = optional(&m.tangents)
        .map(|f| floats(dir, &f, count))
        .transpose()?;
    let uvs = optional(&m.uvs)
        .map(|f| floats(dir, &f, count))
        .transpose()?;
    let skin = if m.skinned {
        let joints = m.joints;
        let unique: HashSet<_> = joints.iter().collect();
        if joints.is_empty() || unique.len() != joints.len() || joints.iter().any(|&j| j >= nodes) {
            return bad("joints must be distinct node indices".into());
        }
        let bind_poses = floats::<16>(dir, &m.bind_poses, joints.len())?;
        let bones: Vec<[u16; 4]> = array(dir, &m.bone_indices, count, u16::from_le_bytes)?;
        let weights: Vec<[f32; 4]> = floats(dir, &m.bone_weights, count)?;
        for (v, (b, w)) in bones.iter().zip(&weights).enumerate() {
            if w.iter().any(|&x| x < 0.0) || w.iter().sum::<f32>() <= 0.0 {
                return bad(format!("vertex {v} has weights {w:?}"));
            }
            if (0..4).any(|i| w[i] > 0.0 && usize::from(b[i]) >= joints.len()) {
                return bad(format!("vertex {v} uses a joint past the last one"));
            }
        }
        Some(Skin {
            joints,
            bind_poses,
            bones,
            weights,
        })
    } else {
        None
    };
    let node = match (m.skinned, usize::try_from(m.node)) {
        (true, _) => None,
        (false, Ok(n)) if n < nodes => Some(n),
        _ => return bad(format!("node {} does not exist", m.node)),
    };
    let mut submeshes = Vec::new();
    for s in m.submeshes {
        let indices: Vec<u32> =
            array::<u32, 1, 4>(dir, &s.indices, s.index_count, u32::from_le_bytes)?
                .into_iter()
                .map(|i| i[0])
                .collect();
        if indices.is_empty() || !indices.len().is_multiple_of(3) || s.material >= materials {
            return bad(format!(
                "{}: not triangles with a known material",
                s.indices
            ));
        }
        if let Some(i) = indices.iter().find(|&&i| i as usize >= count) {
            return bad(format!("{} names vertex {i} of {count}", s.indices));
        }
        submeshes.push((s.material, indices));
    }
    Ok(Mesh {
        name,
        node,
        positions,
        normals,
        tangents,
        uvs,
        skin,
        submeshes,
    })
}

fn clip(dir: &Path, c: ClipInfo, nodes: usize) -> Result<Clip, String> {
    let data: Vec<f32> = {
        // times, then a pose of 10 numbers per node and frame, then 7 numbers of root per frame
        let per_frame = nodes * 10 + 8;
        let rows = c.frames.checked_mul(per_frame).filter(|&r| r > 0);
        let rows = rows.ok_or_else(|| format!("clip {}: no frames", c.name))?;
        floats::<1>(dir, &c.data, rows)?
            .into_iter()
            .map(|v| v[0])
            .collect()
    };
    let (times, rest) = data.split_at(c.frames);
    let (pose, root) = rest.split_at(c.frames * nodes * 10);
    if times[0] < 0.0 || times[c.frames - 1] > MAX_SECONDS || times.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(format!(
            "clip {}: key times must increase and stay within {MAX_SECONDS} s",
            c.name
        ));
    }
    let take = |p: &[f32; 10]| Pose {
        position: [p[0], p[1], p[2]],
        rotation: [p[3], p[4], p[5], p[6]],
        scale: [p[7], p[8], p[9]],
    };
    let poses: Vec<Pose> = pose.as_chunks::<10>().0.iter().map(take).collect();
    if poses
        .iter()
        .any(|p| Quat::from_array(p.rotation).length() < 0.5)
    {
        return Err(format!("clip {}: a rotation is not a quaternion", c.name));
    }
    Ok(Clip {
        name: c.name,
        looping: c.r#loop,
        times: times.to_vec(),
        poses,
        root: root
            .as_chunks::<7>()
            .0
            .iter()
            .map(|r| [r[0], r[1], r[2]])
            .collect(),
    })
}

/// Reads `<dir>/character.json` and every file it names; `textures` also loads the images and `clips`
/// the animation data (a skin only needs the shared skeleton).
pub fn load(dir: &Path, textures: bool, clips: bool) -> Result<Character, String> {
    let json = read(dir, "character.json")?;
    let bake: BakeFile =
        serde_json::from_slice(&json).map_err(|e| format!("character.json: {e}"))?;
    if bake.format_version != FORMAT_VERSION {
        return Err(format!(
            "character.json has format_version {}, this charbake reads {FORMAT_VERSION}",
            bake.format_version
        ));
    }
    let nodes = bake.nodes;
    let ordered = nodes.iter().enumerate().all(|(i, n)| match i {
        0 => n.parent == -1,
        _ => usize::try_from(n.parent).is_ok_and(|p| p < i),
    });
    let finite = |v: &[f32]| v.iter().all(|x| x.is_finite());
    if nodes.is_empty()
        || !ordered
        || !finite(&bake.player_scale)
        || nodes.iter().any(|n| {
            !finite(&n.position)
                || !finite(&n.rotation)
                || !finite(&n.scale)
                || Quat::from_array(n.rotation).length() < 0.5
        })
    {
        return Err("character.json: bad node list".into());
    }
    let mut materials = Vec::new();
    for m in bake.materials {
        let texture = if textures && !m.base_texture.is_empty() {
            Some((m.base_texture.clone(), read(dir, &m.base_texture)?))
        } else {
            None
        };
        materials.push(Material {
            name: m.name,
            base_color: m.base_color,
            texture,
            alpha_blend: m.alpha_blend,
            shader: m.shader,
            props: m.props,
        });
    }
    let meshes = bake
        .meshes
        .into_iter()
        .map(|m| mesh(dir, m, nodes.len(), materials.len()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut attached = HashSet::new();
    if meshes.is_empty()
        || !meshes
            .iter()
            .filter_map(|m| m.node)
            .all(|n| attached.insert(n))
    {
        return Err("character.json: no meshes, or two meshes on one node".into());
    }
    let mut names = HashSet::new();
    let mut loaded = Vec::new();
    for c in bake.clips.into_iter().filter(|_| clips) {
        if c.name.is_empty() || !names.insert(c.name.clone()) {
            return Err(format!(
                "character.json: clip name {:?} is not unique",
                c.name
            ));
        }
        loaded.push(clip(dir, c, nodes.len())?);
    }
    Ok(Character {
        name: bake.character,
        unity_version: bake.unity_version,
        fps: bake.fps,
        scale: bake.player_scale,
        nodes,
        materials,
        meshes,
        clips: loaded,
    })
}
