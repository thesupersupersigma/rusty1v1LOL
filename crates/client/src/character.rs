//! The real character: `player/character.glb` (the Unity bake, `docs/port/character.md`) for every
//! avatar, animated by the original `PlayerAnimator` ([`crate::animator`]) through a Bevy animation
//! graph. Drawing only: the sim decides where bodies are and what they hit.
//!
//! Layers in the Bevy graph (Unity's per-layer weights become clip weights each frame):
//!
//! ```text
//! root (Add) ─┬─ pickaxe (Blend) ─┬─ abilities (Blend) ─┬─ upper (Blend) ─┬─ Base Layer clips (all bones)
//!             │                   │                     │                 └─ UpperBody clips (UpperBody mask)
//!             │                   │                     └─ Abilities clips (full body, Task 16)
//!             │                   └─ PickaxeLayer clips (PickaxeLayer mask)
//!             └─ Shot delta clips (Shot mask, additive)
//! ```
//!
//! Bevy blends a node's children by weighted average, so an override layer at Unity weight `f`
//! gets clip weights summing to `f / (1 - f)` against its sibling's 1: exactly
//! `lerp(below, layer, f)` on the bones the layer's mask keeps. Unity's additive layer adds each
//! clip's change from its first frame; Bevy adds the clip's values, so the Shot clips are rebuilt
//! as changes from their first frame ([`delta_clips`]).
use bevy::animation::animation_curves::{AnimatableCurve, AnimatableKeyframeCurve};
use bevy::animation::{animated_field, AnimationTargetId};
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady};
use rusty1v1_data::animator::BodyPart;
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::HashMap;
use std::f32::consts::PI;

use crate::animator::{self, Animator, Body, Cue, Driver, Graph, Params};
use crate::boot::{GlbBytes, Library};
use crate::ik;
use crate::input::Look;
use crate::scene::{Avatars, SceneSet};
use crate::sim::Sim;
use crate::toon::ToonMaterial;

/// The weapon socket: every weapon is parented here with an identity transform
/// (`DEC/WeaponModel.cs:206`; character.md "Skeleton and attach points").
const HAND: &str = "defaultHandler";
/// The other hand's socket: the pickaxe changes hands between swings (`DEC/MeleeWeaponModel.cs:48-49,
/// 132-136`).
const OFF_HAND: &str = "LHandHolder";
/// The arm bones `PlayerIK` turns: the humanoid's upper arm, lower arm and hand are `Shoulder_*`,
/// `Elbow_*` and `Hand_*` in this rig.
const ARM_BONES: [&str; 6] = [
    "Shoulder_R",
    "Elbow_R",
    "Hand_R",
    "Shoulder_L",
    "Elbow_L",
    "Hand_L",
];

/// Mask groups: Unity's humanoid body parts (bit = `BodyPart` order), and one for the rig's other
/// nodes, which no mask removes.
const OTHER: u32 = 13;

/// Built once the character and the data pack are loaded.
#[derive(Resource)]
pub struct CharacterArt {
    pub scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    /// Graph node of each animator leaf.
    nodes: Vec<AnimationNodeIndex>,
    anim: Graph,
}

/// What one avatar's model is made of, once its instance is ready.
pub struct Rig {
    player: Entity,
    pub hand: Entity,
    pub off_hand: Entity,
    ik: IkRig,
    /// Its own copies of the materials, for the hit flash.
    pub materials: Vec<Handle<StandardMaterial>>,
    pub toons: Vec<Handle<ToonMaterial>>,
    animator: Animator,
    params: Params,
    driver: Driver,
    playing: Vec<AnimationNodeIndex>,
    /// The emote (`locker.ron` index, start tick) the animator last started (Task 13).
    emote: Option<(u16, u64)>,
}

/// What `PlayerIK` works on for one avatar: the entities from its root down to each arm, the indices of
/// the (upper arm, forearm, hand) bones in them, what it remembers, and this frame's input.
struct IkRig {
    right: Vec<Entity>,
    right_arm: [usize; 3],
    left: Vec<Entity>,
    left_arm: [usize; 3],
    state: ik::State,
    /// The aim point another player's weapon follows (`_aimPosition`, lerped).
    point: Option<Vec3>,
    aim: Option<ik::Aim>,
}

/// Rigs by avatar id.
#[derive(Resource, Default)]
pub struct Rigs(pub HashMap<EntityId, Rig>);

/// A model instance of avatar `.0` (on the entity holding its `WorldAssetRoot`).
#[derive(Component)]
pub struct Model(pub EntityId);

