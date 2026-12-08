//! The Clash rounds' screen (`docs/port/modes-box.md` §4): `PauseCanvas/ClashScreen` of the original
//! (`ignored/decompiled/1v1/Justplay/Gameplay/Modes/ClashUIController.cs`, `ClashModeScoreboard.cs`),
//! the converted `clash` screen of `ui.ron`. It reads the sim's [`rusty1v1_sim::clash::Clash`]: the round
//! scoreboard ("Round n" / "Final Round" / "Match Over", a win or loss dot per round played) while a
//! round waits to start and when the match is over, and the countdown (3, 2, 1, then "GO!"). Not
//! drawn: the VS screen with the players' models (`Container`, left out of `ui.ron`), the animations
//! and sounds.
use bevy::prelude::*;
use rusty1v1_sim::clash::{Clash, Stage};
use rusty1v1_sim::data::modes::ModeInfo;
use rusty1v1_sim::game::Phase;

use crate::menu::{set_display, set_text};
use crate::sim::Sim;
use crate::ui::{Label, Tree, Ui};

/// `ClashModeScoreboard`'s serialized texts (`NormalMap` #918).
const ROUND: &str = "Round {0}";
const FINAL_ROUND: &str = "Final Round";
const MATCH_OVER: &str = "Match Over";
/// `ClashUIController._roundStartText` and `_startCountingDownFrom` (#8274).
const GO: &str = "GO!";
const COUNT_FROM: u32 = 3;
/// How long "GO!" shows after a round starts (inferred: the countdown animator's clip is not
/// converted).
const GO_SECONDS: f32 = 1.0;
/// The first countdown shows the board this long after it began: 1 s to `CloseIntroScreen`, then
/// `_delayBeforeShowingScoreboardAtStart` (2.5 s).
const BOARD_AT_START: f32 = 3.5;
/// How long the scoreboard shows after each `Start` trigger: `1v1ClashScoreboard.controller` plays
/// `ScoreboardEnter2` (0.483 s), `ScoreboardIdle` (0.333 s at speed 0.3) and `ScoreboardExit2` (0.25 s,
/// alpha to 0) in a row.
const BOARD_SECONDS: f32 = 0.483_333_3 + 0.333_333_3 / 0.3 + 0.25;

/// What the screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The scoreboard's title, when it shows.
    pub board: Option<String>,
    /// Per round dot: `Some(true)` won, `Some(false)` lost, `None` not played.
    pub dots: [Option<bool>; 3],
    /// The countdown's text, when it shows.
    pub countdown: Option<String>,
}

/// The screen for the player whose side (team, or own id) is `mine`.
pub fn view(c: &Clash, phase: Phase, mine: u32, m: &ModeInfo, dt: f32) -> View {
    let length = m.game_length as f32;
    let mut dots = [None; 3];
    for (d, r) in dots.iter_mut().zip(&c.results) {
        // `RoundOver(isWin)`: nobody left alive counts as a loss for everyone (`EndRound`, :116).
        *d = Some(*r == Some(mine));
    }
    let round_title = || {
        if c.final_round(m.score_to_win) {
            FINAL_ROUND.to_owned()
        } else {
            ROUND.replace("{0}", &c.round.to_string())
        }
    };
    // Seconds until the round starts, while it waits (the first round: the match's countdown).
    let wait = match (phase, c.stage) {
        (Phase::Starting { ticks }, _) => Some(ticks as f32 * dt),
        (Phase::InProgress { .. }, Stage::Waiting { ticks: Some(t) }) => Some(t as f32 * dt),
        _ => None,
    };
    let countdown = wait
        .map(|s| s.ceil() as u32)
        .filter(|&n| n > 0 && n <= COUNT_FROM)
        .map(|n| n.to_string())
        .or_else(|| match (phase, c.stage) {
            // `SetRemainingTime(GameLength)` at `StartRound`: the time since is what is gone of it.
            (Phase::InProgress { ticks: Some(t) }, Stage::Playing)
                if length - t as f32 * dt < GO_SECONDS =>
            {
                Some(GO.to_owned())
            }
            _ => None,
        });
    // Seconds since the board's `Start` trigger: `DisplayRoundStartScoreboard` 1 + 2.5 s into the first
    // countdown (`CloseIntroScreen`, `_delayBeforeShowingScoreboardAtStart`) and at each reset
    // (`OnRoundReset`), `DisplayMatchOver` when the match ends (`OnGameEnded`).
    let shown = |since: f32| (0.0..BOARD_SECONDS).contains(&since);
    let board = match phase {
        Phase::Starting { .. } => wait
            .filter(|&s| shown(m.custom_game_start_delay - BOARD_AT_START - s))
            .map(|_| round_title()),
        Phase::InProgress { .. } => wait
            .filter(|&s| shown(m.custom_game_start_delay - s))
            .map(|_| round_title()),
        Phase::Ending { ticks }
            if shown(m.delay_before_result_screen_display - ticks as f32 * dt) =>
        {
            Some(MATCH_OVER.to_owned())
        }
        _ => None,
    };
    View {
        board,
        dots,
        countdown,
    }
}

