//! The Settings screen (`docs/port/ui.md` §6): the PC page of the original (`OverlayCanvas/Settings/
//! SettingsScreen/SettingsWeb` #114, `DEC/SettingsPanel.cs`) bound to `Profile::settings` and applied
//! live: the mouse look reads them (`input.rs`), edit mode (`edit.rs`), the key bindings rebuild the
//! `Keymap`, the game-sound volume is the master volume. Scene ids are `RE/ui/MainMenu.tree.txt`'s.
//!
//! Tabs (`BottomTabs` #104670, `BottomTabsHelper`): General = `ContentGame` #440, Keyboard =
//! `ContentWeb` #267 (the key bindings and the mouse settings), Controller = `ContentController` #271
//! (`pad.rs`: its Bindings and Settings pages, `ControllerSettings`).
use bevy::audio::{GlobalVolume, Volume};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::{RelativeCursorPosition, UiTransform, Val2};
use rusty1v1_data::input::InputActionsFile;
use rusty1v1_data::ui::UiRect as Rect;
use std::collections::{BTreeMap, HashMap};

use crate::boot::{Game, MatchSetup};
use crate::input::{element, elements, pole, Binding, Keymap};
use crate::menu::{set_display, set_text, Screens};
use crate::profile::{Profile, Settings};
use crate::ui::{shown, Clickable, Clicked, Disabled, Label, TextField, Tree, Ui};

const GAME: &str = "Content/ContentGame[FirstActivated]";
const WEB: &str = "Content/ContentWeb[ShouldBeDisabled]";
const TABS: &str = "Content/BottomTabs";
const CTRL: &str = "Content/ContentController[ShouldBeDisabled]";

/// `SettingsToggle`s of the PC page and what they set (`SettingsPanel._web*Toggle`, `SettingsPanel.cs:
/// 60-109`; the scene object of each from the panel's fields): #89001, #126981, #19148, #19147,
/// #19195, #19131, #57660.
type Flag = fn(&mut Settings) -> &mut bool;
const TOGGLES: [(&str, Flag); 11] = [
    ("ShowFPS (Web)", |s| &mut s.show_fps),
    ("StreamerMode (Web)", |s| &mut s.streamer_mode),
    ("EditOnRelease (Web)", |s| &mut s.edit_on_release),
    ("ScrollWheelReset (Web)", |s| &mut s.scroll_wheel_reset),
    ("InvertY", |s| &mut s.invert_y),
    ("AutoOpenDoors (Web)", |s| &mut s.auto_open_doors),
    ("ResetEditOnRelease (Web)", |s| {
        &mut s.reset_edit_without_confirm
    }),
    // `ControllerSettings._web*` (#86197, #25740, #19187, #133469).
    ("WebControllerLookAcceleration", |s| {
        &mut s.pad.look_acceleration
    }),
    ("WebControllerAutoAim", |s| &mut s.pad.auto_aim),
    ("WebControllerEditOnRelease", |s| &mut s.pad.edit_on_release),
    ("WebControllerResetEditChoice", |s| {
        &mut s.pad.reset_edit_without_confirm
    }),
];

/// `SettingsInputPercents` fields: sensitivity X #67, Y #74528, targeting (`ZoomedInMultiplier`)
/// #74558, sniper #74559.
type Number = fn(&mut Settings) -> &mut f32;
const PERCENTS: [(&str, Number); 6] = [
    ("SensitivityX", |s| &mut s.sensitivity[0]),
    ("SensitivityY", |s| &mut s.sensitivity[1]),
    ("ZoomSensetivity (Web)", |s| &mut s.aim),
    ("SniperSensetivity (Web)", |s| &mut s.sniper_aim),
    // The controller's (#74531, #74552).
    ("WebControllerSensitivity", |s| &mut s.pad.sensitivity),
    ("WebControllerAimSensitivity", |s| &mut s.pad.aim),
];

/// `SettingsInputFloat`s of the controller (#74557, #74545, #74546): the value with one decimal
/// (`ToString("f1")`), what is typed taken as it is (`float.TryParse`, `SettingsInputFloat.cs:49-55`).
const FLOATS: [(&str, Number); 3] = [
    ("WebControllerBuildMultiplier", |s| &mut s.pad.build),
    ("WebControllerEditMultiplier", |s| &mut s.pad.edit),
    ("WebControllerYAxisMultiplier", |s| &mut s.pad.y_axis),
];

/// The controller's `ActionDisplay`s (`ControllerKeys/Categories`, scene order: Shooting #87715 then
/// Building #97938, both `RebindManager`s with `allowConflicts`): map category, Rewired action, pole.
/// #127272 shoot, #15587 aim, #39707 reload, #104852 previous / #32672 next item, #24840 throw, #94445
/// ability, #14882 switch mode, #134016 edit, #900 reset edit, #33138 pickaxe, #122664 interact, #19277
/// jump, #95438 emote, #6137 crouch; #57920 ramp, #71248 roof, #14396 wall, #123523 floor, #31139 rotate,
/// #42161 ability, #63494 switch mode, #102303 edit, #37311 reset edit, #3103 pickaxe, #119545 interact,
/// #52909 jump, #35723 emote.
const PAD_KEYS: [(u8, i32, bool); 28] = [
    (1, 18, false),
    (1, 19, false),
    (1, 20, false),
    (1, 11, true),
    (1, 11, false),
    (1, 48, false),
    (1, 52, false),
    (1, 25, false),
    (1, 7, false),
    (1, 8, false),
    (1, 1, false),
    (1, 9, false),
    (1, 0, false),
    (1, 32, false),
    (1, 26, false),
    (0, 4, false),
    (0, 5, false),
    (0, 2, false),
    (0, 3, false),
    (0, 10, false),
    (0, 52, false),
    (0, 25, false),
    (0, 7, false),
    (0, 8, false),
    (0, 1, false),
    (0, 9, false),
    (0, 0, false),
    (0, 32, false),
];

