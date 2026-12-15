//! hit_poses.ron (HitPosesFile): the bones under the player's hit colliders in every clip of the Animator, from
//! the Unity bake (`ignored/unity-bake-output`, read with `charbake`) and the colliders of
//! `<re>/hitboxes/colliders.json` (`tools/scripts/player_hit_colliders.py`). Task 23, `docs/port/sim.md` "Hitboxes".
use crate::{Output, Res};
use charbake::bake::{self, Clip, Node};
use charbake::glb;
use glam::{Quat, Vec3};
use rusty1v1_data::animator::{AnimatorFile, Motion};
use rusty1v1_data::hit_poses::{nlerp, BoneCollider, HitPosesFile, PoseBone, PoseClip};
use rusty1v1_data::{files, io};
use serde::Deserialize;
use std::path::Path;

/// How far a left-out frame may be from the line between its neighbouring keys: degrees, metres.
const TURN: f32 = 0.5;
const MOVE: f32 = 0.001;
/// The bones the aim IK also needs: the hand socket the weapon hangs from (`SkinPack.DefaultHandler`).
const SOCKET: &str = "defaultHandler";

#[derive(Deserialize)]
struct Dump {
    hit_layers: Vec<u8>,
    prefab_colliders: Vec<Collider>,
}

#[derive(Deserialize)]
struct Collider {
    path: String,
    shape: String,
    layer: u8,
    enabled: bool,
    radius: f32,
    height: f32,
    direction: usize,
    center: [f32; 3],
}

pub fn generate(re: &Path, anim: &AnimatorFile) -> Res<Vec<Output>> {
    let path = re.join("hitboxes/colliders.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dump: Dump = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let bake = bake::load(&re.join("../unity-bake-output"), false, true)?;
    let scale = bake.scale[0];
    let first = bake.clips.first().ok_or("the bake has no clips")?;

    // The colliders below the skeleton's root, by the node they hang from.
    let mut colliders = Vec::new();
    for c in &dump.prefab_colliders {
        if !c.enabled || !dump.hit_layers.contains(&c.layer) || !c.path.contains("/Root/") {
            continue;
        }
        let name = c.path.rsplit('/').next().unwrap_or_default();
        let node = bake
            .nodes
            .iter()
            .position(|n| n.name == name)
            .ok_or_else(|| format!("{}: not in the bake", c.path))?;
        colliders.push((name, node, c));
    }
    let socket = bake
        .nodes
        .iter()
        .position(|n| n.name == SOCKET)
        .ok_or("the bake has no hand socket")?;
    let hips = bake
        .nodes
        .iter()
        .position(|n| n.name == "Hips")
        .ok_or("the bake has no hips")?;

    // Every bone from the hips down to those (nodes are listed parents first).
    let mut wanted = vec![false; bake.nodes.len()];
    for start in colliders.iter().map(|c| c.1).chain([socket]) {
        let mut n = start;
        while n != hips {
            wanted[n] = true;
            n = usize::try_from(bake.nodes[n].parent).map_err(|_| "a collider outside the hips")?;
        }
    }
    wanted[hips] = true;
    let nodes: Vec<usize> = (0..wanted.len()).filter(|&n| wanted[n]).collect();
    let bone = |node: usize| nodes.iter().position(|&n| n == node);

    let bones = nodes
        .iter()
        .map(|&n| PoseBone {
            name: bake.nodes[n].name.clone(),
            parent: usize::try_from(bake.nodes[n].parent).ok().and_then(bone),
            position: Vec3::from(glb::position(first.pose(0, n).position)) + 0.0,
            rotation: Quat::from_array(glb::rotation(first.pose(0, n).rotation)),
        })
        .collect::<Vec<_>>();
    let colliders = colliders
        .into_iter()
        .map(|(name, node, c)| {
            let [s, sy, sz] = bake.nodes[node].scale;
            if (s - sy).abs() > 1e-5 || (s - sz).abs() > 1e-5 {
                return Err(format!("{}: its scale is not uniform", c.path));
            }
            let r = c.radius * s;
            let half = match c.shape.as_str() {
                "CapsuleCollider" => (c.height * s / 2.0 - r).max(0.0),
                "SphereCollider" => 0.0,
                other => return Err(format!("{}: a {other}", c.path)),
            };
            let center = Vec3::from(c.center) * s;
            let axis = Vec3::AXES[c.direction] * half;
            let at = |v: Vec3| Vec3::from(glb::position(v.to_array())) + 0.0;
            Ok(BoneCollider {
                name: name.to_owned(),
                bone: bone(node).expect("wanted"),
                a: at(center - axis),
                b: at(center + axis),
                radius: r * scale,
            })
        })
        .collect::<Result<_, _>>()?;

    // Every clip of the graph, and the mirror image of those a blend tree mirrors.
    let mut mirrored = Vec::new();
    for s in anim.layers.iter().flat_map(|l| &l.machine.states) {
        mirrors(s.motion.as_ref(), false, &mut mirrored);
    }
    let partner = bake::partners(&bake.nodes)?;
    let mut clips = Vec::new();
    for info in &anim.clips {
        let clip = bake
            .clips
            .iter()
            .find(|c| c.name == info.name)
            .ok_or_else(|| format!("the bake has no clip {}", info.name))?;
        clips.push(keys(clip, &bake.nodes, &nodes, hips, &bones)?);
        if mirrored.contains(&info.name) {
            let m = clip.mirror_image(&bake.nodes, &partner)?;
            clips.push(keys(&m, &bake.nodes, &nodes, hips, &bones)?);
        }
    }
    let file = HitPosesFile {
        scale,
        fps: bake.fps as f32,
        bones,
        colliders,
        clips,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::HIT_POSES,
        text: io::to_ron_compact(&file)?,
    }])
}

