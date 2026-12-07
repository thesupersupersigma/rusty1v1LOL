//! The match on screen (modes with a match flow, `sim::game`): waiting for an opponent, the start
//! countdown, match number, score and time left, the win/defeat banner and the result screen with
//! the rematch key. Plain text; the original's screens are art (`ResultScreenManager`).
use bevy::prelude::*;
use bevy::text::FontSize;
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::game::{Match, Phase};
use rusty1v1_sim::EntityId;

use crate::scene::SceneSet;
use crate::sim::Sim;

#[derive(Component)]
struct Top;

#[derive(Component)]
struct Center;

/// The two lines: the status bar at the top and the big message in the middle.
pub fn lines(g: &Match, me: EntityId, roster: &[RosterEntry], dt: f32) -> (String, String) {
    let name = |id: EntityId| {
        roster
            .iter()
            .find(|r| r.player == id)
            .map_or_else(|| format!("Player {id}"), |r| r.name.clone())
    };
    let other = g.players.iter().copied().find(|&p| p != me);
    let score = match other {
        Some(o) => format!("You {} : {} {}", g.wins_of(me), g.wins_of(o), name(o)),
        None => format!("You {}", g.wins_of(me)),
    };
    let secs = |ticks: u32| (ticks as f32 * dt).ceil() as u32;
    let result = || match &g.outcome {
        Some(o) if o.tie => "Draw".to_owned(),
        Some(o) if o.winners.contains(&me) => "Victory".to_owned(),
        Some(_) => "Defeat".to_owned(),
        None => String::new(),
    };
    let top = |extra: String| format!("Match {}   {score}{extra}", g.round);
    match g.phase {
        Phase::Waiting => (String::new(), "Waiting for an opponent...".into()),
        Phase::Starting { ticks } => (
            top(String::new()),
            format!("Match {} starts in {}", g.round, secs(ticks)),
        ),
        Phase::InProgress { ticks } => {
            let clock = ticks.map_or(String::new(), |t| {
                let s = secs(t);
                format!("   {}:{:02}", s / 60, s % 60)
            });
            (top(clock), String::new())
        }
        Phase::Ending { .. } => (top(String::new()), result()),
        Phase::Ended => {
            let asked = g.rematch.contains(&me);
            let hint = if g.players.len() < 2 {
                "Your opponent left. Waiting for a new one...".to_owned()
            } else if asked {
                format!(
                    "Waiting for {} to press Enter...",
                    other.map_or("the other player".into(), name)
                )
            } else {
                "Press Enter for a rematch".to_owned()
            };
            (top(String::new()), format!("{}\n{hint}", result()))
        }
    }
}

fn setup(mut commands: Commands) {
    let font = |px| TextFont {
        font_size: FontSize::Px(px),
        ..default()
    };
    let strip = |top: Val| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top,
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn(strip(px(8))).with_child((
        Top,
        Text::new(""),
        font(20.0),
        TextColor(Color::WHITE),
    ));
    commands.spawn(strip(percent(30))).with_child((
        Center,
        Text::new(""),
        font(40.0),
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
        TextShadow::default(),
    ));
}

fn update(
    sim: Res<Sim>,
    mut top: Query<&mut Text, (With<Top>, Without<Center>)>,
    mut center: Query<&mut Text, (With<Center>, Without<Top>)>,
) {
    let w = sim.world();
    let (t, c) = w.game.as_ref().map_or_else(Default::default, |g| {
        lines(g, sim.me, sim.roster(), w.cfg.dt)
    });
    for mut x in &mut top {
        if x.0 != t {
            x.0.clone_from(&t);
        }
    }
    for mut x in &mut center {
        if x.0 != c {
            x.0.clone_from(&c);
        }
    }
}

pub struct MatchHudPlugin;

impl Plugin for MatchHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(Update, update.in_set(SceneSet::Draw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_sim::game::Outcome;

    #[test]
    fn texts_follow_the_match() {
        let mut g = Match::new();
        let roster = [RosterEntry {
            player: 1,
            name: "Friend".into(),
            skin: String::new(),
            kills: 0,
            deaths: 0,
            connected: true,
        }];
        assert_eq!(lines(&g, 0, &roster, 0.05).1, "Waiting for an opponent...");
        g.players = vec![0, 1];
        g.round = 2;
        g.wins = vec![(0, 1)];
        g.phase = Phase::Starting { ticks: 41 };
        assert_eq!(lines(&g, 0, &roster, 0.05).1, "Match 2 starts in 3");
        g.phase = Phase::InProgress { ticks: Some(2000) };
        assert_eq!(
            lines(&g, 0, &roster, 0.05).0,
            "Match 2   You 1 : 0 Friend   1:40"
        );
        g.outcome = Some(Outcome {
            winners: vec![1],
            tie: false,
            timed_out: false,
        });
        g.phase = Phase::Ended;
        assert_eq!(
            lines(&g, 0, &roster, 0.05).1,
            "Defeat\nPress Enter for a rematch"
        );
        g.rematch = vec![0];
        assert_eq!(
            lines(&g, 0, &roster, 0.05).1,
            "Defeat\nWaiting for Friend to press Enter..."
        );
    }
}
