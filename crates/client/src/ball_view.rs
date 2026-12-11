//! LOL Ball and DogTags on screen (`docs/port/modes-ball.md`): the field ball and its indicator over the
//! holder's head (`LOLBallFieldBall._indicator`, `LateUpdate`), the scene's messages (`LOLBallUIManager`,
//! `DogTagsUIManager`: texts from `NormalMap.unity` &83439 and the DogTags manager's values) as the HUD's
//! toast, and the team counter's "first to" header (`FirstTeamToScoreBackground` of the `team_scores`
//! screen). The ball and the scores are the sim's (`rusty1v1_sim::ball`). The ball's mesh, trail, shadow
//! and the goal effects are not converted: a plain sphere and cone **(inferred colours)**. Drawing only.
use bevy::prelude::*;
use rusty1v1_sim::data::modes::GameModeType;
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::SimEvent;

use crate::fx::Toast;
use crate::matchui::Paint;
use crate::scene::SceneSet;
use crate::sim::Sim;
use crate::ui::Tree;

/// The ball's visible size: the `Mesh` child (scale 1.5, `LOLBall_Arena.unity:238317`) of `Mesh/Neon_Ball.asset`, whose
/// bounds' extent is 0.2004: 0.2004 x 1.5 = 0.30 (the collider is 0.25).
const BALL_RADIUS: f32 = 0.30;
const BALL_COLOR: Color = Color::srgb(1.0, 0.55, 0.1);
const INDICATOR_COLOR: Color = Color::srgb(1.0, 0.85, 0.1);
/// The indicator floats this far over the holder's feet (`PlayerController.HeadPosition` and the arrow's
/// own offset, inferred).
const INDICATOR_HEIGHT: f32 = 2.6;

/// `LOLBallUIManager` (NormalMap.unity &83439).
const SCORE_FORMAT: &str = "Score {0} points to win";
const ALLY_GOAL: &str = "{0} scored a goal!";
const ALLY_OWN_GOAL: &str = "{0} scored an own goal!";
const GOAL_TOAST: f32 = 3.0;
const ALLY_DROPPED: &str = "Oh no! Our team dropped the ball!";
const ENEMY_DROPPED: &str = "Nice! The rival team dropped the ball!";
const DROPPED_TOAST: f32 = 3.0;
const YOU_HAVE_BALL: &str = "You have the ball!\nTake it to the rival's goal post!";
const ALLY_HAS_BALL: &str = "{0} has the ball!\nGo to the rival's goal post!";
const ENEMY_HAS_BALL: &str = "{0} has the ball!\nProtect our goal post";
const GAME_START: &str = "Grab the ball and take it to the rival's goal post!";
const GAME_START_TOAST: f32 = 15.0;
const BALL_RESET: &str = "Ball has been reset.";
const BALL_RESET_TOAST: f32 = 3.0;
/// `_timeRemainingEvents` with a message (26 s only starts a playlist), `_timeRemainingToastDuration` 3.
const TIME_REMAINING: [(u32, &str); 3] = [
    (60, "60 Seconds Remaining"),
    (30, "30 Seconds Remaining"),
    (15, "15 Seconds Remaining"),
];
const TIME_TOAST: f32 = 3.0;
/// `DogTagsUIManager` (the scene's values): `_gameStartedText`, `_scoreTextFormat`,
/// `_alliedTagPickedUpText`, `_enemyTagPickedUpText`, `_eventTextDuration` 2.5.
const TAGS_START: &str = "Eliminate enemies and pick up their Tags";
const TAGS_FORMAT: &str = "Collect {0} Tags to win";
const ALLY_TAG: &str = "Ally Tag saved!";
const ENEMY_TAG: &str = "Enemy Tag collected! +1";
const TAG_TEXT: f32 = 2.5;

#[derive(Component)]
struct BallMesh;

#[derive(Component)]
struct Indicator;

/// The last "seconds remaining" message shown, so each shows once.
#[derive(Resource, Default)]
struct Shown(Option<u32>);

pub struct BallViewPlugin;

impl Plugin for BallViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                messages
                    .in_set(SceneSet::Sync)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                Update,
                (draw, header)
                    .in_set(SceneSet::Draw)
                    .run_if(resource_exists::<Sim>),
            );
    }
}

/// Spawned with the match's entities (gone with them, `menu::leave`).
fn setup(
    mut commands: Commands,
    sim: Res<Sim>,
    mut shown: ResMut<Shown>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    shown.0 = None;
    if !sim.world().ball.as_ref().is_some_and(|s| s.ball.is_some()) {
        return;
    }
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.5,
            ..default()
        })
    };
    let (ball, arrow) = (mat(BALL_COLOR), mat(INDICATOR_COLOR));
    commands.spawn((
        BallMesh,
        Mesh3d(meshes.add(Sphere::new(BALL_RADIUS).mesh().uv(24, 12))),
        MeshMaterial3d(ball),
        Transform::default(),
        Visibility::Hidden,
    ));
    commands.spawn((
        Indicator,
        Mesh3d(meshes.add(Cone::new(0.3, 0.6))),
        MeshMaterial3d(arrow),
        // Point down.
        Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
        Visibility::Hidden,
    ));
}

