//! `ui.ron`: the original's menu, HUD and result-screen layouts (`docs/port/ui.md`), converted from the
//! uGUI scene trees by `datagen` (source: `ignored/re/ui/<scene>.nodes.jsonl`, written by
//! `tools/scripts/ui_tree.py`). Only ids and layout numbers: the sprites, fonts and texts are art and stay
//! in `ignored/assets/ui/` (a text is named by its string-table entry or by the node it sits on).
//!
//! Units are the Canvas scaler's reference pixels (1920 × 1080); y points up, as in Unity.
use crate::error::{ensure, ensure_finite};
use crate::DataError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiFile {
    /// `CanvasScaler.m_ReferenceResolution` (every converted canvas uses the same one).
    pub reference: [f32; 2],
    /// `CanvasScaler.m_ScreenMatchMode`: 0 match width or height, 1 expand, 2 shrink.
    pub match_mode: u8,
    /// `m_MatchWidthOrHeight` (only for mode 0).
    pub match_width_or_height: f32,
    pub screens: Vec<UiScreen>,
    /// Every sprite a converted node or a mode card draws.
    pub sprites: Vec<UiSprite>,
    /// The mode cards of the mode select screen (`ModesMenuSettings`: `_modeUis`, then
    /// `_offlineModeUis`); their names are texts (`ignored/assets/ui/texts_en.ron`, `modes`).
    #[serde(default)]
    pub modes: Vec<UiMode>,
    /// `AbilityUXData.Icon` by ability id (`Scripts/Gameplay/AbilitiesSystem/Data/*/* UX.asset`): the ability's
    /// picture on the champion screens, the HUD's ability slot and the kill feed (Task 16).
    #[serde(default)]
    pub ability_icons: std::collections::BTreeMap<String, String>,
}

/// A `ModeUI`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiMode {
    pub mode: String,
    pub sprite: Option<String>,
    /// `ModeUILayoutType`: 0 small, 1 medium, 2 large card.
    pub layout: u8,
    /// Listed in `_offlineModeUis` (the Practice tab).
    pub offline: bool,
}

