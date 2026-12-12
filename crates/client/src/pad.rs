//! Gamepads (`docs/port/client.md` "Input devices"): the original's Rewired gamepad maps (`gamepad_default`
//! and `gamepad_shooting` in `input_actions.ron`, from `Input Manager.prefab`), the controller look
//! (`InputCalculations.ControllerInput`) and the follower aim assist (`AimAssistEnemyFollower`). All of it
//! ends in `Controls` and `Look` (`input.rs`): the sim only ever sees `PlayerInput`.
use bevy::input::gamepad::{Gamepad, GamepadAxis, GamepadButton};
use bevy::prelude::*;
use rusty1v1_data::input::{InputAction, InputActionsFile};
use rusty1v1_data::player::LookAccelerationParams;
use rusty1v1_sim::camera::Camera;
use std::collections::{BTreeMap, HashSet};

use crate::input::{action, Action};
use crate::profile::PadSettings;

/// Rewired Gamepad Template element names (`tools/scripts/player_rewired.py` `GP`) as Bevy buttons; Bevy
/// calls the bumpers `LeftTrigger`/`RightTrigger` and the triggers `LeftTrigger2`/`RightTrigger2`.
pub const ELEMENTS: [(&str, GamepadButton); 16] = [
    ("A/Cross", GamepadButton::South),
    ("B/Circle", GamepadButton::East),
    ("X/Square", GamepadButton::West),
    ("Y/Triangle", GamepadButton::North),
    ("LeftBumper", GamepadButton::LeftTrigger),
    ("RightBumper", GamepadButton::RightTrigger),
    ("LeftTrigger", GamepadButton::LeftTrigger2),
    ("RightTrigger", GamepadButton::RightTrigger2),
    ("Back/Select", GamepadButton::Select),
    ("Start", GamepadButton::Start),
    ("LeftStickButton", GamepadButton::LeftThumb),
    ("RightStickButton", GamepadButton::RightThumb),
    ("DPadUp", GamepadButton::DPadUp),
    ("DPadRight", GamepadButton::DPadRight),
    ("DPadDown", GamepadButton::DPadDown),
    ("DPadLeft", GamepadButton::DPadLeft),
];

/// `InputBehavior` Default `_buttonDeadZone`: an analog button (a trigger) is down above half way.
const BUTTON_DEAD_ZONE: f32 = 0.5;
/// Edit is a 0.2 s hold on a gamepad (`GetButtonTimedPressDown(7, 0.2f)`, `EditingManager.cs:339`).
const EDIT_HOLD: f32 = 0.2;
/// `InputConstants.SENSITIVITY_BASE_MODIFIER` (`InputCalculations.cs:11`).
const BASE: f32 = 11.4192;

pub fn button(element: &str) -> Option<GamepadButton> {
    ELEMENTS.iter().find(|e| e.0 == element).map(|e| e.1)
}

pub fn element(b: GamepadButton) -> Option<&'static str> {
    ELEMENTS.iter().find(|e| e.1 == b).map(|e| e.0)
}

/// A button as the bindings page writes it: the Xbox letters the default glyphs show (inferred: the
/// `GlyphsSettings.asset` sprites are not converted, so text stands in for them).
pub fn label(element: &str) -> &str {
    match element {
        "A/Cross" => "A",
        "B/Circle" => "B",
        "X/Square" => "X",
        "Y/Triangle" => "Y",
        "LeftBumper" => "LB",
        "RightBumper" => "RB",
        "LeftTrigger" => "LT",
        "RightTrigger" => "RT",
        "LeftStickButton" => "LS",
        "RightStickButton" => "RS",
        "DPadUp" => "D-Pad Up",
        "DPadRight" => "D-Pad Right",
        "DPadDown" => "D-Pad Down",
        "DPadLeft" => "D-Pad Left",
        "Back/Select" => "Back",
        e => e,
    }
}

