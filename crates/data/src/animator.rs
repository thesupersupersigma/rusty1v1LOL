//! `animator.ron`: the player's Animator layers with their body masks, parameters and state
//! names (`docs/port/character.md` §2, "Animator masks").
//!
//! Source: `ignored/re/character/avatar_masks.json`, dumped by `tools/scripts/extract_avatar_masks.py`
//! from the build's compiled `PlayerAnimator` (`resources.assets`). The masks are not in the
//! AssetRipper export (every layer there has `m_Mask: {fileID: 0}`); a build keeps them only as
//! bits, which `datagen` decodes into [`BodyPart`]s.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimatorFile {
    /// Controller name (`PlayerAnimator`).
    pub controller: String,
    /// `m_Values` order.
    pub parameters: Vec<AnimatorParameter>,
    /// `m_LayerArray` order: index = Unity layer index (`Animator.Play(name, layer)`).
    pub layers: Vec<AnimatorLayer>,
    /// Every clip the controller uses, as baked (`tools/scripts/extract_clip_speeds.py`).
    pub clips: Vec<ClipInfo>,
    /// `PlayerIK`'s serialized numbers (`PolyPlayer.prefab`).
    pub ik: PlayerIk,
    /// How each weapon model sits in the hand and what the IK aims with, one per prefab
    /// (`tools/scripts/extract_weapon_grips.py`).
    pub grips: Vec<WeaponGrip>,
}

impl AnimatorFile {
    /// The prefab whose model and grip a weapon of type `t` has; `None`: no model of its own.
    pub fn grip_prefab(t: crate::combat::WeaponType) -> Option<&'static str> {
        use crate::combat::WeaponType as W;
        Some(match t {
            W::Melee => "Pickaxe_0",
            W::Shotgun => "ShotgunPoly",
            W::AssaultRifle => "ARPoly",
            W::SniperRifle => "Sniper",
            W::Pistol => "9mmPistol",
            _ => return None,
        })
    }
}

/// `PlayerIK` (`DEC/PlayerIK.cs`) as set on `PolyPlayer.prefab`; every field has the C# name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerIk {
    /// `_aimPositionLerpSpeed`: how fast another player's aim point follows the received one (1/s).
    pub aim_position_lerp_speed: f32,
    /// `_maxAimAngle`: the arm only follows an aim point within this angle of the head's forward (degrees).
    pub max_aim_angle: f32,
    /// `_smoothArmIKRotation`: rate of the upper arm and hand turning towards the aim (1/s).
    pub smooth_arm_ik_rotation: f32,
    /// `_smoothArmAlignWeight`: rate of the alignment weight rising while aiming (1/s).
    pub smooth_arm_align_weight: f32,
    /// `_rotateWeaponByAnimationSpeed`: rate of the weapon model turning to the state's rotation (1/s).
    pub rotate_weapon_by_animation_speed: f32,
}

/// A weapon prefab's `WeaponModel` references (`_aimReference`, `_handIKTarget`) and where the model sits
/// in the hand. Transforms are relative to the prefab's root, in Bevy space (`coords`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponGrip {
    /// Prefab file name under `Assets/GameObject/` (`ARPoly`, `Pickaxe_0`).
    pub prefab: String,
    /// `_aimReference`: its forward is where the barrel points.
    pub aim_reference: Pose,
    /// `_handIKTarget`: where the support hand goes.
    pub hand_ik_target: Pose,
    /// The root's transform under the hand (`DefaultHandler`): the origin for a gun
    /// (`WeaponModel.AddToPlayerLoadout`), the `_handIKTarget`'s own for a melee weapon
    /// (`MeleeWeaponModel.AddToPlayerLoadout`).
    pub in_hand: Pose,
}