/// The body part a rig node belongs to, from its name and its parent's part.
fn part(name: &str, parent: Option<u32>) -> u32 {
    let side = |l: BodyPart, r: BodyPart| if name.ends_with("_L") { l } else { r };
    let p = match name {
        "Hips" | "Spine_01" | "Spine_02" | "Spine_03" => Some(BodyPart::Body),
        "Neck" | "Head" => Some(BodyPart::Head),
        _ if name.starts_with("UpperLeg_")
            || name.starts_with("LowerLeg_")
            || name.starts_with("Ankle_")
            || name.starts_with("Ball_")
            || name.starts_with("Toes_") =>
        {
            Some(side(BodyPart::LeftLeg, BodyPart::RightLeg))
        }
        _ if ["Clavicle_", "Shoulder_", "Elbow_", "Hand_"]
            .iter()
            .any(|p| name.starts_with(p)) =>
        {
            Some(side(BodyPart::LeftArm, BodyPart::RightArm))
        }
        _ => None,
    };
    if let Some(p) = p {
        return p as u32;
    }
    // Fingers hang under a hand; their names say nothing about the side on the right hand.
    let arm = |g| g == BodyPart::LeftArm as u32 || g == BodyPart::RightArm as u32;
    match parent {
        Some(g) if (name.contains("Finger") || name.contains("Thumb")) && arm(g) => {
            if g == BodyPart::LeftArm as u32 {
                BodyPart::LeftFingers as u32
            } else {
                BodyPart::RightFingers as u32
            }
        }
        Some(g) => g,
        None => OTHER,
    }
}

/// Node names from the scene root, per glTF node, and each node's body part.
fn rig_paths(doc: &gltf::Document) -> Vec<(Vec<String>, u32)> {
    let n = doc.nodes().count();
    let mut parent = vec![None; n];
    for node in doc.nodes() {
        for c in node.children() {
            parent[c.index()] = Some(node.index());
        }
    }
    let name = |i: usize| {
        doc.nodes()
            .nth(i)
            .and_then(|n| n.name())
            .unwrap_or("")
            .to_owned()
    };
    let mut out: Vec<Option<(Vec<String>, u32)>> = vec![None; n];
    fn fill(
        i: usize,
        parent: &[Option<usize>],
        name: &dyn Fn(usize) -> String,
        out: &mut Vec<Option<(Vec<String>, u32)>>,
    ) {
        if out[i].is_some() {
            return;
        }
        let (mut path, up) = match parent[i] {
            Some(p) => {
                fill(p, parent, name, out);
                let (path, g) = out[p].clone().expect("filled");
                (path, Some(g).filter(|&g| g != OTHER))
            }
            None => (Vec::new(), None),
        };
        let me = name(i);
        let g = part(&me, up);
        path.push(me);
        out[i] = Some((path, g));
    }
    for i in 0..n {
        fill(i, &parent, &name, &mut out);
    }
    out.into_iter().map(|o| o.expect("filled")).collect()
}

fn target(path: &[String]) -> AnimationTargetId {
    let names: Vec<Name> = path.iter().map(|s| Name::new(s.clone())).collect();
    AnimationTargetId::from_names(names.iter())
}

/// The clips of `wanted`, each turned into its change from its first frame (rotation `q·q0⁻¹`,
/// translation `t - t0`; scale left out), for Bevy's additive blending.
fn delta_clips(glb: &[u8], wanted: &[&str]) -> Result<HashMap<String, AnimationClip>, String> {
    let g = gltf::Gltf::from_slice(glb).map_err(|e| e.to_string())?;
    let blob = g.blob.as_deref().ok_or("character.glb: no binary chunk")?;
    let paths = rig_paths(&g.document);
    let mut out = HashMap::new();
    for anim in g.document.animations() {
        let Some(name) = anim.name().filter(|n| wanted.contains(n)) else {
            continue;
        };
        let mut clip = AnimationClip::default();
        for ch in anim.channels() {
            let reader = ch.reader(|b| (b.index() == 0).then_some(blob));
            let times: Vec<f32> = reader
                .read_inputs()
                .ok_or("character.glb: animation without times")?
                .collect();
            let id = target(&paths[ch.target().node().index()].0);
            use gltf::animation::util::ReadOutputs;
            match reader.read_outputs() {
                Some(ReadOutputs::Rotations(r)) => {
                    let q: Vec<Quat> = r.into_f32().map(Quat::from_array).collect();
                    let inv = q[0].inverse();
                    let keys = times
                        .iter()
                        .zip(q)
                        .map(|(&t, q)| (t, (q * inv).normalize()));
                    let curve = AnimatableKeyframeCurve::new(keys).map_err(|e| e.to_string())?;
                    clip.add_curve_to_target(
                        id,
                        AnimatableCurve::new(animated_field!(Transform::rotation), curve),
                    );
                }
                Some(ReadOutputs::Translations(t)) => {
                    let v: Vec<Vec3> = t.map(Vec3::from_array).collect();
                    let v0 = v[0];
                    let keys = times.iter().zip(v).map(|(&t, v)| (t, v - v0));
                    let curve = AnimatableKeyframeCurve::new(keys).map_err(|e| e.to_string())?;
                    clip.add_curve_to_target(
                        id,
                        AnimatableCurve::new(animated_field!(Transform::translation), curve),
                    );
                }
                _ => {}
            }
        }
        out.insert(name.to_owned(), clip);
    }
    Ok(out)
}