/// The clips a motion plays mirrored.
fn mirrors(m: Option<&Motion>, mirror: bool, out: &mut Vec<String>) {
    match m {
        Some(Motion::Clip(c)) if mirror => out.push(c.clone()),
        Some(Motion::BlendTree(t)) => {
            for c in &t.children {
                mirrors(Some(&c.motion), mirror ^ c.mirror, out);
            }
        }
        _ => {}
    }
}

fn keys(
    clip: &Clip,
    all: &[Node],
    nodes: &[usize],
    hips: usize,
    bones: &[PoseBone],
) -> Res<PoseClip> {
    let frames = clip.times.len();
    let position = |f: usize, n: usize| Vec3::from(glb::position(clip.pose(f, n).position));
    let mut turns = Vec::new();
    for (&n, bone) in nodes.iter().zip(bones) {
        if n != hips && (0..frames).any(|f| position(f, n).distance(bone.position) > 1e-3) {
            return Err(format!("{}: {} moves, not only the hips", clip.name, all[n].name).into());
        }
        let q: Vec<Quat> = (0..frames)
            .map(|f| Quat::from_array(glb::rotation(clip.pose(f, n).rotation)))
            .collect();
        let off = |a: Quat, b: Quat| a.angle_between(b).to_degrees();
        if q.iter().all(|&x| off(x, bone.rotation) < 1e-2) {
            turns.push(Vec::new());
            continue;
        }
        let kept = reduce(&q, TURN, nlerp, off);
        let key = |f: usize| {
            let [x, y, z, w] = q[f].to_array().map(|v| (v * 1e4).round() as i16);
            [f as i16, x, y, z, w]
        };
        turns.push(kept.into_iter().flat_map(key).collect());
    }
    let p: Vec<Vec3> = (0..frames).map(|f| position(f, hips)).collect();
    let key = |f: usize| {
        let [x, y, z] = p[f].to_array().map(|v| (v * 1e4).round() as i16);
        [f as i16, x, y, z]
    };
    Ok(PoseClip {
        name: clip.name.clone(),
        length: clip.times[frames - 1] - clip.times[0],
        frames: u16::try_from(frames)?,
        hips: reduce(&p, MOVE, |a, b, t| a.lerp(b, t), |a, b| a.distance(b))
            .into_iter()
            .flat_map(key)
            .collect(),
        turns,
    })
}

/// The frames to keep so that every other one is within `tolerance` of the line between its neighbouring keys:
/// from each key the furthest frame that still holds.
fn reduce<T: Copy>(
    v: &[T],
    tolerance: f32,
    mix: impl Fn(T, T, f32) -> T,
    off: impl Fn(T, T) -> f32,
) -> Vec<usize> {
    let mut keys = vec![0];
    if v.iter().all(|&x| off(v[0], x) <= tolerance) {
        return keys;
    }
    let mut from = 0;
    while from + 1 < v.len() {
        let holds = |to: usize| {
            (from + 1..to).all(|m| {
                let t = (m - from) as f32 / (to - from) as f32;
                off(mix(v[from], v[to], t), v[m]) <= tolerance
            })
        };
        let mut to = from + 1;
        while to + 1 < v.len() && holds(to + 1) {
            to += 1;
        }
        keys.push(to);
        from = to;
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_stretches_need_only_their_ends() {
        let v = [0.0, 1.0, 2.0, 3.0, 2.0, 1.0, 1.0f32];
        let keys = reduce(&v, 1e-3, |a, b, t| a + (b - a) * t, |a, b| (a - b).abs());
        assert_eq!(keys, [0, 3, 5, 6]);
        let still = reduce(&[1.0f32; 5], 1e-3, |a, _, _| a, |a, b| (a - b).abs());
        assert_eq!(still, [0]);
    }
}