/// One converted subtree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiScreen {
    /// The name the client asks for (e.g. `lobby`, `result_1v1`).
    pub name: String,
    /// `<scene>#<fileID>` of the root GameObject.
    pub source: String,
    pub root: UiNode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiNode {
    pub name: String,
    /// The GameObject's fileID in its scene: also the key of its static text, if any.
    pub id: i64,
    pub active: bool,
    pub rect: UiRect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<UiImage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<UiText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<UiLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<UiFit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<UiElement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<UiButton>,
    /// `Mask` / `RectMask2D`: children are clipped to this rect.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,
    /// `ScrollRect`: the content scrolls (horizontal, vertical).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<[bool; 2]>,
    /// `TMP_InputField`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub input: bool,
    /// `AspectRatioFitter`: (mode, width / height). Mode 4 = envelope parent, 3 = fit in parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<(u8, f32)>,
    /// A `Canvas` with its own sorting (`m_OverrideSorting`, or a scene's root canvas): its sorting order;
    /// a screen-space-camera root canvas (drawn behind the overlay canvases) is -1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<i32>,
    /// The game's own MonoBehaviours on the node (short class names), for the code that binds to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UiNode>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A RectTransform.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiRect {
    pub anchor_min: [f32; 2],
    pub anchor_max: [f32; 2],
    /// `m_AnchoredPosition`.
    pub pos: [f32; 2],
    /// `m_SizeDelta`.
    pub size: [f32; 2],
    pub pivot: [f32; 2],
    pub scale: [f32; 2],
    /// Rotation about the screen normal, degrees counter-clockwise.
    pub rotation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageKind {
    Simple,
    Sliced,
    Tiled,
    Filled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiImage {
    /// A name of [`UiFile::sprites`]; `None` draws a plain rectangle of `color`.
    pub sprite: Option<String>,
    /// Linear-space RGBA as Unity stores it (sRGB values).
    pub color: [f32; 4],
    pub kind: ImageKind,
    pub preserve_aspect: bool,
    /// `m_PixelsPerUnitMultiplier` (scales the 9-slice borders down).
    pub pixels_per_unit: f32,
    /// `RawImage` (a texture or a render texture, not a sprite).
    #[serde(default, skip_serializing_if = "is_false")]
    pub raw: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSprite {
    /// The sprite asset's file name without `.asset` (unique in `EXP/Sprite/`).
    pub name: String,
    /// Size in texels.
    pub size: [f32; 2],
    /// `m_Border`: left, bottom, right, top texels.
    pub border: [f32; 4],
    /// `m_PixelsToUnits`.
    pub pixels_per_unit: f32,
}

/// A localized string: Unity Localization table collection GUID and key id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextKey {
    pub table: String,
    pub key: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiText {
    /// Its string-table entry; without one, the text is the node's static text (`id`).
    pub key: Option<TextKey>,
    /// The TMP font asset's name (`Blinker-Bold SDF`).
    pub font: String,
    pub size: f32,
    /// Auto-size range (min, max), if enabled.
    pub auto_size: Option<[f32; 2]>,
    pub color: [f32; 4],
    /// `m_HorizontalAlignment` (1 left, 2 center, 4 right, 8 justified) and
    /// `m_VerticalAlignment` (256 top, 512 middle, 1024 bottom, 2048 baseline...).
    pub align: [u16; 2],
    /// `m_fontStyle` bits (1 bold, 2 italic, 4 underline, 8 lower case, 16 upper case...).
    pub style: u16,
    pub wrap: bool,
    /// The TMP material's underlay, a hard shadow (`_UnderlayColor`, `_UnderlayOffsetX/Y`): offset in
    /// canvas units (+y down) at this size, colour sRGB. `None` without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<([f32; 2], [f32; 4])>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutKind {
    Horizontal,
    Vertical,
    Grid,
}

/// A layout group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiLayout {
    pub kind: LayoutKind,
    /// Spacing (x, y); the horizontal and vertical groups use the one on their axis.
    pub spacing: [f32; 2],
    /// left, right, top, bottom.
    pub padding: [f32; 4],
    /// `m_ChildAlignment`: 0 upper left .. 8 lower right, row by row.
    pub align: u8,
    /// Child force expand (width, height), child control size (width, height).
    pub expand: [bool; 2],
    pub control: [bool; 2],
    /// Grid: cell size and the fixed column / row count (0 = flexible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint: Option<(u8, u32)>,
    /// `BidirHorizontalLayoutGroup` / reverse arrangement.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
}

/// A `ContentSizeFitter`: 0 unconstrained, 1 min size, 2 preferred size (horizontal, vertical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiFit(pub u8, pub u8);

/// A `LayoutElement` (-1 = not set).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiElement {
    pub ignore: bool,
    pub min: [f32; 2],
    pub preferred: [f32; 2],
    pub flexible: [f32; 2],
}

/// A `Button` with the look of its `ButtonBehaviourOnAction`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiButton {
    /// Tint of the button image while hovered.
    pub hover: Option<[f32; 4]>,
    /// Scale while pressed.
    pub press_scale: Option<f32>,
    /// Tint of the button image when not interactable.
    pub disabled: Option<[f32; 4]>,
}

impl UiFile {
    pub fn screen(&self, name: &str) -> Option<&UiScreen> {
        self.screens.iter().find(|s| s.name == name)
    }

