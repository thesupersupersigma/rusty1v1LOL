//! Menus with a gamepad (Task 20, `docs/port/client.md` "Menus with a gamepad"). The original has two things:
//!
//! * **Shortcuts** (`DEC/Justplay/Controllers/`): Rewired's `UINavigation` map (category 2, on while a
//!   `ControllerNavigationHandler` is up) raises `ControllerNavigationEvents`, and one handler per place acts on
//!   them: the menu (`MainMenuControllerNavigationHandler`: Back), the lobby (`PlayScreen...`: Play, Options), the
//!   pause menu (`PauseMenu...`: Select resumes, Options opens the settings, Back closes them or, held 2 s, leaves
//!   the match), the result screen (`ResultScreen...`: Back = Continue, Play = Play Again) and spectating
//!   (`Spectate...`: the bumpers change the target, Back leaves). Here each presses the screen's own button
//!   (a [`Clicked`]), so everything a click checks still holds.
//! * **Unity's own UI navigation**: every scene's `EventSystem` has a plain `StandaloneInputModule` on Unity's input
//!   axes `Horizontal` / `Vertical` (joystick axes 0 and 1, the left stick, dead 0.19) and `Submit` (joystick
//!   button 0, A), `m_RepeatDelay` 0.5 s, `m_InputActionsPerSecond` 10 (`ProjectSettings/InputManager.asset`,
//!   `RE/ui/*.nodes.jsonl` #1 / #217). A move goes from the selected button to the best one that way
//!   (`Selectable.FindSelectable`, navigation mode Automatic on nearly all of them), Submit presses it.
//!
//! **Two deliberate differences**, both because the original's navigation cannot start without a mouse (no
//! `m_FirstSelected` anywhere, a button is only selected by clicking it) and shows nothing (`Selectable.transition`
//! is None on 4145 of the menu's 4214 buttons): here the first move with nothing selected picks the button nearest
//! the middle of the screen, and the selected button wears an outline.
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use std::collections::HashSet;

use super::nav::Screen;
use super::{shown, Clickable, Clicked, Disabled, Tree, UiPart};
use crate::matchui::MatchUi;
use crate::menu::{Flow, Phase};

/// Rewired's `UINavigation` actions the handlers use (`RewiredConsts.Action`: 39, 44-47, 49). The D-pad's four
/// (40-43) raise events nobody listens to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavAction {
    Play = 39,
    Select = 44,
    Back = 45,
    TabRight = 46,
    TabLeft = 47,
    Options = 49,
}

const ACTIONS: [NavAction; 6] = [
    NavAction::Play,
    NavAction::Select,
    NavAction::Back,
    NavAction::TabRight,
    NavAction::TabLeft,
    NavAction::Options,
];

/// `InputManager.asset`: the `Horizontal` / `Vertical` joystick axes' `dead`.
const AXIS_DEAD: f32 = 0.19;
/// `StandaloneInputModule.m_RepeatDelay`, `1 / m_InputActionsPerSecond`, and the dead zone it gives
/// `GetAxisEventData` (`DetermineMoveDirection`).
const REPEAT_DELAY: f32 = 0.5;
const REPEAT_EVERY: f32 = 0.1;
const MOVE_DEAD: f32 = 0.6;
/// `PauseMenuControllerNavigationHandler._holdTime` (`Pause Menu/Container` #4931).
const EXIT_HOLD: f32 = 2.0;

/// `StandaloneInputModule.SendMoveEventToSelectedObject`'s memory: the last move, how many in a row, when.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Repeat {
    last: Vec2,
    count: u32,
    at: f32,
}

