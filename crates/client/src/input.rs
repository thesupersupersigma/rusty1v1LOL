//! Keyboard and mouse into `PlayerInput`. The default bindings are the original's, read from
//! `input_actions.ron` by Rewired action id (`RewiredConsts/Action.cs`, `docs/map/player.md` §5).
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_data::building::BuildingType;
use rusty1v1_data::combat::WeaponType;
use rusty1v1_data::input::{InputAction, InputActionsFile};
use rusty1v1_sim::PlayerInput;
use std::collections::{BTreeMap, HashSet};

use crate::pad::{ray_sphere, stick_degrees, Assist, LookState, Pad, SPHERE_HEIGHT, SPHERE_RADIUS};
use crate::profile::{Profile, Settings};
use crate::sim::Sim;
use rusty1v1_sim::player::Avatar;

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
    /// The pause menu's host button (Party).
    ClearBuilds,
    /// `DropWeapon` (48).
    DropWeapon,
    /// `OpenWheel` (32): the emote wheel (`emote_view.rs`).
    OpenWheel,
    /// `FastDiveToggle` (36): no keyboard or mouse binding in the original (a touch button only).
    FastDive,
    /// `Ability1` (52, Q) and `Ability2` (54, T): the champion's ability slots (Task 16).
    Ability(u8),
    /// Gamepad only (`pad.rs`): `ChangeControllerState` (25), B: building and combat swap.
    ChangeState,
    /// Gamepad only: `ScrollBuildings` (11) in the Shooting map, the bumpers; `true` the negative pole.
    Scroll(bool),
}

pub const BUILD_ORDER: [BuildingType; 4] = [
    BuildingType::Wall,
    BuildingType::Floor,
    BuildingType::Ramp,
    BuildingType::Roof,
];