    pub fn sprite(&self, name: &str) -> Option<&UiSprite> {
        self.sprites.iter().find(|s| s.name == name)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        ensure(self.reference.iter().all(|v| *v > 0.0), || {
            "ui: reference resolution must be positive".into()
        })?;
        let sprites: HashSet<&str> = self.sprites.iter().map(|s| s.name.as_str()).collect();
        ensure(sprites.len() == self.sprites.len(), || {
            "ui: duplicate sprite names".into()
        })?;
        let mut names = HashSet::new();
        for s in &self.screens {
            ensure(names.insert(s.name.as_str()), || {
                format!("ui: screen {:?} twice", s.name)
            })?;
            let mut stack = vec![&s.root];
            while let Some(n) = stack.pop() {
                let at = || format!("ui: screen {:?} node {:?} #{}", s.name, n.name, n.id);
                let r = &n.rect;
                for v in r
                    .anchor_min
                    .iter()
                    .chain(&r.anchor_max)
                    .chain(&r.pos)
                    .chain(&r.size)
                {
                    ensure_finite(*v, at)?;
                }
                if let Some(sp) = n.image.as_ref().and_then(|i| i.sprite.as_deref()) {
                    ensure(sprites.contains(sp), || {
                        format!("{}: no sprite {sp:?}", at())
                    })?;
                }
                stack.extend(&n.children);
            }
        }
        for m in &self.modes {
            if let Some(sp) = &m.sprite {
                ensure(sprites.contains(sp.as_str()), || {
                    format!("ui: mode {:?}: no sprite {sp:?}", m.mode)
                })?;
            }
        }
        Ok(())
    }
}

impl UiNode {
    /// The first node below (or at) this one named `name`, depth first.
    pub fn find(&self, name: &str) -> Option<&UiNode> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }

    /// The node at `path` (child names joined by `/`), relative to this one.
    pub fn at(&self, path: &str) -> Option<&UiNode> {
        path.split('/')
            .try_fold(self, |n, part| n.children.iter().find(|c| c.name == part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, children: Vec<UiNode>) -> UiNode {
        UiNode {
            name: name.into(),
            id: 1,
            active: true,
            rect: UiRect {
                anchor_min: [0.0; 2],
                anchor_max: [1.0; 2],
                pos: [0.0; 2],
                size: [0.0; 2],
                pivot: [0.5; 2],
                scale: [1.0; 2],
                rotation: 0.0,
            },
            image: None,
            text: None,
            layout: None,
            fit: None,
            element: None,
            button: None,
            clip: false,
            scroll: None,
            input: false,
            aspect: None,
            sort: None,
            scripts: vec![],
            children,
        }
    }

    #[test]
    fn nodes_are_found_by_name_and_path() {
        let root = node(
            "A",
            vec![node("B", vec![node("C", vec![])]), node("C", vec![])],
        );
        assert_eq!(root.at("B/C").map(|n| n.name.as_str()), Some("C"));
        assert!(root.at("B/X").is_none());
        assert_eq!(root.find("C").map(|n| n.children.len()), Some(0));
    }

    #[test]
    fn the_converted_file_loads_and_writes_back_the_same() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original/ui.ron");
        let text = std::fs::read_to_string(&path).unwrap();
        let f: UiFile = crate::io::from_ron(&text, &path).unwrap();
        f.validate().unwrap();
        assert_eq!(f.reference, [1920.0, 1080.0]);
        assert_eq!(f.match_mode, 1, "Expand");
        let ok = f
            .screen("enter_name")
            .unwrap()
            .root
            .at("Ok (Button)/Text (TMP)")
            .unwrap();
        assert!(
            ok.text.as_ref().unwrap().key.is_some(),
            "a localized text keeps its key"
        );
        assert_eq!(crate::io::to_ron_compact(&f).unwrap(), text);
    }

    #[test]
    fn a_missing_sprite_is_an_error() {
        let mut root = node("A", vec![]);
        root.image = Some(UiImage {
            sprite: Some("nope".into()),
            color: [1.0; 4],
            kind: ImageKind::Simple,
            preserve_aspect: false,
            pixels_per_unit: 1.0,
            raw: false,
        });
        let f = UiFile {
            reference: [1920.0, 1080.0],
            match_mode: 1,
            match_width_or_height: 1.0,
            screens: vec![UiScreen {
                name: "s".into(),
                source: "x#1".into(),
                root,
            }],
            sprites: vec![],
            modes: vec![],
            ability_icons: Default::default(),
        };
        assert!(f.validate().is_err());
    }
}