/// Position and rotation (x, y, z, w).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipInfo {
    /// Asset file name = animation name in `character.glb`.
    pub name: String,
    /// Seconds.
    pub length: f32,
    pub looping: bool,
    /// How fast the feet move over the ground when the clip plays at speed 1 (m/s, at the
    /// prefab's 0.95 scale): mean horizontal speed of a standing ankle. 0 = in place.
    pub ground_speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorParameter {
    pub name: String,
    /// Type and default value (`m_DefaultValues`).
    pub value: ParameterValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ParameterValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Trigger,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorLayer {
    pub name: String,
    pub blending: LayerBlending,
    /// `m_DefaultWeight`. Unity ignores it on layer 0, which always weighs 1 (the build stores 0).
    pub default_weight: f32,
    /// `m_IKPass`: the layer calls `OnAnimatorIK` (`DEC/PlayerIK.cs`).
    pub ik_pass: bool,
    /// Humanoid body parts the layer animates, in [`BodyPart`] order; all 13 = no mask.
    pub body_mask: Vec<BodyPart>,
    /// Transform paths the layer animates (`m_SkeletonMask`, weight > 0); empty = no transform mask.
    pub skeleton_mask: Vec<String>,
    /// State names of the layer's state machine, `m_StateConstantArray` order.
    pub states: Vec<String>,
    /// The state graph from `PlayerAnimator.controller` (`tools/scripts/extract_animator_graph.py`),
    /// sub-state machines flattened: states are named by path (`Airborne/Falling/Falling`).
    pub machine: StateMachine,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateMachine {
    /// Path of the state the layer starts in.
    pub default_state: String,
    /// Any State transitions, in the controller's order (checked before the current state's).
    pub any_state: Vec<Transition>,
    pub states: Vec<AnimatorState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorState {
    /// Sub-machine names and the state name, joined by `/`; unique in the layer.
    pub path: String,
    pub name: String,
    pub tag: String,
    /// `m_Speed`, times `speed_parameter` when there is one.
    pub speed: f32,
    pub speed_parameter: Option<String>,
    pub cycle_offset: f32,
    /// `None`: an empty state (it plays nothing; the layer below shows through).
    pub motion: Option<Motion>,
    /// In the controller's order; the first whose conditions hold wins.
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Motion {
    /// The clip's asset file name, which is also its animation name in `character.glb`.
    Clip(String),
    BlendTree(BlendTree),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendTree {
    pub blend_type: BlendType,
    pub parameter: String,
    /// Empty for 1D trees.
    pub parameter_y: String,
    pub children: Vec<BlendChild>,
}

/// `BlendTreeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendType {
    Simple1D,
    SimpleDirectional2D,
    FreeformDirectional2D,
    FreeformCartesian2D,
    Direct,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendChild {
    pub motion: Motion,
    /// 1D position.
    pub threshold: f32,
    /// 2D position.
    pub position: [f32; 2],
    /// Playback speed; negative plays backwards.
    pub time_scale: f32,
    pub cycle_offset: f32,
    pub mirror: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    /// All must hold (and `exit_time`, if any, must have passed).
    pub conditions: Vec<Condition>,
    /// Where it leads: the first candidate whose own conditions hold (entry and exit transitions of
    /// sub-machines, flattened); the last one has none.
    pub to: Vec<Target>,
    /// Seconds if `fixed_duration`, else a fraction of the source state's length.
    pub duration: f32,
    pub fixed_duration: bool,
    /// Normalised start time in the destination state.
    pub offset: f32,
    /// Normalised time of the source state after which the transition may fire.
    pub exit_time: Option<f32>,
    pub can_transition_to_self: bool,
    /// `TransitionInterruptionSource`: 0 none, 1 source, 2 destination, 3 source then
    /// destination, 4 destination then source.
    pub interruption_source: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub conditions: Vec<Condition>,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub parameter: String,
    pub mode: ConditionMode,
    pub threshold: f32,
}

/// `AnimatorConditionMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionMode {
    If,
    IfNot,
    Greater,
    Less,
    Equals,
    NotEqual,
}

impl StateMachine {
    pub fn state(&self, path: &str) -> Option<&AnimatorState> {
        self.states.iter().find(|s| s.path == path)
    }
}

impl Motion {
    /// Every clip under this motion, depth first.
    pub fn clips(&self) -> Vec<&str> {
        match self {
            Motion::Clip(c) => vec![c.as_str()],
            Motion::BlendTree(t) => t.children.iter().flat_map(|c| c.motion.clips()).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerBlending {
    Override,
    Additive,
}

/// Unity's `AvatarMaskBodyPart`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BodyPart {
    Root,
    Body,
    Head,
    LeftLeg,
    RightLeg,
    LeftArm,
    RightArm,
    LeftFingers,
    RightFingers,
    LeftFootIK,
    RightFootIK,
    LeftHandIK,
    RightHandIK,
}

impl BodyPart {
    pub const ALL: [BodyPart; 13] = [
        BodyPart::Root,
        BodyPart::Body,
        BodyPart::Head,
        BodyPart::LeftLeg,
        BodyPart::RightLeg,
        BodyPart::LeftArm,
        BodyPart::RightArm,
        BodyPart::LeftFingers,
        BodyPart::RightFingers,
        BodyPart::LeftFootIK,
        BodyPart::RightFootIK,
        BodyPart::LeftHandIK,
        BodyPart::RightHandIK,
    ];
}

impl AnimatorFile {
    pub fn layer(&self, name: &str) -> Option<&AnimatorLayer> {
        self.layers.iter().find(|l| l.name == name)
    }

    pub fn clip(&self, name: &str) -> Option<&ClipInfo> {
        self.clips.iter().find(|c| c.name == name)
    }

    /// Unique non-empty names, weights in 0..=1, layer 0 overrides, masks sorted without repeats.
    pub fn validate(&self) -> Result<(), DataError> {
        ensure(!self.controller.is_empty(), || {
            "animator: empty controller".into()
        })?;
        let mut names = HashSet::new();
        for p in &self.parameters {
            ensure(!p.name.is_empty() && names.insert(&p.name), || {
                format!("animator parameter {:?}: empty or duplicate name", p.name)
            })?;
            if let ParameterValue::Float(v) = p.value {
                ensure_finite(v, || format!("animator parameter {:?} default", p.name))?;
            }
        }
        ensure(!self.layers.is_empty(), || "animator: no layers".into())?;
        for c in &self.clips {
            ensure(c.length > 0.0 && c.ground_speed >= 0.0, || {
                format!("animator clip {:?}: length or speed", c.name)
            })?;
        }
        let ik = &self.ik;
        for (what, v) in [
            ("aim_position_lerp_speed", ik.aim_position_lerp_speed),
            ("max_aim_angle", ik.max_aim_angle),
            ("smooth_arm_ik_rotation", ik.smooth_arm_ik_rotation),
            ("smooth_arm_align_weight", ik.smooth_arm_align_weight),
            (
                "rotate_weapon_by_animation_speed",
                ik.rotate_weapon_by_animation_speed,
            ),
        ] {
            ensure_finite(v, || format!("animator ik.{what}"))?;
            ensure(v > 0.0, || format!("animator ik.{what} is not positive"))?;
        }
        let mut prefabs = HashSet::new();
        for g in &self.grips {
            ensure(prefabs.insert(&g.prefab), || {
                format!("animator grip {:?}: duplicate prefab", g.prefab)
            })?;
            for p in [&g.aim_reference, &g.hand_ik_target, &g.in_hand] {
                let q = p.rotation.map(f64::from);
                let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
                ensure(
                    p.position.iter().chain(&p.rotation).all(|v| v.is_finite())
                        && (norm - 1.0).abs() < 1e-3,
                    || {
                        format!(
                            "animator grip {:?}: a pose is not finite or not a rotation",
                            g.prefab
                        )
                    },
                )?;
            }
        }
        ensure(self.layers[0].blending == LayerBlending::Override, || {
            "animator: layer 0 must be Override".into()
        })?;
        let mut names = HashSet::new();
        for l in &self.layers {
            let at = || format!("animator layer {:?}", l.name);
            ensure(!l.name.is_empty() && names.insert(&l.name), || {
                format!("{}: empty or duplicate name", at())
            })?;
            ensure((0.0..=1.0).contains(&l.default_weight), || {
                format!("{}: default_weight {} not in 0..=1", at(), l.default_weight)
            })?;
            ensure(l.body_mask.windows(2).all(|w| w[0] < w[1]), || {
                format!("{}: body_mask not in BodyPart order or repeated", at())
            })?;
            ensure(!l.states.is_empty(), || format!("{}: no states", at()))?;
            self.validate_machine(&l.machine)
                .map_err(|e| DataError::Invalid(format!("{}: {e}", at())))?;
        }
        Ok(())
    }

    /// Paths unique, every target and the default state exist, every parameter is declared.
    fn validate_machine(&self, m: &StateMachine) -> Result<(), String> {
        let mut paths = HashSet::new();
        for s in &m.states {
            if !paths.insert(s.path.as_str()) {
                return Err(format!("state {:?} twice", s.path));
            }
        }
        if !paths.contains(m.default_state.as_str()) {
            return Err(format!("default state {:?} missing", m.default_state));
        }
        let param = |n: &str| {
            self.parameters
                .iter()
                .any(|p| p.name == n)
                .then_some(())
                .ok_or_else(|| format!("unknown parameter {n:?}"))
        };
        let transitions = m
            .any_state
            .iter()
            .chain(m.states.iter().flat_map(|s| &s.transitions));
        for t in transitions {
            if t.to.last().is_none_or(|l| !l.conditions.is_empty()) {
                return Err("a transition without an unconditional last target".into());
            }
            for c in t
                .conditions
                .iter()
                .chain(t.to.iter().flat_map(|x| &x.conditions))
            {
                param(&c.parameter)?;
            }
            for x in &t.to {
                if !paths.contains(x.state.as_str()) {
                    return Err(format!("target {:?} missing", x.state));
                }
            }
            if !(t.duration.is_finite() && t.duration >= 0.0) {
                return Err(format!("duration {}", t.duration));
            }
        }
        for s in &m.states {
            for c in s.motion.iter().flat_map(Motion::clips) {
                if !self.clips.iter().any(|x| x.name == c) {
                    return Err(format!("state {:?}: clip {c:?} not in `clips`", s.path));
                }
            }
            if let Some(p) = &s.speed_parameter {
                param(p)?;
            }
            let mut trees = Vec::new();
            if let Some(Motion::BlendTree(t)) = &s.motion {
                trees.push(t);
            }
            while let Some(t) = trees.pop() {
                param(&t.parameter)?;
                if !t.parameter_y.is_empty() {
                    param(&t.parameter_y)?;
                }
                for c in &t.children {
                    if let Motion::BlendTree(t) = &c.motion {
                        trees.push(t);
                    }
                }
            }
        }
        Ok(())
    }
}