/// Bits of the mask groups a layer leaves alone.
fn layer_mask(keep: &[BodyPart]) -> u64 {
    BodyPart::ALL
        .iter()
        .filter(|p| !keep.contains(p))
        .fold(0, |m, &p| m | 1 << (p as u32))
}

fn build(
    mut commands: Commands,
    lib: Res<Library>,
    gltfs: Res<Assets<Gltf>>,
    bytes: Res<Assets<GlbBytes>>,
    mut clips: ResMut<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let Some(src) = &lib.character else { return };
    let (Some(gltf), Some(glb)) = (gltfs.get(&src.gltf), bytes.get(&src.bytes)) else {
        return;
    };
    let fail = |why: String| warn!("character: {why}; players are capsules");
    let Some(scene) = gltf.scenes.first().cloned() else {
        return fail("no scene".into());
    };
    let anim = match Graph::new(&lib.animator, &animator::LAYERS) {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    let additive: Vec<usize> = (0..anim.layers.len())
        .filter(|&l| anim.layers[l].additive)
        .collect();
    let wanted: Vec<&str> = anim
        .leaves
        .iter()
        .filter(|l| additive.contains(&l.layer))
        .map(|l| l.clip.as_str())
        .collect();
    let deltas = match delta_clips(&glb.0, &wanted) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    let doc = match gltf::Gltf::from_slice(&glb.0) {
        Ok(d) => d,
        Err(e) => return fail(e.to_string()),
    };

    let mut g = AnimationGraph::new();
    // FullBodyOverride (emotes) overrides everything below it, the additive shots too.
    let full = g.add_blend(1.0, g.root);
    let add = g.add_additive_blend(1.0, full);
    let pickaxe = g.add_blend(1.0, add);
    // Unity's layer 2, over UpperBody and under the layers above it.
    let abilities = g.add_blend(1.0, pickaxe);
    let upper = g.add_blend(1.0, abilities);
    for (path, part) in rig_paths(&doc.document) {
        g.add_target_to_mask_group(target(&path), part);
    }
    let parent = |name: &str| match name {
        "FullBodyOverride" => full,
        "PickaxeLayer" => pickaxe,
        "Shot" => add,
        "Abilities" => abilities,
        _ => upper,
    };
    let mut delta_handles: HashMap<&str, Handle<AnimationClip>> = HashMap::new();
    let mut nodes = Vec::new();
    for leaf in &anim.leaves {
        let layer = &anim.layers[leaf.layer];
        let clip = if layer.additive {
            let Some(c) = deltas.get(&leaf.clip) else {
                return fail(format!("no animation {:?}", leaf.clip));
            };
            delta_handles
                .entry(leaf.clip.as_str())
                .or_insert_with(|| clips.add(c.clone()))
                .clone()
        } else {
            // A mirrored child plays `<clip>@mirror`; an older `character.glb` without it plays the clip.
            let found = gltf
                .named_animations
                .get(leaf.asset().as_str())
                .or_else(|| gltf.named_animations.get(leaf.clip.as_str()));
            let Some(c) = found else {
                return fail(format!("no animation {:?}", leaf.clip));
            };
            if leaf.mirror && !gltf.named_animations.contains_key(leaf.asset().as_str()) {
                warn!("character: no {:?}; it plays unmirrored", leaf.asset());
            }
            c.clone()
        };
        let mask = if leaf.layer == 0 {
            0
        } else {
            layer_mask(&layer.mask)
        };
        nodes.push(g.add_clip_with_mask(clip, mask, 1.0, parent(&layer.name)));
    }
    info!(
        "character: {} clips in the animator, {} additive",
        nodes.len(),
        delta_handles.len()
    );
    commands.insert_resource(CharacterArt {
        scene,
        graph: graphs.add(g),
        nodes,
        anim,
    });
}

/// The instance is in the world: find its animation player and hand, copy its materials.
#[allow(clippy::too_many_arguments)]
fn ready(
    on: On<WorldInstanceReady>,
    models: Query<&Model>,
    children: Query<&Children>,
    names: Query<&Name>,
    players: Query<(), With<AnimationPlayer>>,
    parents: Query<&ChildOf>,
    mats: Query<&MeshMaterial3d<StandardMaterial>>,
    extras: Query<&bevy::gltf::GltfMaterialExtras>,
    art: Option<Res<CharacterArt>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut toons: ResMut<Assets<ToonMaterial>>,
    mut rigs: ResMut<Rigs>,
    mut commands: Commands,
) {
    let (Ok(model), Some(art)) = (models.get(on.entity), art) else {
        return;
    };
    let (mut player, mut hand, mut off_hand, mut copies) = (None, None, None, Vec::new());
    let mut toon_copies = Vec::new();
    let mut arm_bones = HashMap::new();
    for e in children.iter_descendants(on.entity) {
        if players.contains(e) {
            player = Some(e);
        }
        if names.get(e).is_ok_and(|n| n.as_str() == HAND) {
            hand = Some(e);
        }
        if names.get(e).is_ok_and(|n| n.as_str() == OFF_HAND) {
            off_hand = Some(e);
        }
        if let Ok(n) = names.get(e) {
            if ARM_BONES.contains(&n.as_str()) {
                arm_bones.insert(n.to_string(), e);
            }
        }
        if let Ok(m) = mats.get(e) {
            // A skin's materials carry the Unity material's numbers: draw them with the toon shader.
            let toon = extras
                .get(e)
                .ok()
                .and_then(|x| serde_json::from_str::<serde_json::Value>(&x.value).ok())
                .zip(materials.get(&m.0))
                .and_then(|(x, sm)| {
                    ToonMaterial::from_extras(
                        &x,
                        sm.base_color.to_linear(),
                        sm.base_color_texture.clone(),
                        sm.emissive_texture.clone(),
                        matches!(sm.alpha_mode, AlphaMode::Blend),
                    )
                });
            if let Some(toon) = toon {
                let h = toons.add(toon);
                commands
                    .entity(e)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(h.clone()));
                toon_copies.push(h);
            } else if let Some(mut copy) = materials.get(&m.0).cloned() {
                // A per-avatar copy for the hit flash; matte like every other model.
                copy.perceptual_roughness = 0.9;
                copy.reflectance = 0.2;
                let h = materials.add(copy);
                commands.entity(e).insert(MeshMaterial3d(h.clone()));
                copies.push(h);
            }
        }
    }
    let (Some(player), Some(hand), Some(off_hand)) = (player, hand, off_hand) else {
        warn!("character: no animation player, {HAND} or {OFF_HAND} in the model");
        return;
    };
    // The chains from the avatar's root down to each arm, for `PlayerIK`.
    let chain = |last: Entity| {
        let mut up = vec![last];
        while let Ok(p) = parents.get(*up.last().expect("not empty")) {
            up.push(p.parent());
        }
        up.reverse();
        up
    };
    let arm = |chain: &[Entity], names: [&str; 3]| -> Option<[usize; 3]> {
        let at = |n: &str| chain.iter().position(|e| arm_bones.get(n) == Some(e));
        Some([at(names[0])?, at(names[1])?, at(names[2])?])
    };
    let (right, left) = (chain(hand), arm_bones.get("Hand_L").map(|&e| chain(e)));
    let (Some(right_arm), Some(left), Some(left_arm)) = (
        arm(&right, ["Shoulder_R", "Elbow_R", "Hand_R"]),
        left.clone(),
        left.as_deref()
            .and_then(|l| arm(l, ["Shoulder_L", "Elbow_L", "Hand_L"])),
    ) else {
        warn!("character: the model lacks an arm for the aim IK");
        return;
    };
    commands
        .entity(player)
        .insert(AnimationGraphHandle(art.graph.clone()));
    rigs.0.insert(
        model.0,
        Rig {
            player,
            hand,
            off_hand,
            ik: IkRig {
                right,
                right_arm,
                left,
                left_arm,
                state: ik::State::default(),
                point: None,
                aim: None,
            },
            materials: copies,
            toons: toon_copies,
            animator: Animator::new(&art.anim),
            params: art.anim.defaults(),
            driver: Driver::default(),
            playing: Vec::new(),
            emote: None,
        },
    );
}