/// The key of an action's pole in map category `cat` (0 Default = building, 1 Shooting) in
/// `PadSettings::bindings`: `1:18+`.
pub fn pole(cat: u8, id: i32, negative: bool) -> String {
    format!("{cat}:{}", crate::input::pole(id, negative))
}

/// The buttons bound to an action's pole in map `cat`: the player's (`overrides`, empty = unbound) else
/// the original's. Stick axes (`[range=..]`) are read as sticks, not here. The export leaves the pole off
/// buttons; the one negative button is `ScrollBuildings`' RightBumper (`_axisContribution` 1 in
/// `Input Manager.prefab`'s Shooting map).
pub fn elements(
    a: &InputAction,
    cat: u8,
    negative: bool,
    overrides: &BTreeMap<String, String>,
) -> Vec<String> {
    if let Some(e) = overrides.get(&pole(cat, a.id, negative)) {
        return (!e.is_empty()).then(|| e.clone()).into_iter().collect();
    }
    let list = if cat == 0 {
        &a.bindings.gamepad_default
    } else {
        &a.bindings.gamepad_shooting
    };
    list.iter()
        .filter(|t| !t.contains('['))
        .filter(|t| (a.id == 11 && t.as_str() == "RightBumper") == negative)
        .cloned()
        .collect()
}

/// What a gamepad action does here: the keyboard's meaning, plus `ScrollBuildings` (the bumpers change
/// weapon in the Shooting map) and `ChangeControllerState` (B switches building and combat).
fn pad_action(id: i32, negative: bool) -> Option<Action> {
    match id {
        11 => Some(Action::Scroll(negative)),
        25 => Some(Action::ChangeState),
        _ => action(id, negative),
    }
}

/// Both maps, Default (building) then Shooting, as (action, button).
pub fn maps(
    file: &InputActionsFile,
    overrides: &BTreeMap<String, String>,
) -> [Vec<(Action, GamepadButton)>; 2] {
    [0, 1].map(|cat| {
        let mut map = Vec::new();
        for a in &file.actions {
            for negative in [false, true] {
                let Some(act) = pad_action(a.id, negative) else {
                    continue;
                };
                for e in elements(a, cat, negative, overrides) {
                    if let Some(b) = button(&e) {
                        map.push((act, b));
                    }
                }
            }
        }
        map
    })
}

/// The first gamepad this frame, as actions (`maxJoysticksPerPlayer` 1).
#[derive(Resource, Debug, Default)]
pub struct Pad {
    /// `InputManager.IsControllerConnected`.
    pub connected: bool,
    /// `IsPhysicalControllerLastUsed`: the gamepad was used last, not the keyboard or the mouse.
    pub last_used: bool,
    pub held: HashSet<Action>,
    pub pressed: HashSet<Action>,
    pub released: HashSet<Action>,
    /// Sticks, -1..1 each axis, +y up (`GetAxisRaw` 14/15, `GetAxis` 12/13).
    pub left: Vec2,
    pub right: Vec2,
    /// The map in force: Shooting in combat, Default while building (`PlayerController.stateToCategory`,
    /// `PlayerController.cs:366-380`; `ChangeState` switches it, `:583-585`).
    pub shooting: bool,
    edit_down: bool,
    edit_held: f32,
    change_down: bool,
    change_from_edit: bool,
    pub map: [Vec<(Action, GamepadButton)>; 2],
}

impl Pad {
    pub fn just_pressed(&self, a: Action) -> bool {
        self.pressed.contains(&a)
    }