/// The ball where it is, hidden while held or after a goal; the indicator over it or its holder.
#[allow(clippy::type_complexity)]
fn draw(
    sim: Res<Sim>,
    time: Res<Time>,
    mut ball: Query<(&mut Transform, &mut Visibility), (With<BallMesh>, Without<Indicator>)>,
    mut arrow: Query<(&mut Transform, &mut Visibility), (With<Indicator>, Without<BallMesh>)>,
) {
    let w = sim.world();
    let Some(b) = w.ball.as_ref().and_then(|s| s.ball.as_ref()) else {
        return;
    };
    let loose = b.active && b.holder.is_none();
    if let Ok((mut t, mut v)) = ball.single_mut() {
        t.translation = b.pos;
        v.set_if_neq(if loose {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
    let over = match b.holder {
        Some(h) => w.avatar(h).map(|a| a.pos + Vec3::Y * INDICATOR_HEIGHT),
        None if b.active => Some(b.pos + Vec3::Y * (BALL_RADIUS + 0.8)),
        None => None,
    };
    if let Ok((mut t, mut v)) = arrow.single_mut() {
        let bob = (time.elapsed_secs() * 3.0).sin() * 0.1;
        if let Some(p) = over {
            t.translation = p + Vec3::Y * bob;
        }
        v.set_if_neq(if over.is_some() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
}

fn show(toast: &mut Toast, text: &str, seconds: f32) {
    toast.show(text);
    toast.left = seconds;
}

/// The managers' messages from this frame's events, before `fx` takes them (`SceneSet::Frame`).
fn messages(sim: Res<Sim>, mut toast: ResMut<Toast>, mut shown: ResMut<Shown>) {
    let w = sim.world();
    let Some(g) = w.game.as_ref() else { return };
    let kind = w.cfg.mode.game_mode_type;
    if !matches!(kind, GameModeType::LOLBall | GameModeType::DogTags) {
        return;
    }
    let me = sim.me;
    let mine = g.team_of(me);
    let name = |id: u32| {
        sim.roster()
            .iter()
            .find(|r| r.player == id)
            .map_or_else(|| format!("Player {id}"), |r| r.name.clone())
    };
    // `HasGameEnded`: no more messages.
    let ended = g.decided();
    for e in &sim.events {
        match *e {
            _ if ended => {}
            SimEvent::RoundStarted { .. } if kind == GameModeType::DogTags => {
                show(&mut toast, TAGS_START, TAG_TEXT);
            }
            SimEvent::BallReset { start } => {
                let (text, s) = if start {
                    (GAME_START, GAME_START_TOAST)
                } else {
                    (BALL_RESET, BALL_RESET_TOAST)
                };
                show(&mut toast, text, s);
            }
            SimEvent::BallPickedUp { player } => {
                let text = if player == me {
                    YOU_HAVE_BALL.to_owned()
                } else if g.team_of(player) == mine {
                    ALLY_HAS_BALL.replace("{0}", &name(player))
                } else {
                    ENEMY_HAS_BALL.replace("{0}", &name(player))
                };
                // `_ballHoldingToast.ShowNonLocalized(text, 0)`: until the ball changes hands.
                show(&mut toast, &text, f32::MAX);
            }
            SimEvent::BallDropped { player } => {
                toast.left = 0.0;
                // Only a death drop is told (`OnBallDropped`: `playerController.IsDead`).
                if !w.avatar(player).is_some_and(|a| a.alive) {
                    let ours = player == me || g.team_of(player) == mine;
                    let text = if ours { ALLY_DROPPED } else { ENEMY_DROPPED };
                    show(&mut toast, text, DROPPED_TOAST);
                }
            }
            SimEvent::GoalScored { team, scorer } => {
                // `ShowGoalMessage`: ours or theirs, own goal or not (the colours are dropped).
                let own = g.team_of(scorer) != Some(team);
                let text = if own { ALLY_OWN_GOAL } else { ALLY_GOAL };
                show(&mut toast, &text.replace("{0}", &name(scorer)), GOAL_TOAST);
            }
            SimEvent::TagCollected { player, scored } if player == me => {
                show(
                    &mut toast,
                    if scored { ENEMY_TAG } else { ALLY_TAG },
                    TAG_TEXT,
                );
            }
            _ => {}
        }
    }
    // `UpdateTimeRemainingMessages` (LOL Ball only).
    if let (GameModeType::LOLBall, Phase::InProgress { ticks: Some(t) }, false) =
        (kind, g.phase, ended)
    {
        let left = (t as f32 * w.cfg.dt).ceil() as u32;
        let due = TIME_REMAINING.iter().rfind(|(s, _)| left <= *s);
        if let Some(&(s, text)) = due {
            if shown.0.is_none_or(|last| s < last) {
                shown.0 = Some(s);
                show(&mut toast, text, TIME_TOAST);
            }
        }
    }
}

/// `UpdateScoreText`: "Score 3 points to win" / "Collect 20 Tags to win" under the team boxes.
fn header(sim: Res<Sim>, trees: Query<&Tree>, mut paint: Paint) {
    let m = &sim.world().cfg.mode;
    let format = match m.game_mode_type {
        GameModeType::LOLBall => SCORE_FORMAT,
        GameModeType::DogTags => TAGS_FORMAT,
        _ => return,
    };
    let Some(t) = trees.iter().find(|t| t.screen == "team_scores") else {
        return;
    };
    let node = "FirstTeamToScoreBackground";
    paint.show(t.get(node), true);
    paint.text(
        t.get(&format!("{node}/FirstTeamToScoreText")),
        &format.replace("{0}", &m.score_to_win.to_string()),
    );
}
