//! A plain HUD: health and armour, ammo, the hotbar, the build pieces, a crosshair on the sim's
//! aim line, FPS and tick, messages and the controls help.
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::text::FontSize;
use rusty1v1_sim::combat;

use crate::edit::Editor;
use crate::fx::{HitMarker, Toast};
use crate::input::{Action, Grab, Keymap, Look, BUILD_ORDER};
use crate::scene::{Alpha, Lockstep, MainCamera, SceneSet};
use crate::sim::Sim;

#[derive(Component, Clone, Copy, PartialEq)]
enum Label {
    Stats,
    Health,
    Armor,
    Ammo,
    Slot(usize),
    Piece(usize),
    Message,
    Banner,
    Help,
    Marker,
}

#[derive(Component)]
struct Fill(Label);

#[derive(Component)]
struct Crosshair;

const PANEL: Color = Color::srgba(0.04, 0.05, 0.08, 0.62);
const SELECTED: Color = Color::srgb(1.0, 0.85, 0.2);
const IDLE: Color = Color::srgba(1.0, 1.0, 1.0, 0.18);

fn text(label: Label, value: &str, size: f32) -> impl Bundle {
    (
        label,
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::WHITE),
    )
}

fn at(left: Option<f32>, right: Option<f32>, top: Option<f32>, bottom: Option<f32>) -> Node {
    let v = |o: Option<f32>| o.map_or(Val::Auto, Val::Px);
    Node {
        position_type: PositionType::Absolute,
        left: v(left),
        right: v(right),
        top: v(top),
        bottom: v(bottom),
        padding: UiRect::all(px(6)),
        ..default()
    }
}

/// Full-width strip whose children are centred.
fn strip(top: Option<Val>, bottom: Option<f32>) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: top.unwrap_or(Val::Auto),
        bottom: bottom.map_or(Val::Auto, Val::Px),
        justify_content: JustifyContent::Center,
        column_gap: px(8),
        ..default()
    }
}

fn boxed(label: Label, value: &str) -> impl Bundle {
    (
        text(label, value, 15.0),
        Node {
            padding: UiRect::axes(px(10), px(6)),
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(IDLE),
        BackgroundColor(PANEL),
    )
}

fn help(keymap: &Keymap) -> String {
    let k = |a| keymap.label(a);
    let all = |a: [Action; 4]| a.map(|a| keymap.label(a)).join("/");
    format!(
        "{} move, {} jump, {} crouch\n{} shoot / place, {} aim / reset edit\n{} pickaxe, {} shotgun, {} rifle, {} sniper\n{} reload / rotate ramp\n{} wall/floor/ramp/roof, wheel cycles\n{} edit: drag over tiles, again to confirm\nclick captures the mouse, {} releases it\nF1 hides this",
        all([Action::Forward, Action::Left, Action::Back, Action::Right]),
        k(Action::Jump),
        k(Action::Crouch),
        k(Action::Fire),
        k(Action::Aim),
        k(Action::Slot(0)),
        k(Action::Slot(1)),
        k(Action::Slot(2)),
        k(Action::Slot(3)),
        k(Action::Reload),
        all(BUILD_ORDER.map(Action::Build)),
        k(Action::Edit),
        k(Action::Release),
    )
}

fn setup(mut commands: Commands, sim: Res<Sim>, keymap: Res<Keymap>) {
    commands.spawn((
        text(Label::Stats, "", 15.0),
        at(Some(8.0), None, Some(8.0), None),
        BackgroundColor(PANEL),
    ));
    commands.spawn((
        text(Label::Help, &help(&keymap), 14.0),
        at(None, Some(8.0), Some(8.0), None),
        BackgroundColor(PANEL),
    ));

    // Health and armour bars, bottom left.
    for (label, color, bottom) in [
        (Label::Health, Color::srgb(0.2, 0.7, 0.28), 16.0),
        (Label::Armor, Color::srgb(0.2, 0.5, 0.9), 46.0),
    ] {
        let frame = Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(bottom),
            width: px(230),
            height: px(24),
            ..default()
        };
        commands
            .spawn((frame, BackgroundColor(PANEL)))
            .with_children(|p| {
                p.spawn((
                    Fill(label),
                    Node {
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(color),
                ));
                p.spawn((
                    text(label, "", 16.0),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(8),
                        top: px(2),
                        ..default()
                    },
                ));
            });
    }
    commands.spawn((
        text(Label::Ammo, "", 26.0),
        at(None, Some(12.0), None, Some(12.0)),
        BackgroundColor(PANEL),
    ));

    commands
        .spawn(strip(None, Some(100.0)))
        .with_children(|row| {
            for (i, kind) in BUILD_ORDER.into_iter().enumerate() {
                row.spawn(boxed(
                    Label::Piece(i),
                    &format!("{} {kind:?}", keymap.label(Action::Build(kind))),
                ));
            }
        });
    let kit = &sim.world.cfg.kit;
    commands
        .spawn(strip(None, Some(56.0)))
        .with_children(|row| {
            for (i, def) in kit.iter().enumerate() {
                let name = def.asset.strip_prefix("Default ").unwrap_or(&def.asset);
                row.spawn(boxed(
                    Label::Slot(i),
                    &format!("{} {name}", keymap.label(Action::Slot(i as u8))),
                ));
            }
        });

    commands
        .spawn(strip(Some(percent(24)), None))
        .with_children(|row| {
            row.spawn((
                text(Label::Message, "", 20.0),
                Node {
                    padding: UiRect::all(px(6)),
                    ..default()
                },
                BackgroundColor(PANEL),
            ));
        });
    commands
        .spawn(strip(Some(percent(62)), None))
        .with_children(|row| {
            row.spawn((
                text(Label::Banner, "", 24.0),
                Node {
                    padding: UiRect::all(px(8)),
                    ..default()
                },
                BackgroundColor(PANEL),
            ));
        });

    commands
        .spawn((
            Crosshair,
            Node {
                position_type: PositionType::Absolute,
                width: px(0),
                height: px(0),
                ..default()
            },
        ))
        .with_children(|c| {
            for (w, h, x, y) in [
                (2.0, 7.0, -1.0, -10.0),
                (2.0, 7.0, -1.0, 3.0),
                (7.0, 2.0, -10.0, -1.0),
                (7.0, 2.0, 3.0, -1.0),
                (2.0, 2.0, -1.0, -1.0),
            ] {
                c.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(x),
                        top: px(y),
                        width: px(w),
                        height: px(h),
                        ..default()
                    },
                    BackgroundColor(Color::WHITE),
                ));
            }
            c.spawn((
                text(Label::Marker, "X", 30.0),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(-9),
                    top: px(-18),
                    ..default()
                },
                Visibility::Hidden,
            ));
        });
}

