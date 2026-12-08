//! The match's own screens from `NormalMap`'s `PauseCanvas` (`docs/port/ui.md` §2–§4): waiting for
//! players, "You were eliminated by", the win / defeat transition, the result screens with Continue
//! and Play Again (`ResultScreenManager`; the 1v1 and default boards `FFALeaderboardManager`, the team
//! board `TeamsLeaderboardManager`, their rows `PlayerLeaderboardItem` / `TeamLeaderboardItem`; which
//! board, the order and the colours: `arena_board`), and the pause menu (`PausePanel`). They read the
//! match from the sim and only send intents: leave (Continue, Exit), queue again (Play Again), resume.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::data::modes::{ModeInfo, WinConditionType};
use rusty1v1_sim::game::{Match, Outcome, Phase};
use rusty1v1_sim::{EntityId, SimEvent};

use crate::arena_board::{self, Board};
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
    /// The killer's name and colour (hex) once I was eliminated (`ShowEliminatedNotification`).
    eliminated_by: Option<(String, String)>,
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

/// A `PlayerLeaderboardItem`: name, `(score/deaths)`, the player's result and its colour index
/// (`ColorType.UI`).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub player: EntityId,
    pub name: String,
    pub details: String,
    pub result: MatchResult,
    pub color: usize,
}

/// The rows of a player board (`FFALeaderboardManager.DisplayResults`): score modes by winners, team
/// score and score (`GetPlayersSortedByTeamsAndScore(winners)`), the others by death time, survivors
/// first (`GetPlayersSortedByDeathTime`; death times are not kept: winners first, then join order,
/// **(inferred)**, exact with two players). `PlayerLeaderboardItem.InitLeaderboardItem`:
/// `(score/deaths)` and `MatchResultInfo.GetMatchResult(player)`.
pub fn rows(mode: &ModeInfo, g: &Match, roster: &[RosterEntry], me: EntityId) -> Vec<Row> {
    let o = g.outcome.as_ref();
    let ids: Vec<EntityId> = roster.iter().map(|r| r.player).collect();
    let order = if mode.is_score_based {
        arena_board::sorted(mode, g, o.map(|o| o.winners.as_slice()), me, &ids)
    } else {
        let mut v = ids;
        v.sort_by_key(|p| !o.is_some_and(|o| o.winners.contains(p) && !o.tie));
        v
    };
    order
        .into_iter()
        .filter_map(|p| roster.iter().find(|r| r.player == p))
        .map(|r| Row {
            player: r.player,
            name: r.name.clone(),
            details: format!("({}/{})", g.score_of(r.player), r.deaths),
            result: result_of(mode, o, r.player, false),
            color: arena_board::color_index(mode, g, r.player, me),
        })
        .collect()
}

/// The teams of the team board in order (`TeamsLeaderboardManager.DisplayResults`: by first appearance
/// in `GetPlayersSortedByTeamsAndScore()`), each with its players' rows in that order.
pub fn team_rows(
    mode: &ModeInfo,
    g: &Match,
    roster: &[RosterEntry],
    me: EntityId,
) -> Vec<(u8, Vec<Row>)> {
    let ids: Vec<EntityId> = roster.iter().map(|r| r.player).collect();
    let all = rows(mode, g, roster, me);
    let mut out: Vec<(u8, Vec<Row>)> = Vec::new();
    for p in arena_board::sorted(mode, g, None, me, &ids) {
        let (Some(t), Some(row)) = (g.team_of(p), all.iter().find(|r| r.player == p)) else {
            continue;
        };
        match out.iter_mut().find(|(x, _)| *x == t) {
            Some((_, v)) => v.push(row.clone()),
            None => out.push((t, vec![row.clone()])),
        }
    }
    out
}

/// The nodes the screens change: shown, text, text colour, image tint.
#[derive(SystemParam)]
pub struct Paint<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    colors: Query<'w, 's, &'static mut TextColor>,
    images: Query<'w, 's, &'static mut ImageNode>,
    /// Images without a sprite are drawn as a background (`ui::Ui::spawn`).
    fills: Query<'w, 's, &'static mut BackgroundColor>,
}

