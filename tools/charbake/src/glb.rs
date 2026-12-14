//! Turns a checked bake into a glTF 2.0 binary. Coordinates follow the AssetRipper GLBs
//! (`docs/port/coordinates.md`): X is mirrored, so the client treats every GLB the same way.

use crate::bake::{Character, Pose};
use glam::{Quat, Vec3};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

const FLOAT: u32 = 5126;
const U16: u32 = 5123;
const U32: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

pub fn position([x, y, z]: [f32; 3]) -> [f32; 3] {
    [-x, y, z]
}

pub fn rotation([x, y, z, w]: [f32; 4]) -> [f32; 4] {
    Quat::from_xyzw(x, -y, -z, w).normalize().to_array()
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    Vec3::from_array(v).normalize_or(Vec3::Y).to_array()
}

/// The mirror also reverses which side the bitangent is on.
fn tangent([x, y, z, w]: [f32; 4]) -> [f32; 4] {
    let [x, y, z] = unit(position([x, y, z]));
    [x, y, z, if w < 0.0 { 1.0 } else { -1.0 }]
}

/// Row-major Unity matrix to glTF's column-major, conjugated by the mirror.
fn matrix(m: &[f32; 16]) -> [f32; 16] {
    std::array::from_fn(|i| {
        let (column, row) = (i / 4, i % 4);
        let sign = if (row == 0) != (column == 0) {
            -1.0
        } else {
            1.0
        };
        sign * m[row * 4 + column]
    })
}

/// Unity stores material colours as sRGB; glTF's colour factor is linear.
fn linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Weights that sum to 1, and joint 0 wherever the weight is 0.
fn influence(bones: [u16; 4], weights: [f32; 4]) -> ([u16; 4], [f32; 4]) {
    let sum: f32 = weights.iter().sum();
    let weights = weights.map(|w| w / sum);
    let bones = std::array::from_fn(|i| if weights[i] > 0.0 { bones[i] } else { 0 });
    (bones, weights)
}

#[derive(Default)]
struct Binary {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Binary {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let mut view =
            json!({"buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len()});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.data.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    fn accessor(
        &mut self,
        bytes: Vec<u8>,
        target: Option<u32>,
        component: u32,
        kind: &str,
        count: usize,
    ) -> usize {
        let view = self.view(&bytes, target);
        self.accessors.push(
            json!({"bufferView": view, "componentType": component, "count": count, "type": kind}),
        );
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, rows: &[[f32; N]], target: Option<u32>) -> usize {
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => "MAT4",
        };
        let bytes = rows
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        self.accessor(bytes, target, FLOAT, kind, rows.len())
    }

    /// `floats` with the value range, which glTF requires for vertex positions and key times.
    fn bounded<const N: usize>(&mut self, rows: &[[f32; N]], target: Option<u32>) -> usize {
        let accessor = self.floats(rows, target);
        let range = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
            (0..N)
                .map(|i| rows.iter().map(|r| r[i]).fold(start, pick))
                .collect()
        };
        self.accessors[accessor]["min"] = json!(range(f32::INFINITY, f32::min));
        self.accessors[accessor]["max"] = json!(range(f32::NEG_INFINITY, f32::max));
        accessor
    }
}

fn differs(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-5)
}

/// Whether a pose moves `path` of a node away from its rest value.
fn moves(path: &str, pose: Pose, rest: &Pose) -> bool {
    match path {
        "translation" => differs(&pose.position, &rest.position),
        "scale" => differs(&pose.scale, &rest.scale),
        // q and -q are the same rotation.
        _ => {
            differs(&pose.rotation, &rest.rotation)
                && differs(&pose.rotation.map(|v| -v), &rest.rotation)
        }
    }
}

/// Which node properties the clips drive. The humanoid retarget writes every bone's rotation and
/// position in every clip, but only the hips' position ever varies within a clip: the others are the
/// avatar's bone lengths, the same in every clip. Those stay the skeleton's own, so a skin keeps its own
/// proportions. `key_joints`: key every joint's rotation even if no clip moves it (a skin's `rest`
/// clip, which only exists so that the glTF loader makes the skeleton an animation root).
fn channels(c: &Character, key_joints: bool) -> Vec<(usize, &'static str)> {
    let joints: HashSet<usize> = c
        .meshes
        .iter()
        .filter_map(|m| m.skin.as_ref())
        .flat_map(|s| s.joints.iter().copied())
        .collect();
    let mut channels = Vec::new();
    for (node, n) in c.nodes.iter().enumerate() {
        let rest = Pose {
            position: n.position,
            rotation: n.rotation,
            scale: n.scale,
        };
        for path in ["translation", "rotation", "scale"] {
            let frames = |clip: &crate::bake::Clip| 0..clip.times.len();
            let animated = c.clips.iter().any(|clip| match path {
                "translation" => frames(clip)
                    .any(|f| differs(&clip.pose(f, node).position, &clip.pose(0, node).position)),
                _ => frames(clip).any(|f| moves(path, clip.pose(f, node), &rest)),
            });
            if animated || (key_joints && path == "rotation" && joints.contains(&node)) {
                channels.push((node, path));
            }
        }
    }
    channels
}

