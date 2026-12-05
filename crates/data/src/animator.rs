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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorFile {
    /// Controller name (`PlayerAnimator`).
    pub controller: String,
    /// `m_Values` order.
    pub parameters: Vec<AnimatorParameter>,
    /// `m_LayerArray` order: index = Unity layer index (`Animator.Play(name, layer)`).
    pub layers: Vec<AnimatorLayer>,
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
        }
        Ok(())
    }
}
