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
    /// Skins only: the `_Emission` texture the toon shading glows with.
    #[serde(default)]
    emission_texture: String,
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
    pub emission: Option<(String, Vec<u8>)>,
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

/// The reflection across the character's middle plane in Unity's space (x to -x), on a rotation.
fn reflect(q: Quat) -> Quat {
    Quat::from_xyzw(q.x, -q.y, -q.z, q.w)
}

/// The side a bone name is on, and its name on the other side: `Hand_L` and `IndexFinger_L_01` are the left
/// ones. Names without a side are their own partner (the spine, the head, the root).
fn partner_name(name: &str) -> String {
    for (a, b) in [("_L", "_R"), ("_R", "_L")] {
        if let Some(at) = name.find(a).filter(|&i| {
            let end = i + 2;
            end == name.len() || name.as_bytes()[end] == b'_'
        }) {
            return format!("{}{}{}", &name[..at], b, &name[at + 2..]);
        }
    }
    name.to_owned()
}

/// Each node's partner on the other side of the character (itself for a middle bone).
pub fn partners(nodes: &[Node]) -> Result<Vec<usize>, String> {
    nodes
        .iter()
        .map(|n| {
            let want = partner_name(&n.name);
            nodes
                .iter()
                .position(|m| m.name == want)
                .ok_or_else(|| format!("{:?} has no partner {want:?} to mirror with", n.name))
        })
        .collect()
}

/// World rotation of every node for `local` rotations, parents first.
fn world_rotations(nodes: &[Node], local: impl Fn(usize) -> Quat) -> Vec<Quat> {
    let mut w: Vec<Quat> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let q = local(i);
        w.push(match usize::try_from(n.parent) {
            Ok(p) => w[p] * q,
            Err(_) => q,
        });
    }
    w
}

impl Clip {
    /// The largest difference between two clips of the same nodes and key times: radians for a rotation,
    /// metres for a position.
    pub fn difference(&self, other: &Clip) -> f32 {
        self.poses
            .iter()
            .zip(&other.poses)
            .map(|(a, b)| {
                let turn = Quat::from_array(a.rotation).angle_between(Quat::from_array(b.rotation));
                let shift =
                    glam::Vec3::from_array(a.position).distance(glam::Vec3::from_array(b.position));
                turn.max(shift)
            })
            .fold(0.0, f32::max)
    }

    /// `<name>@mirror`. The reflection is its own inverse, so mirroring the copy must give the clip back; a rig
    /// that breaks this is refused.
    pub fn mirror_image(&self, nodes: &[Node], partner: &[usize]) -> Result<Clip, String> {
        let mirrored = self.mirrored(nodes, partner, format!("{}@mirror", self.name));
        let error = self.difference(&mirrored.mirrored(nodes, partner, self.name.clone()));
        if error > 1e-3 {
            return Err(format!("mirroring {:?} twice is off by {error}", self.name));
        }
        Ok(mirrored)
    }

