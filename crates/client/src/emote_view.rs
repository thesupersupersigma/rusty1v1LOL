//! The emote wheel and the stickers over players' heads (Task 13, `docs/port/skins.md` §8). Who emotes is the
//! sim's (`rusty1v1_sim::emote`); the dances are the animator's (`character::emote`). `DEC/` =
//! `ignored/decompiled/1v1/`.
//!
//! * **The wheel** (`ChoiceWheelManager`, the converted `choice_wheel` screen = `NormalMap` MainCanvas/ChoiceWheel
//!   #8242): `OpenWheel` (Rewired action 32, `B`) held 0.1 s shows it (`GetButtonTimedPressDown(32, 0.1)`); its
//!   eight options are the equipped emotes (`Profile::emotes`, else `locker.ron`'s default wheel), padded with empty
//!   ones. The pointer's direction from the centre, snapped to 45° (`SnapVectorToDirections`), highlights an option
//!   and remembers it (`_lastId`); releasing the key plays the remembered one, so a quick tap plays the last emote
//!   again; the first show remembers the first equipped one. A click on an option plays it (`WheelOption.
//!   OnPointerDown`; the 0.1 s press animation is left out). Not while dead or paused (`CanShowWheel`).
//!   Differences: the mouse stays captured and its movement steers a virtual pointer from the centre (the original
//!   shows the cursor, `ChangeCursorVisibility`) **(inferred)**; the camera does not turn while the wheel shows
//!   **(inferred)**.
//! * **Stickers** (`EmoteManager._inGameSticker` = `PolyPlayer/InGameSticker`, `StickerObject`, `AlignToCamera`): the
//!   sticker's picture at (0, 2.2, 0.1) above the feet, facing the camera, `ScaleSize`'s scale of its 100 pixels per
//!   unit, for as long as the sim's emote lasts (`_stickerDisplayTime`). Its pop-in animation
//!   (`InGameSticker_0.anim`) and sound are not ported.
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use rusty1v1_data::locker::{EmoteKind, LockerFile};
use rusty1v1_sim::EntityId;

use crate::boot::Game;
use crate::input::{Action, Controls, Grab, Keymap};
use crate::menu::set_display;
use crate::profile::Profile;
use crate::scene::MainCamera;
use crate::sim::Sim;
use crate::ui::{srgba, Tree, Ui};

/// `GetButtonTimedPressDown(32, 0.1f)`.
const HOLD_TO_SHOW: f32 = 0.1;
/// Unity's sprite import (`m_PixelsToUnits`: 100 for every sticker).
const PIXELS_PER_UNIT: f32 = 100.0;

/// Where the item pictures are (`tools/scripts/extract_locker_art.py`): `ThumbnailAdress` names the file.
pub fn thumbnail(name: &str) -> String {
    format!("ui/locker/{name}.png")
}

/// The wheel's slots: the profile's, else the default wheel, padded with empty ones to the slot count.
pub fn slots(locker: &LockerFile, profile: &Profile) -> Vec<String> {
    let mut s = profile
        .emotes
        .clone()
        .unwrap_or_else(|| locker.default_wheel.clone());
    s.resize(usize::from(locker.wheel_slots), String::new());
    s
}

/// `SnapVectorToDirections` → the option index (`_directions`: 0 up, then clockwise every 45°).
pub fn snap(v: Vec2) -> Option<usize> {
    if v == Vec2::ZERO {
        return None;
    }
    let deg = v.x.atan2(v.y).to_degrees().rem_euclid(360.0);
    Some(((deg / 45.0).round() as usize) % 8)
}

/// `ChoiceWheelManager.GetJoysticksNormalizedDirection` (`ChoiceWheelManager.cs:409-436`): each axis
/// 0 up to `_joystickMinThreshold` 0.5, 0.5 up to `_joystickMaxThreshold` 0.9, else 1 (`MainMenu.unity`);
/// y is a half when x is.
pub fn stick_direction(v: Vec2) -> Vec2 {
    let step = |a: f32| match a.abs() {
        a if a <= 0.5 => 0.0,
        a if a <= 0.9 => 0.5,
        _ => 1.0,
    };
    let x = step(v.x);
    let y = if step(v.y) == 1.0 && x == 0.5 {
        0.5
    } else {
        step(v.y)
    };
    Vec2::new(x * v.x.signum(), y * v.y.signum())
}

/// `ChoiceWheelManager`'s state.
#[derive(Resource, Debug, Default)]
pub struct Wheel {
    pub open: bool,
    held: f32,
    pointer: Vec2,
    /// The highlighted option (`_currOption`).
    pub current: Option<usize>,
    /// `_lastId`.
    last: String,
    pub slots: Vec<String>,
    /// The options' pictures must be set again.
    dirty: bool,
}

