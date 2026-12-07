//! animator.ron (AnimatorFile) from `<re>/character/avatar_masks.json`
//! (`tools/scripts/extract_avatar_masks.py`, the build's compiled `PlayerAnimator`) and
//! `<re>/character/animator_graph.json` (`tools/scripts/extract_animator_graph.py`, the export's
//! `PlayerAnimator.controller`: states, motions, transitions) and `<re>/character/clip_speeds.json`
//! (`tools/scripts/extract_clip_speeds.py`, the Unity bake: clip lengths and ground speeds).
//!
//! A layer's body mask is Unity's runtime `HumanPoseMask`: 83 bits in three u32 words.
//! Layout (Unity 2022.3, `docs/port/character.md` "Animator masks"):
//! bit 0 root; 1..=55 the 55 body/head/leg/arm muscles in `HumanTrait.MuscleName` order
//! (AssetRipper `MuscleType`); 56..=59 IK goals in `AvatarIKGoal` order; 60, 61 left/right
//! fingers; 62..=82 the 21 translation DoFs in AssetRipper `TDoFBoneType` order. Every bit
//! belongs to one `BodyPart`, and the editor sets a part's bits all together, so a part
//! that is only partly set means the layout is wrong: refuse it.
use crate::util::ron;
use crate::{Output, Res};
use rusty1v1_data::animator::*;
use rusty1v1_data::coords;
use rusty1v1_data::files;
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Dump {
    controller: String,
    parameters: Vec<Param>,
    layers: Vec<Layer>,
}

#[derive(Deserialize)]
struct Param {
    name: String,
    #[serde(rename = "type")]
    ty: String,
    default: serde_json::Value,
}

#[derive(Deserialize)]
struct Layer {
    name: String,
    synchronized_layer_index: u32,
    blending_mode: u32,
    default_weight: f32,
    ik_pass: bool,
    synced_layer_affects_timing: bool,
    body_mask_words: [u32; 3],
    skeleton_mask: Vec<SkeletonEntry>,
    states: Vec<String>,
}

#[derive(Deserialize)]
struct Graph {
    layers: Vec<GraphLayer>,
}

#[derive(Deserialize)]
struct GraphLayer {
    name: String,
    #[serde(flatten)]
    machine: StateMachine,
}

#[derive(Deserialize)]
struct Speeds {
    clips: Vec<SpeedRow>,
}

#[derive(Deserialize)]
struct SpeedRow {
    name: String,
    length: f32,
    #[serde(rename = "loop")]
    looping: bool,
    ground_speed: f32,
}