/// `SettingsSlider`s under `Game/Sound`: game SFX #53007, music #81375 (0 to 1).
const SLIDERS: [(&str, Number); 2] = [
    ("Sound/Shortcut/volume-slider (web)", |s| &mut s.sfx_volume),
    ("Sound/Shortcut (1)/volume-slider (web)", |s| {
        &mut s.music_volume
    }),
];

/// The `ActionKey`s of `ContentWeb/Keys` #296 in scene order: their `ActionDisplay.ActionInfo` (Rewired
/// action id, negative pole). #203 #43533 #102571 #49497 (move), #79639... (slots), #101696... (build),
/// #36199 jump, #18178 crouch, #75869 interact, #22576 reload, #123045 aim, #50162 rotate, #18997 free
/// cursor, #72053 emote wheel, #46082 edit, #121633 reset edit, #52536 #85830 the wheel (mouse map).
const KEYS: [(i32, bool); 27] = [
    (15, false),
    (14, true),
    (15, true),
    (14, false),
    (1, false),
    (21, false),
    (22, false),
    (27, false),
    (34, false),
    (35, false),
    (52, false),
    (2, false),
    (3, false),
    (4, false),
    (5, false),
    (0, false),
    (26, false),
    (9, false),
    (20, false),
    (19, false),
    (10, false),
    (33, false),
    (32, false),
    (7, false),
    (8, false),
    (11, false),
    (11, true),
];

/// `SettingsPanel.FpsArray` (`SettingsPanel.cs:57`).
const FPS: [u32; 5] = [30, 60, 120, 144, 300];
/// The dropdown's `Label` #12805: its box in #48727 (158.7 - 59.5 by 51.5 - 11.2) and auto-size range.
const FPS_LABEL: (Vec2, [f32; 2]) = (Vec2::new(99.2, 40.3), [23.0, 30.0]);
/// "Settings mobile" table entries: Low, Medium, High (`QualitySettings._low/_medium/_highQualityString`
/// on #61814) and "Unlimited", the last FPS option (inferred: `LocalizedDropDown` localizes it).
const TABLE: &str = "Settings mobile";
const QUALITY: [u64; 3] = [7305506945396736, 7305591355764736, 7305619130445824];
const UNLIMITED: u64 = 9522236589502464;
/// `PaintIsOnToggle._onColor` of the quality bars #36296 #4979 #13805.
const BAR_ON: Color = Color::srgb(0.5518868, 0.9783804, 1.0);

/// B5 (our addition, not in the original): the game server, typed on the General page in the place of
/// the original's region dropdown (`Region` #42197), in a copy of the sensitivity field's look.
const SERVER_TREE: &str = "settings_server";
const SERVER_LABEL: &str = "Server:";

/// `RebindManager` on #267: Escape (`protectedKeyboardKeys` 27) and the left mouse button
/// (`protectedKeys`) cannot be bound; the right button and the wheel may serve several actions
/// (`allowedMultipleKeys`); listening stops after 3 s (`InputMapper.options.timeout`,
/// `RebindManager.cs:70`).
const PROTECTED: [Binding; 2] = [
    Binding::Key(KeyCode::Escape),
    Binding::Mouse(MouseButton::Left),
];
const MULTIPLE: [&str; 2] = ["RightButton", "Wheel"];
const LISTEN_SECONDS: f32 = 3.0;

/// A binding is waiting for its key or button (`RebindManager.IsRebinding`): the gamepad's Back does not close
/// the settings then (`ui/padnav.rs`).
#[derive(Resource, Default)]
pub struct Rebinding(pub bool);

fn rebinding(page: Res<Page>, mut r: ResMut<Rebinding>) {
    if r.0 != page.listening.is_some() {
        r.0 = page.listening.is_some();
    }
}

#[derive(Resource, Default)]
struct Page {
    /// The settings tree this was set up for.
    root: Option<Entity>,
    /// `BottomTabsHelper._currTab`: General (0) first (`BottomTabsHelper.cs:12`), Keyboard 1,
    /// Controller 2.
    tab: u8,
    /// The Controller tab's `TopTabs`: Bindings (`ControllerKeys`) first, else Settings (`Column2`).
    pad_settings: bool,
    /// Listening for a key for this `KEYS` entry (or, `pad`, `PAD_KEYS`), seconds left.
    listening: Option<(usize, f32)>,
    pad_listening: bool,
    /// The volume slider being dragged (`SLIDERS` index).
    dragging: Option<usize>,
    /// Each field's focus last frame and the text it was given.
    fields: HashMap<Entity, (bool, String)>,
    /// The `ActionKey`s and their key texts, in `KEYS` order.
    keys: Vec<(Entity, Entity)>,
    /// The controller's `ActionDisplay`s and their key texts, in `PAD_KEYS` order.
    pad_keys: Vec<(Entity, Entity)>,
    /// Each one's `ControllerKeyImage` (the button's glyph while a gamepad is connected, Task 20).
    pad_glyphs: Vec<Option<Entity>>,
    /// The quality bars and their colour when off.
    bars: Vec<(Entity, Color)>,
    server: Option<Entity>,
}

/// `SettingsInputPercents` shows the value * 100 with one decimal (`GetFormat` "f1",
/// `SettingsInputPercents.cs:94, 122`).
pub fn percent_text(v: f32) -> String {
    format!("{:.1}", v * 100.0)
}

/// `SettingsInputPercents.SetStringValue` (`SettingsInputPercents.cs:97-110`): a number above 1 is a
/// percentage, clamped to 0..10; `None` when it does not parse (the setting stays).
pub fn parse_percent(s: &str) -> Option<f32> {
    let v: f32 = s.trim().parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 10.0))
}