impl Wheel {
    /// `ShowWheel`.
    pub fn show(&mut self, slots: Vec<String>) {
        if self.last.is_empty() {
            self.last = slots
                .iter()
                .find(|s| !s.is_empty())
                .cloned()
                .unwrap_or_default();
        }
        (self.open, self.pointer, self.current, self.slots) = (true, Vec2::ZERO, None, slots);
        self.dirty = true;
    }

    /// `HideWheel`.
    pub fn hide(&mut self) {
        (self.open, self.current) = (false, None);
    }

    /// The pointer moved by `delta` (screen pixels, y up): the option it points at is highlighted and
    /// remembered (`CalculateChosenOption`, `OnOptionHighlighted`).
    pub fn point(&mut self, delta: Vec2) {
        self.pointer += delta;
        self.current = snap(self.pointer);
        if let Some(i) = self.current {
            self.last = self.slots.get(i).cloned().unwrap_or_default();
        }
    }

    /// A gamepad's pick (`CalculateChosenOption`): one of the eight directions highlights its option,
    /// none (the stick at rest) highlights nothing; the last one stays the pick.
    /// Other values are not one of `_directions` and change nothing.
    pub fn aim(&mut self, dir: Vec2) {
        let d = dir.abs();
        if dir == Vec2::ZERO {
            self.current = None;
        } else if [Vec2::X, Vec2::Y, Vec2::splat(0.5)].contains(&d) {
            self.current = snap(dir);
        }
        if let Some(i) = self.current {
            self.last = self.slots.get(i).cloned().unwrap_or_default();
        }
    }

    /// `IsButtonUp` → `OnOptionPressed(_lastId)`: the emote to play, if any; the wheel hides.
    pub fn release(&mut self) -> Option<String> {
        self.hide();
        Some(self.last.clone()).filter(|s| !s.is_empty())
    }

    /// A click on the highlighted option (`WheelOption.OnPointerDown` → `OnOptionPressed(_id)`).
    pub fn click(&mut self) -> Option<String> {
        let id = self.current.and_then(|i| self.slots.get(i).cloned())?;
        self.last = id.clone();
        self.hide();
        Some(id).filter(|s| !s.is_empty())
    }
}

/// Reads `OpenWheel` and the mouse; the picked emote goes out with the next tick (`Controls::emote`). Runs
/// after `input::collect`.
#[allow(clippy::too_many_arguments)]
pub fn wheel_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    keymap: Res<Keymap>,
    grab: Res<Grab>,
    sim: Res<Sim>,
    profile: Res<Profile>,
    game: Option<Res<Game>>,
    screens: Option<Res<crate::matchui::MatchUi>>,
    time: Res<Time>,
    mut controls: ResMut<Controls>,
    mut wheel: ResMut<Wheel>,
    pad: Res<crate::pad::Pad>,
) {
    let Some(game) = game else { return };
    let alive = sim.world().avatar(sim.me).is_some_and(|a| a.alive);
    let paused = screens.is_some_and(|s| s.paused || s.result || s.settings);
    if !grab.captured || !alive || paused || sim.scripted() {
        wheel.hide();
        wheel.held = 0.0;
        controls.wheel = false;
        return;
    }
    let emote_index = |id: &str| {
        sim.world()
            .cfg
            .emotes
            .iter()
            .position(|e| e.id == id)
            .map(|i| i as u16)
    };
    if keymap.pressed(Action::OpenWheel, &keys, &mouse) || pad.held.contains(&Action::OpenWheel) {
        let before = wheel.held;
        wheel.held += time.delta_secs();
        if !wheel.open && before < HOLD_TO_SHOW && wheel.held >= HOLD_TO_SHOW {
            wheel.show(slots(&game.data.locker, &profile));
        }
    }
    if keymap.just_released(Action::OpenWheel, &keys, &mouse)
        || pad.released.contains(&Action::OpenWheel)
    {
        wheel.held = 0.0;
        if let Some(i) = wheel.release().and_then(|id| emote_index(&id)) {
            controls.emote = Some(i);
        }
    }
    if wheel.open {
        wheel.point(Vec2::new(motion.delta.x, -motion.delta.y));
        if pad.last_used {
            wheel.aim(stick_direction(pad.right));
        }
        if mouse.just_pressed(MouseButton::Left) {
            if let Some(i) = wheel.click().and_then(|id| emote_index(&id)) {
                controls.emote = Some(i);
            }
        }
    }
    // The click that picked an option does not shoot: the mouse stays the wheel's until it is let go.
    controls.wheel = wheel.open || (controls.wheel && mouse.pressed(MouseButton::Left));
}

/// The wheel's screen.
#[derive(Resource)]
struct WheelView {
    tree: Entity,
}