/// The prefab root's scale, 0.95 (on the model's top node). A weapon keeps world scale 1 in the hand:
/// it is created unparented and `SetParent` keeps the world scale (`WeaponModel.cs:204`) **(inferred)**.
const PLAYER_SCALE: f32 = 0.95;

/// Where a weapon's root sits under the hand socket for `grip`: its transform converted into the
/// character's mirrored GLB space, and the scale that undoes the model's 0.95.
pub fn hold(grip: &rusty1v1_data::animator::WeaponGrip) -> Transform {
    let turn = Quat::from_rotation_y(PI);
    let p = &grip.in_hand;
    Transform {
        translation: turn * Vec3::from_array(p.position),
        rotation: turn * Quat::from_array(p.rotation) * turn.inverse(),
        scale: Vec3::splat(1.0 / PLAYER_SCALE),
    }
}

impl Rig {
    /// The socket the held weapon is in: the left hand during the pickaxe's left swing. The swing state
    /// is entered when its transition starts and left when the transition out of it ends
    /// (`MeleeSwingBehaviour` with `_isAlternativeHandHolding` on `SwingLeft`, not on `SwingRight`).
    pub fn socket(&self, art: &CharacterArt) -> Entity {
        let g = &art.anim;
        let left = g.layer("PickaxeLayer").is_some_and(|l| {
            let (now, to) = self.animator.running(l);
            [Some(now), to]
                .into_iter()
                .flatten()
                .any(|s| g.state_path(l, s) == "SwingLeft")
        });
        if left {
            self.off_hand
        } else {
            self.hand
        }
    }
}