impl Repeat {
    /// One frame with the axes at `movement` (x right, y up) at `time` seconds: the move to make now, if any.
    /// The first move goes at once, the second after the repeat delay, the rest ten a second; turning by a right
    /// angle or more starts over.
    pub fn step(&mut self, movement: Vec2, time: f32) -> Option<Vec2> {
        if movement == Vec2::ZERO {
            self.count = 0;
            return None;
        }
        let similar = movement.dot(self.last) > 0.0;
        let wait = if similar && self.count == 1 {
            REPEAT_DELAY
        } else {
            REPEAT_EVERY
        };
        if time <= self.at + wait {
            return None;
        }
        // `DetermineMoveDirection`: nothing inside the dead zone, else the larger axis.
        if movement.length_squared() < MOVE_DEAD * MOVE_DEAD {
            self.count = 0;
            return None;
        }
        let dir = if movement.x.abs() > movement.y.abs() {
            Vec2::new(movement.x.signum(), 0.0)
        } else {
            Vec2::new(0.0, movement.y.signum())
        };
        if !similar {
            self.count = 0;
        }
        self.count += 1;
        self.at = time;
        self.last = movement;
        Some(dir)
    }
}

/// `Selectable.FindSelectable(dir)` (Unity UI): from the point where `dir` leaves the selected rect (centre
/// `from`, `size`), the candidate whose centre lies most in that direction: the largest `dot(dir, to) / |to|²`
/// among those with a positive dot. `dir` and the positions share one frame (here: screen pixels, y down).
pub fn find(from: Vec2, size: Vec2, dir: Vec2, others: &[(Entity, Vec2)]) -> Option<Entity> {
    // `GetPointOnRectEdge`.
    let d = dir / dir.x.abs().max(dir.y.abs()).max(f32::EPSILON);
    let start = from + size * d * 0.5;
    let mut best = None;
    let mut top = f32::NEG_INFINITY;
    for &(e, centre) in others {
        let to = centre - start;
        let dot = dir.dot(to);
        if dot <= 0.0 {
            continue;
        }
        let score = dot / to.length_squared();
        if score > top {
            (top, best) = (score, Some(e));
        }
    }
    best
}

/// The gamepad in the menus: what was pressed this frame, the selected button, the pause menu's hold.
#[derive(Resource, Default)]
pub struct PadNav {
    /// `InputManager.IsControllerConnected`.
    pub connected: bool,
    /// The gamepad is a PlayStation one (its Rewired definition: the glyphs' names differ).
    pub sony: bool,
    pressed: HashSet<NavAction>,
    back_held: bool,
    /// Unity's `Horizontal` / `Vertical` (y up) and `Submit`.
    axes: Vec2,
    submit: bool,
    repeat: Repeat,
    /// `EventSystem.currentSelectedGameObject`.
    pub selected: Option<Entity>,
    /// `_holdButtonTime`: seconds Back has been held in the pause menu (it runs back down when let go).
    pub exit_hold: f32,
}

/// One axis as Unity's input manager gives it: nothing inside `dead`, the rest stretched to 0..1.
fn axis(v: f32) -> f32 {
    if v.abs() <= AXIS_DEAD {
        0.0
    } else {
        v.signum() * ((v.abs() - AXIS_DEAD) / (1.0 - AXIS_DEAD)).min(1.0)
    }
}

/// Reads the first gamepad's navigation buttons (the `gamepad_navigation` bindings of `input_actions.ron`) and
/// Unity's axes.
fn read(
    pads: Query<(&Gamepad, Option<&Name>)>,
    game: Option<Res<crate::boot::Game>>,
    mut nav: ResMut<PadNav>,
) {
    let first = pads.iter().next();
    nav.connected = first.is_some();
    nav.pressed.clear();
    (nav.back_held, nav.axes, nav.submit) = (false, Vec2::ZERO, false);
    let (Some((g, name)), Some(game)) = (first, game) else {
        return;
    };
    let ids = g.vendor_id().zip(g.product_id());
    let def = crate::pad::definition(
        &game.data.input_actions.pads,
        ids,
        name.map_or("", |n| n.as_str()),
    );
    nav.sony = def.is_some_and(|d| d.name.starts_with("Sony"));
    for a in ACTIONS {
        let actions = &game.data.input_actions.actions;
        let elements = actions
            .iter()
            .find(|x| x.id == a as i32)
            .map(|x| x.bindings.gamepad_navigation.as_slice())
            .unwrap_or_default();
        for b in elements.iter().filter_map(|e| crate::pad::button(e)) {
            if g.just_pressed(b) {
                nav.pressed.insert(a);
            }
            if a == NavAction::Back && g.pressed(b) {
                nav.back_held = true;
            }
        }
    }
    let get = |x| g.get(x).unwrap_or(0.0);
    nav.axes = Vec2::new(
        axis(get(GamepadAxis::LeftStickX)),
        axis(get(GamepadAxis::LeftStickY)),
    );
    nav.submit = g.just_pressed(GamepadButton::South);
}

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static UiPart,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Has<Disabled>,
    ),
    With<Clickable>,