    /// The clip as its mirror image: the character does on its right what the clip does on its left. Every
    /// bone's turn away from its rest pose (in world space) is reflected across the middle plane and given
    /// to the bone's partner, so the bones' own axes, which are not mirror images of each other in this rig,
    /// do not matter; the hips' position goes from x to -x. Bone lengths are the node's own and stay.
    pub fn mirrored(&self, nodes: &[Node], partner: &[usize], name: String) -> Clip {
        let count = nodes.len();
        let rest = world_rotations(nodes, |i| Quat::from_array(nodes[i].rotation));
        // Which nodes the clip moves by position: only these are reflected.
        let moves: Vec<bool> = (0..count)
            .map(|n| {
                (1..self.times.len()).any(|f| {
                    let (a, b) = (self.pose(f, n).position, self.pose(0, n).position);
                    (0..3).any(|k| (a[k] - b[k]).abs() > 1e-5)
                })
            })
            .collect();
        // A node without a side that hangs below a bone with one (a finger set, a hand socket) has no partner
        // to take a turn from: it stays fixed to its parent, which does the mirroring.
        let mut rigid = vec![false; count];
        for m in 0..count {
            if let Ok(p) = usize::try_from(nodes[m].parent) {
                rigid[m] = partner[m] == m && (rigid[p] || partner[p] != p);
            }
        }
        let mut poses = Vec::with_capacity(self.poses.len());
        for f in 0..self.times.len() {
            let world = world_rotations(nodes, |i| Quat::from_array(self.pose(f, i).rotation));
            // What each node turns to: its partner's turn reflected onto it, or its parent's turn.
            let mut target: Vec<Quat> = Vec::with_capacity(count);
            for m in 0..count {
                let q = match usize::try_from(nodes[m].parent) {
                    Ok(p) if rigid[m] => target[p] * Quat::from_array(self.pose(f, m).rotation),
                    _ => {
                        let p = partner[m];
                        reflect(world[p] * rest[p].inverse()) * rest[m]
                    }
                };
                target.push(q);
            }
            for m in 0..count {
                let src = self.pose(f, m);
                let parent_world =
                    usize::try_from(nodes[m].parent).map_or(Quat::IDENTITY, |p| target[p]);
                let p = src.position;
                poses.push(Pose {
                    position: if moves[m] { [-p[0], p[1], p[2]] } else { p },
                    rotation: if rigid[m] {
                        src.rotation
                    } else {
                        (parent_world.inverse() * target[m]).normalize().to_array()
                    },
                    scale: src.scale,
                });
            }
        }
        Clip {
            name,
            looping: self.looping,
            times: self.times.clone(),
            poses,
            root: self.root.iter().map(|r| [-r[0], r[1], r[2]]).collect(),
        }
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
        let emission = if textures && !m.emission_texture.is_empty() {
            Some((m.emission_texture.clone(), read(dir, &m.emission_texture)?))
        } else {
            None
        };
        materials.push(Material {
            name: m.name,
            base_color: m.base_color,
            texture,
            emission,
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

#[cfg(test)]
mod tests {
    use super::*;
    use glam::EulerRot;

    fn node(name: &str, parent: i32, position: [f32; 3], rotation: Quat) -> Node {
        Node {
            name: name.into(),
            parent,
            position,
            rotation: rotation.to_array(),
            scale: [1.0; 3],
        }
    }

    /// A made-up rig whose arms' own axes are not mirror images of each other (the right arm is the left one
    /// turned half a turn about its own axis), as in the game's rig: Rig / Hips / Arm_L, Arm_R.
    fn rig() -> Vec<Node> {
        let flip = Quat::from_rotation_x(std::f32::consts::PI);
        vec![
            node("Rig", -1, [0.0; 3], Quat::IDENTITY),
            node("Hips", 0, [0.0, 1.0, 0.0], Quat::from_rotation_z(0.3)),
            node("Arm_L", 1, [-0.3, 0.0, 0.0], Quat::from_rotation_y(0.5)),
            node(
                "Arm_R",
                1,
                [0.3, 0.0, 0.0],
                Quat::from_rotation_y(-0.5) * flip,
            ),
        ]
    }

    /// Two frames: the left arm turned by `turn` in world space, the hips moved to x = 0.2.
    fn clip(nodes: &[Node], turn: Quat) -> Clip {
        let rest = world_rotations(nodes, |i| Quat::from_array(nodes[i].rotation));
        let pose = |i: usize, left_turn: Quat, x: f32| {
            let mut q = Quat::from_array(nodes[i].rotation);
            if nodes[i].name == "Arm_L" {
                // world turn `left_turn` on the arm: local = parent_world^-1 * (turn * rest_world)
                q = rest[1].inverse() * (left_turn * rest[i]);
            }
            let mut position = nodes[i].position;
            if nodes[i].name == "Hips" {
                position[0] = x;
            }
            Pose {
                position,
                rotation: q.to_array(),
                scale: [1.0; 3],
            }
        };
        let mut poses = Vec::new();
        for (t, x) in [(Quat::IDENTITY, 0.0), (turn, 0.2)] {
            poses.extend((0..nodes.len()).map(|i| pose(i, t, x)));
        }
        Clip {
            name: "walk".into(),
            looping: true,
            times: vec![0.0, 1.0],
            poses,
            root: vec![[0.1, 0.0, 0.0]; 2],
        }
    }

    #[test]
    fn partners_are_the_other_side() {
        assert_eq!(partner_name("Hand_L"), "Hand_R");
        assert_eq!(partner_name("IndexFinger_R_02"), "IndexFinger_L_02");
        assert_eq!(partner_name("Spine_03"), "Spine_03");
        assert_eq!(partner_name("Finger_01 1"), "Finger_01 1");
        assert_eq!(partners(&rig()).unwrap(), [0, 1, 3, 2]);
        let mut odd = rig();
        odd.remove(3);
        assert!(partners(&odd).unwrap_err().contains("Arm_R"));
    }

    #[test]
    fn the_mirror_turns_the_other_arm_the_other_way() {
        let nodes = rig();
        let partner = partners(&nodes).unwrap();
        // The left arm turns 40 degrees about the world's up axis.
        let source = clip(&nodes, Quat::from_rotation_y(40f32.to_radians()));
        let mirrored = source.mirrored(&nodes, &partner, "walk@mirror".into());
        let (world, rest) = (
            world_rotations(&nodes, |i| Quat::from_array(mirrored.pose(1, i).rotation)),
            world_rotations(&nodes, |i| Quat::from_array(nodes[i].rotation)),
        );
        // In the mirror image the right arm turns 40 degrees the other way about the up axis...
        let right = world[3] * rest[3].inverse();
        assert!(
            right.angle_between(Quat::from_rotation_y(-40f32.to_radians())) < 1e-4,
            "{right}"
        );
        // ... and the left arm, which the clip did not drive but the mirror image of the right arm's rest does
        // not either, stays where it was.
        assert!((world[2] * rest[2].inverse()).angle_between(Quat::IDENTITY) < 1e-4);
        // The hips move to the other side; the first frame is the rest pose.
        assert_eq!(mirrored.pose(1, 1).position, [-0.2, 1.0, 0.0]);
        assert_eq!(mirrored.root[0], [-0.1, 0.0, 0.0]);
        for (n, node) in nodes.iter().enumerate() {
            let p = mirrored.pose(0, n).rotation;
            assert!(Quat::from_array(p).angle_between(Quat::from_array(node.rotation)) < 1e-4);
        }
    }

    #[test]
    fn mirroring_twice_gives_the_clip_back() {
        let nodes = rig();
        let partner = partners(&nodes).unwrap();
        let source = clip(&nodes, Quat::from_euler(EulerRot::YXZ, 0.7, -0.4, 0.2));
        let back =
            source
                .mirrored(&nodes, &partner, "a".into())
                .mirrored(&nodes, &partner, "walk".into());
        assert!(
            source.difference(&back) < 1e-4,
            "{}",
            source.difference(&back)
        );
        assert!(source.difference(&source.mirrored(&nodes, &partner, "b".into())) > 0.1);
    }
}
