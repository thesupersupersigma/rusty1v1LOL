//! The match's own screens from `NormalMap`'s `PauseCanvas` (`docs/port/ui.md` §2–§4): waiting for
//! players, "You were eliminated by", the win / defeat transition, the 1v1 result screen with Continue
//! and Play Again (`ResultScreenManager`, `FFALeaderboardManager`, `PlayerLeaderboardItem`), and the pause
//! menu (`PausePanel`). They read the match from the sim and only send intents: leave (Continue, Exit),
//! queue again (Play Again), resume.
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::data::modes::{ModeInfo, WinConditionType};
use rusty1v1_sim::game::{Match, Outcome, Phase};
use rusty1v1_sim::{EntityId, SimEvent};

use crate::input::Grab;
use crate::menu::{set_display, set_text, Flow, Leave};
use crate::profile::{MatchResult, Profile};
use crate::sim::Sim;
use crate::ui::{Clicked, Label, Tree, Ui};

/// What the match screens show; the HUD hides while either is up (`MainCanvasManager.SetVisibility`).
#[derive(Resource, Default, Debug)]
pub struct MatchUi {
    pub paused: bool,
    pub result: bool,
    /// The killer's name once I was eliminated (`ShowEliminatedNotification`).
    eliminated_by: Option<String>,
    /// The match's result was counted into the profile.
    counted: bool,
    /// Settings opened from the pause menu.
    pub settings: bool,
    /// Ask the input to take the mouse (the pause menu's "click to resume").
    pub grab: bool,
}

#[derive(Resource)]
struct Screens {
    results: Entity,
    pause: Entity,
}

/// "Results screens" table entries (`MatchResultInfo.GetResultString`; the English defaults are the
/// `DEFAULT_*_RESULT_TEXT` constants, `DEC/MatchResultInfo.cs`).
const RESULTS: &str = "Results screens";
const VICTORY: (u64, &str) = (5551487616970752, "Victory!");
const DEFEAT: (u64, &str) = (5551538967834624, "Defeat");
const TIME_UP: (u64, &str) = (5551625475354624, "Time's Up!");
const ELIMINATED: (u64, &str) = (
    9128096139735040,
    "You were\n<size=120><color=#FF3000>Eliminated</color></size>\nby <color=#{0}><noparse>{1}</noparse></color>",
);

fn entry(ui: &Ui, (key, english): (u64, &str)) -> String {
    crate::ui::text::plain(ui.texts.entry(RESULTS, key).unwrap_or(english))
}

/// `MatchResultInfo.GetMatchResult`.
pub fn result_of(
    mode: &ModeInfo,
    outcome: Option<&Outcome>,
    me: EntityId,
    left: bool,
) -> MatchResult {
    if mode.win_condition_type == WinConditionType::Undefined {
        return MatchResult::None;
    }
    let Some(o) = outcome else {
        return MatchResult::None;
    };
    if left || !o.winners.contains(&me) {
        MatchResult::Loss
    } else if o.tie {
        MatchResult::Tie
    } else {
        MatchResult::Win
    }
}

/// Whether a match counts into the stats (`ModeInfo.ShouldUpdateProgressAndStats`, `DEC/ModeInfo.cs:447`):
/// not offline, not a custom game (the `1v1` mode is one, so its wins are not counted: Super's decision
/// of 2026-12-08, `docs/port/ui.md` §4), not Zombies, Race or without a win condition. `GachaFTUE` is
/// never active here.
pub fn counts(mode: &ModeInfo) -> bool {
    !mode.is_offline
        && !mode.is_custom_game
        && !matches!(
            mode.win_condition_type,
            WinConditionType::Zombies | WinConditionType::Undefined | WinConditionType::Race
        )
}

/// The rows of the 1v1 result: players by death time, the survivors first
/// (`PlayersManager.GetPlayersSortedByDeathTime`), with `(kills/deaths)` (`PlayerLeaderboardItem`).
pub fn rows(g: &Match, roster: &[RosterEntry]) -> Vec<(String, String, MatchResult)> {
    let o = g.outcome.as_ref();
    let mut players: Vec<&RosterEntry> = roster.iter().collect();
    // Winners first, then the others in join order (who died last is not kept; with two players
    // the loser is the only other one).
    players.sort_by_key(|r| !o.is_some_and(|o| o.winners.contains(&r.player) && !o.tie));
    players
        .into_iter()
        .map(|r| {
            let result = match o {
                Some(o) if o.tie && o.winners.contains(&r.player) => MatchResult::Tie,
                Some(o) if o.winners.contains(&r.player) => MatchResult::Win,
                _ => MatchResult::Loss,
            };
            (
                r.name.clone(),
                format!("({}/{})", r.kills, r.deaths),
                result,
            )
        })
        .collect()
}