/// What the label should read; `None` hides it.
fn content(
    label: Label,
    sim: &Sim,
    editor: &Editor,
    toast: &Toast,
    grab: &Grab,
    fps: Option<f64>,
) -> Option<String> {
    let a = sim.world.avatar(sim.me)?;
    let cfg = &sim.world.cfg;
    Some(match label {
        Label::Stats => match fps {
            Some(fps) => format!("FPS {fps:.0}   tick {}", sim.world.tick),
            // Game time is faked in lockstep, and with it Bevy's frame rate.
            None => format!("lockstep   tick {}", sim.world.tick),
        },
        Label::Health => format!("HP {} / {}", a.health, a.max_health),
        Label::Armor => format!("Armor {} / {}", a.armor, a.max_armor),
        Label::Ammo => {
            if let Some(kind) = a.building {
                if cfg.mode.is_building_ammo_unlimited {
                    format!("{kind:?}")
                } else {
                    format!("{kind:?}  {} mats", a.materials)
                }
            } else {
                let w = a.weapons.get(usize::from(a.slot))?;
                let def = &cfg.kit[w.def];
                if combat::is_melee(def) || !def.uses_ammo {
                    return None;
                }
                let reserve = if cfg.mode.is_weapon_ammo_unlimited {
                    "inf".into()
                } else {
                    w.reserve.to_string()
                };
                let reloading = if w.reload_ticks.is_some() {
                    "  reloading"
                } else {
                    ""
                };
                format!("{} / {reserve}{reloading}", w.magazine)
            }
        }
        Label::Message => {
            if let Some(e) = &editor.0 {
                let p = sim.world.pieces.get(&e.piece)?;
                let def = cfg.piece(p.kind)?;
                let shape = def
                    .edit_patterns
                    .iter()
                    .find(|x| x.mask == e.mask)
                    .and_then(|x| def.options.get(usize::from(x.option)));
                let shape = shape.map_or("no such shape", |o| o.name.as_str());
                if toast.left > 0.0 {
                    format!("Editing {:?}: {shape}\n{}", p.kind, toast.text)
                } else {
                    format!("Editing {:?}: {shape}", p.kind)
                }
            } else if toast.left > 0.0 {
                toast.text.clone()
            } else {
                return None;
            }
        }
        Label::Banner => {
            if !a.alive {
                "You died. Respawning...".into()
            } else if !grab.captured && !sim.scripted() {
                "Click to capture the mouse".into()
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    editor: Res<Editor>,
    grab: Res<Grab>,
    time: Res<Time>,
    diagnostics: Res<DiagnosticsStore>,
    lockstep: Res<Lockstep>,
    mut toast: ResMut<Toast>,
    mut marker: ResMut<HitMarker>,
    mut labels: Query<(
        &Label,
        &mut Text,
        &mut TextColor,
        &mut Visibility,
        Option<&mut BorderColor>,
    )>,
    mut fills: Query<(&Fill, &mut Node)>,
) {
    let fps = (!lockstep.0).then(|| {
        diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FPS)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0)
    });
    let Some(a) = sim.world.avatar(sim.me) else {
        return;
    };
    for (label, mut text, mut color, mut visible, border) in &mut labels {
        let shown = match *label {
            Label::Slot(i) => {
                if let Some(mut b) = border {
                    b.set_if_neq(BorderColor::all(
                        if a.building.is_none() && usize::from(a.slot) == i {
                            SELECTED
                        } else {
                            IDLE
                        },
                    ));
                }
                continue;
            }
            Label::Piece(i) => {
                if let Some(mut b) = border {
                    b.set_if_neq(BorderColor::all(if a.building == Some(BUILD_ORDER[i]) {
                        SELECTED
                    } else {
                        IDLE
                    }));
                }
                continue;
            }
            Label::Help => continue,
            Label::Marker => {
                color.set_if_neq(TextColor(marker.color));
                marker.left > 0.0
            }
            other => match content(other, &sim, &editor, &toast, &grab, fps) {
                Some(s) => {
                    if text.0 != s {
                        text.0 = s;
                    }
                    true
                }
                None => false,
            },
        };
        visible.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (fill, mut node) in &mut fills {
        let (value, max) = if fill.0 == Label::Health {
            (a.health, a.max_health)
        } else {
            (a.armor, a.max_armor)
        };
        node.width = percent(100.0 * value as f32 / max.max(1) as f32);
    }
    toast.left -= time.delta_secs();
    marker.left -= time.delta_secs();
}

/// The crosshair marks where the sim's ray goes. It starts at the camera pivot, 0.2 m left of the
/// camera (`docs/port/sim.md` difference 4), so up close that is left of the screen centre.
fn crosshair(
    sim: Res<Sim>,
    alpha: Res<Alpha>,
    look: Res<Look>,
    camera: Single<(&Camera, &Transform), With<MainCamera>>,
    mut node: Single<&mut Node, With<Crosshair>>,
) {
    let Some(a) = sim.world.avatar(sim.me) else {
        return;
    };
    let cfg = &sim.world.cfg;
    let held = a
        .weapons
        .get(usize::from(a.slot))
        .filter(|_| a.building.is_none());
    let range = held.map_or(100.0, |w| cfg.kit[w.def].range.min(100.0));
    let eye = a.eye(cfg);
    // Distance from the sim, direction and position from this frame, so it does not trail the mouse.
    let distance = sim
        .world
        .aim_point(sim.me, range)
        .map_or(range, |p| p.distance(eye));
    let target =
        sim.feet(sim.me, alpha.0) + (eye - a.pos) + look.rotation() * Vec3::NEG_Z * distance;
    if let Ok(p) = camera
        .0
        .world_to_viewport(&GlobalTransform::from(*camera.1), target)
    {
        node.left = px(p.x);
        node.top = px(p.y);
    }
}

fn toggle_help(keys: Res<ButtonInput<KeyCode>>, mut labels: Query<(&Label, &mut Visibility)>) {
    if keys.just_pressed(KeyCode::F1) {
        for (label, mut v) in &mut labels {
            if *label == Label::Help {
                *v = if *v == Visibility::Hidden {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(Update, (update, toggle_help).in_set(SceneSet::Draw))
            // After the camera has moved this frame.
            .add_systems(
                PostUpdate,
                crosshair.before(bevy::ui::UiSystems::Prepare).run_if(
                    any_with_component::<Crosshair>.and_then(any_with_component::<MainCamera>),
                ),
            );
    }
}
