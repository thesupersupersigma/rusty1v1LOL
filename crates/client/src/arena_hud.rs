//! The match counters of NormalMap's `MainCanvas` that show scores (`docs/port/modes-arena.md`):
//! `TeamScoreCounter`'s team boxes (screen `team_scores`, `Counters/SafeArea/TeamsCanvas`) and
//! `ScoreboardUIManager`'s player list (screen `scoreboard`, `PlayerScoreboard`). They run in every map
//! scene; `ModeInfo` decides whether they show. Hidden under the pause menu and the result screen like
//! the rest of `MainCanvas` (`MainCanvasManager.SetVisibility`).
use bevy::prelude::*;
use rusty1v1_data::ui::{UiNode, UiText};
use rusty1v1_sim::data::modes::{GameModeType, ModeInfo, RespawnGameType};
use rusty1v1_sim::game::{Match, Phase};
use rusty1v1_sim::EntityId;

use crate::arena_board;
use crate::matchui::{counts, MatchUi, Paint};
use crate::sim::Sim;
use crate::ui::{Tree, Ui};

/// `TeamsList`'s boxes (`TeamScoreCounter._teamScores`) and `PlayerScoresContainer`'s items
/// (`ScoreboardUIManager._userScoreItems`).
const TEAM_BOXES: usize = 8;
const USER_ITEMS: usize = 16;

#[derive(Resource)]
struct ArenaHud {
    root: Entity,
    teams: Option<Entity>,
    board: Option<Entity>,
}

/// `ModeInfo.ShouldDisplayTeamScoreboard` (`DEC/ModeInfo.cs:427-445`).
pub fn shows_team_scores(m: &ModeInfo) -> bool {
    m.is_teams
        && (m.is_score_based
            || (m.respawn_on_death
                && m.respawn_type != RespawnGameType::Elimination
                && m.game_mode_type != GameModeType::Clash))
}

/// `ScoreboardUIManager.Awake`: only with `CanSeePlayerList` and without stats.
pub fn shows_player_list(m: &ModeInfo) -> bool {
    m.can_see_player_list && !counts(m)
}

/// `TeamScoreCounter.InitializeTeamScoreboard`: one box per team in the room, mine first, then by team.
pub fn team_order(g: &Match, me: EntityId) -> Vec<u8> {
    let mine = g.team_of(me);
    let mut ts: Vec<u8> = g.players.iter().filter_map(|&p| g.team_of(p)).collect();
    ts.sort_by_key(|&t| (Some(t) != mine, t));
    ts.dedup();
    ts
}

/// The team boxes' score is a legacy `UnityEngine.UI.Text` (white, 20, best fit 1-40, italic, centred,
/// "0"; `NormalMap.unity` &39447), which `ui.ron` does not convert: give it a text the UI can draw. Its
/// font is not in the export: the UI's fallback **(inferred)**.
fn add_score_texts(n: &mut UiNode, in_team: bool) {
    if in_team && n.name == "Text" && n.text.is_none() {
        n.text = Some(UiText {
            key: None,
            font: "Blinker-Bold SDF".into(),
            size: 20.0,
            auto_size: Some([1.0, 40.0]),
            color: [1.0, 1.0, 1.0, 1.0],
            align: [2, 512],
            style: 2,
            wrap: false,
            shadow: None,
        });
    }
    let team = n.name.starts_with("Team");
    for c in &mut n.children {
        add_score_texts(c, team);
    }
}