/// A Rewired element as `ActionDisplay` shows it (`elementIdentifierName`): the mouse names are
/// `RebindManager`'s (`Left Mouse Button`, `Right Mouse Button`, `Mouse Wheel`); keys are split into
/// words (`Left Shift`; inferred from Rewired's naming), `Mouse Button 3` inferred.
pub fn key_name(element: &str) -> String {
    match element {
        "LeftButton" => "Left Mouse Button".into(),
        "RightButton" => "Right Mouse Button".into(),
        "MiddleButton" => "Mouse Button 3".into(),
        "Wheel" => "Mouse Wheel".into(),
        _ => {
            let mut s = String::new();
            for (i, c) in element.chars().enumerate() {
                if i > 0 && c.is_ascii_uppercase() {
                    s.push(' ');
                }
                s.push(c);
            }
            s
        }
    }
}

/// Binds `element` to an action's pole as `RebindManager` does with `allowConflicts` off: the element
/// leaves any other action that has it (`ConflictResponse.Replace`) unless it may serve several
/// (`RebindManager.cs:231-247`). One element per pole is kept (inferred simplification: Rewired replaces
/// the first element map and keeps the others).
pub fn rebind(
    file: &InputActionsFile,
    overrides: &mut BTreeMap<String, String>,
    id: i32,
    negative: bool,
    element: &str,
) {
    if !MULTIPLE.contains(&element) {
        for a in file.actions.iter().filter(|a| a.category == "Default") {
            for neg in [false, true] {
                let mut had = elements(a, neg, overrides);
                if (a.id, neg) != (id, negative) && had.iter().any(|e| e == element) {
                    had.retain(|e| e != element);
                    overrides.insert(pole(a.id, neg), had.first().cloned().unwrap_or_default());
                }
            }
        }
    }
    overrides.insert(pole(id, negative), element.to_owned());
}

/// TMP auto-size, roughly: the largest size in `range` at which the text fits the box on one line
/// (inferred: an average glyph is half as wide as the size, a line 1.2 sizes high).
pub(crate) fn fit_size(text: &str, size: Vec2, range: [f32; 2]) -> f32 {
    let chars = text.chars().count().max(1) as f32;
    (size.x / (0.5 * chars))
        .min(size.y / 1.2)
        .clamp(range[0], range[1])
}

