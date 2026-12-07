//! `charbake skin`: one player skin (`tools/scripts/extract_skins.py` writes it in the bake format, no clips)
//! as a GLB the client can drive with the shared animation clips of `character.glb`.
//!
//! The clips find their bones by name path (`PolyPlayer/QUICK/Root/Hips/...`), so a skin is bound to the
//! shared animated skeleton when its joints have the shared skeleton's names and parents. That is checked
//! here against the Unity bake of the default character. The skin carries its own skeleton nodes (its bone
//! lengths, where its mesh was bound) and a `rest` clip: the glTF loader only makes a skeleton an animation
//! root, with an animation target on every node, if some clip moves it.

use crate::bake::{self, Character, Clip, Pose};
use crate::glb;
use std::collections::HashMap;
use std::path::Path;

/// The clip the skin carries so that its skeleton is an animation root; it keeps every joint at rest.
const REST: &str = "rest";

fn parent(c: &Character, index: i32) -> Option<&str> {
    usize::try_from(index)
        .ok()
        .map(|p| c.nodes[p].name.as_str())
}

/// Every joint of the skin names a joint of the shared skeleton, below the same parent, and the sockets
/// the client attaches weapons to exist.
pub fn check(skin: &Character, shared: &Character) -> Result<(), String> {
    let by_name: HashMap<&str, &bake::Node> =
        shared.nodes.iter().map(|n| (n.name.as_str(), n)).collect();
    if skin.nodes[0].name != shared.nodes[0].name || skin.scale != shared.scale {
        return Err(format!(
            "the skin's root is {:?} at scale {:?}, the shared skeleton's {:?} at {:?}",
            skin.nodes[0].name, skin.scale, shared.nodes[0].name, shared.scale
        ));
    }
    let joints = skin
        .meshes
        .iter()
        .filter_map(|m| m.skin.as_ref())
        .flat_map(|s| s.joints.iter().copied());
    for j in joints {
        let name = skin.nodes[j].name.as_str();
        let Some(shared_node) = by_name.get(name) else {
            return Err(format!("joint {name:?} is not in the shared skeleton"));
        };
        let shared_parent = parent(shared, shared_node.parent);
        if parent(skin, skin.nodes[j].parent) != shared_parent {
            return Err(format!(
                "joint {name:?} hangs below {:?}, in the shared skeleton below {shared_parent:?}",
                parent(skin, skin.nodes[j].parent)
            ));
        }
    }
    for socket in ["defaultHandler", "LHandHolder"] {
        if !skin.nodes.iter().any(|n| n.name == socket) {
            return Err(format!("no {socket} node"));
        }
    }
    Ok(())
}

/// The skin's GLB, and a line saying what is in it.
pub fn build(skin_dir: &Path, shared_dir: &Path) -> Result<(Vec<u8>, String), String> {
    let mut skin = bake::load(skin_dir, true, true)?;
    let shared = bake::load(shared_dir, false, false)?;
    if !skin.clips.is_empty() {
        return Err("a skin bake has no clips".into());
    }
    check(&skin, &shared)?;
    let nodes = skin.nodes.len();
    skin.clips.push(Clip {
        name: REST.into(),
        looping: true,
        times: vec![0.0, 0.1],
        poses: (0..2)
            .flat_map(|_| {
                skin.nodes.iter().map(|n| Pose {
                    position: n.position,
                    rotation: n.rotation,
                    scale: n.scale,
                })
            })
            .collect(),
        root: vec![[0.0; 3]; 2],
    });
    let glb = glb::build(&skin, true)?;
    glb::check(&glb, 1)?;
    let joints: usize = skin
        .meshes
        .iter()
        .filter_map(|m| m.skin.as_ref())
        .map(|s| s.joints.len())
        .sum();
    let vertices: usize = skin.meshes.iter().map(|m| m.positions.len()).sum();
    let triangles: usize = skin
        .meshes
        .iter()
        .flat_map(|m| &m.submeshes)
        .map(|s| s.1.len() / 3)
        .sum();
    let line = format!(
        "{nodes} nodes, {joints} joints, {vertices} vertices, {triangles} triangles, {} materials, {} bytes",
        skin.materials.len(),
        glb.len()
    );
    Ok((glb, line))
}