fn spawn(
    mut commands: Commands,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    mut state: ResMut<MatchUi>,
) {
    let Some(ui) = ui else { return };
    // The original locks the mouse when the match loads; a browser only lets a click do that, so
    // there the pause menu's "click to resume" comes first.
    *state = MatchUi {
        grab: cfg!(not(target_arch = "wasm32")),
        ..MatchUi::default()
    };
    // Roots of their own: the match's entities, gone with it (`menu::leave`).
    let root = |commands: &mut Commands, z: i32| {
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                GlobalZIndex(z),
            ))
            .id()
    };
    let (r, p) = (root(&mut commands, 20), root(&mut commands, 21));
    let results = ui.spawn(&mut commands, &server, "results", r, true);
    let pause = ui.spawn(&mut commands, &server, "pause", p, true);
    if let (Some(results), Some(pause)) = (results, pause) {
        commands.insert_resource(Screens { results, pause });
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    ui: Res<Ui>,
    grab: Res<Grab>,
    mut state: ResMut<MatchUi>,
    mut profile: ResMut<Profile>,
    flow: Res<Flow>,
) {
    let Some(screens) = screens else { return };
    let (Ok(res), Ok(pause)) = (trees.get(screens.results), trees.get(screens.pause)) else {
        return;
    };
    let w = sim.world();
    let me = sim.me;
    for e in &sim.events {
        if let SimEvent::Killed {
            victim,
            killer: Some(k),
            ..
        } = e
        {
            if *victim == me && *k != me {
                let name = sim
                    .roster()
                    .iter()
                    .find(|r| r.player == *k)
                    .map_or_else(|| format!("Player {k}"), |r| r.name.clone());
                state.eliminated_by = Some(name);
            }
        }
    }
    let game = w.game.as_ref();
    let phase = game.map(|g| g.phase);
    let ended = matches!(phase, Some(Phase::Ended));
    let ending = matches!(phase, Some(Phase::Ending { .. }));
    let waiting = matches!(phase, Some(Phase::Waiting));
    let mine = result_of(
        &w.cfg.mode,
        game.and_then(|g| g.outcome.as_ref()),
        me,
        false,
    );
    let won = mine == MatchResult::Win;
    // The stats, once per match (`GameManager.PostGameUpdates` → `UpdateLocalStats`).
    if let (Some(g), false) = (game, state.counted) {
        if g.outcome.is_some() && counts(&w.cfg.mode) {
            let row = sim.roster().iter().find(|r| r.player == me);
            let (kills, deaths) = row.map_or((0, 0), |r| (r.kills, r.deaths));
            profile
                .stats
                .update(mine, &w.cfg.mode.mode_name, deaths, kills);
            state.counted = true;
        }
    }
    state.result = ended;
    let at = |p: &str| res.get(&format!("Container/{p}"));
    set_display(&mut nodes, res.get("Container"), true);
    set_display(&mut nodes, at("BlackBG"), false);
    set_display(&mut nodes, at("Lost"), false);
    set_display(&mut nodes, at("Timeout"), false);
    set_display(&mut nodes, at("Placement"), false);
    set_display(&mut nodes, at("Spectators"), false);
    set_display(&mut nodes, at("ReportHolder"), false);
    // Waiting for players (`WaitingForPlayersHUD`): "Waiting for players (1/2)".
    set_display(&mut nodes, at("Waiting"), waiting);
    if waiting {
        let n = sim.roster().iter().filter(|r| r.connected).count();
        let max = w.cfg.mode.max_players;
        set_text(
            &mut texts,
            &labels,
            at("Waiting/NumOfPlayers (TMP)"),
            &format!("({n}/{max})"),
        );
    }
    // Eliminated (until the result screen).
    let elim = state.eliminated_by.clone().filter(|_| !ended);
    set_display(&mut nodes, at("Eliminated"), elim.is_some());
    set_display(&mut nodes, at("Eliminated/Container"), elim.is_some());
    if let Some(by) = &elim {
        let s = crate::ui::text::format(&entry(&ui, ELIMINATED), &["FF3000", by]);
        set_text(
            &mut texts,
            &labels,
            at("Eliminated/Container/EliminationText (TMP)"),
            &s,
        );
    }
    // The transition between the end and the result screen (`MatchWinTransition` / `...Defeat...`).
    set_display(&mut nodes, at("WinFxHolder"), ending && won);
    set_display(&mut nodes, at("DefeatFxHolder"), ending && !won);
    // The result screen.
    set_display(&mut nodes, at("ResultScreensContainer"), ended);
    let board = "ResultScreensContainer/1v1LeaderboardResults";
    set_display(&mut nodes, at(board), ended);
    if let (true, Some(g)) = (ended, game) {
        let b = |p: &str| at(&format!("{board}/{p}"));
        let title = match mine {
            MatchResult::Win => entry(&ui, VICTORY),
            MatchResult::Loss => entry(&ui, DEFEAT),
            _ => entry(&ui, TIME_UP),
        };
        set_text(&mut texts, &labels, b("TopPanel/ResultText (TMP)"), &title);
        set_text(
            &mut texts,
            &labels,
            b("TopPanel/Details/ModeText (TMP)"),
            &crate::menu::mode_display(&ui, &w.cfg.mode.mode_name),
        );
        // Rank gain only with `ShouldUpdateRank` (off for `1v1`).
        set_display(
            &mut nodes,
            b("TopPanel/Details/Trophies"),
            w.cfg.mode.should_update_rank,
        );
        let rows = rows(g, sim.roster());
        for i in 0..2 {
            let item = format!(
                "MiddlePanel/LeaderboardContainer/ResultsLeaderboardItem ({})",
                i + 1
            );
            let row = rows.get(i);
            set_display(&mut nodes, b(&item), row.is_some());
            let Some((name, details, r)) = row else {
                continue;
            };
            let p = |x: &str| b(&format!("{item}/{x}"));
            set_text(&mut texts, &labels, p("NameText (TMP)"), name);
            set_text(&mut texts, &labels, p("DetailsText (TMP)"), details);
            // No ranks without the backend: the rank icon stays off.
            set_display(&mut nodes, p("RankIcon"), false);
            set_display(&mut nodes, p("WinnerContainer"), *r == MatchResult::Win);
            set_display(&mut nodes, p("TieContainer"), *r == MatchResult::Tie);
        }
        // `ShouldShowPlayAgainButton`: no party here, `DisablePlayAgain` is not set for `1v1`.
        set_display(&mut nodes, b("BottomPanel/BarContainer/PlayAgain"), true);
    }
    // The pause menu (`PausePanel.PauseGame`): the mouse was let go during the match.
    let alive = w.avatar(me).is_some_and(|a| a.alive);
    let paused =
        !grab.captured && alive && !ended && !waiting && flow.phase == crate::menu::Phase::Match;
    if paused != state.paused {
        state.paused = paused;
        if !paused {
            state.settings = false;
        }
    }
    set_display(
        &mut nodes,
        pause.get("Container"),
        state.paused && !state.settings,
    );
    set_display(
        &mut nodes,
        pause.get("Container/Container/PartyIngameSettings"),
        false,
    );
    set_display(
        &mut nodes,
        pause.get("Container/Container/ColorSettings"),
        false,
    );
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut leave: MessageWriter<Leave>,
    mut state: ResMut<MatchUi>,
    mut flow: ResMut<Flow>,
) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            ("results", "Continue") => {
                leave.write(Leave::ToLobby);
            }
            ("results", "PlayAgain") => {
                leave.write(Leave::PlayAgain);
            }
            ("pause", "ExitButton") => {
                leave.write(Leave::ToLobby);
            }
            ("pause", "ClickToResumeArea") => state.grab = true,
            ("pause", "Settings") => {
                state.settings = true;
                flow.show_settings_over_match(true);
            }
            ("top_panel", "BackButton" | "HomeButton") if state.settings => {
                state.settings = false;
                flow.show_settings_over_match(false);
            }
            _ => {}
        }
    }
}