/// The model of one avatar: a skin's scene (or the character's own), under the mirrored-GLB fix
/// (`docs/port/coordinates.md`; the prefab's 0.95 scale is already on its top node), `ground_offset`
/// metres up so that a skin with other leg lengths stands on the same ground (`skins.ron`).
pub fn spawn_model(
    commands: &mut Commands,
    scene: Handle<WorldAsset>,
    ground_offset: f32,
    root: Entity,
    id: EntityId,
) -> Entity {
    commands
        .spawn((
            Model(id),
            WorldAssetRoot(scene),
            Transform::from_xyz(0.0, ground_offset, 0.0).with_rotation(Quat::from_rotation_y(PI)),
            Visibility::default(),
            ChildOf(root),
        ))
        .id()
}

/// This frame's animation cues per avatar, from the sim's events (read before the effects take
/// them).
#[derive(Resource, Default)]
pub(crate) struct Cues(Vec<(EntityId, Cue)>, Vec<EntityId>);

fn cues(sim: Res<Sim>, mut cues: ResMut<Cues>) {
    cues.0.clear();
    cues.1.clear();
    let w = sim.world();
    for e in &sim.events {
        match *e {
            // An ability performed: its trigger on the Abilities layer (`animator::ability_trigger`).
            SimEvent::Ability {
                player,
                what: rusty1v1_sim::abilities::AbilityEvent::Used { slot },
            } => {
                let class = rusty1v1_sim::abilities::kit(w, player)
                    .and_then(|k| k.slots.get(usize::from(slot))?.ability)
                    .and_then(|a| rusty1v1_sim::abilities::class_of(w, a));
                if let Some(c) = class {
                    cues.0.push((player, Cue::Ability(c)));
                }
            }
            SimEvent::ShotFired { player, .. } => cues.0.push((player, Cue::Shot)),
            SimEvent::ReloadStarted { player, .. } => cues.0.push((player, Cue::Reload)),
            SimEvent::Jumped { player } => cues.0.push((player, Cue::Jump)),
            SimEvent::Respawned { player, .. } | SimEvent::Spawned { player, .. } => {
                cues.1.push(player)
            }
            _ => {}
        }
    }
}