/// `FpsCounter.FormatValue`: `#,##0`.
fn thousands(v: f64) -> String {
    let digits = (v.max(0.0).round() as u64).to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn named(tree: &Tree, name: &str) -> Option<Entity> {
    tree.named(name).next().map(|x| x.1)
}

const STRETCH: Rect = Rect {
    anchor_min: [0.0, 0.0],
    anchor_max: [1.0, 1.0],
    pos: [0.0, 0.0],
    size: [0.0, 0.0],
    pivot: [0.5, 0.5],
    scale: [1.0, 1.0],
    rotation: 0.0,
};

/// Once the screen exists: what this port leaves out, the widgets uGUI has and the converter does not
/// (dropdown, slider), the server field.
#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    mut page: ResMut<Page>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    names: Query<&Name>,
    kids: Query<&Children>,
    parents: Query<&ChildOf>,
    images: Query<&ImageNode>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
) {
    let Some(root) = screens.get("settings") else {
        return;
    };
    let Ok(tree) = trees.get(root) else { return };
    if page.root == Some(root) {
        return;
    }
    page.root = Some(root);
    let game = |p: &str| tree.get(&format!("{GAME}/{p}"));
    // Remote-config links (Discord, policies...), the install token and "How to bind mouse buttons?"
    // need the original's servers (`RemoteConfigLink`, `InstallTokenInfo`): left out, as ui.md §5.
    for p in [
        "Profile/IGRButton",
        "Profile/DiscordButton",
        "Profile/TiktokButton",
        "Profile/YoutubeButton",
        "Profile/BottomLayoutButtonsHolder",
        #[cfg(target_arch = "wasm32")]
        "Profile/ResponsibleGamingButton",
        "InstallationToken",
    ] {
        set_display(&mut nodes, game(p), false);
    }
    // Native: that button is "Game files" (Task 28, `setup.rs`: repair them, save them as a zip): the game again
    // with `--repair`.
    #[cfg(not(target_arch = "wasm32"))]
    set_text(
        &mut texts,
        &labels,
        game("Profile/ResponsibleGamingButton/Button/ResponsibleGamingText (TMP)"),
        "Game files",
    );
    set_display(
        &mut nodes,
        tree.get(&format!("{WEB}/Keys/HowToBindButton")),
        false,
    );
    // "No controller found": the help links are remote config (`RemoteConfigLink`), left out as above.
    for b in ["xBoxButton", "pSButton", "NintendoButton"] {
        set_display(
            &mut nodes,
            tree.get(&format!("{CTRL}/ControllerKeys/Blocker/{b}")),
            false,
        );
    }
    // Only the English texts are extracted: the language button shows "English" and does nothing.
    if let Some(e) = game("Profile/LanguageSelectMainButton") {
        commands.entity(e).insert(Disabled);
    }
    // The FPS limit shows on Steam (`_webFpsLimitDropdownContainer.SetActive(IsSteam)`,
    // `SettingsPanel.cs:372`); its `TMP_Dropdown` steps through the options on a click (inferred: the
    // option list is not drawn).
    if let Some(dd) = named(tree, "FpsDropdown (Web)") {
        set_display(&mut nodes, parents.get(dd).ok().map(ChildOf::parent), true);
        commands
            .entity(dd)
            .insert((Clickable::default(), RelativeCursorPosition::default()));
    }
    // The quality bars are coloured by the value (`PaintIsOnToggle`), set by the arrows.
    page.bars = (1..=3)
        .filter_map(|i| named(tree, &format!("QualitySettingToggle/Bg/{i}")))
        .filter_map(|e| Some((e, images.get(e).ok()?.color)))
        .collect();
    for (e, _) in &page.bars {
        commands.entity(*e).remove::<Clickable>();
    }
    // Which graphics backend runs (Task 27: WebGPU or WebGL2 in a browser), small under the quality; not the
    // original's, whose web build had only WebGL.
    if let (Some(quality), Some(a)) = (named(tree, "QualitySettingToggle"), adapter) {
        commands.spawn((
            Text::new(crate::render20::backend_name(a.backend.to_str())),
            TextFont {
                font: ui.font("Blinker-Bold SDF").into(),
                font_size: 20.0.into(),
                ..default()
            },
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
            Node {
                position_type: PositionType::Absolute,
                top: percent(100),
                right: px(0),
                ..default()
            },
            ChildOf(quality),
        ));
    }
    for (path, _) in SLIDERS {
        if let Some(e) = game(&format!("Game/{path}/Handle Slide Area")) {
            commands.entity(e).insert(RelativeCursorPosition::default());
        }
    }
    // The key bindings page: every `ActionKey` and its key text; no controller glyphs.
    let keys = tree.get(&format!("{WEB}/Keys"));
    let children = |e: Entity| kids.get(e).map(|c| c.to_vec()).unwrap_or_default();
    let name_of = |e: Entity| names.get(e).ok().map(|n| n.as_str().to_owned());
    page.keys.clear();
    for key in keys.map(children).unwrap_or_default() {
        if name_of(key).as_deref() != Some("ActionKey") {
            continue;
        }
        let mut text = None;
        for c in children(key) {
            match name_of(c).as_deref() {
                Some("WText (TMP)") => text = Some(c),
                Some("ControllerKeyImage") => set_display(&mut nodes, Some(c), false),
                _ => {}
            }
        }
        if let Some(t) = text {
            page.keys.push((key, t));
        }
    }
    // The controller's: every `ActionDisplay` of the two columns of each category: the button's glyph with a
    // gamepad connected, else its name as text (`ActionDisplay.UpdateDisplay`; `show` decides).
    page.pad_keys.clear();
    page.pad_glyphs.clear();
    for (cat, cols) in [
        ("Shooting", ["Shooting1", "Shooting2"]),
        ("Building", ["Building1", "Building2"]),
    ] {
        for col in cols {
            let path = format!("{CTRL}/ControllerKeys/Categories/{cat}/{col}");
            for key in tree.get(&path).map(children).unwrap_or_default() {
                let (mut text, mut glyph) = (None, None);
                for c in children(key) {
                    match name_of(c).as_deref() {
                        Some("WText (TMP)") => text = Some(c),
                        Some("ControllerKeyImage") => glyph = Some(c),
                        _ => {}
                    }
                }
                if let Some(t) = text {
                    page.pad_keys.push((key, t));
                    page.pad_glyphs.push(glyph);
                }
            }
        }
    }
    if page.pad_keys.len() != PAD_KEYS.len() {
        warn!(
            "settings: {} controller bindings, expected {}",
            page.pad_keys.len(),
            PAD_KEYS.len()
        );
    }
    if page.keys.len() != KEYS.len() {
        warn!(
            "settings: {} key bindings, expected {}",
            page.keys.len(),
            KEYS.len()
        );
    }
    // B5: the server field.
    let dropdown = ui.node(
        "settings",
        &format!("{GAME}/Profile/Region/RegionDropdown (Web)"),
    );
    if let (Some(region), Some(rect)) = (game("Profile/Region"), dropdown.map(|n| n.rect)) {
        set_display(
            &mut nodes,
            game("Profile/Region/RegionDropdown (Web)"),
            false,
        );
        set_text(
            &mut texts,
            &labels,
            game("Profile/Region/RegionText (TMP)"),
            SERVER_LABEL,
        );
        page.server = ui.spawn_part(
            &mut commands,
            &server,
            "settings",
            &format!("{WEB}/Settings/Shortcut/SensitivityX"),
            SERVER_TREE,
            region,
            |n| {
                n.rect = rect;
                for c in &mut n.children {
                    c.rect = STRETCH;
                }
            },
        );
    }
}