>;
type Nodes<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        Option<&'static Visibility>,
        Option<&'static ChildOf>,
    ),
>;

/// The handlers and Unity's navigation, for this frame's presses.
#[allow(clippy::too_many_arguments)]
fn navigate(
    mut commands: Commands,
    mut nav: ResMut<PadNav>,
    flow: Res<Flow>,
    mut state: ResMut<MatchUi>,
    sim: Option<Res<crate::sim::Sim>>,
    rebinding: Option<Res<crate::settings::Rebinding>>,
    real: Res<Time<Real>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    buttons: Buttons,
    nodes: Nodes,
    trees: Query<&Tree>,
    mut state_mut: Local<Option<Entity>>,
    mut clicked: ParamSet<(MessageReader<Clicked>, MessageWriter<Clicked>)>,
) {
    // A click selects its button (`Selectable.OnPointerDown`); pressing anywhere else selects nothing.
    if mouse.just_pressed(MouseButton::Left) {
        nav.selected = None;
    }
    if let Some(c) = clicked.p0().read().last() {
        nav.selected = Some(c.entity);
    }
    let usable = |e: Entity| shown(e, &nodes) && buttons.get(e).is_ok_and(|b| !b.4);
    if nav.selected.is_some_and(|e| !usable(e)) {
        nav.selected = None;
    }
    let mut presses: Vec<Clicked> = Vec::new();
    // The button `name` of a shown screen, as a click.
    let press = |screen: &str, name: &str| {
        let hit = buttons.iter().find(|(e, part, ..)| {
            part.path.rsplit('/').next() == Some(name)
                && trees.get(part.root).is_ok_and(|t| t.screen == screen)
                && usable(*e)
        });
        hit.map(|(e, part, ..)| Clicked {
            screen: screen.to_owned(),
            path: part.path.clone(),
            entity: e,
        })
    };
    let on = |a: NavAction| nav.pressed.contains(&a);
    let in_match = flow.phase == Phase::Match && sim.is_some();
    let dt = real.delta_secs();
    let mut hold = false;
    if in_match && state.paused {
        // `PauseMenuControllerNavigationHandler`.
        if on(NavAction::Select) && !state.settings {
            presses.extend(press("pause", "ClickToResumeArea"));
        }
        if on(NavAction::Options) {
            presses.extend(press("pause", "Settings"));
        }
        if state.settings {
            // Back closes the settings, not while a binding listens (`_rebindMangaers`).
            if on(NavAction::Back) && !rebinding.is_some_and(|r| r.0) {
                presses.extend(press("top_panel", "BackButton"));
            }
        } else {
            hold = nav.back_held;
        }
    } else if in_match && state.result {
        // `ResultScreenControllerNavigationHandler`.
        if on(NavAction::Back) {
            presses.extend(press("results", "Continue").or_else(|| press("results", "Exit")));
        }
        if on(NavAction::Play) {
            presses.extend(press("results", "PlayAgain"));
        }
    } else if in_match && state.spectating.is_some() {
        // `SpectateControllerNavigationHandler`: the bumpers change the target.
        if on(NavAction::Back) {
            presses.extend(press("spectate", "ExitButton"));
        }
        for (a, reverse) in [(NavAction::TabRight, false), (NavAction::TabLeft, true)] {
            if let (true, Some(sim)) = (on(a), &sim) {
                state.spectate_next(sim, reverse);
            }
        }
    } else if flow.phase == Phase::Menu {
        // `MainMenuControllerNavigationHandler`: `BackButtonHelper.OnBackButtonPressed(isControllerPress: true)`,
        // the last screen (never the quit popup). `PlayScreenControllerNavigationHandler` on the lobby.
        if on(NavAction::Back) {
            presses.extend(press("top_panel", "BackButton"));
        }
        if flow.nav.current() == Screen::Lobby {
            if on(NavAction::Play) {
                presses.extend(press("lobby", "PlayButton"));
            }
            if on(NavAction::Options) {
                presses.extend(press("lobby", "ChangeModeButtonChapter2"));
            }
        }
    }
    // `UpdateBackPressTime`: up while held, down again when let go; full: `ExitGameSession`.
    nav.exit_hold = (nav.exit_hold + if hold { dt } else { -dt }).clamp(0.0, EXIT_HOLD);
    if !(in_match && state.paused) {
        nav.exit_hold = 0.0;
    }
    if nav.exit_hold >= EXIT_HOLD {
        nav.exit_hold = 0.0;
        presses.extend(press("pause", "ExitButton"));
    }
    // Unity's navigation: wherever buttons show and the game does not have the stick.
    let menus = flow.phase != Phase::Match || state.paused || state.result;
    let movement = if menus { nav.axes } else { Vec2::ZERO };
    let time = real.elapsed_secs();
    if let Some(dir) = nav.repeat.step(movement, time) {
        // Screen pixels, y down.
        let dir = Vec2::new(dir.x, -dir.y);
        let all: Vec<(Entity, Vec2)> = buttons
            .iter()
            .filter(|b| usable(b.0) && Some(b.0) != nav.selected)
            .map(|b| (b.0, b.3.translation))
            .collect();
        let current = nav.selected.and_then(|e| buttons.get(e).ok());
        nav.selected = match current {
            Some((e, _, node, at, _)) => find(at.translation, node.size(), dir, &all).or(Some(e)),
            // Nothing selected (the original stops here): the button nearest the middle of the screen.
            None => {
                let middle = window.physical_size().as_vec2() / 2.0;
                let near = |a: &&(Entity, Vec2), b: &&(Entity, Vec2)| {
                    (a.1 - middle).length().total_cmp(&(b.1 - middle).length())
                };
                all.iter().min_by(near).map(|b| b.0)
            }
        };
    }
    if menus && nav.submit {
        // `SendSubmitEventToSelectedObject` → `Button.OnSubmit`.
        let selected = nav.selected.and_then(|e| buttons.get(e).ok());
        if let Some((e, part, ..)) = selected {
            if let Ok(tree) = trees.get(part.root) {
                presses.push(Clicked {
                    screen: tree.screen.clone(),
                    path: part.path.clone(),
                    entity: e,
                });
            }
        }
    }
    for p in presses {
        clicked.p1().write(p);
    }
    // The selection's outline (the port's own: the original shows none).
    if *state_mut != nav.selected {
        if let Some(old) = state_mut.take() {
            commands.entity(old).try_remove::<Outline>();
        }
        if let Some(new) = nav.selected {
            commands
                .entity(new)
                .try_insert(Outline::new(px(3), px(2), Color::WHITE));
        }
        *state_mut = nav.selected;
    }
}