pub fn build(c: &Character, key_joints: bool) -> Result<Vec<u8>, String> {
    let mut bin = Binary::default();
    let channels = channels(c, key_joints);

    let (mut materials, mut images, mut textures) = (Vec::new(), Vec::new(), Vec::new());
    let mut files: Vec<String> = Vec::new();
    for m in &c.materials {
        let [r, g, b, a] = m.base_color;
        let color = [linear(r), linear(g), linear(b), a.clamp(0.0, 1.0)];
        let mut pbr =
            json!({"baseColorFactor": color, "metallicFactor": 0.0, "roughnessFactor": 1.0});
        let mut texture = |texture: &Option<(String, Vec<u8>)>| -> Result<Option<usize>, String> {
            let Some((file, bytes)) = texture else {
                return Ok(None);
            };
            Ok(Some(match files.iter().position(|f| f == file) {
                Some(i) => i,
                None => {
                    let mime = match bytes.get(..3) {
                        Some([0x89, b'P', b'N']) => "image/png",
                        Some([0xFF, 0xD8, 0xFF]) => "image/jpeg",
                        _ => return Err(format!("{file}: not a PNG or JPEG image")),
                    };
                    let view = bin.view(bytes, None);
                    images.push(json!({"bufferView": view, "mimeType": mime}));
                    textures.push(json!({"source": images.len() - 1}));
                    files.push(file.clone());
                    files.len() - 1
                }
            }))
        };
        if let Some(index) = texture(&m.texture)? {
            pbr["baseColorTexture"] = json!({"index": index});
        }
        let emission = texture(&m.emission)?;
        let mut material = json!({"name": m.name, "pbrMetallicRoughness": pbr});
        if let Some(index) = emission {
            material["emissiveTexture"] = json!({"index": index});
            material["emissiveFactor"] = json!([1.0, 1.0, 1.0]);
        }
        if m.alpha_blend {
            material["alphaMode"] = json!("BLEND");
        }
        if !m.shader.is_empty() {
            material["extras"] = json!({"shader": m.shader, "props": m.props});
            // Unity's `_Cull`: 2 back faces culled (the default), 0 both sides drawn.
            if m.props.get("_Cull").and_then(Value::as_f64) == Some(0.0) {
                material["doubleSided"] = json!(true);
            }
        }
        materials.push(material);
    }

    // glTF node 0 is the character, carrying the prefab's scale; the bake's nodes follow in order.
    let mut nodes = vec![json!({"name": c.name, "scale": c.scale})];
    let mut children = vec![Vec::new(); c.nodes.len() + 1];
    for (i, n) in c.nodes.iter().enumerate() {
        // A bone whose position is not keyed rests where the clips put it (the avatar's bone length).
        let at = match (c.clips.first(), channels.contains(&(i, "translation"))) {
            (Some(clip), false) => clip.pose(0, i).position,
            _ => n.position,
        };
        nodes.push(json!({
            "name": n.name,
            "translation": position(at),
            "rotation": rotation(n.rotation),
            "scale": n.scale,
        }));
        children[usize::try_from(n.parent + 1).unwrap_or(0)].push(i + 1);
    }
    for (node, list) in nodes.iter_mut().zip(children) {
        if !list.is_empty() {
            node["children"] = json!(list);
        }
    }

    let (mut meshes, mut skins, mut roots) = (Vec::new(), Vec::new(), vec![0]);
    for (index, m) in c.meshes.iter().enumerate() {
        let mut attributes = Map::new();
        let mut set = |name: &str, accessor: usize| attributes.insert(name.into(), accessor.into());
        let positions: Vec<_> = m.positions.iter().map(|&p| position(p)).collect();
        set("POSITION", bin.bounded(&positions, Some(ARRAY_BUFFER)));
        let normals: Vec<_> = m.normals.iter().map(|&n| unit(position(n))).collect();
        set("NORMAL", bin.floats(&normals, Some(ARRAY_BUFFER)));
        if let Some(tangents) = &m.tangents {
            let tangents: Vec<_> = tangents.iter().map(|&t| tangent(t)).collect();
            set("TANGENT", bin.floats(&tangents, Some(ARRAY_BUFFER)));
        }
        if let Some(uvs) = &m.uvs {
            // Unity's V runs up the image, glTF's down.
            let uvs: Vec<_> = uvs.iter().map(|&[u, v]| [u, 1.0 - v]).collect();
            set("TEXCOORD_0", bin.floats(&uvs, Some(ARRAY_BUFFER)));
        }
        if let Some(skin) = &m.skin {
            let (bones, weights): (Vec<_>, Vec<_>) = skin
                .bones
                .iter()
                .zip(&skin.weights)
                .map(|(&b, &w)| influence(b, w))
                .unzip();
            let bytes = bones
                .iter()
                .flatten()
                .flat_map(|b| b.to_le_bytes())
                .collect();
            set(
                "JOINTS_0",
                bin.accessor(bytes, Some(ARRAY_BUFFER), U16, "VEC4", bones.len()),
            );
            set("WEIGHTS_0", bin.floats(&weights, Some(ARRAY_BUFFER)));
        }
        let mut primitives = Vec::new();
        for (material, indices) in &m.submeshes {
            // Mirroring turns every triangle inside out; swapping two corners turns it back.
            let wound = indices
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|t| [t[0], t[2], t[1]]);
            let (bytes, component) = if m.positions.len() <= usize::from(u16::MAX) {
                (wound.flat_map(|i| (i as u16).to_le_bytes()).collect(), U16)
            } else {
                (wound.flat_map(u32::to_le_bytes).collect::<Vec<u8>>(), U32)
            };
            let accessor = bin.accessor(
                bytes,
                Some(ELEMENT_ARRAY_BUFFER),
                component,
                "SCALAR",
                indices.len(),
            );
            primitives
                .push(json!({"attributes": attributes, "indices": accessor, "material": material}));
        }
        meshes.push(json!({"name": m.name, "primitives": primitives}));
        if let Some(skin) = &m.skin {
            let binds: Vec<_> = skin.bind_poses.iter().map(matrix).collect();
            let joints: Vec<_> = skin.joints.iter().map(|j| j + 1).collect();
            let accessor = bin.floats(&binds, None);
            skins.push(json!({"name": m.name, "joints": joints, "inverseBindMatrices": accessor}));
            roots.push(nodes.len());
            nodes.push(json!({"name": m.name, "mesh": index, "skin": skins.len() - 1}));
        } else if let Some(node) = m.node {
            nodes[node + 1]["mesh"] = json!(index);
        }
    }

    let mut animations = Vec::new();
    for clip in &c.clips {
        let times: Vec<_> = clip.times.iter().map(|&t| [t]).collect();
        let input = bin.bounded(&times, None);
        let (mut samplers, mut targets) = (Vec::new(), Vec::new());
        for &(node, path) in &channels {
            let poses = (0..clip.times.len()).map(|f| clip.pose(f, node));
            let output = match path {
                "translation" => {
                    let values: Vec<_> = poses.map(|p| position(p.position)).collect();
                    bin.floats(&values, None)
                }
                "scale" => {
                    let values: Vec<_> = poses.map(|p| p.scale).collect();
                    bin.floats(&values, None)
                }
                _ => {
                    // Keep neighbouring keys in one hemisphere, so no player turns the long way.
                    let mut last = None::<Quat>;
                    let values: Vec<_> = poses
                        .map(|p| {
                            let q = Quat::from_array(rotation(p.rotation));
                            let q = if last.is_some_and(|l| l.dot(q) < 0.0) {
                                -q
                            } else {
                                q
                            };
                            last = Some(q);
                            q.to_array()
                        })
                        .collect();
                    bin.floats(&values, None)
                }
            };
            targets.push(
                json!({"sampler": samplers.len(), "target": {"node": node + 1, "path": path}}),
            );
            samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
        }
        let extras = json!({"loop": clip.looping});
        animations.push(
            json!({"name": clip.name, "samplers": samplers, "channels": targets, "extras": extras}),
        );
    }

    let mut root = json!({
        "asset": {"version": "2.0", "generator": concat!("rusty1v1LOL charbake ", env!("CARGO_PKG_VERSION"))},
        "scene": 0,
        "scenes": [{"nodes": roots}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
    });
    // glTF forbids empty lists.
    for (key, list) in [
        ("skins", skins),
        ("textures", textures),
        ("images", images),
        ("animations", animations),
    ] {
        if !list.is_empty() {
            root[key] = list.into();
        }
    }
    bin.data.resize(bin.data.len().next_multiple_of(4), 0);
    root["accessors"] = bin.accessors.into();
    root["bufferViews"] = bin.views.into();
    root["buffers"] = json!([{"byteLength": bin.data.len()}]);
    container(&root, &bin.data)
}

