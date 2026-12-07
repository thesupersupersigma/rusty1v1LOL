//! A plain HUD: health and armour, ammo, the hotbar, the build pieces, a crosshair in the screen
//! centre (the sim's aim rays run along the camera's view axis), FPS and tick, messages and the
//! controls help.
use bevy::asset::RenderAssetUsages;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;
use rusty1v1_sim::combat;

use crate::edit::Editor;
use crate::fx::{HitMarker, Toast};
use crate::input::{Action, Grab, Keymap, BUILD_ORDER};
use crate::scene::{Lockstep, SceneSet};
use crate::sim::Sim;
use rusty1v1_protocol::session::Status;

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

/// A line of the crosshair (the hit marker stays when the scope hides these).
#[derive(Component)]
struct CrosshairLine;

/// A centred row near the bottom, at this height on wide windows.
#[derive(Component)]
struct BottomRow(f32);

/// Window width below which the centred rows would run into the health bars and the ammo box.
const NARROW: f32 = 1120.0;

/// On narrow windows the rows sit above the bars and the ammo box.
fn bottom_rows(
    window: Single<&Window, With<PrimaryWindow>>,
    mut rows: Query<(&BottomRow, &mut Node)>,
) {
    let lift = if window.width() < NARROW { 24.0 } else { 0.0 };
    for (row, mut node) in &mut rows {
        let bottom = px(row.0 + lift);
        if node.bottom != bottom {
            node.bottom = bottom;
        }
    }
}

/// The sniper scope overlay.
#[derive(Component)]
struct Scope;

/// A square, black outside a circle: the view through the scope.
fn scope_mask() -> Image {
    const N: u32 = 512;
    let data = (0..N * N)
        .flat_map(|i| {
            let p = Vec2::new((i % N) as f32, (i / N) as f32) + 0.5;
            let d = p.distance(Vec2::splat(N as f32 / 2.0));
            let alpha = (d - (N as f32 / 2.0 - 4.0)).clamp(0.0, 1.0);
            [0, 0, 0, (alpha * 255.0) as u8]
        })
        .collect();
    let size = Extent3d {
        width: N,
        height: N,
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// The overlay under the rest of the HUD: the masked square in the middle, black beside it, and a
/// thin reticle. A plain stand-in for the original's scope art.
fn scope_setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mask = images.add(scope_mask());
    let full = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let side = || {
        (
            Node {
                flex_grow: 1.0,
                height: percent(100),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        )
    };
    commands
        .spawn((Scope, full, Visibility::Hidden, GlobalZIndex(-1)))
        .with_children(|root| {
            root.spawn(side());
            root.spawn((
                ImageNode::new(mask),
                Node {
                    height: percent(100),
                    aspect_ratio: Some(1.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            root.spawn(side());
            for (left, top, width, height) in [
                (percent(0), percent(50), percent(100), px(1)),
                (percent(50), percent(0), px(1), percent(100)),
            ] {
                root.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left,
                        top,
                        width,
                        height,
                        ..default()
                    },
                    BackgroundColor(Color::BLACK),
                ));
            }
        });
}

/// The scope replaces the crosshair while it is up.
fn scope(
    sim: Res<Sim>,
    mut overlay: Query<&mut Visibility, (With<Scope>, Without<CrosshairLine>)>,
    mut lines: Query<&mut Visibility, (With<CrosshairLine>, Without<Scope>)>,
) {
    let up = sim.scoped();
    let show = |on: bool| {
        if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    for mut v in &mut overlay {
        v.set_if_neq(show(up));
    }
    for mut v in &mut lines {
        v.set_if_neq(show(!up));
    }
}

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
        "{} move, {} jump, {} crouch\n{} shoot / place, {} aim / reset edit\n{} pickaxe, {} shotgun, {} rifle, {} sniper\n{} reload / rotate ramp\n{} wall/floor/ramp/roof, wheel cycles\n{} edit: drag over tiles, again to confirm\n{} open / close a door (walking in opens it)\nclick captures the mouse, {} releases it\nF1 hides this",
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
        k(Action::Interact),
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
        .spawn((strip(None, Some(100.0)), BottomRow(100.0)))
        .with_children(|row| {
            for (i, kind) in BUILD_ORDER.into_iter().enumerate() {
                row.spawn(boxed(
                    Label::Piece(i),
                    &format!("{} {kind:?}", keymap.label(Action::Build(kind))),
                ));
            }
        });
    let kit = &sim.world().cfg.kit;
    commands
        .spawn((strip(None, Some(56.0)), BottomRow(56.0)))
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
                left: percent(50),
                top: percent(50),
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
                    CrosshairLine,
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
    let a = sim.world().avatar(sim.me)?;
    let cfg = &sim.world().cfg;
    Some(match label {
        Label::Stats => match fps {
            Some(fps) => format!(
                "FPS {fps:.0}   tick {}{}",
                sim.world().tick,
                sim.server
                    .as_deref()
                    .map_or(String::new(), |s| format!("   {s}   Tab: scores"))
            ),
            // Game time is faked in lockstep, and with it Bevy's frame rate.
            None => format!("lockstep   tick {}", sim.world().tick),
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
                let p = sim.world().pieces.get(&e.piece)?;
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
            if let Status::Closed(why) = sim.status() {
                format!(
                    "Disconnected from {}: {why}",
                    sim.server.as_deref().unwrap_or("the game")
                )
            } else if !a.alive && sim.world().cfg.mode.respawn_on_death {
                "You died. Respawning...".into()
            } else if !a.alive {
                // No respawn (1v1): the match HUD says how it ended.
                return None;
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
    let Some(a) = sim.world().avatar(sim.me) else {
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
            .add_systems(Update, (setup, scope_setup).run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (update, toggle_help, scope, bottom_rows).in_set(SceneSet::Draw),
            );
    }
}
