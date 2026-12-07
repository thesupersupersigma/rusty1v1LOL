//! Keyboard and mouse into `PlayerInput`. The default bindings are the original's, read from
//! `input_actions.ron` by Rewired action id (`RewiredConsts/Action.cs`, `docs/map/player.md` §5).
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_data::building::BuildingType;
use rusty1v1_data::input::InputActionsFile;
use rusty1v1_sim::PlayerInput;
use std::collections::HashSet;

use crate::sim::Sim;

/// What a binding does in this client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Left,
    Right,
    Forward,
    Back,
    Jump,
    Crouch,
    Fire,
    Aim,
    Reload,
    Rotate,
    Slot(u8),
    Build(BuildingType),
    Place,
    Edit,
    ResetEdit,
    Interact,
    Release,
    /// Play again on the result screen: a client key (Enter), not a Rewired action; the original
    /// has a result-screen button (`ResultScreenManager.OnPlayAgainPressed`).
    Rematch,
}

pub const BUILD_ORDER: [BuildingType; 4] = [
    BuildingType::Wall,
    BuildingType::Floor,
    BuildingType::Ramp,
    BuildingType::Roof,
];

/// Rewired action id (and axis direction) to client action. Ids without a client meaning
/// (traps, abilities, emotes, spectate, UI navigation) are `None`.
fn action(id: i32, negative: bool) -> Option<Action> {
    Some(match id {
        0 => Action::Jump,
        1 => Action::Slot(0),
        2 => Action::Build(BuildingType::Wall),
        3 => Action::Build(BuildingType::Floor),
        4 => Action::Build(BuildingType::Ramp),
        5 => Action::Build(BuildingType::Roof),
        7 => Action::Edit,
        8 => Action::ResetEdit,
        9 => Action::Interact,
        10 => Action::Rotate,
        14 if negative => Action::Left,
        14 => Action::Right,
        15 if negative => Action::Back,
        15 => Action::Forward,
        16 => Action::Place,
        17 => Action::Release,
        18 => Action::Fire,
        19 => Action::Aim,
        20 => Action::Reload,
        21 => Action::Slot(1),
        22 => Action::Slot(2),
        26 => Action::Crouch,
        27 => Action::Slot(3),
        34 => Action::Slot(4),
        35 => Action::Slot(5),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Key(KeyCode),
    Mouse(MouseButton),
}

/// A Rewired element name (`W`, `1`, `Space`, `LeftButton`) as a Bevy key or button.
fn binding(element: &str) -> Option<Binding> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    if let [c] = element.as_bytes() {
        return match c {
            b'A'..=b'Z' => Some(Binding::Key(LETTERS[usize::from(c - b'A')])),
            b'0'..=b'9' => Some(Binding::Key(DIGITS[usize::from(c - b'0')])),
            _ => None,
        };
    }
    Some(match element {
        "Space" => Binding::Key(Space),
        "Escape" => Binding::Key(Escape),
        "Tab" => Binding::Key(Tab),
        "LeftShift" => Binding::Key(ShiftLeft),
        "RightShift" => Binding::Key(ShiftRight),
        "LeftControl" => Binding::Key(ControlLeft),
        "RightControl" => Binding::Key(ControlRight),
        "LeftAlt" => Binding::Key(AltLeft),
        "RightAlt" => Binding::Key(AltRight),
        "LeftButton" => Binding::Mouse(MouseButton::Left),
        "RightButton" => Binding::Mouse(MouseButton::Right),
        "MiddleButton" => Binding::Mouse(MouseButton::Middle),
        _ => return None,
    })
}

#[derive(Resource, Debug, Default)]
pub struct Keymap(pub Vec<(Action, Binding)>);

impl Keymap {
    pub fn from_actions(file: &InputActionsFile) -> Self {
        let mut map = Vec::new();
        for a in &file.actions {
            for text in a.bindings.keyboard.iter().chain(&a.bindings.mouse) {
                // `<element>[range=..]{pos|neg}`
                let element = text.split(['[', '{']).next().unwrap_or_default();
                let Some(act) = action(a.id, text.ends_with("{neg}")) else {
                    continue;
                };
                match binding(element) {
                    Some(b) => map.push((act, b)),
                    None => warn!(
                        "input_actions.ron: unknown element {element:?} for {}",
                        a.name
                    ),
                }
            }
        }
        map.push((Action::Rematch, Binding::Key(KeyCode::Enter)));
        Self(map)
    }

    fn bindings(&self, action: Action) -> impl Iterator<Item = Binding> + '_ {
        self.0
            .iter()
            .filter(move |(a, _)| *a == action)
            .map(|(_, b)| *b)
    }

    pub fn just_pressed(
        &self,
        action: Action,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        self.bindings(action).any(|b| match b {
            Binding::Key(k) => keys.just_pressed(k),
            Binding::Mouse(m) => mouse.just_pressed(m),
        })
    }

    pub fn pressed(
        &self,
        action: Action,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        self.bindings(action).any(|b| match b {
            Binding::Key(k) => keys.pressed(k),
            Binding::Mouse(m) => mouse.pressed(m),
        })
    }

    /// Short name of the first binding, for the HUD.
    pub fn label(&self, action: Action) -> String {
        match self.bindings(action).next() {
            Some(Binding::Key(k)) => {
                let s = format!("{k:?}");
                s.strip_prefix("Key")
                    .or_else(|| s.strip_prefix("Digit"))
                    .map(str::to_owned)
                    .unwrap_or(s)
            }
            Some(Binding::Mouse(MouseButton::Left)) => "LMB".into(),
            Some(Binding::Mouse(MouseButton::Right)) => "RMB".into(),
            Some(Binding::Mouse(m)) => format!("{m:?}"),
            None => "-".into(),
        }
    }
}