/// Parameters from the sim, the animator's step, and its clip weights onto the Bevy graph.
#[allow(clippy::too_many_arguments)]
fn animate(
    time: Res<Time>,
    sim: Res<Sim>,
    look: Res<Look>,
    art: Option<Res<CharacterArt>>,
    lib: Res<Library>,
    cues: Res<Cues>,
    mut rigs: ResMut<Rigs>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Some(art) = art else { return };
    let (g, dt) = (&art.anim, time.delta_secs());
    let w = sim.world();
    let sprint = w.cfg.player.movement.strafe_sprint_speed;
    for (&id, rig) in rigs.0.iter_mut() {
        let Some(a) = w.avatar(id) else { continue };
        if cues.1.contains(&id) {
            // A (re)spawn is a new `PolyPlayer` (`player.md` §6.2): a fresh animator.
            (rig.animator, rig.params, rig.driver) =
                (Animator::new(g), g.defaults(), Driver::default());
        }
        let yaw = if id == sim.me {
            look.yaw
        } else {
            sim.look_of(id).0
        };
        let turn = Quat::from_rotation_y(yaw);
        let (fwd, right) = (turn * Vec3::NEG_Z, turn * Vec3::X);
        let held = a
            .weapons
            .get(usize::from(a.slot))
            .filter(|_| a.building.is_none() && a.downed.is_none())
            .map(|s| (s.def, &w.cfg.kit[s.def].animation));
        let kit = rusty1v1_sim::abilities::kit(w, id);
        let body = Body {
            local_vel: Vec2::new(a.vel.dot(right), a.vel.dot(fwd)),
            vertical_vel: a.vel.y,
            // Dummies are static targets the sim never grounds (`sim.md`, (inferred) list).
            grounded: a.grounded || a.kind != rusty1v1_sim::player::AvatarKind::Human,
            crouched: a.crouched,
            crawling: a.downed.is_some(),
            weapon: held,
            aiming: a.aim.aiming,
            sprint_speed: sprint,
            power_up: kit.is_some_and(|k| k.power_up) && rusty1v1_sim::abilities::channeling(w, id),
            aqua_cannon: kit.is_some_and(|k| {
                k.slots.iter().any(|s| {
                    s.activated
                        && s.ability
                            .and_then(|x| rusty1v1_sim::abilities::class_of(w, x))
                            == Some(rusty1v1_sim::abilities::Class::AquaCannon)
                })
            }),
        };
        let mine: Vec<Cue> = cues.0.iter().filter(|c| c.0 == id).map(|c| c.1).collect();
        if let Some((state, fade)) =
            animator::drive(g, &mut rig.params, &mut rig.driver, &body, &mine, dt)
        {
            rig.animator.cross_fade(g, 0, state, fade);
        }
        let playing = a.emote.map(|e| (e.emote, e.start));
        if playing != rig.emote {
            rig.emote = playing;
            let def = a.emote.and_then(|e| w.cfg.emotes.get(usize::from(e.emote)));
            emote(g, rig, def, true);
        }
        let speed = Vec2::new(a.vel.x, a.vel.z).length();
        let rate = animator::locomotion_rate(speed, rig.animator.ground_speed(g, &rig.params));
        rig.animator.step(g, &mut rig.params, dt, rate);
        rig.ik.aim = aim_input(
            &mut rig.ik.point,
            &rig.animator,
            g,
            rig.driver.aim_pose(),
            held.map(|h| h.0),
            &AimContext {
                sim: &sim,
                lib: &lib,
                id,
                look: if id == sim.me {
                    (look.yaw, look.pitch)
                } else {
                    sim.look_of(id)
                },
                dt,
            },
        );

        pose(&art, rig, &mut players);
    }
}

/// The emotes layer when the sim's emote changes (`EmoteManager`, `docs/port/skins.md` §8): a dance starts
/// at once (`EmoteUtils.PlayEmote`: `Animator.Play(MainAnimationName, 5, 0)`; in a match a sticker plays no
/// animation, it shows over the head, `emote_view.rs`); the emote over, the layer gets `StopEmote` unless
/// it is back in `Default` already (`WaitForAnimationToStart`, `EmoteManager.cs:240-252`).
pub fn emote(g: &Graph, rig: &mut Rig, def: Option<&rusty1v1_data::locker::Emote>, in_match: bool) {
    let Some(l) = g.layer("FullBodyOverride") else {
        return;
    };
    match def {
        Some(d) if !in_match || d.kind == rusty1v1_data::locker::EmoteKind::Dance => {
            rig.animator.cross_fade(g, l, &d.state, 0.0);
        }
        Some(_) => {}
        None => {
            if g.state_path(l, rig.animator.state(l)) != "Default" {
                rig.params.trigger(g, "StopEmote");
            }
        }
    }
}

/// Plays emote `def` on a stage's model (the locker's `EmotePreviewPresenter`; in the menu a sticker plays its
/// `Sticker` hold too), or stops it.
pub fn stage_emote(art: &CharacterArt, rig: &mut Rig, def: Option<&rusty1v1_data::locker::Emote>) {
    emote(&art.anim, rig, def, false);
}

/// A model with no avatar behind it (the locker's preview, `SkinPreviewPresenter`): its animator stays
/// in its default state, stepped and posed like an avatar's. The menu's own controller
/// (`MenuPlayer.controller`, `new_idle_animation`) is not baked, so it stands in the game's idle
/// **(inferred)**.
pub fn idle(art: &CharacterArt, rig: &mut Rig, dt: f32, players: &mut Query<&mut AnimationPlayer>) {
    rig.animator.step(&art.anim, &mut rig.params, dt, 1.0);
    pose(art, rig, players);
}