/// Clicks on the page: tabs, toggles, the quality arrows, the FPS limit, a key binding, reset keybinds.
fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut page: ResMut<Page>,
    mut profile: ResMut<Profile>,
    parents: Query<&ChildOf>,
    #[cfg(not(target_arch = "wasm32"))] mut exit: MessageWriter<AppExit>,
) {
    for c in clicked.read().filter(|c| c.screen == "settings") {
        let parent = c.path.rsplit('/').nth(1).unwrap_or("");
        match c.name() {
            // `BottomTabsButton.Init`: the inactive button of a tab opens it (`BottomTabsHelper.
            // OnButtonPressed`).
            "InActive" if parent == "General" => page.tab = 0,
            "InActive" if parent == "Keyboard" => page.tab = 1,
            "InActive" if parent == "Controller" => page.tab = 2,
            // The Controller tab's own tabs (`TopTabs` #29990).
            "Inactive" if c.path.contains("TopTabs") => page.pad_settings = parent == "Settings",
            // Both halves of a `SettingsToggle` call `SetValue()`: the other state
            // (`SettingsToggle.cs:312-315`, the buttons' `m_OnClick`).
            "Active" | "Inactive" => {
                if let Some((_, flag)) = TOGGLES.iter().find(|t| t.0 == parent) {
                    let v = flag(&mut profile.settings);
                    *v = !*v;
                }
            }
            // `SettingsToggleGroup.PreviousToggle` / `NextToggle`, within the three toggles.
            "ButtonL" if profile.settings.quality > 0 => profile.settings.quality -= 1,
            "ButtonR" if profile.settings.quality < 2 => profile.settings.quality += 1,
            "FpsDropdown (Web)" => {
                profile.settings.fps_limit = (profile.settings.fps_limit + 1) % FPS.len();
            }
            // `RebindManager.RestoreDefaults`: the default maps again.
            "ResetKeybindsButton" if c.path.contains("ContentController") => {
                profile.settings.pad.bindings.clear();
            }
            "ResetKeybindsButton" => profile.settings.bindings.clear(),
            #[cfg(not(target_arch = "wasm32"))]
            "ResponsibleGamingButton" => match crate::setup::relaunch() {
                Ok(()) => {
                    exit.write(AppExit::Success);
                }
                Err(e) => error!("Game files: {e}"),
            },
            // `RebindManager.OnRebindClicked`: "..." until a key comes, one at a time.
            "Bg" if page.listening.is_none() => {
                let key = parents.get(c.entity).ok().map(ChildOf::parent);
                let find = |list: &[(Entity, Entity)]| list.iter().position(|k| Some(k.0) == key);
                let (i, pad) = match find(&page.keys) {
                    Some(i) => (Some(i), false),
                    None => (find(&page.pad_keys), true),
                };
                page.listening = i.map(|i| (i, LISTEN_SECONDS));
                page.pad_listening = pad;
            }
            _ => {}
        }
    }
}

/// The key pressed while listening becomes the binding (`RebindManager.OnInputMapped` /
/// `CustomOnInputMapped`).
fn listen(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut page: ResMut<Page>,
    mut profile: ResMut<Profile>,
    game: Res<Game>,
    pads: Query<&bevy::input::gamepad::Gamepad>,
) {
    let Some((i, left)) = page.listening else {
        return;
    };
    // A controller binding takes the next gamepad button; conflicts are allowed there
    // (`RebindManager.allowConflicts` on #87715 and #97938).
    if page.pad_listening {
        let pressed = pads
            .iter()
            .flat_map(|g| g.get_just_pressed())
            .find_map(|b| crate::pad::element(*b));
        page.listening = match pressed {
            Some(e) => {
                let (cat, id, negative) = PAD_KEYS[i];
                let key = crate::pad::pole(cat, id, negative);
                profile.settings.pad.bindings.insert(key, e.to_owned());
                None
            }
            None => Some((i, left - time.delta_secs())).filter(|l| l.1 > 0.0),
        };
        return;
    }
    let pressed = keys
        .get_just_pressed()
        .map(|k| Binding::Key(*k))
        .chain(mouse.get_just_pressed().map(|m| Binding::Mouse(*m)))
        .filter(|b| !PROTECTED.contains(b))
        .find_map(element);
    page.listening = match pressed {
        Some(e) => {
            let (id, negative) = KEYS[i];
            let file = &game.data.input_actions;
            rebind(file, &mut profile.settings.bindings, id, negative, &e);
            None
        }
        None => Some((i, left - time.delta_secs())).filter(|l| l.1 > 0.0),
    };
}

/// The value fields: they show the setting, and what is typed applies when the edit ends (Enter or a
/// click elsewhere: `onEndEdit`). Focusing a field selects its text (`m_OnFocusSelectAll`): typing
/// replaces it.
fn fields(
    mut page: ResMut<Page>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut fields: Query<&mut TextField>,
    mut profile: ResMut<Profile>,
) {
    let Some(tree) = screens.get("settings").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let server = page
        .server
        .and_then(|e| trees.get(e).ok())
        .and_then(|t| t.get("InputField (TMP)"));
    let field = |name: &str| named(tree, &format!("{name}/InputField (TMP)"));
    let mut list: Vec<(Entity, Option<(Number, bool)>)> = PERCENTS
        .iter()
        .map(|(name, f)| (*name, (*f, true)))
        .chain(FLOATS.iter().map(|(name, f)| (*name, (*f, false))))
        .filter_map(|(name, f)| Some((field(name)?, Some(f))))
        .collect();
    list.extend(server.map(|e| (e, None)));
    for (e, number) in list {
        let Ok(mut f) = fields.get_mut(e) else {
            continue;
        };
        let (was, last) = page.fields.entry(e).or_default();
        if f.focused {
            if !*was {
                f.value.clear();
                *was = true;
            }
            if !f.submitted {
                continue;
            }
            f.focused = false;
        }
        let ended = std::mem::take(was) || f.value != *last;
        let s = &mut profile;
        let want = match number {
            Some((get, percent)) => {
                let parsed = if percent {
                    parse_percent(&f.value)
                } else {
                    f.value.trim().parse().ok().filter(|v: &f32| v.is_finite())
                };
                if let Some(v) = parsed.filter(|_| ended) {
                    *get(&mut s.settings) = v;
                }
                let v = *get(&mut s.settings.clone());
                if percent {
                    percent_text(v)
                } else {
                    format!("{v:.1}")
                }
            }
            None => {
                f.max = f.max.max(200);
                if ended && f.value.trim() != s.server {
                    s.server = f.value.trim().to_owned();
                }
                // B5: empty is the server that served this page (`menu::page_server`), shown as
                // such (the copied field has no placeholder text).
                if s.server.is_empty() {
                    crate::menu::server_url(&MatchSetup::default(), &Profile::default())
                } else {
                    s.server.clone()
                }
            }
        };
        if f.value != want {
            f.value.clone_from(&want);
        }
        *last = want;
    }
}