    /// One frame: `value` reads a button (0..1), `editing` is edit mode.
    pub fn update(&mut self, value: impl Fn(GamepadButton) -> f32, editing: bool, dt: f32) {
        let map = &self.map[usize::from(self.shooting)];
        let mut held: HashSet<Action> = map
            .iter()
            .filter(|(_, b)| value(*b) > BUTTON_DEAD_ZONE)
            .map(|(a, _)| *a)
            .collect();
        // B is Edit and Switch mode (`ChangeControllerState`) in both maps. Edit: a 0.2 s hold, or a
        // press in edit mode (it confirms, `EditingManager.cs:219`). Switch mode: the release
        // (`PlayerController.ChangeStatePressed`, `GetButtonUp(25)`), not while editing
        // (`isChangingStateAllowed`, `EditingManager.cs:51, 398`).
        let edit = held.remove(&Action::Edit);
        let change = held.remove(&Action::ChangeState);
        let was = std::mem::take(&mut self.held);
        self.pressed = held.difference(&was).copied().collect();
        self.released = was.difference(&held).copied().collect();
        self.held = held;
        if edit {
            let before = self.edit_held;
            self.edit_held += dt;
            let fire = if editing {
                !self.edit_down
            } else {
                before < EDIT_HOLD && self.edit_held >= EDIT_HOLD
            };
            if fire {
                self.pressed.insert(Action::Edit);
            }
        } else {
            self.edit_held = 0.0;
        }
        if change && !self.change_down {
            self.change_from_edit = editing;
        }
        if self.change_down && !change && !editing && !self.change_from_edit {
            self.pressed.insert(Action::ChangeState);
        }
        (self.edit_down, self.change_down) = (edit, change);
    }
}

/// Reads the first gamepad into `Pad` before `input::collect`.
#[allow(clippy::too_many_arguments)]
pub fn read(
    pads: Query<&Gamepad>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    game: Option<Res<crate::boot::Game>>,
    profile: Res<crate::profile::Profile>,
    sim: Res<crate::sim::Sim>,
    controls: Res<crate::input::Controls>,
    time: Res<Time>,
    mut pad: ResMut<Pad>,
) {
    if let Some(game) = game.filter(|g| profile.is_changed() || g.is_added()) {
        pad.map = maps(&game.data.input_actions, &profile.settings.pad.bindings);
    }
    pad.shooting = sim
        .world()
        .avatar(sim.me)
        .is_none_or(|a| a.building.is_none());
    let first = pads.iter().next();
    pad.connected = first.is_some();
    let read = |b| first.and_then(|g| g.get(b)).unwrap_or(0.0);
    let stick = |x, y| Vec2::new(read_axis(first, x), read_axis(first, y));
    pad.left = stick(GamepadAxis::LeftStickX, GamepadAxis::LeftStickY);
    pad.right = stick(GamepadAxis::RightStickX, GamepadAxis::RightStickY);
    pad.update(read, controls.editing, time.delta_secs());
    // The last device used decides the aim assist (`InputManager.GetLastUsedController`).
    if !pad.held.is_empty() || pad.left != Vec2::ZERO || pad.right != Vec2::ZERO {
        pad.last_used = true;
    } else if keys.get_just_pressed().next().is_some()
        || mouse.get_just_pressed().next().is_some()
        || motion.delta != Vec2::ZERO
    {
        pad.last_used = false;
    }
}

fn read_axis(pad: Option<&Gamepad>, axis: GamepadAxis) -> f32 {
    pad.and_then(|g| g.get(axis)).unwrap_or(0.0)
}

/// What the look depends on besides the stick.
#[derive(Debug, Clone, Copy, Default)]
pub struct LookState {
    pub aiming: bool,
    pub scoped: bool,
    pub building: bool,
    pub editing: bool,
}

/// `LookAccelerationSettings.CalculateAcceleration` (the "New" settings `Instance` uses, the remote
/// factors at their default 1): `curve(|v| * deltaFactor) * accelerationFactor * sign(v)`.
fn accelerate(v: f32, a: &LookAccelerationParams) -> f32 {
    if v == 0.0 {
        return 0.0;
    }
    a.curve.evaluate(v.abs() * a.delta_factor) * a.acceleration_factor * v.signum()
}