fn spawn(mut commands: Commands, ui: Option<Res<Ui>>, server: Res<AssetServer>) {
    commands.insert_resource(Wheel::default());
    let Some(ui) = ui else { return };
    let root = commands
        .spawn((
            Name::new("ChoiceWheel"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(6),
        ))
        .id();
    if let Some(tree) = ui.spawn(&mut commands, &server, "choice_wheel", root, true) {
        commands.insert_resource(WheelView { tree });
    }
}

/// The option node `i` and its picture (`Image`, `Image (1)` on two of them in the scene).
fn option_paths(i: usize) -> (String, String) {
    let o = format!("Container/Wheel/Frames/WheelOption{i}");
    let image = if i == 5 || i == 7 {
        "Image (1)"
    } else {
        "Image"
    };
    (o.clone(), format!("{o}/{image}"))
}

#[allow(clippy::too_many_arguments)]
fn draw_wheel(
    mut commands: Commands,
    mut wheel: ResMut<Wheel>,
    view: Option<Res<WheelView>>,
    trees: Query<&Tree>,
    game: Option<Res<Game>>,
    server: Res<AssetServer>,
    mut nodes: Query<&mut Node>,
    mut images: Query<&mut ImageNode>,
) {
    let (Some(view), Some(game)) = (view, game) else {
        return;
    };
    let Ok(t) = trees.get(view.tree) else { return };
    let locker = &game.data.locker;
    set_display(&mut nodes, t.get("Container/BG"), wheel.open);
    set_display(&mut nodes, t.get("Container/Wheel"), wheel.open);
    if !wheel.open {
        return;
    }
    let s = &locker.settings;
    for i in 0..usize::from(locker.wheel_slots) {
        let (option, picture) = option_paths(i);
        // `HighlightOption` / `UnSelect`: the option's background colour.
        let color = if wheel.current == Some(i) {
            s.selected_color
        } else {
            s.normal_color
        };
        if let Some(mut im) = t.get(&option).and_then(|e| images.get_mut(e).ok()) {
            im.color = srgba(color);
        }
        if !wheel.dirty {
            continue;
        }
        // `WheelOption.Init`: the emote's picture, shown when there is one.
        let emote = wheel
            .slots
            .get(i)
            .and_then(|id| locker.emotes.iter().find(|e| e.id == *id));
        let Some(e) = t.get(&picture) else { continue };
        set_display(&mut nodes, Some(e), emote.is_some());
        if let Some(em) = emote {
            commands
                .entity(e)
                .remove::<BackgroundColor>()
                .insert(ImageNode::new(server.load(thumbnail(&em.thumbnail))));
        }
    }
    wheel.dirty = false;
}

/// A sticker over a player's head.
#[derive(Component)]
struct Sticker {
    player: EntityId,
    emote: u16,
    start: u64,
}

/// Shows, places and drops the stickers of the sim's emotes.
#[allow(clippy::too_many_arguments)]
fn stickers(
    mut commands: Commands,
    sim: Res<Sim>,
    game: Option<Res<Game>>,
    server: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<MainCamera>>,
    image_assets: Res<Assets<Image>>,
    materials_q: Query<&MeshMaterial3d<StandardMaterial>>,
    mut shown: Query<(Entity, &Sticker, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut quad: Local<Option<Handle<Mesh>>>,
) {
    let Some(game) = game else { return };
    let w = sim.world();
    let locker = &game.data.locker;
    let playing = |p: EntityId| {
        w.avatar(p)
            .and_then(|a| a.emote.filter(|_| a.alive))
            .filter(|e| {
                w.cfg
                    .emotes
                    .get(usize::from(e.emote))
                    .is_some_and(|d| d.kind == EmoteKind::Sticker)
            })
    };
    let facing = camera.iter().next().map(|c| c.rotation());
    let [ox, oy, oz] = locker.settings.sticker_offset;
    let mut have = Vec::new();
    for (e, s, mut t) in &mut shown {
        let now = playing(s.player);
        if now.is_none_or(|n| (n.emote, n.start) != (s.emote, s.start)) {
            commands.entity(e).despawn();
            continue;
        }
        have.push(s.player);
        let yaw = if s.player == sim.me {
            w.avatar(s.player).map_or(0.0, |a| a.yaw)
        } else {
            sim.look_of(s.player).0
        };
        // Unity's +z (forward) is the port's -z.
        let offset = Quat::from_rotation_y(yaw) * Vec3::new(ox, oy, -oz);
        t.translation = sim.feet(s.player, sim.alpha()) + offset;
        if let Some(r) = facing {
            t.rotation = r;
        }
        // The picture's size once it has loaded: its pixels at 100 per unit, times `ScaleSize`'s value.
        let def = &w.cfg.emotes[usize::from(s.emote)];
        let size = materials_q
            .get(e)
            .ok()
            .and_then(|m| materials.get(&m.0))
            .and_then(|m| m.base_color_texture.as_ref())
            .and_then(|h| image_assets.get(h))
            .map(|i| i.size_f32() / PIXELS_PER_UNIT * def.scale);
        if let Some(size) = size {
            t.scale = size.extend(1.0);
        }
    }
    for a in &w.avatars {
        let Some(p) = playing(a.id).filter(|_| !have.contains(&a.id)) else {
            continue;
        };
        let def = &w.cfg.emotes[usize::from(p.emote)];
        let mesh = quad
            .get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0)))
            .clone();
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(server.load(thumbnail(&def.thumbnail))),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        commands.spawn((
            Name::new("Sticker"),
            Sticker {
                player: a.id,
                emote: p.emote,
                start: p.start,
            },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            // Hidden until placed (next frame) and sized.
            Transform::from_scale(Vec3::ZERO),
        ));
    }
}