/// A `ControllerDependantImage`: the glyph of a navigation action on the button it presses, shown while a
/// gamepad is connected (`DEC/Justplay/Controllers/UI/ControllerDependantImage.cs`).
#[derive(Component)]
struct Hint(NavAction);

/// The pause menu's hold-to-exit ring (`PauseMenuControllerNavigationHandler._image`: `ExitButton/
/// ControllerKeyImage/loader` #3750, filled clockwise from the top).
#[derive(Component)]
struct Loader;

/// Which action a `ControllerKeyImage` shows, by the button it sits on (the `_action` of each of the scenes' 17
/// outside the settings: `PlayControllerKeyImage` and the Play Again buttons 39, Continue / Exit / Back 45, the
/// pause menu's Settings 49 and "click to resume" 44, the spectate arrows 46 and 47).
pub fn hint_of(path: &str) -> Option<NavAction> {
    let mut parts = path.rsplit('/');
    let (name, parent, grand) = (parts.next()?, parts.next()?, parts.next());
    match (name, parent, grand) {
        ("PlayControllerKeyImage", ..) => Some(NavAction::Play),
        ("ControllerKeyImage", "PlayAgainButton" | "PlayAgain", _) => Some(NavAction::Play),
        ("ControllerKeyImage", "Exit" | "Continue" | "ExitButton" | "BackButton", _) => {
            Some(NavAction::Back)
        }
        ("ControllerKeyImage", "Settings", _) => Some(NavAction::Options),
        ("ControllerKeyImage", "ActionKeyHolder", _) => Some(NavAction::Select),
        ("ControllerKeyImage", "Icon", Some("Arrow (1)")) => Some(NavAction::TabRight),
        ("ControllerKeyImage", "Icon", Some("Arrow")) => Some(NavAction::TabLeft),
        _ => None,
    }
}