impl Paint<'_, '_> {
    pub fn show(&mut self, e: Option<Entity>, shown: bool) {
        set_display(&mut self.nodes, e, shown);
    }
    pub fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }
    pub fn color(&mut self, e: Option<Entity>, c: Color) {
        let Some(l) = e.and_then(|e| self.labels.get(e).ok()) else {
            return;
        };
        if let Ok(mut t) = self.colors.get_mut(l.0) {
            t.set_if_neq(TextColor(c));
        }
    }
    pub fn tint(&mut self, e: Option<Entity>, c: Color) {
        let Some(e) = e else { return };
        if let Ok(mut i) = self.images.get_mut(e) {
            if i.color != c {
                i.color = c;
            }
        } else if let Ok(mut f) = self.fills.get_mut(e) {
            f.set_if_neq(BackgroundColor(c));
        }
    }

    /// `PlayerLeaderboardItem.InitLeaderboardItem` on the item at `item`; hidden without a row.
    fn item(&mut self, at: &dyn Fn(&str) -> Option<Entity>, item: &str, row: Option<&Row>) {
        self.show(at(item), row.is_some());
        let Some(r) = row else { return };
        let p = |x: &str| at(&format!("{item}/{x}"));
        let c = arena_board::color(r.color, true);
        self.text(p("NameText (TMP)"), &r.name);
        self.text(p("DetailsText (TMP)"), &r.details);
        for x in ["PositionText (TMP)", "NameText (TMP)", "DetailsText (TMP)"] {
            self.color(p(x), c);
        }
        // No ranks without the backend: the rank icon stays off.
        self.show(p("RankIcon"), false);
        self.show(p("WinnerContainer"), r.result == MatchResult::Win);
        self.show(p("TieContainer"), r.result == MatchResult::Tie);
    }
}

/// The boards under `ResultScreensContainer` (`ResultScreenManager._1v1Leaderboard`, `_teamsLeaderboard`,
/// `_defaultLeaderboard`).
const ONE_V_ONE: &str = "1v1LeaderboardResults";
const TEAMS: &str = "TeamLeaderboardResults";
const DEFAULT: &str = "DefaultLeaderboardResults";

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
    let pause = ui.spawn_part(&mut commands, &server, "pause", "", "pause", p, party_button_text);
    if let (Some(results), Some(pause)) = (results, pause) {
        commands.insert_resource(Screens { results, pause });
    }
}