/// The animator's clip weights onto the Bevy graph.
fn pose(art: &CharacterArt, rig: &mut Rig, players: &mut Query<&mut AnimationPlayer>) {
    let g = &art.anim;
    let Ok(mut player) = players.get_mut(rig.player) else {
        return;
    };
    let poses = rig.animator.poses(g, &rig.params);
    let mut total = vec![0.0f32; g.layers.len()];
    for p in &poses {
        total[g.leaves[p.leaf].layer] += p.weight;
    }
    let mut now = Vec::with_capacity(poses.len());
    for p in &poses {
        let layer = g.leaves[p.leaf].layer;
        // Override layers above the base: weight f against the layer below's 1 (module doc).
        let scale = if layer == 0 || g.layers[layer].additive {
            1.0
        } else {
            1.0 / (1.0 - total[layer].min(0.999))
        };
        let node = art.nodes[p.leaf];
        player
            .play(node)
            .set_speed(0.0)
            .set_seek_time(p.seconds)
            .set_weight(p.weight * scale);
        now.push(node);
    }
    for old in rig.playing.drain(..) {
        if !now.contains(&old) {
            player.stop(old);
        }
    }
    rig.playing = now;
}

/// What [`aim_input`] needs to know about the frame.
struct AimContext<'a> {
    sim: &'a Sim,
    lib: &'a Library,
    id: EntityId,
    look: (f32, f32),
    dt: f32,
}

/// The weapon and the aim of avatar `c.id` for the IK, `None` when the held weapon has no IK. The aim
/// point is a long way along the camera's forward (`PlayerIK.Update`); another player's follows its
/// received one at `_aimPositionLerpSpeed`.
fn aim_input(
    smoothed: &mut Option<Vec3>,
    animator: &Animator,
    g: &Graph,
    posed: bool,
    held: Option<usize>,
    c: &AimContext,
) -> Option<ik::Aim> {
    let w = c.sim.world();
    let a = w.avatar(c.id)?;
    let def = &w.cfg.kit[held?];
    let grip = c.lib.grip(def)?;
    let anim = &def.animation;
    if !(anim.align_right_hand_to_aim || anim.align_right_upper_arm_to_aim || anim.use_ik_on_aiming)
    {
        return None;
    }
    let eye = rusty1v1_sim::camera::Eye {
        pivot: a.pos + Vec3::Y * (a.eye(&w.cfg).y - a.pos.y),
        yaw: c.look.0,
        pitch: c.look.1,
        zoom: a.aim.zoom,
        recoil: a.kick.recoil,
        shake: a.kick.shake,
    };
    let view = w.camera_at(c.id, &eye);
    let target = view.position + view.forward * ik::AIM_DISTANCE;
    let point = if c.id == c.sim.me {
        target
    } else {
        let p = smoothed.unwrap_or(target);
        p.lerp(
            target,
            (c.lib.animator.ik.aim_position_lerp_speed * c.dt).min(1.0),
        )
    };
    *smoothed = Some(point);
    let pose = |p: &rusty1v1_data::animator::Pose| {
        let turn = Quat::from_rotation_y(PI);
        Transform {
            translation: turn * Vec3::from_array(p.position),
            rotation: turn * Quat::from_array(p.rotation) * turn.inverse(),
            scale: Vec3::ONE,
        }
    };
    Some(ik::Aim {
        point,
        posed,
        hold: hold(grip),
        aim_reference: pose(&grip.aim_reference),
        hand_ik_target: pose(&grip.hand_ik_target),
        align_hand: anim.align_right_hand_to_aim,
        align_arm: anim.align_right_upper_arm_to_aim,
        support: anim.use_ik_on_aiming && !anim.disable_ik_on_shot,
        forward: Quat::from_rotation_y(c.look.0) * Vec3::NEG_Z,
        upper_time: g
            .layer("UpperBody")
            .map_or(1.0, |l| animator.time(l))
            .clamp(0.0, 1.0),
        dt: c.dt,
    })
}