/// Degrees the camera turns this frame for a right stick (+x right, +y up), the PC controller way:
/// `InputCalculations.ControllerInput` (`InputCalculations.cs:136-176`) then the controller branch of
/// `CalculateCameraRotation` (`:83-95`): x = stick * (s / 0.4) * 11.4192 * s, y the same * 0.5 * the Y
/// multiplier; aiming uses the aim sensitivity (a * a / 0.4) and through a scope the sniper multiplier
/// / 4; building and edit multipliers outside aiming; look acceleration (on by default) bends it by the
/// curve and doubles the per-frame rate; then * dt * 60 (120). A setting of 0 counts as its default
/// (`SetSensitivitySettings`, `:184-206`).
pub fn stick_degrees(
    stick: Vec2,
    s: &PadSettings,
    sniper_aim: f32,
    accel: &LookAccelerationParams,
    st: LookState,
    dt: f32,
) -> Vec2 {
    let or = |v: f32, d: f32| if v == 0.0 { d } else { v };
    let (sens, aim) = (or(s.sensitivity, 0.4), or(s.aim, 0.4));
    let k = sens / 0.4 * BASE;
    let mut v = Vec2::new(stick.x * k, stick.y * 0.5 * or(s.y_axis, 1.0) * k);
    v *= if st.aiming {
        aim * (aim / 0.4) * if st.scoped { sniper_aim * 0.25 } else { 1.0 }
    } else if st.editing {
        sens * or(s.edit, 1.0)
    } else if st.building {
        sens * or(s.build, 1.0)
    } else {
        sens
    };
    let mut per_frame = 60.0;
    if s.look_acceleration {
        v = Vec2::new(accelerate(v.x, accel), accelerate(v.y, accel));
        per_frame = 120.0;
    }
    v * dt * per_frame
}

/// `FollowerAimAssistSettings` the controller uses (`ControllerSettings.AimAssistSettings`,
/// `ControllerSettings.cs:24-28`: 40, 40, 2, 0.5, 0.5 and the constructor's 5, 100, 5), each under
/// `_aimAssistControllerMaximums` (`PolyPlayer.prefab`: 60, 60, 5, 1, 1, 8, 100, 100). Firebase's
/// `ControllerAimAssist` could replace them; not on disk (inferred: the defaults).
const FOLLOW_FORCE: Vec2 = Vec2::new(40.0, 40.0);
const MAX_FOLLOW: f32 = 2.0;
const DRAG_FORCE: Vec2 = Vec2::new(0.5, 0.5);
const MAGNET_FORCE: f32 = 5.0;
const MAX_ENEMY_DISTANCE: f32 = 100.0;
/// The `AutoAim` trigger sphere on every player (`PolyPlayer.prefab` #1601984538237284): radius 0.6 at
/// (0, 1.014, 0), scale 2.3013, under the root scaled 0.95.
pub const SPHERE_RADIUS: f32 = 0.6 * 2.3013 * 0.95;
pub const SPHERE_HEIGHT: f32 = 1.014 * 0.95;

/// A point in the camera's plane (`ProjectPointOnXYPlaneRelativeToMainCamera`).
fn project(cam: &Camera, p: Vec3) -> Vec2 {
    let d = p - cam.position;
    Vec2::new(d.dot(cam.right), d.dot(cam.up))
}

/// `LegacyMagneticAimAssist.ProjectIntervalOnVerticalLine`.
fn interval_on_vertical(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    if p.y > b.y {
        b - p
    } else if p.y < a.y {
        a - p
    } else {
        a.lerp(b, (p.y - a.y) / (b.y - a.y))
    }
}