/// The host button's label is a legacy `UnityEngine.UI.Text` ("Destroy All\nBuildings", 30, white;
/// `NormalMap` #5582) that `ui.ron` does not convert. Font: the UI's fallback **(inferred)**.
fn party_button_text(n: &mut rusty1v1_data::ui::UiNode) {
    if n.name == "PartyIngameSettings" {
        if let Some(t) = n.children.iter_mut().find(|c| c.name == "Text") {
            t.text = Some(rusty1v1_data::ui::UiText {
                key: None,
                font: "Blinker-Bold SDF".into(),
                size: 30.0,
                auto_size: None,
                color: [1.0, 1.0, 1.0, 1.0],
                align: [2, 512],
                style: 0,
                wrap: true,
            });
        }
        return;
    }
    n.children.iter_mut().for_each(party_button_text);
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut paint: Paint,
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
    let mode = &w.cfg.mode;
    let game = w.game.as_ref();
    let phase = game.map(|g| g.phase);
    for e in &sim.events {
        match e {
            SimEvent::Killed {
                victim,
                killer: Some(k),
                ..
            } if *victim == me && *k != me => {
                let name = sim
                    .roster()
                    .iter()
                    .find(|r| r.player == *k)
                    .map_or_else(|| format!("Player {k}"), |r| r.name.clone());
                // The killer's name in `PlayerColors.GetPlayerColor(killer)`.
                let c = game.map_or(0, |g| arena_board::player_color_index(mode, g, *k, me));
                let hex = arena_board::color(c, false).to_srgba().to_hex();
                state.eliminated_by = Some((name, hex.trim_start_matches('#')[..6].to_owned()));
            }
            // `ResultScreenManager.OnPlayerSpawned`: my respawn during the match hides it.
            SimEvent::Respawned { player, .. }
                if *player == me && matches!(phase, Some(Phase::InProgress { .. })) =>
            {
                state.eliminated_by = None;
            }
            _ => {}
        }
    }
    let ended = matches!(phase, Some(Phase::Ended));
    let ending = matches!(phase, Some(Phase::Ending { .. }));
    let waiting = matches!(phase, Some(Phase::Waiting));
    let mine = result_of(mode, game.and_then(|g| g.outcome.as_ref()), me, false);
    let won = mine == MatchResult::Win;
    // The stats, once per match (`GameManager.PostGameUpdates` → `UpdateLocalStats`).
    if let (Some(g), false) = (game, state.counted) {
        if g.outcome.is_some() && counts(mode) {
            let row = sim.roster().iter().find(|r| r.player == me);
            let (kills, deaths) = row.map_or((0, 0), |r| (r.kills, r.deaths));
            profile.stats.update(mine, &mode.mode_name, deaths, kills);
            state.counted = true;
        }
    }
    state.result = ended;
    let at = |p: &str| res.get(&format!("Container/{p}"));
    paint.show(res.get("Container"), true);
    for x in [
        "BlackBG",
        "Lost",
        "Timeout",
        "Placement",
        "Spectators",
        "ReportHolder",
    ] {
        paint.show(at(x), false);
    }
    // Waiting for players (`WaitingForPlayersHUD`): "Waiting for players (1/2)".
    paint.show(at("Waiting"), waiting);
    if waiting {
        let n = sim.roster().iter().filter(|r| r.connected).count();
        let max = mode.max_players;
        paint.text(at("Waiting/NumOfPlayers (TMP)"), &format!("({n}/{max})"));
    }
    // Eliminated (until the result screen).
    let elim = state.eliminated_by.clone().filter(|_| !ended);
    paint.show(at("Eliminated"), elim.is_some());
    paint.show(at("Eliminated/Container"), elim.is_some());
    if let Some((by, color)) = &elim {
        let s = crate::ui::text::format(&entry(&ui, ELIMINATED), &[color, by]);
        paint.text(at("Eliminated/Container/EliminationText (TMP)"), &s);
    }
    // The transition between the end and the result screen (`MatchWinTransition` / `...Defeat...`).
    paint.show(at("WinFxHolder"), ending && won);
    paint.show(at("DefeatFxHolder"), ending && !won);
    // The result screen (`ResultScreenManager.ShowEndgameScreen`). A `ui.ron` without the team and
    // default boards falls back to the 1v1 board.
    paint.show(at("ResultScreensContainer"), ended);
    let kind = arena_board::board(mode);
    let name = match kind {
        Board::Teams => TEAMS,
        Board::Default => DEFAULT,
        Board::Solo | Board::OneVsOne => ONE_V_ONE,
    };
    let name = if at(&format!("ResultScreensContainer/{name}")).is_some() {
        name
    } else {
        ONE_V_ONE
    };
    for b in [ONE_V_ONE, TEAMS, DEFAULT] {
        paint.show(
            at(&format!("ResultScreensContainer/{b}")),
            ended && b == name,
        );
    }
    if let (true, Some(g)) = (ended, game) {
        let board = format!("ResultScreensContainer/{name}");
        let b = |p: &str| at(&format!("{board}/{p}"));
        let title = match mine {
            MatchResult::Win => entry(&ui, VICTORY),
            MatchResult::Loss => entry(&ui, DEFEAT),
            _ => entry(&ui, TIME_UP),
        };
        paint.text(b("TopPanel/ResultText (TMP)"), &title);
        paint.text(
            b("TopPanel/Details/ModeText (TMP)"),
            &crate::menu::mode_display(&ui, &mode.mode_name),
        );
        // Rank gain only with `ShouldUpdateRank`.
        paint.show(b("TopPanel/Details/Trophies"), mode.should_update_rank);
        let list = "MiddlePanel/LeaderboardContainer";
        if name == TEAMS {
            draw_teams(&mut paint, &b, list, mode, g, sim.roster(), me);
        } else {
            let rows = rows(mode, g, sim.roster(), me);
            let n = if name == ONE_V_ONE { 2 } else { 16 };
            for i in 0..n {
                let item = format!("{list}/ResultsLeaderboardItem ({})", i + 1);
                paint.item(&b, &item, rows.get(i));
            }
        }
        // `ShouldShowPlayAgainButton`: no party here, `DisablePlayAgain` is not set for these modes.
        paint.show(b("BottomPanel/BarContainer/PlayAgain"), true);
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
    paint.show(pause.get("Container"), state.paused && !state.settings);
    // `PartyIngameSettings.Start`: only `ActorNumber` 1 (our first player, inferred) in a party mode.
    let host = game.and_then(|g| g.players.first().copied()) == Some(me);
    paint.show(
        pause.get("Container/Container/PartyIngameSettings"),
        mode.is_special_party_mode && host,
    );
    paint.text(
        pause.get("Container/Container/PartyIngameSettings/Text"),
        "Destroy All\nBuildings",
    );
    paint.show(pause.get("Container/Container/ColorSettings"), false);
}

/// `TeamsLeaderboardManager.DisplayResults`: team `k` in `Row{k / 2 + 1}/TeamResultItem ({k % 2 + 1})`
/// (`_leaderboardRows`, `_leaderboardItems`), `TeamLeaderboardItem.InitTeamItem`: the header in the
/// team's UI colour, "<colour> Team", winner / tie by the result of its first player; then its players.
fn draw_teams(
    paint: &mut Paint,
    b: &dyn Fn(&str) -> Option<Entity>,
    list: &str,
    mode: &ModeInfo,
    g: &Match,
    roster: &[RosterEntry],
    me: EntityId,
) {
    let teams = team_rows(mode, g, roster, me);
    for k in 0..4 {
        let row = format!("{list}/Row{}", k / 2 + 1);
        let item = format!("{row}/TeamResultItem ({})", k % 2 + 1);
        let team = teams.get(k);
        if k % 2 == 0 {
            paint.show(b(&row), team.is_some());
        }
        paint.show(b(&item), team.is_some());
        let Some((t, players)) = team else { continue };
        let color = arena_board::team_color_index(mode, g, *t as usize, me);
        let p = |x: &str| b(&format!("{item}/{x}"));
        paint.tint(p("TopBar"), arena_board::color(color, true));
        paint.text(p("TopBar/TeamText (TMP)"), &arena_board::team_name(color));
        let result = players.first().map_or(MatchResult::None, |r| r.result);
        paint.show(p("TopBar/Winner"), result == MatchResult::Win);
        paint.show(p("TopBar/Tie"), result == MatchResult::Tie);
        for j in 0..8 {
            let at = format!("{item}/PlayerList/ResultsLeaderboardItem ({})", j + 1);
            paint.item(b, &at, players.get(j));
        }
    }
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut leave: MessageWriter<Leave>,
    mut state: ResMut<MatchUi>,
    mut flow: ResMut<Flow>,
    mut controls: ResMut<crate::input::Controls>,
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
            ("pause", "PartyIngameSettings") => {
                controls.observe(crate::input::Action::ClearBuilds, false, true);
            }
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
        g.players = vec![0, 1];
        g.scores = vec![(0, 0), (1, 1)];
        g.outcome = Some(won);
        let roster = [entry(0, "Ann", 0, 1), entry(1, "Bob", 1, 0)];
        // I am 0: the other is Red (index 0), I am Blue (8).
        let r = rows(m, &g, &roster, 0);
        let view = |r: &Row| (r.name.clone(), r.details.clone(), r.result, r.color);
        assert_eq!(
            view(&r[0]),
            ("Bob".into(), "(1/0)".into(), MatchResult::Win, 0)
        );
        assert_eq!(
            view(&r[1]),
            ("Ann".into(), "(0/1)".into(), MatchResult::Loss, 8)
        );
    }

    #[test]
    fn the_team_board_groups_players_by_team() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("2v2").unwrap();
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        g.teams = vec![(0, 0), (1, 1), (2, 1), (3, 0)];
        g.team_scores = vec![2, 0];
        g.scores = vec![(0, 1), (1, 0), (2, 0), (3, 1)];
        g.outcome = Some(Outcome {
            winners: vec![0, 3],
            tie: false,
            timed_out: false,
        });
        let roster: Vec<RosterEntry> = (0..4).map(|p| entry(p, "P", 0, 0)).collect();
        let t = team_rows(m, &g, &roster, 1);
        assert_eq!(t.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 1]);
        assert!(t[0].1.iter().all(|r| r.result == MatchResult::Win));
        // I am on team 1 (Blue); team 0 is Red.
        assert_eq!(t[0].1[0].color, 0);
        assert_eq!(t[1].1[0].color, 8);
    }
}