/// Dragging a volume slider (`Slider`, 0 to 1 over its `Handle Slide Area`).
fn sliders(
    mouse: Res<ButtonInput<MouseButton>>,
    mut page: ResMut<Page>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    areas: Query<&RelativeCursorPosition>,
    nodes: Query<(&Node, Option<&Visibility>, Option<&ChildOf>)>,
    mut profile: ResMut<Profile>,
) {
    let Some(tree) = screens.get("settings").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let area = |i: usize| tree.get(&format!("{GAME}/Game/{}/Handle Slide Area", SLIDERS[i].0));
    if mouse.just_pressed(MouseButton::Left) {
        page.dragging = (0..SLIDERS.len()).find(|&i| {
            area(i).is_some_and(|e| {
                shown(e, &nodes) && areas.get(e).is_ok_and(RelativeCursorPosition::cursor_over)
            })
        });
    }
    if !mouse.pressed(MouseButton::Left) {
        page.dragging = None;
    }
    let Some(i) = page.dragging else { return };
    let Some(x) = area(i)
        .and_then(|e| areas.get(e).ok())
        .and_then(|c| c.normalized)
    else {
        return;
    };
    let v = (x.x + 0.5).clamp(0.0, 1.0);
    let slot = SLIDERS[i].1;
    if *slot(&mut profile.settings.clone()) != v {
        *slot(&mut profile.settings) = v;
    }
}

/// The page is up, or was until the last frame (what was being typed then still ends): the systems that fill it
/// and read it have nothing to do otherwise.
fn open(
    screens: Option<Res<Screens>>,
    nodes: Query<(&Node, &Visibility)>,
    mut was: Local<bool>,
) -> bool {
    let page = screens.and_then(|s| s.get("settings"));
    let now = (page.and_then(|e| nodes.get(e).ok()))
        .is_some_and(|(n, v)| n.display != Display::None && *v != Visibility::Hidden);
    std::mem::replace(&mut *was, now) || now
}