/// Device state collected per frame and handed to the sim once per tick.
#[derive(Resource, Debug, Default)]
pub struct Controls {
    held: HashSet<Action>,
    /// Pressed since the last tick, so that a tap between two ticks is not lost.
    latched: HashSet<Action>,
    /// Edit mask confirmed in edit mode, sent with the next tick.
    pub edit: Option<u32>,
    /// In edit mode the mouse buttons belong to the tile overlay.
    pub editing: bool,
}

impl Controls {
    pub fn begin_frame(&mut self) {
        self.held.clear();
    }

    pub fn observe(&mut self, action: Action, held: bool, just_pressed: bool) {
        if held {
            self.held.insert(action);
        }
        if just_pressed {
            self.latched.insert(action);
        }
    }

    pub fn release_all(&mut self) {
        self.held.clear();
        self.latched.clear();
    }

    /// The command for the next tick: edge actions go out once, held actions every tick.
    pub fn take(&mut self, yaw: f32, pitch: f32) -> PlayerInput {
        let down = |a: Action| self.held.contains(&a) || self.latched.contains(&a);
        let hit = |a: Action| self.latched.contains(&a);
        let axis =
            |plus: Action, minus: Action| f32::from(i8::from(down(plus)) - i8::from(down(minus)));
        let mouse = !self.editing;
        let input = PlayerInput {
            player: 0,
            move_x: axis(Action::Right, Action::Left),
            move_y: axis(Action::Forward, Action::Back),
            yaw,
            pitch,
            jump: hit(Action::Jump),
            crouch: hit(Action::Crouch),
            fire: mouse && down(Action::Fire),
            aim: mouse && down(Action::Aim),
            reload: hit(Action::Reload),
            slot: (0..6).find(|&i| hit(Action::Slot(i))),
            build: BUILD_ORDER.into_iter().find(|&k| hit(Action::Build(k))),
            place: mouse && down(Action::Place),
            rotate: hit(Action::Rotate),
            interact: hit(Action::Interact),
            edit: self.edit.take(),
            rematch: hit(Action::Rematch),
        };
        self.latched.clear();
        input
    }
}

/// Mouse look, in the sim's convention: radians, yaw 0 faces -Z and grows to the left, pitch up.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
}

/// Degrees per mouse count: Unity axis sensitivity 0.1 * 8.267501 * the sensitivity slider
/// (`InputCalculations.cs:19-75`), which the PC settings start at 0.28 (`SettingsPanel.cs:381-382`).
const DEGREES_PER_COUNT: f32 = 0.1 * 8.267501 * 0.28;
/// Extra factor while aiming: `ZoomedInMultiplier`, 1.0 by default (`SettingsPanel.cs:383`).
const AIM_SENSITIVITY: f32 = 1.0;
/// While aiming a scoped weapon: `SniperZoomedInMultiplier` (1.0, `:384`) * 0.25
/// (`InputCalculations.cs:26`).
const SCOPE_SENSITIVITY: f32 = 0.25;
/// Camera limits `vThirdPersonCamera` `yMinLimit` -89 (up) / `yMaxLimit` 80 (down, Unity sign).
const PITCH_UP_DEG: f32 = 89.0;
const PITCH_DOWN_DEG: f32 = -80.0;

