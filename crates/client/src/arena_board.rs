//! What the Arena family's result boards and scoreboards show, as pure functions of the match: which
//! result screen a mode uses (`ResultScreenManager.GetResultScreenType`), the order of the rows
//! (`PlayersManager.GetPlayersSortedByTeamsAndScore`) and the players' and teams' colours
//! (`PlayerColors`, `EXP/Resources/PlayerColors.asset`). Drawn by `matchui.rs` and `arena_hud.rs`.
use bevy::color::Color;
use rusty1v1_sim::data::modes::ModeInfo;
use rusty1v1_sim::game::Match;
use rusty1v1_sim::EntityId;

/// `EndResultScreen` of the modes that have a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    /// `SoloEndGameResults` (`UseSoloMatchResultScreen`; `BotsPracticeEndGameResults` in the bots
    /// practice modes): the player's model, the result or placement, the mode, eliminations.
    Solo,
    /// `1v1LeaderboardResults` (`MaxPlayers == 2`).
    OneVsOne,
    /// `TeamLeaderboardResults` (teams, at most 4, not a custom game).
    Teams,
    /// `DefaultLeaderboardResults` (everything else here).
    Default,
}

/// `ResultScreenManager.GetResultScreenType` (`ResultScreenManager.cs:539-562`; Race and Zombies are not
/// Arena modes).
pub fn board(mode: &ModeInfo) -> Board {
    if mode.use_solo_match_result_screen {
        Board::Solo
    } else if mode.max_players == 2 {
        Board::OneVsOne
    } else if mode.is_teams && mode.number_of_teams <= 4 && !mode.is_custom_game {
        Board::Teams
    } else {
        Board::Default
    }
}