/// The glyph hints and the hold ring.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hints(
    mut commands: Commands,
    nav: Res<PadNav>,
    ui: Option<Res<super::Ui>>,
    game: Option<Res<crate::boot::Game>>,
    server: Res<AssetServer>,
    new: Query<(Entity, &UiPart), Added<UiPart>>,
    marked: Query<(Entity, &Hint, Has<ImageNode>)>,
    mut loaders: Query<(&mut Node, &mut super::radial::Radial), With<Loader>>,
) {
    for (e, part) in &new {
        if let Some(a) = hint_of(&part.path) {
            commands.entity(e).insert(Hint(a));
        } else if part.path.ends_with("ExitButton/ControllerKeyImage/loader") {
            commands.entity(e).insert((
                Loader,
                super::radial::Radial {
                    amount: 0.0,
                    clockwise: true,
                },
            ));
        }
    }
    let (Some(ui), Some(game)) = (ui, game) else {
        return;
    };
    for (e, hint, drawn) in &marked {
        // `InputManager.GetActionGlyph`: the action's first element's glyph; none, no image.
        let actions = &game.data.input_actions.actions;
        let glyph = actions
            .iter()
            .find(|a| a.id == hint.0 as i32)
            .and_then(|a| a.bindings.gamepad_navigation.first())
            .filter(|_| nav.connected)
            .and_then(|el| ui.file.glyphs.get(crate::pad::glyph_key(el, nav.sony)));
        match (glyph, drawn) {
            (Some(g), false) => {
                let image = server.load(format!("{}/sprites/{g}.png", super::ART));
                commands.entity(e).try_insert(ImageNode::new(image));
            }
            (None, true) => {
                commands.entity(e).try_remove::<ImageNode>();
            }
            _ => {}
        }
    }
    for (mut node, mut ring) in &mut loaders {
        let d = if nav.connected {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != d {
            node.display = d;
        }
        let amount = nav.exit_hold / EXIT_HOLD;
        if ring.amount != amount {
            ring.amount = amount;
        }
    }
}

pub(super) fn build(app: &mut App) {
    app.init_resource::<PadNav>()
        .add_systems(PreUpdate, read.after(bevy::input::InputSystems))
        .add_systems(Update, hints)
        // Before the screens read the frame's clicks.
        .add_systems(
            PreUpdate,
            navigate
                .after(read)
                .run_if(resource_exists::<Flow>)
                .run_if(resource_exists::<MatchUi>),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_stick_moves_once_waits_then_repeats() {
        let mut r = Repeat::default();
        let right = Vec2::new(1.0, 0.0);
        // Held from t = 10: at once, then nothing until 0.5 s later, then every 0.1 s.
        assert_eq!(r.step(right, 10.0), Some(right));
        assert_eq!(r.step(right, 10.3), None);
        assert_eq!(r.step(right, 10.5), None, "not before the delay is over");
        assert_eq!(r.step(right, 10.51), Some(right));
        assert_eq!(r.step(right, 10.6), None);
        assert_eq!(r.step(right, 10.62), Some(right));
        // Turning down (a right angle) starts over after a tenth, with the delay again.
        let down = Vec2::new(0.0, -1.0);
        assert_eq!(r.step(down, 10.65), None);
        assert_eq!(r.step(down, 10.73), Some(down));
        assert_eq!(r.step(down, 10.9), None, "the delay again");
        // A slanted stick moves along its larger axis: (0.3, -0.9) is down.
        assert_eq!(
            Repeat::default().step(Vec2::new(0.3, -0.9), 1.0),
            Some(down)
        );
        // Half tilt (0.5 < 0.6) moves nothing; letting go resets.
        assert_eq!(r.step(Vec2::new(0.5, 0.0), 12.0), None);
        assert_eq!(r.step(Vec2::ZERO, 12.1), None);
        assert_eq!(r.step(right, 12.2), Some(right));
        // Unity's axis dead zone: 0.19 is nothing, 0.595 is (0.595 - 0.19) / 0.81 = 0.5.
        assert_eq!(axis(0.19), 0.0);
        assert!((axis(-0.595) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn glyph_hints_sit_on_the_buttons_the_actions_press() {
        use NavAction::*;
        for (path, want) in [
            (
                "BottomPanel/PlayButtonParent/PlayControllerKeyImage",
                Some(Play),
            ),
            (
                "Container/X/BottomPanel/BarContainer/PlayAgain/ControllerKeyImage",
                Some(Play),
            ),
            (
                "Container/X/BottomPanel/BarContainer/Continue/ControllerKeyImage",
                Some(Back),
            ),
            (
                "Container/Container/Settings/ControllerKeyImage",
                Some(Options),
            ),
            (
                "Container/ClicktoResumeHolder/ActionKeyHolder/ControllerKeyImage",
                Some(Select),
            ),
            (
                "Container/Spectate/Arrow (1)/Icon/ControllerKeyImage",
                Some(TabRight),
            ),
            (
                "Container/Spectate/Arrow/Icon/ControllerKeyImage",
                Some(TabLeft),
            ),
            // A key hint of the HUD or the bindings page is not one (`ActionDisplay` draws those).
            (
                "WebProV1/Weapons/WeaponsParent/Slot1/Container/ActionKey/ControllerKeyImage",
                None,
            ),
            ("ControllerKeyImage", None),
        ] {
            assert_eq!(hint_of(path), want, "{path}");
        }
    }

    #[test]
    fn the_selection_moves_to_the_best_button_that_way() {
        let e = |i: u32| Entity::from_raw_u32(i).unwrap();
        // The selected button, 100 x 40 at (200, 200). Going right starts at its right edge (250, 200).
        // A at (400, 200): dot 150, |to|² 22500: 0.00667. B at (300, 260): dot 50, |to|² 6100: 0.0082 (nearer,
        // though lower): B wins. C at (100, 200) is behind.
        let others = [
            (e(1), Vec2::new(400.0, 200.0)),
            (e(2), Vec2::new(300.0, 260.0)),
            (e(3), Vec2::new(100.0, 200.0)),
        ];
        let (from, size) = (Vec2::new(200.0, 200.0), Vec2::new(100.0, 40.0));
        assert_eq!(find(from, size, Vec2::X, &others), Some(e(2)));
        assert_eq!(find(from, size, Vec2::NEG_X, &others), Some(e(3)));
        // Down (y grows downwards) from the bottom edge (200, 220): only B is below.
        assert_eq!(find(from, size, Vec2::Y, &others), Some(e(2)));
        assert_eq!(
            find(from, size, Vec2::NEG_Y, &others),
            None,
            "nothing above"
        );
    }
}