/// Draws the settings: the tab, the toggles, the quality, the FPS limit, the sliders, the key texts.
#[allow(clippy::too_many_arguments)]
fn show(
    page: Res<Page>,
    profile: Res<Profile>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    ui: Res<Ui>,
    game: Res<Game>,
    mut nodes: Query<&mut Node>,
    mut transforms: Query<&mut UiTransform>,
    mut images: Query<&mut ImageNode>,
    mut texts: Query<&mut Text>,
    mut fonts: Query<&mut TextFont>,
    labels: Query<&Label>,
    pads: Query<(), With<bevy::input::gamepad::Gamepad>>,
    (server, nav): (Res<AssetServer>, Res<crate::ui::padnav::PadNav>),
) {
    let Some(tree) = screens.get("settings").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    // `BottomTabsButton.ChangeButtonState`: the tab's active button and its page.
    for (i, (tab, content)) in [("General", GAME), ("Keyboard", WEB), ("Controller", CTRL)]
        .into_iter()
        .enumerate()
    {
        let on = usize::from(page.tab) == i;
        set_display(&mut nodes, tree.get(content), on);
        set_display(&mut nodes, tree.get(&format!("{TABS}/{tab}/Active")), on);
        set_display(&mut nodes, tree.get(&format!("{TABS}/{tab}/InActive")), !on);
    }
    // The Controller tab: Bindings or Settings (`TopTabs`), and "No controller found" over the
    // bindings without one (`ControllerOptions._controllerBlockers`, `ControllerOptions.cs:18-24`).
    for (tab, content, on) in [
        ("Keys", "ControllerKeys", !page.pad_settings),
        ("Settings", "Column2", page.pad_settings),
    ] {
        set_display(&mut nodes, tree.get(&format!("{CTRL}/{content}")), on);
        let top = |p: &str| tree.get(&format!("{CTRL}/TopTabs/{tab}/{p}"));
        set_display(&mut nodes, top("Active"), on);
        set_display(&mut nodes, top("Inactive"), !on);
    }
    set_display(
        &mut nodes,
        tree.get(&format!("{CTRL}/ControllerKeys/Blocker")),
        pads.is_empty(),
    );
    let mut s = profile.settings.clone();
    // `SettingsToggle.SetValueByPlatform`: `_on` (Active) or `_off` (Inactive).
    for (name, flag) in TOGGLES {
        let v = *flag(&mut s);
        set_display(&mut nodes, named(tree, &format!("{name}/Active")), v);
        set_display(&mut nodes, named(tree, &format!("{name}/Inactive")), !v);
    }
    // `QualitySettings.OnQualitySettingsChanged`: the level's name; the bar of the level is lit.
    let q = usize::from(s.quality.min(2));
    let quality = ui.texts.entry(TABLE, QUALITY[q]).unwrap_or_default();
    set_text(
        &mut texts,
        &labels,
        named(tree, "QualitySettingToggle/Bg/Text (TMP)"),
        quality,
    );
    for (i, (e, off)) in page.bars.iter().enumerate() {
        if let Ok(mut img) = images.get_mut(*e) {
            let want = if i == q { BAR_ON } else { *off };
            if img.color != want {
                img.color = want;
            }
        }
    }
    let fps = match FPS.get(s.fps_limit) {
        Some(_) if s.fps_limit == FPS.len() - 1 => {
            ui.texts.entry(TABLE, UNLIMITED).unwrap_or("").to_owned()
        }
        Some(v) => v.to_string(),
        None => String::new(),
    };
    let label = named(tree, "FpsDropdown (Web)/Label");
    set_text(&mut texts, &labels, label, &fps);
    fit(
        &mut fonts,
        &labels,
        label,
        fit_size(&fps, FPS_LABEL.0, FPS_LABEL.1),
    );
    // `Slider.UpdateVisuals`: the fill's right anchor and the handle's anchors at the value.
    for (path, slot) in SLIDERS {
        let v = *slot(&mut s) * 100.0;
        let at = |p: &str| tree.get(&format!("{GAME}/Game/{path}/{p}"));
        for (e, handle) in [
            (at("Fill Area/Fill"), false),
            (at("Handle Slide Area/Handle"), true),
        ] {
            let Some(e) = e else { continue };
            if let Ok(mut n) = nodes.get_mut(e) {
                let mut want = n.clone();
                (want.top, want.bottom, want.height, want.margin) =
                    (Val::ZERO, Val::ZERO, Val::Auto, bevy::ui::UiRect::ZERO);
                if handle {
                    want.left = Val::Percent(v);
                } else {
                    (want.left, want.right, want.width) =
                        (Val::ZERO, Val::Percent(100.0 - v), Val::Auto);
                }
                n.set_if_neq(want);
            }
            if let Ok(mut t) = transforms.get_mut(e) {
                let x = if handle {
                    Val::Percent(-50.0)
                } else {
                    Val::ZERO
                };
                let want = Val2::new(x, Val::ZERO);
                if t.translation != want {
                    t.translation = want;
                }
            }
        }
    }
    // `ActionDisplay.UpdateDisplay`: the first element bound to the action, "..." while listening.
    let key_box = ui
        .node("settings", &format!("{WEB}/Keys/ActionKey/WText (TMP)"))
        .and_then(|n| Some((Vec2::from(n.rect.size), n.text.as_ref()?.auto_size?)));
    let actions = &game.data.input_actions.actions;
    for (i, (_, text)) in page.keys.iter().enumerate() {
        let (id, negative) = KEYS[i];
        let label = if !page.pad_listening && page.listening.is_some_and(|l| l.0 == i) {
            "...".to_owned()
        } else {
            actions
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| elements(a, negative, &s.bindings).into_iter().next())
                .map(|e| key_name(&e))
                .unwrap_or_default()
        };
        set_text(&mut texts, &labels, Some(*text), &label);
        if let Some((size, range)) = key_box {
            fit(
                &mut fonts,
                &labels,
                Some(*text),
                fit_size(&label, size, range),
            );
        }
    }
    // The controller's: the first button of the action in its map, "..." while listening.
    let pad_box = ui
        .node(
            "settings",
            &format!("{CTRL}/ControllerKeys/Categories/Shooting/Shooting1/Shoot/WText (TMP)"),
        )
        .and_then(|n| Some((Vec2::from(n.rect.size), n.text.as_ref()?.auto_size?)));
    for (i, (_, text)) in page.pad_keys.iter().enumerate() {
        let (cat, id, negative) = PAD_KEYS[i];
        let listening = page.pad_listening && page.listening.is_some_and(|l| l.0 == i);
        let element = actions.iter().find(|a| a.id == id).and_then(|a| {
            crate::pad::elements(a, cat, negative, &s.pad.bindings)
                .into_iter()
                .next()
        });
        // `InputManager.GetActionGlyph`: with a controller connected, the element's glyph of
        // `GlyphsSettings` (`ui.ron` `glyphs`); without one, or for an element without a glyph, its name.
        let glyph = element
            .as_deref()
            .filter(|_| !listening && !pads.is_empty())
            .and_then(|e| ui.file.glyphs.get(crate::pad::glyph_key(e, nav.sony)));
        let image = page.pad_glyphs.get(i).copied().flatten();
        set_display(&mut nodes, image, glyph.is_some());
        if let (Some(g), Some(mut img)) = (glyph, image.and_then(|e| images.get_mut(e).ok())) {
            let h = server.load(format!("{}/sprites/{g}.png", crate::ui::ART));
            if img.image != h {
                img.image = h;
            }
        }
        let label = match (listening, glyph, &element) {
            (true, ..) => "...".to_owned(),
            (_, Some(_), _) => String::new(),
            (_, None, e) => e
                .as_deref()
                .map(|e| crate::pad::label(e).to_owned())
                .unwrap_or_default(),
        };
        set_text(&mut texts, &labels, Some(*text), &label);
        if let Some((size, range)) = pad_box {
            fit(
                &mut fonts,
                &labels,
                Some(*text),
                fit_size(&label, size, range),
            );
        }
    }
}

/// Sets the font size of a node's text.
pub(crate) fn fit(
    fonts: &mut Query<&mut TextFont>,
    labels: &Query<&Label>,
    e: Option<Entity>,
    size: f32,
) {
    let want = FontSize::Px(size);
    if let Some(mut f) = e
        .and_then(|e| labels.get(e).ok())
        .and_then(|l| fonts.get_mut(l.0).ok())
    {
        if f.font_size != want {
            f.font_size = want;
        }
    }
}

/// Applies the settings that act at once: the key bindings into the `Keymap`, the game-sound volume as
/// the master volume (`AudioManager.SetGameSfxVolume` sets `MasterAudio.MasterVolumeLevel`,
/// `AudioManager.cs:27-30`); the music slider is read each frame by `audio.rs` (`SetMusicVolume`:
/// `PlaylistMasterVolume`, music only). FPS limit, quality,
/// streamer mode, colour and auto-open doors are kept, not applied (`docs/port/ui.md` §6).
fn apply(
    profile: Res<Profile>,
    game: Option<Res<Game>>,
    keymap: Option<ResMut<Keymap>>,
    mut volume: ResMut<GlobalVolume>,
) {
    let (Some(game), Some(mut keymap)) = (game, keymap) else {
        return;
    };
    if !(profile.is_changed() || keymap.is_changed()) {
        return;
    }
    keymap.set_if_neq(Keymap::with(
        &game.data.input_actions,
        &profile.settings.bindings,
    ));
    *volume = GlobalVolume::new(Volume::Linear(profile.settings.sfx_volume));
}