#[derive(Resource)]
struct ClashScreen(Entity);

fn spawn(mut commands: Commands, ui: Option<Res<Ui>>, server: Res<AssetServer>, sim: Res<Sim>) {
    let Some(ui) = ui else { return };
    if sim.world().clash.is_none() {
        return;
    }
    // A root of its own under the result screens (20): the match's, gone with it (`menu::leave`).
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(19),
        ))
        .id();
    if let Some(e) = ui.spawn(&mut commands, &server, "clash", root, true) {
        commands.insert_resource(ClashScreen(e));
    }
}

fn update(
    sim: Res<Sim>,
    screen: Option<Res<ClashScreen>>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    mut colors: Query<&mut TextColor>,
    labels: Query<&Label>,
) {
    let w = sim.world();
    let (Some(c), Some(g), Some(s)) = (&w.clash, &w.game, screen) else {
        return;
    };
    let Ok(t) = trees.get(s.0) else { return };
    let m = &w.cfg.mode;
    let mine = if m.is_teams {
        g.team_of(sim.me).map_or(u32::MAX, u32::from)
    } else {
        sim.me
    };
    let v = view(c, g.phase, mine, m, w.cfg.dt);
    set_display(&mut nodes, t.get("Scoreboard"), v.board.is_some());
    if let Some(title) = &v.board {
        set_text(
            &mut texts,
            &labels,
            t.get("Scoreboard/bg/Title/RoundText (TMP)"),
            title,
        );
    }
    for (i, d) in v.dots.iter().enumerate() {
        let dot = |n: &str| t.get(&format!("Scoreboard/bg/Round{}/{n}", i + 1));
        set_display(&mut nodes, dot("ScoreDotWin"), *d == Some(true));
        set_display(&mut nodes, dot("ScoreDotLose"), *d == Some(false));
    }
    let go = t.get("1v1ClashCountdown/GoText (TMP)");
    set_display(&mut nodes, go, v.countdown.is_some());
    if let Some(n) = &v.countdown {
        set_text(&mut texts, &labels, go, n);
        // Authored transparent: the countdown animator fades it in.
        if let Some(mut col) = go
            .and_then(|e| labels.get(e).ok())
            .and_then(|l| colors.get_mut(l.0).ok())
        {
            col.0.set_alpha(1.0);
        }
    }
}

pub struct ClashViewPlugin;

impl Plugin for ClashViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, spawn.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                update
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_go_and_the_scoreboard() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("1v1_Clash_Box").unwrap();
        let dt = 0.05;
        let mut c = Clash::default();
        // First countdown (7 s): the board from 3.5 s left, digits from 3 s left.
        let v = view(&c, Phase::Starting { ticks: 100 }, 0, m, dt);
        assert_eq!((v.board, v.countdown), (None, None));
        let v = view(&c, Phase::Starting { ticks: 41 }, 0, m, dt);
        assert_eq!(v.board.as_deref(), Some("Round 1"));
        assert_eq!(v.countdown.as_deref(), Some("3"));
        // The board's animation is over 1.84 s after it began: the digits show alone.
        let v = view(&c, Phase::Starting { ticks: 30 }, 0, m, dt);
        assert_eq!((v.board, v.countdown.as_deref()), (None, Some("2")));
        c.stage = Stage::Playing;
        let v = view(&c, Phase::InProgress { ticks: Some(1790) }, 0, m, dt);
        assert_eq!((v.board, v.countdown.as_deref()), (None, Some("GO!")));
        // Round 2 lost by me (side 0), then round 3 is the final one.
        c.results = vec![Some(1), None];
        c.round = 3;
        c.stage = Stage::Waiting { ticks: Some(130) };
        let v = view(&c, Phase::InProgress { ticks: Some(1800) }, 0, m, dt);
        assert_eq!(v.board.as_deref(), Some("Final Round"));
        assert_eq!(v.dots, [Some(false), Some(false), None]);
        c.stage = Stage::Waiting { ticks: Some(20) };
        let v = view(&c, Phase::InProgress { ticks: Some(1800) }, 0, m, dt);
        assert_eq!((v.board, v.countdown.as_deref()), (None, Some("1")));
        c.results.push(Some(0));
        let v = view(&c, Phase::Ending { ticks: 100 }, 0, m, dt);
        assert_eq!(v.board.as_deref(), Some("Match Over"));
        assert_eq!(v.dots, [Some(false), Some(false), Some(true)]);
    }
}
