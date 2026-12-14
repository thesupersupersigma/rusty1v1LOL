//! `input_actions.ron`: the Rewired action table with default bindings (`docs/map/player.md` §5).
//!
//! Source: `ignored/re/player/rewired_actions.csv`, flattened by `tools/scripts/player_rewired.py`
//! from `Assets/GameObject/Input Manager.prefab` (`_userData`); ids match `RewiredConsts/Action.cs`.
use crate::error::ensure;
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputActionsFile {
    /// Source CSV row order (ascending `id`; ids have gaps).
    pub actions: Vec<InputAction>,
    /// Rewired's hardware definitions of the common gamepads (Task 20): their stick dead zone and the devices
    /// they match. The last one, without devices, is Rewired's definition for a gamepad it does not know.
    #[serde(default)]
    pub pads: Vec<PadDef>,
}

/// A Rewired `HardwareJoystickMap` (`EXP/Assets/MonoBehaviour/<file>.asset`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadDef {
    /// `controllerName`.
    pub name: String,
    /// `axisDeadZone` of the four stick axes (the same in every platform map that sets one).
    pub stick_dead_zone: f32,
    /// `matchingCriteria.productGUID`s as (USB vendor id, product id).
    pub ids: Vec<(u16, u16)>,
}

/// One Rewired `InputAction`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputAction {
    /// `_id` (= `RewiredConsts.Action.<name>`). csv `action_id`.
    pub id: i32,
    /// `_name`. csv `name`.
    pub name: String,
    /// `_descriptiveName`. csv `descriptive_name`.
    pub descriptive_name: String,
    /// `_type` (0 Axis, 1 Button). csv `type`.
    pub kind: ActionKind,
    /// Action category name (`actionCategories[_categoryId]._name`: `Default` or `UINavigation`). csv `action_category`.
    pub category: String,
    /// `_behaviorId` (index into Rewired `inputBehaviors`). csv `input_behavior_id`.
    pub behavior_id: i32,
    /// Default bindings. csv `keyboard(...)`..`touch(...)`.
    pub bindings: Bindings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionKind {
    Button,
    Axis,
}

/// Default bindings per device and controller-map category, as Task 01 wrote them
/// (`<element>[range=..]{pos|neg}`; touch entries are custom-controller element names).
/// Map categories: 0 Default (building/edit layout), 1 Shooting (combat layout),
/// 2 Navigation (UI). Keyboard and mouse only have a category-0 map holding everything.
/// Each list keeps the csv order of the ` | `-separated entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bindings {
    /// csv `keyboard(map cat 0)`.
    pub keyboard: Vec<String>,
    /// csv `mouse(map cat 0)`.
    pub mouse: Vec<String>,
    /// csv `gamepad(map cat 0)`.
    pub gamepad_default: Vec<String>,
    /// csv `gamepad(map cat 1)`.
    pub gamepad_shooting: Vec<String>,
    /// csv `gamepad(map cat 2)`.
    pub gamepad_navigation: Vec<String>,
    /// csv `touch(map cat 0)`.
    pub touch_default: Vec<String>,
    /// csv `touch(map cat 1)`.
    pub touch_shooting: Vec<String>,
}

impl InputActionsFile {
    /// Unique non-negative ids and names, non-empty names/category, no empty binding entries.
    pub fn validate(&self) -> Result<(), DataError> {
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for a in &self.actions {
            let at = || format!("input action {} {:?}", a.id, a.name);
            ensure(a.id >= 0 && ids.insert(a.id), || {
                format!("{}: negative or duplicate id", at())
            })?;
            ensure(!a.name.is_empty() && names.insert(a.name.as_str()), || {
                format!("{}: empty or duplicate name", at())
            })?;
            ensure(
                !a.descriptive_name.is_empty() && !a.category.is_empty(),
                || format!("{}: empty descriptive_name or category", at()),
            )?;
            ensure(a.behavior_id >= 0, || {
                format!("{}: negative behavior_id", at())
            })?;
            let b = &a.bindings;
            for list in [
                &b.keyboard,
                &b.mouse,
                &b.gamepad_default,
                &b.gamepad_shooting,
                &b.gamepad_navigation,
                &b.touch_default,
                &b.touch_shooting,
            ] {
                ensure(list.iter().all(|s| !s.trim().is_empty()), || {
                    format!("{}: empty binding entry", at())
                })?;
            }
        }
        Ok(())
    }
}