/// Escape on the result screen is Continue (`ResultScreenManager.Update`); the result screen and the
/// pause menu need the mouse.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<MatchUi>,
    mut leave: MessageWriter<Leave>,
    mut cursor: Query<&mut CursorOptions>,
) {
    if state.result {
        for mut c in &mut cursor {
            if c.grab_mode != CursorGrabMode::None {
                c.grab_mode = CursorGrabMode::None;
                c.visible = true;
            }
        }
        if keys.just_pressed(KeyCode::Escape) {
            leave.write(Leave::ToLobby);
        }
    }
    if state.grab {
        state.grab = false;
        for mut c in &mut cursor {
            c.grab_mode = CursorGrabMode::Locked;
            c.visible = false;
        }
    }
}

pub struct MatchUiPlugin;

impl Plugin for MatchUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MatchUi>()
            .add_systems(Update, spawn.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (clicks, update, keys)
                    .chain()
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(player: EntityId, name: &str, kills: u32, deaths: u32) -> RosterEntry {
        RosterEntry {
            player,
            name: name.into(),
            skin: String::new(),
            kills,
            deaths,
            connected: true,
        }
    }

    #[test]
    fn results_count_like_the_original() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("1v1").unwrap();
        let won = Outcome {
            winners: vec![1],
            tie: false,
            timed_out: false,
        };
        assert_eq!(result_of(m, Some(&won), 1, false), MatchResult::Win);
        assert_eq!(result_of(m, Some(&won), 0, false), MatchResult::Loss);
        assert_eq!(
            result_of(m, Some(&won), 1, true),
            MatchResult::Loss,
            "left mid-game"
        );
        let tie = Outcome {
            winners: vec![0, 1],
            tie: true,
            timed_out: true,
        };
        assert_eq!(result_of(m, Some(&tie), 0, false), MatchResult::Tie);
        let practice = data.modes.mode("Practice").unwrap();
        assert_eq!(result_of(practice, Some(&won), 1, false), MatchResult::None);
        assert!(!counts(m), "1v1 is a custom game");
        assert!(!counts(practice));
        assert!(counts(data.modes.mode("1v1_Competitive").unwrap()));
        let mut g = Match::new();
        g.outcome = Some(won);
        let roster = [entry(0, "Super", 0, 1), entry(1, "Friend", 1, 0)];
        let r = rows(&g, &roster);
        assert_eq!(r[0], ("Friend".into(), "(1/0)".into(), MatchResult::Win));
        assert_eq!(r[1], ("Super".into(), "(0/1)".into(), MatchResult::Loss));
    }
}