/// `PlayerColors._mainColors`: `ColorName`, `PlayerColor`, `UIColor` (sRGB). `Awake` swaps "Blue" to the
/// end, where it already is: the local player's colour (`_localPlayerColorIndex` = 8).
pub const COLORS: [(&str, [f32; 3], [f32; 3]); 9] = [
    ("Red", [1.0, 0.418, 0.4], [1.0, 0.211_764_7, 0.321_568_6]),
    (
        "Green",
        [0.464_56, 1.0, 0.4],
        [0.223_529_4, 0.862_745_1, 0.545_098_1],
    ),
    ("Yellow", [1.0, 0.910_12, 0.4], [1.0, 0.752_941_2, 0.0]),
    ("Orange", [1.0, 0.546_56, 0.2], [1.0, 0.596_078_5, 0.0]),
    (
        "Purple",
        [0.709, 0.4, 1.0],
        [0.811_764_7, 0.321_568_6, 0.886_274_5],
    ),
    // Its `ColorName` is empty in the asset.
    ("", [0.4, 0.978_4, 1.0], [0.0, 1.0, 1.0]),
    ("Pink", [1.0, 0.4, 0.802_48], [1.0, 0.501_960_8, 0.772_549]),
    ("Black", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    (
        "Blue",
        [0.4, 0.608_32, 1.0],
        [0.125_490_2, 0.488_289_5, 1.0],
    ),
];
const LOCAL: usize = 8;
/// `Teams.Team.None`: the team of every player of a mode without teams.
const NO_TEAM: usize = 9;

/// `ColorType.Player` or `ColorType.UI` of a colour index (wrapped like `GetColor`).
pub fn color(index: usize, ui: bool) -> Color {
    let (_, p, u) = COLORS[index % COLORS.len()];
    let c = if ui { u } else { p };
    Color::srgb(c[0], c[1], c[2])
}

/// `TeamLeaderboardItem.InitTeamItem`: `ColorName + " Team"`.
pub fn team_name(index: usize) -> String {
    format!("{} Team", COLORS[index % COLORS.len()].0)
}

fn team(g: &Match, p: EntityId) -> usize {
    g.team_of(p).map_or(NO_TEAM, usize::from)
}

/// `PlayerColors.GetTeamColorIndex` in a map scene: two fixed teams are the local player's (Blue) and
/// the other (Red); else the team's own.
pub fn team_color_index(mode: &ModeInfo, g: &Match, t: usize, me: EntityId) -> usize {
    if mode.is_teams && mode.number_of_teams == 2 && mode.is_number_of_teams_constant {
        if t == team(g, me) {
            LOCAL
        } else {
            0
        }
    } else {
        t
    }
}

/// `PlayerColors.GetColorIndex` (results and kill feed, `ColorType.UI`): by team in team and
/// custom-colour modes; else the local player is Blue and the others take their place in the room
/// (`RoomOrderIndex`), or Red when there are only two.
pub fn color_index(mode: &ModeInfo, g: &Match, p: EntityId, me: EntityId) -> usize {
    let teamed = mode.is_teams && g.team_of(p).is_some();
    if mode.is_player_custom_color || teamed {
        return team_color_index(mode, g, team(g, p), me);
    }
    if mode.are_player_colors_static {
        return p as usize % COLORS.len();
    }
    if p == me {
        return LOCAL;
    }
    let mut room: Vec<EntityId> = g.players.iter().chain(&g.left).copied().collect();
    room.sort_unstable();
    if room.len() > 2 {
        room.iter().position(|&x| x == p).unwrap_or(0)
    } else {
        0
    }
}

/// `PlayerColors.GetPlayerColor` (scoreboard names, `ColorType.Player`): the team's colour, else
/// [`color_index`]. **(inferred)** `IsPlayerCustomColor` modes use the colour each player picks in the
/// pause menu's colour settings (`PlayerEffects.PlayerColorVal`), not ported: their team's colour
/// stands in.
pub fn player_color_index(mode: &ModeInfo, g: &Match, p: EntityId, me: EntityId) -> usize {
    if mode.is_teams && g.team_of(p).is_some() {
        team_color_index(mode, g, team(g, p), me)
    } else {
        color_index(mode, g, p, me)
    }
}

/// `PlayersManager.GetPlayersSortedByTeamsAndScore(winners)`: winners first, then (team modes) by team
/// score and the team's colour index, then by score. `List.Sort` is not stable; equal rows keep the
/// room order here **(inferred)**.
pub fn sorted(
    mode: &ModeInfo,
    g: &Match,
    winners: Option<&[EntityId]>,
    me: EntityId,
    players: &[EntityId],
) -> Vec<EntityId> {
    let team_score = |p: EntityId| {
        g.team_of(p)
            .and_then(|t| g.team_scores.get(t as usize))
            .copied()
            .unwrap_or(0)
    };
    let mut v = players.to_vec();
    v.sort_by(|&a, &b| {
        let won = |p| winners.is_some_and(|w| w.contains(&p));
        let mut o = won(b).cmp(&won(a));
        if o.is_eq() && mode.is_teams {
            o = team_score(b).cmp(&team_score(a)).then_with(|| {
                team_color_index(mode, g, team(g, a), me).cmp(&team_color_index(
                    mode,
                    g,
                    team(g, b),
                    me,
                ))
            });
        }
        o.then_with(|| g.score_of(b).cmp(&g.score_of(a)))
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(n: &str) -> ModeInfo {
        crate::sim::tests::data().modes.mode(n).unwrap().clone()
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn every_arena_mode_has_its_board() {
        let b = |n: &str| board(&mode(n));
        assert_eq!(b("1v1"), Board::OneVsOne);
        assert_eq!(b("Arena"), Board::OneVsOne);
        assert_eq!(b("1v1_Competitive"), Board::Solo);
        for n in ["2v2", "3v3", "4v4", "Teams_2v2"] {
            assert_eq!(b(n), Board::Teams, "{n}");
        }
        for n in [
            "FFA_Normal",
            "FreeForAll",
            "Deathmatch_Custom",
            "1v1_Custom",
            "Party",
        ] {
            assert_eq!(b(n), Board::Default, "{n}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn colours_follow_player_colors() {
        // 2v2: my team Blue, the other Red, named after the colour.
        let m = mode("2v2");
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        g.teams = vec![(0, 0), (1, 1), (2, 1), (3, 0)];
        assert_eq!(team_color_index(&m, &g, 0, 0), 8);
        assert_eq!(team_color_index(&m, &g, 1, 0), 0);
        assert_eq!(color_index(&m, &g, 3, 0), 8);
        assert_eq!(team_name(team_color_index(&m, &g, 1, 0)), "Red Team");
        // FFA of three: me Blue, the others by room order.
        let f = mode("FFA_Normal");
        let mut g = Match::new();
        g.players = vec![0, 1, 2];
        assert_eq!([0, 1, 2].map(|p| color_index(&f, &g, p, 1)), [0, LOCAL, 2]);
        // Two players: the other is Red.
        g.players = vec![0, 1];
        assert_eq!(color_index(&f, &g, 0, 1), 0);
        // Deathmatch_Custom (custom colours, 8 teams): by team.
        let d = mode("Deathmatch_Custom");
        let mut g = Match::new();
        g.players = vec![0, 1];
        g.teams = vec![(0, 3), (1, 5)];
        assert_eq!(color_index(&d, &g, 1, 0), 5);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn rows_sort_by_winners_team_score_and_score() {
        let m = mode("2v2");
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        g.teams = vec![(0, 0), (1, 1), (2, 1), (3, 0)];
        g.team_scores = vec![1, 2];
        g.scores = vec![(0, 0), (1, 2), (2, 0), (3, 1)];
        // No winners: team B (2) first, then A; inside a team by score.
        assert_eq!(sorted(&m, &g, None, 0, &g.players), [1, 2, 3, 0]);
        // Winners first.
        assert_eq!(sorted(&m, &g, Some(&[0, 3]), 0, &g.players), [3, 0, 1, 2]);
        let f = mode("FFA_Normal");
        let mut g = Match::new();
        g.players = vec![0, 1, 2];
        g.scores = vec![(0, 1), (1, 3), (2, 2)];
        assert_eq!(sorted(&f, &g, Some(&[1]), 0, &g.players), [1, 2, 0]);
    }
}