/// `AimAssistEnemyFollower.GetMoveVector` for a target held since last frame: follow the target's move
/// across the screen (`EnemyFollowDirection`), resist the player's own look (`InputDragDirection`) and,
/// while shooting, pull sideways toward the body-to-head line (`EnemyMagnetDirection`). `me`, `enemy`:
/// the roots; `old_dir`: last frame's `enemy - me`; `input`: this frame's look in degrees; `sphere`,
/// `head`: the target's auto-aim sphere centre and head.
#[allow(clippy::too_many_arguments)]
pub fn follow(
    cam: &Camera,
    me: Vec3,
    enemy: Vec3,
    old_dir: Vec3,
    input: Vec2,
    shooting: bool,
    sphere: Vec3,
    head: Vec3,
) -> Vec2 {
    let dist = (enemy - me).length();
    if dist > MAX_ENEMY_DISTANCE || dist == 0.0 {
        return Vec2::ZERO;
    }
    let moved = (project(cam, enemy) - project(cam, me + old_dir)) / dist * FOLLOW_FORCE;
    let mut v = moved.clamp_length_max(MAX_FOLLOW) - input * DRAG_FORCE;
    if shooting {
        let mut o = interval_on_vertical(project(cam, sphere), project(cam, head), Vec2::ZERO);
        o.y = 0.0;
        v += o.lerp(Vec2::ZERO, o.length().min(1.0)) * MAGNET_FORCE / dist;
    }
    v
}

/// First distance along a unit ray at which it enters the sphere; 0 when it starts inside (the
/// `OverlapSphereNonAlloc` fallback, `WeaponsController.cs:1880-1886`).
pub fn ray_sphere(o: Vec3, d: Vec3, c: Vec3, r: f32) -> Option<f32> {
    let oc = o - c;
    if oc.length_squared() <= r * r {
        return Some(0.0);
    }
    let b = oc.dot(d);
    let disc = b * b - (oc.length_squared() - r * r);
    (b < 0.0 && disc >= 0.0).then(|| -b - disc.sqrt())
}

/// The follower's memory between frames (`_lastRaycastHitCollider`, `_oldEnemyDirection`,
/// `_lastFrameIndex`) and `WeaponsController._isAutoAiming` / `_moveVector`.
#[derive(Resource, Debug, Default)]
pub struct Assist {
    target: Option<u32>,
    old_dir: Vec3,
    active: bool,
    pub moving: Vec2,
}

impl Assist {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// The move to apply, while aiming at a target (`_isAutoAiming`).
    pub fn pending(&self) -> Option<Vec2> {
        self.active.then_some(self.moving)
    }