/// The binary container: a 12-byte header, the JSON chunk and the data chunk.
fn container(root: &Value, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut text = root.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = u32::try_from(28 + text.len() + data.len())
        .map_err(|_| "the GLB would be over 4 GiB".to_owned())?;
    let mut out = Vec::with_capacity(total as usize);
    for word in [0x4654_6C67, 2, total, text.len() as u32, 0x4E4F_534A] {
        out.extend_from_slice(&u32::to_le_bytes(word));
    }
    out.extend_from_slice(&text);
    for word in [data.len() as u32, 0x004E_4942] {
        out.extend_from_slice(&u32::to_le_bytes(word));
    }
    out.extend_from_slice(data);
    Ok(out)
}

/// Loads a GLB the way a client would and checks what drawing and animating it rely on.
pub fn check(glb: &[u8], clips: usize) -> Result<String, String> {
    let (doc, buffers, images) = gltf::import_slice(glb).map_err(|e| format!("validate: {e}"))?;
    let mut vertices = 0;
    for node in doc.nodes() {
        let (Some(mesh), Some(skin)) = (node.mesh(), node.skin()) else {
            continue;
        };
        let joints = skin.joints().count();
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|b| Some(&buffers[b.index()]));
            let (Some(j), Some(w)) = (reader.read_joints(0), reader.read_weights(0)) else {
                return Err(format!(
                    "validate: {:?} has no joints or weights",
                    mesh.name()
                ));
            };
            for (j, w) in j.into_u16().zip(w.into_f32()) {
                if (w.iter().sum::<f32>() - 1.0).abs() > 1e-4
                    || j.iter().any(|&j| usize::from(j) >= joints)
                {
                    return Err(format!(
                        "validate: {:?}: joints {j:?}, weights {w:?}",
                        mesh.name()
                    ));
                }
                vertices += 1;
            }
        }
    }
    for animation in doc.animations() {
        for channel in animation.channels() {
            let reader = channel.reader(|b| Some(&buffers[b.index()]));
            let times: Vec<f32> = reader.read_inputs().into_iter().flatten().collect();
            if times.is_empty()
                || times.windows(2).any(|w| w[1] <= w[0])
                || channel.sampler().output().count() != times.len()
            {
                return Err(format!("validate: bad keys in {:?}", animation.name()));
            }
        }
    }
    if doc.animations().count() != clips {
        return Err(format!(
            "validate: {} animations for {clips} clips",
            doc.animations().count()
        ));
    }
    Ok(format!(
        "validate: OK ({vertices} skinned vertices with weights summing to 1, {clips} animations, {} images)",
        images.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::{Clip, Node};

    fn node(name: &str, parent: i32, position: [f32; 3]) -> Node {
        Node {
            name: name.into(),
            parent,
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }

    /// The JSON chunk of a GLB.
    fn json(glb: &[u8]) -> Value {
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + len]).unwrap()
    }

    #[test]
    fn only_the_hips_are_keyed_by_position_and_a_bone_rests_where_the_clips_put_it() {
        // Rig / Hips / Arm; the clip holds the arm 0.1 m off its prefab rest and lifts the hips.
        let nodes = vec![
            node("Rig", -1, [0.0; 3]),
            node("Hips", 0, [0.0, 1.0, 0.0]),
            node("Arm", 1, [0.5, 0.0, 0.0]),
        ];
        let frame = |hips: [f32; 3]| {
            let pose = |p: [f32; 3]| Pose {
                position: p,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            };
            [pose([0.0; 3]), pose(hips), pose([0.6, 0.0, 0.0])]
        };
        let clip = Clip {
            name: "idle".into(),
            looping: true,
            times: vec![0.0, 1.0],
            poses: [frame([0.0, 1.0, 0.0]), frame([0.0, 0.9, 0.0])].concat(),
            root: vec![[0.0; 3]; 2],
        };
        let c = Character {
            name: "Dummy".into(),
            unity_version: "test".into(),
            fps: 30,
            scale: [1.0; 3],
            nodes,
            materials: vec![],
            meshes: vec![],
            clips: vec![clip],
        };
        let json = json(&build(&c, false).unwrap());
        let keyed: Vec<(u64, String)> = json["animations"][0]["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["target"]["node"].as_u64().unwrap(),
                    c["target"]["path"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        // Glb node 0 is the character, so Hips is 2: its position is keyed, nothing else is.
        assert_eq!(keyed, [(2, "translation".to_owned())]);
        // The arm is not keyed and rests at 0.6 (mirrored in X), where the clip put it.
        let at = |n: usize| -> Vec<f64> {
            json["nodes"][n]["translation"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect()
        };
        assert!(at(3)
            .iter()
            .zip([-0.6, 0.0, 0.0])
            .all(|(a, b)| (a - b).abs() < 1e-6));
        // The hips keep their own rest position.
        assert!(at(2)
            .iter()
            .zip([0.0, 1.0, 0.0])
            .all(|(a, b)| (a - b).abs() < 1e-6));
    }
}