fn spawn(mut commands: Commands, ui: Option<Res<Ui>>, server: Res<AssetServer>) {
    let Some(ui) = ui else { return };
    let root = commands
        .spawn((
            Name::new("ArenaHud"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(5),
        ))
        .id();
    let teams = ui.spawn_part(
        &mut commands,
        &server,
        "team_scores",
        "",
        "team_scores",
        root,
        |n| add_score_texts(n, false),
    );
    let board = ui.spawn(&mut commands, &server, "scoreboard", root, true);
    commands.insert_resource(ArenaHud { root, teams, board });
}

fn update(
    sim: Res<Sim>,
    hud: Option<Res<ArenaHud>>,
    trees: Query<&Tree>,
    state: Res<MatchUi>,
    mut paint: Paint,
) {
    let Some(hud) = hud else { return };
    let w = sim.world();
    let (mode, me) = (&w.cfg.mode, sim.me);
    let Some(g) = w.game.as_ref() else {
        paint.show(Some(hud.root), false);
        return;
    };
    paint.show(Some(hud.root), !(state.paused || state.result));
    // Team boxes, from `GameStarted` on.
    let started = matches!(
        g.phase,
        Phase::InProgress { .. } | Phase::Ending { .. } | Phase::Ended
    );
    if let Some(t) = hud.teams.and_then(|e| trees.get(e).ok()) {
        let order = if started && shows_team_scores(mode) {
            team_order(g, me)
        } else {
            Vec::new()
        };
        for k in 0..TEAM_BOXES {
            let path = match k {
                0 => "TeamsList/Team".to_owned(),
                k => format!("TeamsList/Team ({k})"),
            };
            let team = order.get(k).copied();
            paint.show(t.get(&path), team.is_some());
            let Some(team) = team else { continue };
            // `TeamScoreUI.AssignTeam`: `GetTeamColor(team)` (`ColorType.Player`).
            let c = arena_board::team_color_index(mode, g, team as usize, me);
            paint.tint(t.get(&path), arena_board::color(c, false));
            let score = g.team_scores.get(team as usize).copied().unwrap_or(0);
            paint.text(t.get(&format!("{path}/Text")), &score.to_string());
        }
    }
    // The player list (`ScoreboardUIManager.PopulateScoreboard`): `PlayerInfos` (no zombies,
    // `bot::has_player_info`) by team and score; a player not in the game any more (left, or dead
    // without respawn: `IsPlayerInGame`) is hidden.
    if let Some(t) = hud.board.and_then(|e| trees.get(e).ok()) {
        let on = shows_player_list(mode);
        paint.show(t.get("PlayerScoresContainer"), on);
        let players = if on {
            let listed: Vec<_> = g
                .players
                .iter()
                .copied()
                .filter(|&p| rusty1v1_sim::bot::has_player_info(w, p))
                .collect();
            arena_board::sorted(mode, g, None, me, &listed)
        } else {
            Vec::new()
        };
        // `ModeInfo.ShowPlayerScore`.
        let score = mode.is_teams || mode.is_score_based;
        for i in 0..USER_ITEMS {
            let item = format!("PlayerScoresContainer/UserScoreItem ({})", i + 1);
            let p = players.get(i).copied().filter(|&p| {
                let alive = w.avatar(p).is_some_and(|a| a.alive);
                alive || mode.respawn_on_death
            });
            paint.show(t.get(&item), p.is_some());
            let Some(p) = p else { continue };
            let at = |x: &str| t.get(&format!("{item}/{x}"));
            let c = arena_board::color(arena_board::player_color_index(mode, g, p, me), false);
            let name = sim
                .roster()
                .iter()
                .find(|r| r.player == p)
                .map_or_else(|| format!("Player {p}"), |r| r.name.clone());
            paint.text(at("NameContainer/UserName"), &name);
            paint.color(at("NameContainer/UserName"), c);
            paint.show(at("NameContainer/UserScore"), score);
            if score {
                paint.text(at("NameContainer/UserScore"), &g.score_of(p).to_string());
                paint.color(at("NameContainer/UserScore"), c);
            }
        }
    }
}

pub struct ArenaHudPlugin;

impl Plugin for ArenaHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                spawn.run_if(resource_added::<Sim>),
                update
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            )
                .chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn which_arena_modes_show_the_counters() {
        let data = crate::sim::tests::data();
        let m = |n: &str| data.modes.mode(n).unwrap().clone();
        let teams: Vec<&str> = [
            "1v1",
            "1v1_Competitive",
            "1v1_Custom",
            "2v2",
            "3v3",
            "4v4",
            "Teams_2v2",
            "FFA_Normal",
            "FreeForAll",
            "Deathmatch_Custom",
            "Arena",
            "Party",
        ]
        .into_iter()
        .filter(|n| shows_team_scores(&m(n)))
        .collect();
        assert_eq!(teams, ["1v1_Custom", "Deathmatch_Custom"]);
        let lists: Vec<&str> = [
            "1v1",
            "1v1_Competitive",
            "1v1_Custom",
            "FFA_Normal",
            "Party",
        ]
        .into_iter()
        .filter(|n| shows_player_list(&m(n)))
        .collect();
        assert_eq!(lists, ["1v1", "1v1_Custom", "Party"]);
    }

    #[test]
    fn my_team_box_comes_first() {
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        g.teams = vec![(0, 0), (1, 1), (2, 2), (3, 1)];
        assert_eq!(team_order(&g, 2), [2, 0, 1]);
    }
}