pub struct EmoteViewPlugin;

impl Plugin for EmoteViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wheel>().add_systems(
            Update,
            (
                spawn.run_if(resource_added::<Sim>),
                (draw_wheel, stickers).run_if(resource_exists::<Sim>),
            )
                .chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stick_picks_like_the_original() {
        // 0.5 and below is nothing, up to 0.9 a half, beyond a whole; y halves with a half x.
        assert_eq!(stick_direction(Vec2::new(0.3, 0.95)), Vec2::new(0.0, 1.0));
        assert_eq!(stick_direction(Vec2::new(-0.7, 0.95)), Vec2::new(-0.5, 0.5));
        assert_eq!(stick_direction(Vec2::new(0.95, -0.6)), Vec2::new(1.0, -0.5));
        let mut w = Wheel {
            slots: (0..8).map(|i| format!("e{i}")).collect(),
            ..Wheel::default()
        };
        w.aim(stick_direction(Vec2::new(0.95, 0.0))); // right: option 2
        assert_eq!(w.current, Some(2));
        w.aim(Vec2::new(1.0, -0.5)); // not a direction: unchanged
        assert_eq!(w.current, Some(2));
        w.aim(Vec2::ZERO); // at rest: nothing highlighted, the pick stays
        assert_eq!((w.current, w.release()), (None, Some("e2".to_owned())));
    }

    #[test]
    fn directions_snap_to_the_eight_options() {
        assert_eq!(snap(Vec2::ZERO), None);
        assert_eq!(snap(Vec2::new(0.0, 10.0)), Some(0));
        assert_eq!(snap(Vec2::new(7.0, 7.0)), Some(1));
        assert_eq!(snap(Vec2::new(10.0, 1.0)), Some(2));
        assert_eq!(snap(Vec2::new(0.0, -3.0)), Some(4));
        assert_eq!(snap(Vec2::new(-5.0, 0.2)), Some(6));
        assert_eq!(snap(Vec2::new(-5.0, 5.5)), Some(7));
        assert_eq!(snap(Vec2::new(-0.1, 9.0)), Some(0), "359° is up");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn release_plays_the_remembered_option() {
        let data = crate::sim::tests::data();
        let slots = slots(&data.locker, &Profile::default());
        assert_eq!(slots.len(), 8);
        let mut w = Wheel::default();
        // A tap before the wheel ever showed: nothing.
        assert_eq!(w.release(), None);
        // The first show remembers the first emote; releasing without pointing plays it.
        w.show(slots.clone());
        assert_eq!(w.release().as_deref(), Some(slots[0].as_str()));
        // Point right (option 2), release: that one; a later tap plays it again.
        w.show(slots.clone());
        w.point(Vec2::new(40.0, 0.0));
        assert_eq!(w.current, Some(2));
        w.point(Vec2::new(-40.0, 0.0)); // back to the centre: nothing highlighted, still remembered
        assert_eq!(w.current, None);
        assert_eq!(w.release().as_deref(), Some(slots[2].as_str()));
        assert_eq!(w.release().as_deref(), Some(slots[2].as_str()));
        // A click picks the highlighted one; an empty slot plays nothing.
        let profile = Profile {
            emotes: Some(vec![slots[3].clone()]),
            ..Profile::default()
        };
        w.show(super::slots(&data.locker, &profile));
        w.point(Vec2::new(0.0, 30.0));
        assert_eq!(w.click().as_deref(), Some(slots[3].as_str()));
        w.show(super::slots(&data.locker, &profile));
        w.point(Vec2::new(0.0, -30.0));
        assert_eq!(w.click(), None);
        assert!(!w.open);
    }
}