    /// One frame with `target` (its root, sphere centre and head) under the crosshair: the move vector.
    #[allow(clippy::too_many_arguments)]
    pub fn track(
        &mut self,
        cam: &Camera,
        me: Vec3,
        target: (u32, Vec3, Vec3, Vec3),
        input: Vec2,
        shooting: bool,
    ) -> Vec2 {
        let (id, enemy, sphere, head) = target;
        let same = self.active && self.target == Some(id);
        let old = self.old_dir;
        self.target = Some(id);
        self.old_dir = enemy - me;
        self.active = true;
        self.moving = if same {
            follow(cam, me, enemy, old, input, shooting, sphere, head)
        } else {
            Vec2::ZERO
        };
        self.moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::tests::data;
    use rusty1v1_data::building::BuildingType;

    fn pad() -> Pad {
        Pad {
            map: maps(&data().input_actions, &BTreeMap::new()),
            shooting: true,
            ..Pad::default()
        }
    }

    fn with(buttons: &[GamepadButton]) -> impl Fn(GamepadButton) -> f32 + '_ {
        move |b| if buttons.contains(&b) { 1.0 } else { 0.0 }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_original_maps_by_mode() {
        use GamepadButton as B;
        let mut p = pad();
        // Shooting map: RT shoots, LT aims, X reloads and interacts, A jumps, RS crouches,
        // DPad left the pickaxe, down the emote wheel, up drops, Y the first ability, Start pauses.
        p.update(
            with(&[B::RightTrigger2, B::LeftTrigger2, B::West]),
            false,
            0.016,
        );
        for a in [
            Action::Fire,
            Action::Place,
            Action::Aim,
            Action::Reload,
            Action::Interact,
        ] {
            assert!(p.held.contains(&a) && p.pressed.contains(&a), "{a:?}");
        }
        assert!(!p.held.contains(&Action::Build(BuildingType::Wall)));
        // Building map: the triggers and bumpers are the pieces and place them; X is ability 2.
        p.shooting = false;
        p.update(with(&[B::RightTrigger2, B::West]), false, 0.016);
        assert!(p.held.contains(&Action::Build(BuildingType::Wall)));
        assert!(p.held.contains(&Action::Place) && !p.held.contains(&Action::Fire));
        assert!(p.held.contains(&Action::Ability(1)) && !p.held.contains(&Action::Reload));
        // Released: what was held and is not.
        p.update(with(&[]), false, 0.016);
        assert!(p.released.contains(&Action::Build(BuildingType::Wall)));
        let one = |p: &mut Pad, b| {
            p.update(with(&[b]), false, 0.016);
            let got = p.held.iter().copied().collect::<Vec<_>>();
            p.update(with(&[]), false, 0.016);
            got
        };
        let mut p = pad();
        assert_eq!(one(&mut p, B::South), [Action::Jump]);
        assert_eq!(one(&mut p, B::DPadLeft), [Action::Slot(0)]);
        assert_eq!(one(&mut p, B::DPadDown), [Action::OpenWheel]);
        assert_eq!(one(&mut p, B::DPadUp), [Action::DropWeapon]);
        assert_eq!(one(&mut p, B::North), [Action::Ability(0)]);
        assert_eq!(one(&mut p, B::Start), [Action::Release]);
        let mut got = one(&mut p, B::RightThumb);
        got.sort_by_key(|a| format!("{a:?}"));
        assert_eq!(got, [Action::Crouch, Action::ResetEdit]);
        // The bumpers change weapon in the Shooting map: LeftBumper the positive pole.
        assert_eq!(one(&mut p, B::LeftTrigger), [Action::Scroll(false)]);
        assert_eq!(one(&mut p, B::RightTrigger), [Action::Scroll(true)]);
        // A trigger is down past half way (`_buttonDeadZone` 0.5).
        p.update(
            |b| if b == B::RightTrigger2 { 0.4 } else { 0.0 },
            false,
            0.016,
        );
        assert!(!p.held.contains(&Action::Fire));
        p.update(
            |b| if b == B::RightTrigger2 { 0.6 } else { 0.0 },
            false,
            0.016,
        );
        assert!(p.held.contains(&Action::Fire));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn b_taps_switch_mode_and_holds_edit() {
        let b = with(&[GamepadButton::East]);
        let none = with(&[]);
        let mut p = pad();
        // A tap (0.1 s): no edit, the release switches mode.
        p.update(&b, false, 0.05);
        p.update(&b, false, 0.05);
        assert!(!p.just_pressed(Action::Edit));
        p.update(&none, false, 0.05);
        assert!(p.just_pressed(Action::ChangeState));
        // A hold: edit once at 0.2 s (0.1 + 0.1 crosses it), and the release does not switch while
        // editing.
        p.update(&b, false, 0.1);
        assert!(!p.just_pressed(Action::Edit));
        p.update(&b, false, 0.1);
        assert!(p.just_pressed(Action::Edit));
        p.update(&b, true, 0.1);
        assert!(!p.just_pressed(Action::Edit), "once");
        p.update(&none, true, 0.05);
        assert!(!p.just_pressed(Action::ChangeState));
        // In edit mode a press confirms at once; its release does not switch either.
        p.update(&b, true, 0.01);
        assert!(p.just_pressed(Action::Edit));
        p.update(&none, false, 0.01);
        assert!(!p.just_pressed(Action::ChangeState));
        // A hold with nothing to edit (edit refused, still not editing): the release switches.
        p.update(&b, false, 0.25);
        p.update(&none, false, 0.01);
        assert!(p.just_pressed(Action::ChangeState));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn rebound_buttons_replace_the_originals() {
        let file = &data().input_actions;
        let mut over = BTreeMap::new();
        over.insert(pole(1, 0, false), "Y/Triangle".to_owned()); // Jump in combat
        over.insert(pole(1, 20, false), String::new()); // Reload: none
        let [building, shooting] = maps(file, &over);
        let has = |m: &[(Action, GamepadButton)], a, b| m.contains(&(a, b));
        assert!(has(&shooting, Action::Jump, GamepadButton::North));
        assert!(!has(&shooting, Action::Jump, GamepadButton::South));
        assert!(!shooting.iter().any(|x| x.0 == Action::Reload));
        assert!(
            has(&building, Action::Jump, GamepadButton::South),
            "the other map keeps A"
        );
        for (name, b) in ELEMENTS {
            assert_eq!(button(element(b).unwrap()), Some(b), "{name}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_stick_turns_as_far_as_the_original() {
        let accel = data().player.look_acceleration.clone();
        let off = PadSettings {
            look_acceleration: false,
            ..PadSettings::default()
        };
        let st = LookState::default();
        // Full right at 60 fps, defaults: 1 * (0.35 / 0.4) * 11.4192 * 0.35 = 3.49713 deg/frame.
        let d = stick_degrees(Vec2::X, &off, 1.0, &accel, st, 1.0 / 60.0);
        assert!((d.x - 3.497_13).abs() < 1e-4 && d.y == 0.0, "{d}");
        // Up: half of it (y * 0.5).
        let d = stick_degrees(Vec2::Y, &off, 1.0, &accel, st, 1.0 / 60.0);
        assert!((d.y - 1.748_56).abs() < 1e-4, "{d}");
        // Aiming: 0.875 * 11.4192 * 0.28 * (0.28 / 0.4) = 1.95836; a scope at 2: * 0.5.
        let aim = LookState { aiming: true, ..st };
        let d = stick_degrees(Vec2::X, &off, 1.0, &accel, aim, 1.0 / 60.0);
        assert!((d.x - 1.958_36).abs() < 1e-4, "{d}");
        let scoped = LookState {
            scoped: true,
            ..aim
        };
        let d2 = stick_degrees(Vec2::X, &off, 2.0, &accel, scoped, 1.0 / 60.0);
        assert!((d2.x - d.x * 0.5).abs() < 1e-5);
        // Build multiplier 2 while building; 0 counts as the default 1 (`SetSensitivitySettings`).
        let b = PadSettings {
            build: 2.0,
            edit: 0.0,
            ..off.clone()
        };
        let build = LookState {
            building: true,
            ..st
        };
        assert!(
            (stick_degrees(Vec2::X, &b, 1.0, &accel, build, 1.0 / 60.0).x - 6.994_26).abs() < 1e-3
        );
        let edit = LookState {
            editing: true,
            ..st
        };
        assert!(
            (stick_degrees(Vec2::X, &b, 1.0, &accel, edit, 1.0 / 60.0).x - 3.497_13).abs() < 1e-4
        );
        // Look acceleration: curve(3.49713 * 4 = 13.9885) * 1, * dt * 120. The curve is 2 at 12.3389
        // and 3 at 15.25, so the value is between, and the turn between 4 and 6 degrees a frame.
        let on = PadSettings::default();
        let d = stick_degrees(Vec2::X, &on, 1.0, &accel, st, 1.0 / 60.0);
        let c = accel.curve.evaluate(3.497_13 * 4.0);
        assert!(
            (d.x - c * 2.0).abs() < 1e-4 && (2.0..3.0).contains(&c),
            "{d} {c}"
        );
        assert_eq!(
            stick_degrees(Vec2::ZERO, &on, 1.0, &accel, st, 0.016),
            Vec2::ZERO
        );
    }

    fn camera() -> Camera {
        // At the origin looking down -Z: right +X, up +Y.
        Camera {
            position: Vec3::ZERO,
            forward: Vec3::NEG_Z,
            right: Vec3::X,
            up: Vec3::Y,
            fov_deg: 60.0,
        }
    }

    #[test]
    fn the_follower_tracks_a_moving_target() {
        let cam = camera();
        let me = Vec3::ZERO;
        let mut a = Assist::default();
        let target = |x: f32| {
            (
                7,
                Vec3::new(x, 0.0, -10.0),
                Vec3::new(x, SPHERE_HEIGHT, -10.0),
                Vec3::new(x, 1.6, -10.0),
            )
        };
        // The first frame on a target only remembers it.
        assert_eq!(
            a.track(&cam, me, target(0.0), Vec2::ZERO, false),
            Vec2::ZERO
        );
        // It moved 0.1 m right at 10 m: 0.1 / 10 * 40 = 0.4 degrees right.
        let v = a.track(&cam, me, target(0.1), Vec2::ZERO, false);
        assert!((v - Vec2::new(0.4, 0.0)).length() < 1e-4, "{v}");
        // Fast moves are capped at MaxFollow 2; the player's own look is resisted at half.
        let v = a.track(&cam, me, target(2.1), Vec2::new(1.0, 0.0), false);
        assert!((v - Vec2::new(2.0 - 0.5, 0.0)).length() < 1e-4, "{v}");
        // A new target starts again.
        assert_eq!(
            a.track(&cam, me, (8, Vec3::X, Vec3::X, Vec3::X), Vec2::ZERO, false),
            Vec2::ZERO
        );
    }

    #[test]
    fn shooting_pulls_toward_the_body() {
        let cam = camera();
        // Body line 0.5 m right of the crosshair at 10 m, standing still: the magnet only. The line
        // spans the crosshair's height, so the pull is (0.5, 0) * (1 - 0.5) * 5 / |enemy - me|, the
        // distance sqrt(0.25 + 1 + 100) = 10.0623: 0.124226 right.
        let (enemy, sphere, head) = (
            Vec3::new(0.5, -1.0, -10.0),
            Vec3::new(0.5, -0.04, -10.0),
            Vec3::new(0.5, 0.6, -10.0),
        );
        let v = follow(
            &cam,
            Vec3::ZERO,
            enemy,
            enemy,
            Vec2::ZERO,
            true,
            sphere,
            head,
        );
        assert!((v - Vec2::new(0.124_226, 0.0)).length() < 1e-5, "{v}");
        assert_eq!(
            follow(
                &cam,
                Vec3::ZERO,
                enemy,
                enemy,
                Vec2::ZERO,
                false,
                sphere,
                head
            ),
            Vec2::ZERO
        );
        // Beyond MaxEnemyDistance 100: nothing.
        let far = Vec3::new(0.0, 0.0, -101.0);
        assert_eq!(
            follow(&cam, Vec3::ZERO, far, far, Vec2::ZERO, true, far, far),
            Vec2::ZERO
        );
    }

    #[test]
    fn the_crosshair_ray_finds_the_sphere() {
        let r = SPHERE_RADIUS; // 1.31174
        assert!((r - 1.311_741).abs() < 1e-5);
        // Straight at a sphere 10 m ahead: it enters at 10 - r.
        let t = ray_sphere(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(0.0, 0.0, -10.0), r).unwrap();
        assert!((t - (10.0 - r)).abs() < 1e-4);
        assert_eq!(
            ray_sphere(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(1.4, 0.0, -10.0), r),
            None
        );
        assert_eq!(
            ray_sphere(Vec3::ZERO, Vec3::Z, Vec3::new(0.0, 0.0, -10.0), r),
            None,
            "behind"
        );
        assert_eq!(
            ray_sphere(Vec3::ZERO, Vec3::Z, Vec3::new(0.0, 1.0, 0.0), r),
            Some(0.0),
            "inside"
        );
    }
}