/// Rewired action id (and axis direction) to client action. Ids without a client meaning
/// (traps, abilities, spectate, UI navigation) are `None`.
pub(crate) fn action(id: i32, negative: bool) -> Option<Action> {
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
        48 => Action::DropWeapon,
        32 => Action::OpenWheel,
        36 => Action::FastDive,
        52 => Action::Ability(0),
        54 => Action::Ability(1),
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

/// Rewired element names (as `input_actions.ron` spells them) other than single letters and digits.
const NAMED: [(&str, Binding); 12] = [
    ("Space", Binding::Key(KeyCode::Space)),
    ("Escape", Binding::Key(KeyCode::Escape)),
    ("Tab", Binding::Key(KeyCode::Tab)),
    ("LeftShift", Binding::Key(KeyCode::ShiftLeft)),
    ("RightShift", Binding::Key(KeyCode::ShiftRight)),
    ("LeftControl", Binding::Key(KeyCode::ControlLeft)),
    ("RightControl", Binding::Key(KeyCode::ControlRight)),
    ("LeftAlt", Binding::Key(KeyCode::AltLeft)),
    ("RightAlt", Binding::Key(KeyCode::AltRight)),
    ("LeftButton", Binding::Mouse(MouseButton::Left)),
    ("RightButton", Binding::Mouse(MouseButton::Right)),
    ("MiddleButton", Binding::Mouse(MouseButton::Middle)),
];

const LETTERS: [KeyCode; 26] = {
    use KeyCode::*;
    [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ]
};
const DIGITS: [KeyCode; 10] = {
    use KeyCode::*;
    [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ]
};

/// A Rewired element name (`W`, `1`, `Space`, `LeftButton`) as a Bevy key or button.
fn binding(element: &str) -> Option<Binding> {
    if let [c] = element.as_bytes() {
        return match c {
            b'A'..=b'Z' => Some(Binding::Key(LETTERS[usize::from(c - b'A')])),
            b'0'..=b'9' => Some(Binding::Key(DIGITS[usize::from(c - b'0')])),
            _ => None,
        };
    }
    NAMED.iter().find(|n| n.0 == element).map(|n| n.1)
}

/// The element name of a key or button (the settings' key bindings store these); `None` for keys this
/// client cannot bind.
pub fn element(b: Binding) -> Option<String> {
    let index = |list: &[KeyCode], k| list.iter().position(|x| *x == k);
    if let Binding::Key(k) = b {
        if let Some(i) = index(&LETTERS, k) {
            return Some(char::from(b'A' + i as u8).to_string());
        }
        if let Some(i) = index(&DIGITS, k) {
            return Some(i.to_string());
        }
    }
    NAMED.iter().find(|n| n.1 == b).map(|n| n.0.to_owned())
}

/// The key of an action's positive or negative pole in the settings' key bindings (`15+`, `14-`).
pub fn pole(id: i32, negative: bool) -> String {
    format!("{id}{}", if negative { '-' } else { '+' })
}

/// The elements bound to an action's pole: the player's (`overrides`, empty = unbound) else the
/// original's keyboard then mouse defaults (`<element>[range=..]{pos|neg}`).
pub fn elements(
    a: &InputAction,
    negative: bool,
    overrides: &BTreeMap<String, String>,
) -> Vec<String> {
    if let Some(e) = overrides.get(&pole(a.id, negative)) {
        return (!e.is_empty()).then(|| e.clone()).into_iter().collect();
    }
    a.bindings
        .keyboard
        .iter()
        .chain(&a.bindings.mouse)
        .filter(|t| t.ends_with("{neg}") == negative)
        .map(|t| t.split(['[', '{']).next().unwrap_or_default().to_owned())
        .collect()
}

#[derive(Resource, Debug, Default, PartialEq)]
pub struct Keymap(pub Vec<(Action, Binding)>);

impl Keymap {
    pub fn from_actions(file: &InputActionsFile) -> Self {
        Self::with(file, &BTreeMap::new())
    }

    /// The original's bindings with the player's own (`Settings::bindings`) in place of theirs.
    pub fn with(file: &InputActionsFile, overrides: &BTreeMap<String, String>) -> Self {
        let mut map = Vec::new();
        for a in &file.actions {
            for negative in [false, true] {
                let Some(act) = action(a.id, negative) else {
                    continue;
                };
                for element in elements(a, negative, overrides) {
                    match binding(&element) {
                        Some(b) => map.push((act, b)),
                        None => warn!(
                            "input_actions.ron: unknown element {element:?} for {}",
                            a.name
                        ),
                    }
                }
            }
        }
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

    pub fn just_released(
        &self,
        action: Action,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        self.bindings(action).any(|b| match b {
            Binding::Key(k) => keys.just_released(k),
            Binding::Mouse(m) => mouse.just_released(m),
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
    /// The emote picked on the wheel, sent with the next tick (`emote_view.rs`).
    pub emote: Option<u16>,
    /// The emote wheel has the mouse: no look, no shooting.
    pub wheel: bool,
    /// The gamepad's left stick (+y forward); it moves instead of the keys when it is off centre.
    pub stick: Vec2,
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
        self.stick = Vec2::ZERO;
    }

    /// The command for the next tick: edge actions go out once, held actions every tick.
    pub fn take(&mut self, yaw: f32, pitch: f32) -> PlayerInput {
        let down = |a: Action| self.held.contains(&a) || self.latched.contains(&a);
        let hit = |a: Action| self.latched.contains(&a);
        let axis =
            |plus: Action, minus: Action| f32::from(i8::from(down(plus)) - i8::from(down(minus)));
        let mouse = !self.editing && !self.wheel;
        let (move_x, move_y) = if self.stick == Vec2::ZERO {
            (
                axis(Action::Right, Action::Left),
                axis(Action::Forward, Action::Back),
            )
        } else {
            (self.stick.x, self.stick.y)
        };
        let input = PlayerInput {
            player: 0,
            move_x,
            move_y,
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
            clear_builds: hit(Action::ClearBuilds),
            drop_weapon: hit(Action::DropWeapon),
            emote: self.emote.take(),
            stop_emote: false,
            fast_dive: hit(Action::FastDive),
            ability: (0..2).find(|&i| hit(Action::Ability(i))),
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

/// Unity's mouse axis sensitivity (0.1 per count) * `MOUSE_SENSITIVITY_MODIFIER` 8.267501
/// (`InputCalculations.cs:229`): degrees per count at a sensitivity slider of 1.
const DEGREES_PER_COUNT: f32 = 0.1 * 8.267501;
/// Through a scope the sniper multiplier counts a quarter (`InputCalculations.cs:243`).
const SCOPE_FACTOR: f32 = 0.25;
/// Camera limits `vThirdPersonCamera` `yMinLimit` -89 (up) / `yMaxLimit` 80 (down, Unity sign).
const PITCH_UP_DEG: f32 = 89.0;
const PITCH_DOWN_DEG: f32 = -80.0;

/// Degrees per mouse count, x and y, the PC way (`InputCalculations.CalculateCameraRotation`,
/// `InputCalculations.cs:243, 283-296`): 0.1 * 8.267501 * the sensitivity slider of the axis
/// (`SettingsPanel.SensitivityX/Y`, 0.28 by default, `SettingsPanel.cs:381-382`), times the aim
/// multiplier while aiming (`ZoomedInMultiplier`) or the sniper multiplier * 0.25 through a scope
/// (`SniperZoomedInMultiplier`; it replaces the aim multiplier on PC), y negated with invert Y.
pub fn degrees_per_count(s: &Settings, aiming: bool, scoped: bool) -> Vec2 {
    let m = match (aiming, scoped) {
        (false, _) => 1.0,
        (true, true) => s.sniper_aim * SCOPE_FACTOR,
        (true, false) => s.aim,
    };
    let invert = if s.invert_y { -1.0 } else { 1.0 };
    Vec2::new(s.sensitivity[0], s.sensitivity[1] * invert) * DEGREES_PER_COUNT * m
}

impl Look {
    /// `delta` in mouse counts, +x right, +y down; `degrees` per count ([`degrees_per_count`]).
    pub fn turn(&mut self, delta: Vec2, degrees: Vec2) {
        let k = degrees * std::f32::consts::PI / 180.0;
        self.yaw = (self.yaw - delta.x * k.x).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - delta.y * k.y)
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
#[allow(clippy::too_many_arguments)]
fn grab_cursor(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keymap: Res<Keymap>,
    mut cursor: Single<&mut CursorOptions>,
    mut grab: ResMut<Grab>,
    pointer: Option<Res<crate::ui::Pointer>>,
    screens: Option<Res<crate::matchui::MatchUi>>,
    pad: Res<crate::pad::Pad>,
) {
    // A click on a menu button, or while a match screen has the mouse, is the screen's.
    let screen = screens.as_ref().is_some_and(|s| s.result || s.settings);
    let ui_owns = pointer.is_some_and(|p| p.over_ui) || screen || screens.is_some_and(|s| s.paused);
    // Start pauses and resumes (`Pause` 17 in both gamepad maps); in a browser the page may refuse the
    // pointer lock without a click.
    let start = pad.just_pressed(Action::Release);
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

    if captured && (start || keymap.just_pressed(Action::Release, &keys, &mouse)) {
        set_grab(&mut cursor, false);
    } else if !captured && mouse.just_pressed(MouseButton::Left) && !ui_owns {
        set_grab(&mut cursor, true);
        grab.swallow = true;
    } else if !captured && start && !screen {
        set_grab(&mut cursor, true);
    }
    if grab.swallow && !mouse.pressed(MouseButton::Left) && !mouse.just_pressed(MouseButton::Left) {
        grab.swallow = false;
    }
    grab.captured = captured;
}

/// Degrees per mouse count right now: the settings, aiming, through a scope.
fn sensitivity(sim: &Sim, settings: &Settings) -> Vec2 {
    let aiming = sim.world().avatar(sim.me).filter(|a| a.aim.aiming);
    let scoped = aiming.is_some_and(|a| {
        a.weapons
            .get(usize::from(a.slot))
            .is_some_and(|w| sim.world().cfg.kit[w.def].zoom.has_scope)
    });
    degrees_per_count(settings, aiming.is_some(), scoped)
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
    profile: Res<Profile>,
    mut controls: ResMut<Controls>,
    mut look: ResMut<Look>,
    pad: Res<Pad>,
    mut assist: ResMut<Assist>,
    game: Option<Res<crate::boot::Game>>,
    time: Res<Time<Virtual>>,
    mut memory: Local<PadMemory>,
) {
    if sim.scripted() {
        return;
    }
    if !grab.captured {
        controls.release_all();
        assist.stop();
        return;
    }
    if !controls.wheel {
        look.turn(motion.delta, sensitivity(&sim, &profile.settings));
    }
    controls.begin_frame();
    for &(action, b) in &keymap.0 {
        let (held, just) = match b {
            Binding::Key(k) => (keys.pressed(k), keys.just_pressed(k)),
            Binding::Mouse(m) if !grab.swallow => (mouse.pressed(m), mouse.just_pressed(m)),
            Binding::Mouse(_) => (false, false),
        };
        controls.observe(action, held, just);
    }
    if let Some(game) = game {
        let accel = &game.data.player.look_acceleration;
        let s = &profile.settings;
        let dt = (time.delta_secs(), time.relative_speed());
        pad_input(
            &pad,
            &sim,
            s,
            accel,
            dt,
            &mut controls,
            &mut look,
            &mut assist,
            &mut memory,
        );
    }
    // Mouse wheel (inferred, `player.md` §5): cycles build pieces while building, else weapons; not
    // with "Scroll wheel reset" on (`PlayerBuildingManager.cs:400`, `WeaponsController.cs:1661`).
    if wheel.delta.y != 0.0 && !profile.settings.scroll_wheel_reset {
        let step: usize = if wheel.delta.y < 0.0 { 1 } else { 3 };
        if let Some(a) = sim.world().avatar(sim.me) {
            let next = match a.building {
                Some(kind) => {
                    let i = BUILD_ORDER.iter().position(|&k| k == kind).unwrap_or(0);
                    Action::Build(BUILD_ORDER[(i + step) % BUILD_ORDER.len()])
                }
                // The next slot the mode lets the player pick (`WeaponsController.cs:1715`).
                None => Action::Slot(cycle(&sim, a, step == 1, 0)),
            };
            controls.observe(next, false, true);
        }
    }
}

/// The next (or previous) weapon slot from the current one, at `min` or above, that holds a weapon the
/// mode allows (`WeaponsController.cs:1660-1720`): the current one when there is none.
fn cycle(sim: &Sim, a: &Avatar, forward: bool, min: usize) -> u8 {
    let w = sim.world();
    let n = a.weapons.len().max(1);
    let back = if forward { 1 } else { n - 1 };
    let pickable = |i: &usize| {
        *i >= min
            && a.weapons.get(*i).is_some_and(|s| {
                w.cfg.mode.allow_sniper || w.cfg.kit[s.def].weapon_type != WeaponType::SniperRifle
            })
    };
    (1..=n)
        .map(|k| (usize::from(a.slot) + back * k) % n)
        .find(pickable)
        .unwrap_or(usize::from(a.slot)) as u8
}

/// What the gamepad needs remembered across frames: the weapon before the pickaxe
/// (`_weaponIndexBeforeSwitchingToPickaxe`) and the last building piece (`currentBuildingType`; Wall
/// until one is picked, inferred).
#[derive(Default)]
pub struct PadMemory {
    before_pickaxe: Option<u8>,
    last_build: Option<BuildingType>,
}

/// The gamepad into `Controls` and `Look` (`pad.rs`).
#[allow(clippy::too_many_arguments)]
fn pad_input(
    pad: &Pad,
    sim: &Sim,
    s: &Settings,
    accel: &rusty1v1_data::player::LookAccelerationParams,
    dt: (f32, f32),
    controls: &mut Controls,
    look: &mut Look,
    assist: &mut Assist,
    memory: &mut PadMemory,
) {
    let w = sim.world();
    let Some(a) = w.avatar(sim.me) else { return };
    if a.slot != 0 {
        memory.before_pickaxe = Some(a.slot);
    }
    if a.building.is_some() {
        memory.last_build = a.building;
    }
    for &act in pad.held.union(&pad.pressed) {
        let just = pad.pressed.contains(&act);
        match act {
            // The pickaxe button on the pickaxe goes back to the weapon before it
            // (`WeaponsController.HandlePickaxeSlotButtonPress`, `:1603-1611`).
            Action::Slot(0) if a.slot == 0 && a.building.is_none() => {
                if let Some(slot) = memory.before_pickaxe.filter(|_| just) {
                    controls.observe(Action::Slot(slot), false, true);
                }
            }
            // B's release: to the last piece from combat (`BuildingManager.cs:169-175`), to the weapon
            // in hand from building (`WeaponsController.cs:1564-1570`).
            Action::ChangeState => {
                let to = match a.building {
                    Some(_) => Action::Slot(a.slot),
                    None => Action::Build(memory.last_build.unwrap_or(BuildingType::Wall)),
                };
                controls.observe(to, false, true);
            }
            // The positive bumper goes one slot back, the negative one forward, never to the pickaxe
            // with a gamepad (`WeaponsController.cs:1670-1700`).
            Action::Scroll(negative) if just => {
                controls.observe(Action::Slot(cycle(sim, a, negative, 1)), false, true);
            }
            Action::Scroll(_) => {}
            _ => controls.observe(act, pad.held.contains(&act), just),
        }
    }
    controls.stick = pad.left;
    if controls.wheel || !a.alive {
        assist.stop();
        return;
    }
    let scoped = a.aim.aiming
        && a.weapons
            .get(usize::from(a.slot))
            .is_some_and(|w2| w.cfg.kit[w2.def].zoom.has_scope);
    let st = LookState {
        aiming: a.aim.aiming,
        scoped,
        building: a.building.is_some(),
        editing: controls.editing,
    };
    // `dt.1`: `Time.timeScale`, once more on top of the scaled frame time (`InputCalculations.cs:93-94`): the
    // stick turns slower still in the match end's slow motion.
    let deg = stick_degrees(pad.right, &s.pad, s.sniper_aim, accel, st, dt.0) * dt.1;
    // `WeaponsController.AllowCameraMovement`: on a target, the magnetic assist's move is the whole turn.
    let legacy = s.pad.legacy_aim_assist.then_some(dt.0);
    if legacy.is_none() || assist.pending().is_none() {
        look.turn(Vec2::new(deg.x, -deg.y), Vec2::ONE);
    }
    if pad.last_used && s.pad.auto_aim && a.building.is_none() {
        let shooting = pad.held.contains(&Action::Fire);
        aim_assist(sim, a, look, assist, deg, shooting, scoped, legacy);
    } else {
        assist.stop();
    }
}

/// `WeaponsController.HandleAimAssist` with a gamepad (`AimAssistEngager.IsAimAssistEnabled`: the
/// gamepad used last, "Aim assist" on) for a weapon that `UsesAimAssist`: the crosshair ray from the
/// shoot ray pose along the view, the weapon's range, must reach an enemy's `AutoAim` sphere before
/// any building or map collider (`_autoAimMask`: AutoAim, buildings, ground; not the barrier).
/// Teammates and the player have the sphere off (`PlayerController.cs:434, 442`).
#[allow(clippy::too_many_arguments)]
fn aim_assist(
    sim: &Sim,
    a: &Avatar,
    look: &mut Look,
    assist: &mut Assist,
    input: Vec2,
    shooting: bool,
    scoped: bool,
    legacy: Option<f32>,
) {
    let w = sim.world();
    let cfg = &w.cfg;
    let Some(def) = a
        .weapons
        .get(usize::from(a.slot))
        .map(|s| &cfg.kit[s.def])
        .filter(|d| d.uses_aim_assist)
    else {
        assist.stop();
        return;
    };
    // Last frame's move turns the camera first, not a sniper's unless scoped (`WeaponsController.cs:
    // 400-403`, before `HandleAimAssist`).
    if let Some(m) = assist.pending() {
        if def.weapon_type != WeaponType::SniperRifle || scoped {
            look.turn(Vec2::new(m.x, -m.y), Vec2::ONE);
        }
    }
    let view = sim.camera(a.eye(cfg), look.yaw, look.pitch, 1.0);
    let c = &cfg.player.camera;
    let o = view.on_axis(if a.aim.aiming {
        c.aimed_shot_ray_offset
    } else {
        c.shot_ray_offset
    });
    let wall = w.solid_ray(o, view.forward, def.range).unwrap_or(def.range);
    let team = |id| w.game.as_ref().and_then(|g| g.team_of(id));
    let mine = team(a.id);
    let hit = w
        .avatars
        .iter()
        .filter(|e| e.id != a.id && e.alive && (mine.is_none() || team(e.id) != mine))
        .filter_map(|e| {
            let centre = e.pos + Vec3::Y * SPHERE_HEIGHT;
            let t = ray_sphere(o, view.forward, centre, SPHERE_RADIUS).filter(|t| *t <= wall)?;
            Some((t, (e.id, e.pos, centre, e.eye(cfg))))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0));
    match hit {
        Some((_, target)) => {
            assist.track(&view, a.pos, target, input, shooting, legacy);
        }
        None => assist.stop(),
    }
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Keymap>()
            .init_resource::<Controls>()
            .init_resource::<Look>()
            .init_resource::<Grab>()
            .init_resource::<Pad>()
            .init_resource::<Assist>()
            // Before `Sim::advance`, so this frame's input reaches this frame's ticks.
            .add_systems(
                PreUpdate,
                (
                    crate::pad::read,
                    grab_cursor,
                    collect,
                    crate::emote_view::wheel_input,
                )
                    .chain()
                    .after(bevy::input::InputSystems)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                PreUpdate,
                crate::pad::raw_axes.before(bevy::input::InputSystems),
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
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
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
        let s = Settings::default();
        let k = degrees_per_count(&s, false, false);
        assert!((k.x - 0.231_49).abs() < 1e-4 && k.x == k.y);
        assert_eq!(degrees_per_count(&s, true, false), k, "aim multiplier 1");
        assert_eq!(degrees_per_count(&s, true, true), k * 0.25);
        let mut l = Look::default();
        l.turn(Vec2::new(-100.0, 0.0), k);
        assert!((l.yaw.to_degrees() - 23.149).abs() < 1e-2);
    }

    #[test]
    fn the_settings_steer_the_look() {
        let s = Settings {
            sensitivity: [0.5, 0.25],
            aim: 0.8,
            sniper_aim: 2.0,
            invert_y: true,
            ..Settings::default()
        };
        let base = 0.1 * 8.267501;
        let k = degrees_per_count(&s, false, false);
        assert!((k.x - 0.5 * base).abs() < 1e-6 && (k.y + 0.25 * base).abs() < 1e-6);
        // Aiming takes the aim multiplier; through a scope the sniper one, a quarter of it, instead.
        assert!((degrees_per_count(&s, true, false).x - 0.4 * base).abs() < 1e-6);
        assert!((degrees_per_count(&s, true, true).x - 0.25 * base).abs() < 1e-6);
        // Invert Y: the mouse going down looks up.
        let mut l = Look::default();
        l.turn(Vec2::new(0.0, 100.0), k);
        assert!(l.pitch > 0.0);
        assert!((l.pitch.to_degrees() - 25.0 * base).abs() < 1e-3);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn rebound_keys_replace_the_originals_and_name_back() {
        let file = &data().input_actions;
        let mut over = BTreeMap::new();
        over.insert(pole(0, false), "J".to_owned()); // Jump
        over.insert(pole(20, false), String::new()); // Reload: unbound
        let m = Keymap::with(file, &over);
        assert_eq!(m.label(Action::Jump), "J");
        assert_eq!(m.label(Action::Reload), "-");
        assert_eq!(
            m.label(Action::Forward),
            "W",
            "the others keep the original's"
        );
        for b in [
            Binding::Key(KeyCode::KeyQ),
            Binding::Key(KeyCode::Digit7),
            Binding::Key(KeyCode::ShiftLeft),
            Binding::Mouse(MouseButton::Right),
        ] {
            assert_eq!(element(b).and_then(|e| binding(&e)), Some(b));
        }
        assert_eq!(element(Binding::Key(KeyCode::F13)), None);
    }

    #[test]
    fn mouse_look_uses_the_sim_convention() {
        let k = Vec2::splat(0.2315);
        let mut l = Look::default();
        l.turn(Vec2::new(100.0, 0.0), k); // right: yaw goes negative (wrapped)
        assert!((l.rotation() * Vec3::NEG_Z).x > 0.1);
        let mut l = Look::default();
        l.turn(Vec2::new(0.0, 100.0), k); // down
        assert!(l.pitch < 0.0);
        l.turn(Vec2::new(0.0, 1e6), k);
        assert!((l.pitch - (-80f32).to_radians()).abs() < 1e-6);
        l.turn(Vec2::new(0.0, -1e6), k);
        assert!((l.pitch - 89f32.to_radians()).abs() < 1e-6);
    }
}