impl Look {
    /// `delta` in mouse counts, +x right, +y down.
    pub fn turn(&mut self, delta: Vec2, sensitivity: f32) {
        let k = DEGREES_PER_COUNT.to_radians() * sensitivity;
        self.yaw = (self.yaw - delta.x * k).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - delta.y * k)
            .clamp(PITCH_DOWN_DEG.to_radians(), PITCH_UP_DEG.to_radians());
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }
}

/// Does the game own the mouse right now?
#[derive(Resource, Debug, Default)]
pub struct Grab {
    pub captured: bool,
    /// The click that captured the mouse must not shoot.
    swallow: bool,
    #[cfg(target_arch = "wasm32")]
    was_locked: bool,
}

#[cfg(target_arch = "wasm32")]
fn browser_locked() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| d.pointer_lock_element().is_some())
}

fn set_grab(cursor: &mut CursorOptions, grab: bool) {
    cursor.grab_mode = if grab {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    cursor.visible = !grab;
}

/// Click captures, Escape releases. In a browser the page owns the pointer lock (Escape never
/// reaches the game there), so the browser's answer is the truth.
fn grab_cursor(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keymap: Res<Keymap>,
    mut cursor: Single<&mut CursorOptions>,
    mut grab: ResMut<Grab>,
) {
    #[cfg(target_arch = "wasm32")]
    let captured = {
        let locked = browser_locked();
        if grab.was_locked && !locked {
            set_grab(&mut cursor, false);
        }
        grab.was_locked = locked;
        locked
    };
    #[cfg(not(target_arch = "wasm32"))]
    let captured = cursor.grab_mode != CursorGrabMode::None;

    if captured && keymap.just_pressed(Action::Release, &keys, &mouse) {
        set_grab(&mut cursor, false);
    } else if !captured && mouse.just_pressed(MouseButton::Left) {
        set_grab(&mut cursor, true);
        grab.swallow = true;
    }
    if grab.swallow && !mouse.pressed(MouseButton::Left) && !mouse.just_pressed(MouseButton::Left) {
        grab.swallow = false;
    }
    grab.captured = captured;
}

/// The look factor of the moment: lower while aiming through a scope.
fn sensitivity(sim: &Sim) -> f32 {
    let Some(a) = sim.world().avatar(sim.me).filter(|a| a.aim.aiming) else {
        return 1.0;
    };
    let scoped = a
        .weapons
        .get(usize::from(a.slot))
        .is_some_and(|w| sim.world().cfg.kit[w.def].zoom.has_scope);
    if scoped {
        SCOPE_SENSITIVITY
    } else {
        AIM_SENSITIVITY
    }
}

#[allow(clippy::too_many_arguments)]
fn collect(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    wheel: Res<AccumulatedMouseScroll>,
    keymap: Res<Keymap>,
    grab: Res<Grab>,
    sim: Res<Sim>,
    mut controls: ResMut<Controls>,
    mut look: ResMut<Look>,
) {
    if sim.scripted() {
        return;
    }
    if !grab.captured {
        controls.release_all();
        // The rematch key also works with the mouse free (the result screen).
        if keymap.just_pressed(Action::Rematch, &keys, &mouse) {
            controls.observe(Action::Rematch, false, true);
        }
        return;
    }
    look.turn(motion.delta, sensitivity(&sim));
    controls.begin_frame();
    for &(action, b) in &keymap.0 {
        let (held, just) = match b {
            Binding::Key(k) => (keys.pressed(k), keys.just_pressed(k)),
            Binding::Mouse(m) if !grab.swallow => (mouse.pressed(m), mouse.just_pressed(m)),
            Binding::Mouse(_) => (false, false),
        };
        controls.observe(action, held, just);
    }
    // Mouse wheel (inferred, `player.md` §5): cycles build pieces while building, else weapons.
    if wheel.delta.y != 0.0 {
        let step: usize = if wheel.delta.y < 0.0 { 1 } else { 3 };
        if let Some(a) = sim.world().avatar(sim.me) {
            let next = match a.building {
                Some(kind) => {
                    let i = BUILD_ORDER.iter().position(|&k| k == kind).unwrap_or(0);
                    Action::Build(BUILD_ORDER[(i + step) % BUILD_ORDER.len()])
                }
                None => {
                    let n = a.weapons.len().max(1);
                    let back = if step == 1 { 1 } else { n - 1 };
                    Action::Slot(((usize::from(a.slot) + back) % n) as u8)
                }
            };
            controls.observe(next, false, true);
        }
    }
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Keymap>()
            .init_resource::<Controls>()
            .init_resource::<Look>()
            .init_resource::<Grab>()
            // Before `Sim::advance`, so this frame's input reaches this frame's ticks.
            .add_systems(
                PreUpdate,
                (grab_cursor, collect)
                    .chain()
                    .after(bevy::input::InputSystems)
                    .run_if(resource_exists::<Sim>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::tests::data;

    fn keymap() -> Keymap {
        Keymap::from_actions(&data().input_actions)
    }

    #[test]
    fn default_bindings_come_from_the_original() {
        let m = keymap();
        let expect = [
            (Action::Forward, "W"),
            (Action::Back, "S"),
            (Action::Left, "A"),
            (Action::Right, "D"),
            (Action::Jump, "Space"),
            (Action::Crouch, "ShiftLeft"),
            (Action::Slot(0), "F"),
            (Action::Slot(1), "1"),
            (Action::Slot(2), "2"),
            (Action::Slot(3), "3"),
            (Action::Build(BuildingType::Wall), "Z"),
            (Action::Build(BuildingType::Floor), "X"),
            (Action::Build(BuildingType::Ramp), "C"),
            (Action::Build(BuildingType::Roof), "V"),
            (Action::Fire, "LMB"),
            (Action::Place, "LMB"),
            (Action::Aim, "RMB"),
            (Action::ResetEdit, "RMB"),
            (Action::Reload, "R"),
            (Action::Rotate, "R"),
            (Action::Edit, "G"),
            (Action::Interact, "E"),
            (Action::Release, "Escape"),
        ];
        for (a, key) in expect {
            assert_eq!(m.label(a), key, "{a:?}");
        }
    }

    #[test]
    fn edges_go_out_once_and_held_actions_every_tick() {
        let mut c = Controls::default();
        c.observe(Action::Jump, true, true);
        c.observe(Action::Forward, true, true);
        c.observe(Action::Fire, true, true);
        c.observe(Action::Slot(2), false, true); // tapped and released between two ticks
        c.edit = Some(493);
        let a = c.take(1.0, 0.5);
        assert!(a.jump && a.fire && a.move_y == 1.0);
        assert_eq!(
            (a.slot, a.edit, a.yaw, a.pitch),
            (Some(2), Some(493), 1.0, 0.5)
        );
        let b = c.take(1.0, 0.5); // nothing changed on the devices
        assert!(!b.jump && b.fire && b.move_y == 1.0);
        assert_eq!((b.slot, b.edit), (None, None));
        c.release_all();
        assert_eq!(c.take(0.0, 0.0), PlayerInput::default());
    }

    #[test]
    fn short_click_still_fires_and_edit_mode_holds_the_mouse() {
        let mut c = Controls::default();
        c.observe(Action::Fire, false, true);
        assert!(c.take(0.0, 0.0).fire);
        assert!(!c.take(0.0, 0.0).fire);
        c.editing = true;
        c.observe(Action::Fire, true, true);
        c.observe(Action::Place, true, true);
        c.observe(Action::Aim, true, true);
        let i = c.take(0.0, 0.0);
        assert!(!i.fire && !i.place && !i.aim);
    }

    #[test]
    fn a_mouse_count_turns_as_far_as_the_original() {
        // 0.1 (axis) * 8.267501 * 0.28 (default slider) = 0.2315 deg; a quarter through a scope
        let mut l = Look::default();
        l.turn(Vec2::new(-100.0, 0.0), 1.0);
        assert!((l.yaw.to_degrees() - 23.149).abs() < 1e-2);
        let mut s = Look::default();
        s.turn(Vec2::new(-100.0, 0.0), SCOPE_SENSITIVITY);
        assert!((s.yaw * 4.0 - l.yaw).abs() < 1e-5);
    }

    #[test]
    fn mouse_look_uses_the_sim_convention() {
        let mut l = Look::default();
        l.turn(Vec2::new(100.0, 0.0), 1.0); // right: yaw goes negative (wrapped)
        assert!((l.rotation() * Vec3::NEG_Z).x > 0.1);
        let mut l = Look::default();
        l.turn(Vec2::new(0.0, 100.0), 1.0); // down
        assert!(l.pitch < 0.0);
        l.turn(Vec2::new(0.0, 1e6), 1.0);
        assert!((l.pitch - (-80f32).to_radians()).abs() < 1e-6);
        l.turn(Vec2::new(0.0, -1e6), 1.0);
        assert!((l.pitch - 89f32.to_radians()).abs() < 1e-6);
    }
}