#[derive(Deserialize)]
struct SkeletonEntry {
    path: String,
    weight: f32,
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let path = re.join("character/avatar_masks.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dump: Dump = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let at = |what: String| format!("{}: {what}", path.display());
    let graph_path = re.join("character/animator_graph.json");
    let text = std::fs::read_to_string(&graph_path)
        .map_err(|e| format!("{}: {e}", graph_path.display()))?;
    let graph: Graph =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", graph_path.display()))?;
    let mut machines: std::collections::HashMap<_, _> = graph
        .layers
        .into_iter()
        .map(|l| (l.name, l.machine))
        .collect();

    let mut parameters = Vec::new();
    for p in dump.parameters {
        let d = &p.default;
        let value = match p.ty.as_str() {
            "Float" => d.as_f64().map(|v| ParameterValue::Float(v as f32)),
            "Int" => d
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .map(ParameterValue::Int),
            "Bool" => d.as_bool().map(ParameterValue::Bool),
            "Trigger" => Some(ParameterValue::Trigger),
            _ => None,
        }
        .ok_or_else(|| at(format!("parameter {:?}: type {} default {d}", p.name, p.ty)))?;
        parameters.push(AnimatorParameter {
            name: p.name,
            value,
        });
    }

    let mut layers = Vec::new();
    for l in dump.layers {
        // Not carried into the RON; PlayerAnimator uses neither.
        if l.synchronized_layer_index != 0 || l.synced_layer_affects_timing {
            return Err(at(format!("layer {:?} is a synced layer", l.name)).into());
        }
        let blending = match l.blending_mode {
            0 => LayerBlending::Override,
            1 => LayerBlending::Additive,
            m => return Err(at(format!("layer {:?}: blending mode {m}", l.name)).into()),
        };
        let mut machine = machines.remove(&l.name).ok_or_else(|| {
            at(format!(
                "layer {:?} is not in {}",
                l.name,
                graph_path.display()
            ))
        })?;
        // The build and the export must describe the same machine.
        let mut built = l.states.clone();
        let mut exported: Vec<_> = machine.states.iter().map(|s| s.name.clone()).collect();
        built.sort();
        exported.sort();
        if built != exported {
            return Err(at(format!("layer {:?}: the export's states differ", l.name)).into());
        }
        // A candidate after an unconditional one can never be picked.
        let transitions = machine.any_state.iter_mut().chain(
            machine
                .states
                .iter_mut()
                .flat_map(|s| s.transitions.iter_mut()),
        );
        for t in transitions {
            if let Some(i) = t.to.iter().position(|x| x.conditions.is_empty()) {
                t.to.truncate(i + 1);
            }
        }
        layers.push(AnimatorLayer {
            machine,
            body_mask: body_parts(l.body_mask_words)
                .map_err(|e| at(format!("layer {:?}: {e}", l.name)))?,
            skeleton_mask: l
                .skeleton_mask
                .into_iter()
                .filter(|e| e.weight > 0.0)
                .map(|e| e.path)
                .collect(),
            name: l.name,
            blending,
            default_weight: l.default_weight,
            ik_pass: l.ik_pass,
            states: l.states,
        });
    }

    let grips = weapon_grips(re)?;
    let speeds_path = re.join("character/clip_speeds.json");
    let text = std::fs::read_to_string(&speeds_path)
        .map_err(|e| format!("{}: {e}", speeds_path.display()))?;
    let speeds: Speeds =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", speeds_path.display()))?;
    let mut clips: Vec<_> = speeds
        .clips
        .into_iter()
        .map(|c| ClipInfo {
            name: c.name,
            length: c.length,
            looping: c.looping,
            ground_speed: c.ground_speed,
        })
        .collect();
    clips.sort_by(|a, b| a.name.cmp(&b.name));
    let file = AnimatorFile {
        controller: dump.controller,
        parameters,
        layers,
        clips,
        ik: grips.ik,
        grips: grips.grips,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::ANIMATOR,
        text: ron(&file)?,
    }])
}

#[derive(Deserialize)]
struct GripsDump {
    player_ik: IkDump,
    models: Vec<GripDump>,
}

#[derive(Deserialize)]
struct IkDump {
    #[serde(rename = "_aimPositionLerpSpeed")]
    aim_position_lerp_speed: f32,
    #[serde(rename = "_maxAimAngle")]
    max_aim_angle: f32,
    #[serde(rename = "_smoothArmIKRotation")]
    smooth_arm_ik_rotation: f32,
    #[serde(rename = "_smoothArmAlignWeight")]
    smooth_arm_align_weight: f32,
    #[serde(rename = "_rotateWeaponByAnimationSpeed")]
    rotate_weapon_by_animation_speed: f32,
}

#[derive(Deserialize)]
struct GripDump {
    prefab: String,
    aim_reference: PoseDump,
    hand_ik_target: PoseDump,
    in_hand: PoseDump,
}

#[derive(Deserialize)]
struct PoseDump {
    position: [f32; 3],
    rotation: [f32; 4],
}

struct Grips {
    ik: PlayerIk,
    grips: Vec<WeaponGrip>,
}

