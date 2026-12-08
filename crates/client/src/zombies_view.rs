//! Zombies' screens (`docs/port/modes-zombies.md`): the wave counter (`ZombiesModeManager._waveCounter`, the
//! Zombies scene's `MainCanvas/CurrentWave`), the break's countdown (`_waveBreakCountDown`, `CountDown`:
//! "ZOMBIES ARRIVE IN" and `Mathf.Ceil` of the seconds left) and the Zombies result board
//! (`ZombiesLeaderboardManager`: the result and the mode's name). They read the sim's
//! [`rusty1v1_sim::zombies::State`]. The revive popup (a rewarded ad) is not drawn: there are no ads.
use bevy::prelude::*;
use rusty1v1_sim::data::modes::ModeInfo;
use rusty1v1_sim::game::Phase;

use crate::matchui::result_of;
use crate::menu::{set_display, set_text, Leave};
use crate::profile::MatchResult;
use crate::sim::Sim;
use crate::ui::{Clicked, Label, Tree, Ui};

/// `MatchResultInfo.GetResultString`: "Results screens" entries (as `matchui`).
const RESULTS: &str = "Results screens";
const VICTORY: (u64, &str) = (5551487616970752, "Victory!");
const DEFEAT: (u64, &str) = (5551538967834624, "Defeat");

#[derive(Resource)]
struct Screens {
    wave: Entity,
    countdown: Entity,
    results: Entity,
}

/// `ResultScreenManager.GetResultScreenType`: the Zombies board when no board before it in that order
/// applies (`Zombies_Co-op` is a team mode of one team, so it gets the team board).
pub fn uses_zombies_board(m: &ModeInfo) -> bool {
    !m.use_solo_match_result_screen
        && m.max_players != 2
        && !(m.is_teams && m.number_of_teams <= 4 && !m.is_custom_game)
        && !m.is_parkour_mode
        && m.is_zombies_mode
}

fn spawn(mut commands: Commands, ui: Option<Res<Ui>>, server: Res<AssetServer>, sim: Res<Sim>) {
    let Some(ui) = ui else { return };
    if sim.world().zombies.is_none() {
        return;
    }
    // Roots of their own (the match's entities, gone with it): the HUD under the result screens (20), the
    // board over them.
    let mut root = |z: i32| {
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
    let (hud, board) = (root(18), root(22));
    let wave = ui.spawn(&mut commands, &server, "zombies_wave", hud, true);
    let countdown = ui.spawn(&mut commands, &server, "zombies_countdown", hud, true);
    let results = ui.spawn(&mut commands, &server, "zombies_results", board, true);
    if let (Some(wave), Some(countdown), Some(results)) = (wave, countdown, results) {
        commands.insert_resource(Screens {
            wave,
            countdown,
            results,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    ui: Res<Ui>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
) {
    let w = sim.world();
    let (Some(s), Some(g), Some(z)) = (screens, &w.game, &w.zombies) else {
        return;
    };
    let ended = g.phase == Phase::Ended;
    // The counter shows from the first wave on; the countdown while a break runs (`CountDown.Count`).
    let n = z.counter();
    set_display(&mut nodes, Some(s.wave), n > 0 && !ended);
    set_text(&mut texts, &labels, Some(s.wave), &n.to_string());
    let left = z.break_left(w.tick, w.cfg.dt).filter(|_| !ended);
    set_display(&mut nodes, Some(s.countdown), left.is_some());
    if let Some(t) = left {
        set_text(
            &mut texts,
            &labels,
            Some(s.countdown),
            &t.ceil().to_string(),
        );
    }
    // The board (`ZombiesLeaderboardManager.DisplayResults`).
    let m = &w.cfg.mode;
    let shown = ended && uses_zombies_board(m);
    set_display(&mut nodes, Some(s.results), shown);
    let Ok(t) = trees.get(s.results) else { return };
    if shown {
        let (key, english) = match result_of(m, g.outcome.as_ref(), sim.me, false) {
            MatchResult::Win => VICTORY,
            _ => DEFEAT,
        };
        let title = crate::ui::text::plain(ui.texts.entry(RESULTS, key).unwrap_or(english));
        set_text(
            &mut texts,
            &labels,
            t.get("TopPanel/ResultText (TMP)"),
            &title,
        );
        set_text(
            &mut texts,
            &labels,
            t.get("TopPanel/Details/ModeText (TMP)"),
            &crate::menu::mode_display(&ui, &m.mode_name),
        );
        // As the other boards here: Play Again (no party).
        set_display(
            &mut nodes,
            t.get("BottomPanel/BarContainer/PlayAgain"),
            true,
        );
    }
}

fn clicks(mut clicked: MessageReader<Clicked>, mut leave: MessageWriter<Leave>) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            ("zombies_results", "Continue") => {
                leave.write(Leave::ToLobby);
            }
            ("zombies_results", "PlayAgain") => {
                leave.write(Leave::PlayAgain);
            }
            _ => {}
        }
    }
}

pub struct ZombiesViewPlugin;

impl Plugin for ZombiesViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, spawn.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (clicks, update)
                    .chain()
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            );
    }
}