/// "Show FPS" in the lobby's `FpsCounter` (`TopInfoLayout/Counters` #130071, `SettingsPanel.OnShowFps`):
/// "FPS:" (#49428, a legacy `Text` the converter does not carry, so drawn here) and the frame rate
/// (#106031, `1 / Time.smoothDeltaTime` as `#,##0`, every 0.5 s: `_updateEvery`, latest value). The
/// match HUD's counter (`MainCanvas/Counters` #4147) is not converted.
#[allow(clippy::too_many_arguments)]
fn fps_counter(
    mut commands: Commands,
    mut spawned: Local<Option<(Entity, Entity)>>,
    mut every: Local<f32>,
    time: Res<Time<Real>>,
    profile: Res<Profile>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    ui: Res<Ui>,
    diagnostics: Res<DiagnosticsStore>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let at = |p: &str| lobby.get(&format!("TopInfoLayout/Counters/FpsCanvas/{p}"));
    let (Some(label), Some(value)) = (at("FpsText"), at("FpsText2")) else {
        return;
    };
    let (_, number) = *spawned.get_or_insert_with(|| {
        // Legacy `Text`: Blinker-Bold, best fit up to 40 in a 32-high box (26: inferred).
        let mut text = |parent: Entity, s: &str, alpha: f32| {
            commands
                .spawn((
                    Text::new(s),
                    TextFont {
                        font: ui.font("Blinker-Bold SDF").into(),
                        font_size: 26.0.into(),
                        ..default()
                    },
                    TextColor(Color::srgba(1.0, 1.0, 1.0, alpha)),
                    ChildOf(parent),
                ))
                .id()
        };
        (text(label, "FPS:", 0.7058824), text(value, "", 1.0))
    });
    set_display(
        &mut nodes,
        lobby.get("TopInfoLayout/Counters/FpsCanvas"),
        profile.settings.show_fps,
    );
    *every -= time.delta_secs();
    if !profile.settings.show_fps || *every > 0.0 {
        return;
    }
    *every = 0.5;
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    if let Ok(mut t) = texts.get_mut(number) {
        t.0 = thousands(fps);
    }
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Page>()
            .init_resource::<Rebinding>()
            .add_systems(Update, rebinding)
            .add_systems(
                Update,
                (
                    setup,
                    clicks,
                    listen,
                    fields.run_if(open),
                    sliders.run_if(open),
                    show.run_if(open),
                    fps_counter,
                )
                    .chain()
                    .after(crate::menu::MenuSet)
                    .run_if(resource_exists::<Screens>)
                    .run_if(resource_exists::<Ui>)
                    .run_if(resource_exists::<Game>),
            )
            .add_systems(Update, apply);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Action;

    #[test]
    fn values_show_and_read_like_the_original() {
        assert_eq!(percent_text(0.28), "28.0");
        assert_eq!(percent_text(1.0), "100.0");
        assert_eq!(percent_text(0.075), "7.5");
        // Above 1 is a percentage; 1 and below is the value itself; 0..10.
        assert_eq!(parse_percent("28"), Some(0.28));
        assert_eq!(parse_percent(" 50.5 "), Some(0.505));
        assert_eq!(parse_percent("0.5"), Some(0.5));
        assert_eq!(parse_percent("1"), Some(1.0));
        assert_eq!(parse_percent("5000"), Some(10.0));
        assert_eq!(parse_percent("-3"), Some(0.0));
        assert_eq!(parse_percent("abc"), None);
        assert_eq!(parse_percent(""), None);
        let v = parse_percent(&percent_text(0.28)).unwrap();
        assert!((v - 0.28).abs() < 1e-6, "a shown value reads back");
        assert_eq!(thousands(1234.4), "1,234");
        assert_eq!(thousands(60.0), "60");
        assert_eq!(key_name("LeftShift"), "Left Shift");
        assert_eq!(key_name("W"), "W");
        assert_eq!(key_name("RightButton"), "Right Mouse Button");
        assert!(fit_size("W", Vec2::new(58.0, 47.6), [18.0, 46.0]) > 39.0);
        assert_eq!(
            fit_size("Left Mouse Button", Vec2::new(58.0, 47.6), [18.0, 46.0]),
            18.0
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_new_binding_takes_the_key_from_the_others() {
        let file = &crate::sim::tests::data().input_actions;
        let mut over = BTreeMap::new();
        // R is reload and rotate: binding it to jump takes it from both.
        rebind(file, &mut over, 0, false, "R");
        let m = Keymap::with(file, &over);
        assert_eq!(m.label(Action::Jump), "R");
        assert_eq!(m.label(Action::Reload), "-");
        assert_eq!(m.label(Action::Rotate), "-");
        assert_eq!(m.label(Action::Forward), "W");
        // The right button may serve several: aim keeps it when reset edit takes it too.
        rebind(file, &mut over, 8, false, "RightButton");
        let m = Keymap::with(file, &over);
        assert_eq!(
            (m.label(Action::Aim), m.label(Action::ResetEdit)),
            ("RMB".into(), "RMB".into())
        );
        // Moving left (14 negative) to Q keeps moving right on D.
        rebind(file, &mut over, 14, true, "Q");
        let m = Keymap::with(file, &over);
        assert_eq!(
            (m.label(Action::Left), m.label(Action::Right)),
            ("Q".into(), "D".into())
        );
        // The bindings survive the profile (`profile.rs` keeps them as they are).
        let p = Profile {
            settings: Settings {
                bindings: over.clone(),
                ..Settings::default()
            },
            ..Profile::default()
        };
        let text = ron::ser::to_string(&p).unwrap();
        let back: Profile = ron::from_str(&text).unwrap();
        assert_eq!(Keymap::with(file, &back.settings.bindings), m);
    }
}
