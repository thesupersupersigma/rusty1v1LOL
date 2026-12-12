//! The Clash rounds' screen (`docs/port/modes-box.md` §4): `PauseCanvas/ClashScreen` of the original
//! (`ignored/decompiled/1v1/Justplay/Gameplay/Modes/ClashUIController.cs`, `ClashModeScoreboard.cs`),
//! the converted `clash` screen of `ui.ron`. It reads the sim's [`rusty1v1_sim::clash::Clash`]: the round
//! scoreboard ("Round n" / "Final Round" / "Match Over", a win or loss dot per round played) while a
//! round waits to start and when the match is over, the countdown (3, 2, 1, then "GO!") and the VS
//! screen (`Container`: each side's first player drawn by a stage like the locker's, the names, the winner
//! banner). Not drawn: the animations, particles and sounds, and the VS screen's other team members' models.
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

/// The VS screen's `Enter` animation waits in `Idle` for `MatchStart`, which `CloseIntroScreen` sends 1 s
/// after the countdown began; then `Exit` (0.333 s) slides it away (`1v1Clash.controller`).
const INTRO_AFTER_COUNTDOWN: f32 = 1.0 + 0.333_333_3;
/// `EndMatch`: `Enter-endmatch-win`/`-loose` (0.5 s), `Win`/`Loose` (2.5 s), `Exit-endmatch-*` (0.5 s).
const OUTRO_SECONDS: f32 = 3.5;

/// When the VS screen shows: from the match's load until the intro is gone (`EnterMatch`, only with
/// others in the room), and as the match ends (`EndMatch`).
pub fn vs_shown(phase: Phase, others: bool, m: &ModeInfo, dt: f32) -> bool {
    others
        && match phase {
            Phase::Waiting => true,
            Phase::Starting { ticks } => {
                m.custom_game_start_delay - ticks as f32 * dt < INTRO_AFTER_COUNTDOWN
            }
            Phase::Ending { ticks } => {
                m.delay_before_result_screen_display - (ticks as f32 * dt) < OUTRO_SECONDS
            }
            _ => false,
        }
}

/// The VS screen's sides (`EnterMatch`): me, then my teammates (teams) on the left, the others on the right,
/// in room order.
pub fn vs_sides(g: &rusty1v1_sim::game::Match, m: &ModeInfo, me: u32) -> (Vec<u32>, Vec<u32>) {
    let mut left = vec![me];
    let mut right = Vec::new();
    for &p in g
        .players
        .iter()
        .filter(|&&p| p != me && !g.left.contains(&p))
    {
        if m.is_teams && g.team_of(p) == g.team_of(me) {
            left.push(p);
        } else {
            right.push(p);
        }
    }
    (left, right)
}

/// The two VS stages (left, right): their own render layers and rig ids, next to the locker's.
#[derive(Resource)]
struct VsStages([crate::locker::Stage; 2]);
const VS_LAYERS: [usize; 2] = [8, 9];
const VS_RIGS: [u32; 2] = [u32::MAX - 1, u32::MAX - 2];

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

#[allow(clippy::too_many_arguments)]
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
    // The VS screen.
    let (left, right) = vs_sides(g, m, sim.me);
    let vs = vs_shown(g.phase, !right.is_empty(), m, w.cfg.dt);
    set_display(&mut nodes, t.get("Container"), vs);
    let won = g.outcome.as_ref().map(|o| o.winners.contains(&sim.me));
    for (side, players) in [("l", &left), ("r", &right)] {
        let panel_side = if side == "l" {
            "LeftPanel"
        } else {
            "RightPanel"
        };
        let first = format!("Container/{panel_side}/PlayerPanel-{side}");
        for i in 0..4 {
            // The other three panels are children of the first.
            let path = if i == 0 {
                first.clone()
            } else {
                format!("{first}/PlayerPanel-{side} ({i})")
            };
            let at = |x: &str| t.get(&format!("{path}/{x}"));
            let p = players.get(i);
            set_display(&mut nodes, at("Bg"), p.is_some());
            set_display(&mut nodes, at("PlayerNameText (TMP)"), p.is_some());
            // No ranks without accounts (`GetRankByXP`).
            set_display(&mut nodes, at("RankIcon"), false);
            let winner =
                matches!((g.phase, won), (Phase::Ending { .. }, Some(w)) if w == (side == "l"));
            set_display(
                &mut nodes,
                at(&format!("WinnerContainer-{side}")),
                p.is_some() && winner,
            );
            if let Some(r) = p.and_then(|&p| sim.roster().iter().find(|r| r.player == p)) {
                set_text(&mut texts, &labels, at("PlayerNameText (TMP)"), &r.name);
            }
        }
    }
}