/// `PlayerIK.LateUpdate`: after the animation has posed the bones and before their transforms are
/// propagated, the right arm is turned to the aim and the left hand put on the weapon.
fn aim_ik(lib: Res<Library>, mut rigs: ResMut<Rigs>, mut transforms: Query<&mut Transform>) {
    let ik = &lib.animator.ik;
    let settings = ik::Settings {
        max_aim_angle: ik.max_aim_angle,
        smooth_arm_ik_rotation: ik.smooth_arm_ik_rotation,
        smooth_arm_align_weight: ik.smooth_arm_align_weight,
    };
    for rig in rigs.0.values_mut() {
        let Some(aim) = rig.ik.aim else { continue };
        let read = |chain: &[Entity]| -> Option<ik::Chain> {
            let local = chain
                .iter()
                .map(|&e| transforms.get(e).ok().copied())
                .collect::<Option<Vec<_>>>()?;
            Some(ik::Chain::new(local))
        };
        let (Some(mut right), Some(mut left)) = (read(&rig.ik.right), read(&rig.ik.left)) else {
            continue;
        };
        let (ra, la) = (rig.ik.right_arm, rig.ik.left_arm);
        ik::step(
            &mut rig.ik.state,
            &aim,
            &settings,
            &mut right,
            ra,
            &mut left,
            la,
        );
        // Only these bones' rotations change.
        for (chain, entities, bones) in [
            (&right, &rig.ik.right, [ra[0], ra[2]].as_slice()),
            (&left, &rig.ik.left, la.as_slice()),
        ] {
            for &i in bones {
                if let Ok(mut t) = transforms.get_mut(entities[i]) {
                    t.rotation = chain.local[i].rotation;
                }
            }
        }
    }
}

/// Avatars that are gone from the world lose their rigs.
fn forget(sim: Res<Sim>, mut rigs: ResMut<Rigs>, avatars: Option<Res<Avatars>>) {
    if avatars.is_none() {
        return;
    }
    // Stage rigs (the locker's, the result and VS screens') have ids from `EntityId::MAX` down.
    let n = sim.world().avatars.len() as EntityId;
    rigs.0.retain(|&id, _| id < n || id > EntityId::MAX - 16);
}

pub struct CharacterPlugin;

impl Plugin for CharacterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rigs>()
            .init_resource::<Cues>()
            .add_observer(ready)
            .add_systems(
                Update,
                build
                    .run_if(resource_added::<Library>)
                    .run_if(not(resource_exists::<CharacterArt>)),
            )
            .add_systems(Update, (cues, forget).chain().in_set(SceneSet::Sync))
            .add_systems(Update, animate.in_set(SceneSet::Draw))
            .add_systems(
                PostUpdate,
                aim_ik
                    .run_if(resource_exists::<Library>)
                    .after(bevy::app::AnimationSystems)
                    // Effects on bones (Task 20) read the pose the IK leaves.
                    .before(crate::ability_art::follow)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_nodes_get_their_body_parts() {
        let p = |name: &str, parent: Option<BodyPart>| part(name, parent.map(|p| p as u32));
        assert_eq!(p("Hips", None), BodyPart::Body as u32);
        assert_eq!(p("Spine_03", Some(BodyPart::Body)), BodyPart::Body as u32);
        assert_eq!(p("Neck", Some(BodyPart::Body)), BodyPart::Head as u32);
        assert_eq!(p("Jaw", Some(BodyPart::Head)), BodyPart::Head as u32);
        assert_eq!(
            p("Clavicle_L", Some(BodyPart::Body)),
            BodyPart::LeftArm as u32
        );
        assert_eq!(
            p("Hand_R", Some(BodyPart::RightArm)),
            BodyPart::RightArm as u32
        );
        // Right-hand fingers carry no side in their names.
        assert_eq!(
            p("IndexFinger_01 1", Some(BodyPart::RightArm)),
            BodyPart::RightFingers as u32
        );
        assert_eq!(
            p("Thumb_L_02", Some(BodyPart::LeftFingers)),
            BodyPart::LeftFingers as u32
        );
        assert_eq!(
            p("defaultHandler", Some(BodyPart::RightArm)),
            BodyPart::RightArm as u32
        );
        assert_eq!(
            p("Toes_R", Some(BodyPart::RightLeg)),
            BodyPart::RightLeg as u32
        );
        assert_eq!(p("QUICK", None), OTHER);
        // UpperBody keeps head, arms and fingers: the legs' groups are masked out.
        let m = layer_mask(&[
            BodyPart::Head,
            BodyPart::LeftArm,
            BodyPart::RightArm,
            BodyPart::LeftFingers,
            BodyPart::RightFingers,
        ]);
        assert_ne!(m & 1 << BodyPart::LeftLeg as u32, 0);
        assert_eq!(m & 1 << BodyPart::RightArm as u32, 0);
        assert_eq!(m & 1 << OTHER, 0);
    }
}
