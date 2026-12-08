//! The tutorials' `Tutorial Canvas` (`docs/port/modes-training.md` §5) as the sim's
//! [`rusty1v1_sim::training::TutorialState`] has it: the black screen fading out at the start and half back at
//! the end (`TutorialManager.TurnOffBlackScreen` / `TurnOnBlackScreen`), the welcome text until the first
//! instruction (`OpenText`), the current instruction's text (`Instruction/Text/MainText`), the "Skip tutorial"
//! button (`Skip` → `FinishTutorial(didSkip: true)` → `LeaveRoom`), and the finish screen ("Tutorial Complete",
//! "Continue" → `TutorialFinishScreen.Finish` → `LeaveRoom`). Plain Bevy UI with the scene's texts and font at the
//! canvas's anchors (the panel top left, Skip top right, the welcome top centre) **(inferred: the canvas's sizes,
//! sprites and the instructor portraits are not converted)**.
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_sim::training::TutorialState;

use crate::menu::Leave;
use crate::sim::Sim;

/// `Tutorial Canvas` texts (`ShortTutorial.unity` / `LongTutorial.unity`); `OpenText` is "Welcome to" over the
/// game's logo, here its name **(inferred)**.
const WELCOME: &str = "Welcome to 1v1.LOL";
const SKIP: &str = "Skip tutorial";
const COMPLETE: &str = "Tutorial Complete";
const CONTINUE: &str = "Continue";
/// `TurnOffBlackScreen`: alpha 0 at once (the scene's own loader covers the load), 0.5 s, then 1 → 0.
const FADE_WAIT: f32 = 0.5;
/// `TurnOnBlackScreen`: 0 → 0.5 at the finish.
const FINISH_ALPHA: f32 = 0.5;

#[derive(Resource)]
struct Canvas {
    black: Entity,
    welcome: Entity,
    instruction: Entity,
    text: Entity,
    finish: Entity,
    /// When the finish was first seen (seconds of match time).
    finished_at: Option<f32>,
}

/// Skip and Continue: both leave the room.
#[derive(Component)]
struct LeaveButton;

fn spawn(
    mut commands: Commands,
    sim: Res<Sim>,
    canvas: Option<Res<Canvas>>,
    ui: Option<Res<crate::ui::Ui>>,
) {
    let w = sim.world();
    if canvas.is_some() || w.training.as_ref().is_none_or(|t| t.tutorial.is_none()) {
        return;
    }
    let full = Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    // The canvas's TMP font (`Blinker-Bold SDF`), as the converted screens draw it.
    let face = ui.map(|u| u.font("Blinker-Bold SDF")).unwrap_or_default();
    let font = |size: f32| TextFont {
        font: face.clone().into(),
        font_size: bevy::text::FontSize::Px(size),
        ..default()
    };
    // A root of its own, gone with the match (`menu::leave` despawns the match's roots).
    let root = commands.spawn((full.clone(), GlobalZIndex(18))).id();
    let black = commands
        .spawn((full.clone(), BackgroundColor(Color::BLACK), ChildOf(root)))
        .id();
    let welcome = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(30.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            ChildOf(root),
        ))
        .with_child((Text::new(WELCOME), font(48.0), TextColor(Color::WHITE)))
        .id();
    let instruction = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(24.0),
                left: Val::Px(24.0),
                ..default()
            },
            Visibility::Hidden,
            ChildOf(root),
        ))
        .id();
    let text = commands
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(28.0), Val::Px(14.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.08, 0.2, 0.85)),
            ChildOf(instruction),
        ))
        .with_child((Text::new(""), font(30.0), TextColor(Color::WHITE)))
        .id();
    commands
        .spawn((
            LeaveButton,
            RelativeCursorPosition::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(30.0),
                top: Val::Px(28.0),
                padding: UiRect::axes(Val::Px(18.0), Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
            ChildOf(root),
        ))
        .with_child((Text::new(SKIP), font(22.0), TextColor(Color::WHITE)));
    let finish = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(32.0),
                ..default()
            },
            Visibility::Hidden,
            ChildOf(root),
        ))
        .with_child((Text::new(COMPLETE), font(64.0), TextColor(Color::WHITE)))
        .with_child((
            LeaveButton,
            RelativeCursorPosition::default(),
            Node {
                padding: UiRect::axes(Val::Px(40.0), Val::Px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.98, 0.78, 0.1)),
            children![(Text::new(CONTINUE), font(30.0), TextColor(Color::BLACK))],
        ))
        .id();
    commands.insert_resource(Canvas {
        black,
        welcome,
        instruction,
        text,
        finish,
        finished_at: None,
    });
}

/// The canvas for the tutorial's state at match time `t` (seconds).
fn black_alpha(t: &TutorialState, now: f32, fade: f32, finished_at: Option<f32>) -> f32 {
    match finished_at {
        Some(at) if t.finished => FINISH_ALPHA * ((now - at) / fade).clamp(0.0, 1.0),
        _ => 1.0 - ((now - FADE_WAIT) / fade).clamp(0.0, 1.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    canvas: Option<ResMut<Canvas>>,
    mut vis: Query<&mut Visibility>,
    mut bg: Query<&mut BackgroundColor>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
    mut cursor: Query<&mut CursorOptions>,
) {
    let (Some(mut c), w) = (canvas, sim.world()) else {
        return;
    };
    let (Some(t), Some(def)) = (
        w.training.as_ref().and_then(|s| s.tutorial.as_ref()),
        rusty1v1_sim::training::data(w).and_then(|d| d.tutorial.as_ref()),
    ) else {
        return;
    };
    let now = w.tick as f32 * w.cfg.dt;
    if t.finished && c.finished_at.is_none() {
        c.finished_at = Some(now);
        // The finish screen's button needs the mouse.
        for mut o in &mut cursor {
            o.grab_mode = CursorGrabMode::None;
            o.visible = true;
        }
    }
    let mut show = |e: Entity, on: bool| {
        if let Ok(mut v) = vis.get_mut(e) {
            *v = if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    };
    show(c.welcome, t.index.is_none());
    show(c.instruction, t.index.is_some() && !t.finished);
    show(c.finish, t.finished);
    if let Ok(mut b) = bg.get_mut(c.black) {
        b.0 = Color::srgba(
            0.0,
            0.0,
            0.0,
            black_alpha(t, now, def.black_screen_time, c.finished_at),
        );
    }
    let line = t
        .index
        .and_then(|i| def.instructions.get(i as usize))
        .map_or("", |i| i.text.as_str());
    if let Some(&label) = children.get(c.text).ok().and_then(|k| k.first()) {
        if let Ok(mut s) = texts.get_mut(label) {
            if s.0 != line {
                s.0 = line.to_owned();
            }
        }
    }
}

fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    q: Query<(&RelativeCursorPosition, &InheritedVisibility), With<LeaveButton>>,
    mut leave: MessageWriter<Leave>,
) {
    let over = |(c, v): (&RelativeCursorPosition, &InheritedVisibility)| c.cursor_over() && v.get();
    if mouse.just_released(MouseButton::Left) && q.iter().any(over) {
        leave.write(Leave::ToLobby);
    }
}

fn clear(mut commands: Commands, sim: Option<Res<Sim>>, canvas: Option<Res<Canvas>>) {
    if sim.is_none() && canvas.is_some() {
        commands.remove_resource::<Canvas>();
    }
}

pub struct TrainingViewPlugin;

impl Plugin for TrainingViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (spawn, update, clicks)
                .chain()
                .run_if(resource_exists::<Sim>),
        )
        .add_systems(Update, clear);
    }
}