/// Each VS side's first player on a stage of its own, drawn into the side's `PlayerTexture`.
#[allow(clippy::too_many_arguments)]
fn vs_stages(
    mut commands: Commands,
    sim: Option<Res<Sim>>,
    screen: Option<Res<ClashScreen>>,
    stages: Option<ResMut<VsStages>>,
    trees: Query<&Tree>,
    nodes: Query<&Node>,
    mut images: Query<&mut ImageNode>,
    mut assets: ResMut<Assets<Image>>,
    mut skins: ResMut<crate::skins::Skins>,
    art: Option<Res<crate::character::CharacterArt>>,
    mut rigs: ResMut<crate::character::Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let tree = screen.as_ref().and_then(|s| trees.get(s.0).ok());
    let shown = tree
        .and_then(|t| t.get("Container"))
        .and_then(|e| nodes.get(e).ok())
        .is_some_and(|n| n.display != Display::None);
    let (Some(sim), Some(t), true) = (sim, tree, shown) else {
        if let Some(s) = stages {
            for st in &s.0 {
                crate::locker::drop_stage(&mut commands, st, &mut rigs);
            }
            commands.remove_resource::<VsStages>();
        }
        return;
    };
    let w = sim.world();
    let Some(g) = &w.game else { return };
    let (left, right) = vs_sides(g, &w.cfg.mode, sim.me);
    let Some(mut stages) = stages else {
        let mut make = |i: usize, panel: &str| {
            let size = crate::locker::TEXTURE_SIZE;
            let image = assets.add(Image::new_target_texture(
                size,
                size,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                None,
            ));
            let texture = t.get(&format!(
                "Container/{panel}/CharacterDisplay-{}/PlayerTexture",
                ["l", "r"][i]
            ));
            if let Some(mut n) = texture.and_then(|e| images.get_mut(e).ok()) {
                n.image = image.clone();
            }
            crate::locker::spawn_stage(&mut commands, image, VS_LAYERS[i], VS_RIGS[i])
        };
        let s = [make(0, "LeftPanel"), make(1, "RightPanel")];
        commands.insert_resource(VsStages(s));
        return;
    };
    for (i, side) in [&left, &right].into_iter().enumerate() {
        let skin = side
            .first()
            .and_then(|&p| sim.roster().iter().find(|r| r.player == p))
            .map_or_else(|| skins.data.default.clone(), |r| r.skin.clone());
        let st = &mut stages.0[i];
        crate::locker::show_skin(
            &mut commands,
            st,
            &mut skins,
            art.as_deref(),
            &mut rigs,
            &server,
            &skin,
        );
        crate::locker::idle_stage(
            st,
            art.as_deref(),
            &mut rigs,
            time.delta_secs(),
            &mut players,
        );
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
            )
            .add_systems(
                Update,
                vs_stages
                    .after(update)
                    .run_if(resource_exists::<crate::skins::Skins>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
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

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_vs_screen_shows_for_the_intro_and_the_outro() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("1v1_Clash_Box").unwrap();
        let dt = 0.05;
        assert!(vs_shown(Phase::Waiting, true, m, dt));
        assert!(
            !vs_shown(Phase::Waiting, false, m, dt),
            "alone: no VS screen"
        );
        // 7 s countdown: shown for 1 + 0.333 s of it.
        assert!(vs_shown(Phase::Starting { ticks: 120 }, true, m, dt));
        assert!(!vs_shown(Phase::Starting { ticks: 110 }, true, m, dt));
        assert!(!vs_shown(
            Phase::InProgress { ticks: Some(10) },
            true,
            m,
            dt
        ));
        // The end: 3.5 s of the 5 s before the result screen.
        assert!(vs_shown(Phase::Ending { ticks: 100 }, true, m, dt));
        assert!(!vs_shown(Phase::Ending { ticks: 20 }, true, m, dt));
    }
}
