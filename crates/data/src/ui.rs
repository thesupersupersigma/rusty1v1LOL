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
    /// UI animation clips (Task 18): Unity `AnimationClip`s that move, fade and show the converted nodes (the loot
    /// box opening, the roulette's spin).
    #[serde(default)]
    pub clips: Vec<UiClip>,
    /// The HUD's crosshairs (Task 20): each `CrosshairController` under `CrosshairContainer` #3758.
    #[serde(default)]
    pub crosshairs: Vec<UiCrosshair>,
    /// Controller glyphs (Task 20): `GlyphsSettings.asset`'s `ControllerButtonsType.Default` entries, the Rewired
    /// element name (`A`, `Left Shoulder`, `Cross`, ...; the fallback names `Button 1`..`4` too) to its sprite.
    #[serde(default)]
    pub glyphs: std::collections::BTreeMap<String, String>,
}

/// A `CrosshairController`'s serialized numbers (`DEC/CrosshairController.cs`): what is added to the crosshair's
/// `sizeDelta` (both axes) each frame while it spreads, and its limits. Its resting size is its node's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiCrosshair {
    /// The crosshair object's name under `CrosshairContainer`.
    pub node: String,
    /// `_slowSpreadPower`, `_fastSpreadPower`.
    pub slow: f32,
    pub fast: f32,
    /// `_slowSpreadDecreasePower`, `_fastSpreadDecreasePower` (negative).
    pub slow_in: f32,
    pub fast_in: f32,
    /// `_maxSpread`, `_minSpread`.
    pub max: f32,
    pub min: f32,
    /// `_isStatic`: stays as the scene has it.
    pub fixed: bool,
}

/// An `AnimationClip` of the UI: curves on the nodes under the animated object, sampled as Unity does (cubic Hermite
/// between keys; an infinite slope holds the key's value until the next).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiClip {
    /// The clip's file name.
    pub name: String,
    /// `m_StopTime`, seconds; `m_LoopTime`.
    pub length: f32,
    pub looping: bool,
    pub curves: Vec<UiCurve>,
    /// `m_Events`: (time, function name).
    pub events: Vec<(f32, String)>,
    /// `m_PPtrCurves` that swap an `Image`'s sprite (Task 20: the win transition's sparks, the chains' flash):
    /// (path, keys of (time, sprite name)); each sprite shows from its key until the next.
    #[serde(default)]
    pub sprites: Vec<(String, Vec<(f32, String)>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiCurve {
    /// From the animated object, `/`-separated names; empty: the object itself.
    pub path: String,
    /// The property: `rot.x` … `rot.w` (a local rotation quaternion's components), `pos.x`, `pos.y`
    /// (`m_LocalPosition`), `scale.x`, `scale.y`, or the float curve's attribute (`m_AnchoredPosition.x`,
    /// `m_SizeDelta.y`, `m_Color.a`, `m_fontColor.a`, `m_Alpha`, `m_IsActive`, ...), `euler.z` (degrees).
    pub prop: String,
    /// Keys: (time, value, in slope, out slope).
    pub keys: Vec<[f32; 4]>,
}

impl UiClip {
    /// The clip's value of `curve` at `t` seconds (clamped to the keys, as `m_PreInfinity` / `m_PostInfinity` 2).
    pub fn sample(curve: &UiCurve, t: f32) -> f32 {
        let k = &curve.keys;
        let Some(first) = k.first() else { return 0.0 };
        if t <= first[0] {
            return first[1];
        }
        let i = k.partition_point(|key| key[0] <= t);
        if i >= k.len() {
            return k[k.len() - 1][1];
        }
        let (a, b) = (k[i - 1], k[i]);
        let dt = b[0] - a[0];
        if !a[3].is_finite() || !b[2].is_finite() || dt <= 0.0 {
            return a[1];
        }
        let s = (t - a[0]) / dt;
        let (s2, s3) = (s * s, s * s * s);
        (2.0 * s3 - 3.0 * s2 + 1.0) * a[1]
            + (s3 - 2.0 * s2 + s) * a[3] * dt
            + (-2.0 * s3 + 3.0 * s2) * b[1]
            + (s3 - s2) * b[2] * dt
    }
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
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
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
            clips: vec![],
            crosshairs: vec![],
            glyphs: Default::default(),
        };
        assert!(f.validate().is_err());
    }

    #[test]
    fn a_clip_samples_like_unity() {
        // Two keys 0 → 10 over 2 s with flat slopes: smoothstep, so 1 s (s = 0.5) gives 5 and 0.5 s
        // (s = 0.25) gives 10 * (3 * 0.0625 - 2 * 0.015625) = 1.5625; before and after, the end keys.
        let c = UiCurve {
            path: String::new(),
            prop: "m_Color.a".into(),
            keys: vec![[0.0, 0.0, 0.0, 0.0], [2.0, 10.0, 0.0, 0.0]],
        };
        assert_eq!(UiClip::sample(&c, 1.0), 5.0);
        assert!((UiClip::sample(&c, 0.5) - 1.5625).abs() < 1e-5);
        assert_eq!(
            (UiClip::sample(&c, -1.0), UiClip::sample(&c, 3.0)),
            (0.0, 10.0)
        );
        // Linear slopes (5 per second) give a straight line: 0.5 s → 2.5.
        let lin = UiCurve {
            keys: vec![[0.0, 0.0, 5.0, 5.0], [2.0, 10.0, 5.0, 5.0]],
            ..c.clone()
        };
        assert!((UiClip::sample(&lin, 0.5) - 2.5).abs() < 1e-5);
        // An infinite slope steps: the first key's value until the second's time.
        let step = UiCurve {
            keys: vec![
                [0.0, 0.0, f32::INFINITY, f32::INFINITY],
                [1.0, 1.0, f32::INFINITY, 0.0],
            ],
            ..c
        };
        assert_eq!(
            (UiClip::sample(&step, 0.99), UiClip::sample(&step, 1.0)),
            (0.0, 1.0)
        );
    }
}