/// `PlayerIK`'s numbers and the weapon grips (`tools/scripts/extract_weapon_grips.py`), the poses
/// converted from Unity to Bevy space and rounded to 0.1 mm.
fn weapon_grips(re: &Path) -> Res<Grips> {
    let path = re.join("character/weapon_grips.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let d: GripsDump =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let pose = |p: PoseDump| {
        let round = |v: f32| (v * 1e4).round() / 1e4 + 0.0;
        let q = coords::rot(glam::Quat::from_array(p.rotation)).normalize();
        Pose {
            position: coords::pos(glam::Vec3::from_array(p.position))
                .to_array()
                .map(round),
            rotation: q.to_array().map(|v| (v * 1e6).round() / 1e6 + 0.0),
        }
    };
    let ik = d.player_ik;
    Ok(Grips {
        ik: PlayerIk {
            aim_position_lerp_speed: ik.aim_position_lerp_speed,
            max_aim_angle: ik.max_aim_angle,
            smooth_arm_ik_rotation: ik.smooth_arm_ik_rotation,
            smooth_arm_align_weight: ik.smooth_arm_align_weight,
            rotate_weapon_by_animation_speed: ik.rotate_weapon_by_animation_speed,
        },
        grips: d
            .models
            .into_iter()
            .map(|m| WeaponGrip {
                prefab: m.prefab,
                aim_reference: pose(m.aim_reference),
                hand_ik_target: pose(m.hand_ik_target),
                in_hand: pose(m.in_hand),
            })
            .collect(),
    })
}

/// Number of bits in a `HumanPoseMask`.
const MASK_BITS: u32 = 83;

/// The `HumanPoseMask` bits of each body part (layout: module doc).
fn part_bits(p: BodyPart) -> Vec<u32> {
    use BodyPart::*;
    let r = |a: u32, b: u32| (a..=b).collect::<Vec<_>>();
    let cat = |a: Vec<u32>, b: Vec<u32>| [a, b].concat();
    match p {
        Root => vec![0],
        // Spine/Chest/UpperChest muscles; Spine, Chest, UpperChest translation.
        Body => cat(r(1, 9), r(62, 64)),
        // Neck/Head/Eyes/Jaw muscles; Neck, Head translation.
        Head => cat(r(10, 21), r(65, 66)),
        LeftLeg => cat(r(22, 29), r(67, 70)),
        RightLeg => cat(r(30, 37), r(71, 74)),
        LeftArm => cat(r(38, 46), r(75, 78)),
        RightArm => cat(r(47, 55), r(79, 82)),
        LeftFootIK => vec![56],
        RightFootIK => vec![57],
        LeftHandIK => vec![58],
        RightHandIK => vec![59],
        LeftFingers => vec![60],
        RightFingers => vec![61],
    }
}

/// Decodes a `HumanPoseMask` into the body parts it enables; errors on a part only partly set
/// or a bit past the last one.
fn body_parts(words: [u32; 3]) -> Res<Vec<BodyPart>> {
    let mask = words[0] as u128 | (words[1] as u128) << 32 | (words[2] as u128) << 64;
    if mask >> MASK_BITS != 0 {
        return Err(format!("bits set past bit {} in {words:?}", MASK_BITS - 1).into());
    }
    let mut parts = Vec::new();
    for p in BodyPart::ALL {
        let bits = part_bits(p);
        let set = bits.iter().filter(|&&b| mask >> b & 1 == 1).count();
        if set == bits.len() {
            parts.push(p);
        } else if set != 0 {
            return Err(
                format!("{p:?} only partly set ({set}/{}) in {words:?}", bits.len()).into(),
            );
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_every_bit_once() {
        let mut seen = vec![0; MASK_BITS as usize];
        for p in BodyPart::ALL {
            for b in part_bits(p) {
                seen[b as usize] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1), "{seen:?}");
    }

    #[test]
    fn decodes_the_builds_masks() {
        use BodyPart::*;
        // Base Layer: everything (resources.assets PlayerAnimator, m_LayerArray[0]).
        let full = [u32::MAX, u32::MAX, (1 << 19) - 1];
        assert_eq!(body_parts(full).unwrap(), BodyPart::ALL.to_vec());
        // UpperBody (m_LayerArray[1]).
        assert_eq!(
            body_parts([4193280, 1023410112, 522246]).unwrap(),
            [
                Head,
                LeftArm,
                RightArm,
                LeftFingers,
                RightFingers,
                LeftHandIK,
                RightHandIK
            ]
        );
        // A part only partly set is refused, as is a bit past 82.
        assert!(body_parts([1 << 1, 0, 0]).is_err());
        assert!(body_parts([0, 0, 1 << 19]).is_err());
    }
}
