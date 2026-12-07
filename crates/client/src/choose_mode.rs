//! The mode select screen (`ChangeModesScreen`, `ModeMenuManager`, `ChangeModeButton`; `docs/port/ui.md`
//! §3): four categories of mode cards in a row, tabs that jump to them, a card picks the mode and goes
//! back to the lobby (`ChangeModeButton.cs:336-367`). Which modes the online categories list comes from
//! the original's remote config (`GameModesV5`), which is not on disk; this port lists a set of the
//! original's modes there (inferred) and lets only the ones it can play be picked (`menu::playable`).
use bevy::prelude::*;

use crate::matchui::counts;
use crate::menu::{mode_display, playable, set_display, set_text, Flow, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Disabled, Label, Tree, Ui};

/// (category node, its tab, the modes listed). Practice lists `ModesMenuSettings._offlineModeUis`
/// (`ModeMenuManager.SetCategoryModes` falls back to them without remote config).
const CATEGORIES: [(&str, &str, &[&str]); 4] = [
    (
        "Competitive",
        "CompButton",
        &[
            "1v1_Competitive",
            "BoxFight_1v1_Competitive",
            "Teams_2v2_Competitive",
        ],
    ),
    (
        "Casual",
        "CasualButton",
        &[
            "Showdown",
            "BoxFight_1v1",
            "2v2",
            "BoxFight_Teams_2v2",
            "FFA_Normal",
        ],
    ),
    ("Practice", "PracticeButton", &[]),
    ("Custom", "CustomButton", &["1v1"]),
];

const ITEMS: &str = "Content/Items/Content";
/// "To be unlocked" (the `Locker` table): the stripe of a mode this version cannot play yet, on the
/// card's lock overlay (inferred use; the original locks cards for login or parties).
const LOCKED: (&str, u64) = ("99b7569e4a621624ea34206fead8240e", 15667141177344);

/// A filled card: which mode it starts.
#[derive(Component)]
struct Card(String);

#[derive(Resource, Default)]
struct Filled(bool);

/// The card slots of a category's grid, in order: (path, entity).
fn slots(tree: &Tree, grid: &str) -> Vec<(String, Entity)> {
    let mut v: Vec<(String, Entity)> = tree
        .children(grid)
        .map(|(p, e)| (p.to_owned(), e))
        .collect();
    // "ChangeModeButton", "ChangeModeButton (1)", ...: the scene's order.
    v.sort_by_key(|(p, _)| {
        let n = p.rsplit('/').next().unwrap_or("");
        let k: u32 = n
            .rsplit_once('(')
            .and_then(|(_, r)| r.trim_end_matches(')').parse().ok())
            .map_or(0, |i: u32| i + 1);
        k
    });
    v
}

#[allow(clippy::too_many_arguments)]
fn fill(
    mut commands: Commands,
    mut filled: ResMut<Filled>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    mut images: Query<&mut ImageNode>,
    ui: Res<Ui>,
    game: Res<crate::boot::Game>,
    profile: Res<Profile>,
    server: Res<AssetServer>,
) {
    if filled.0 && !profile.is_changed() || flow.nav.current() != Screen::ChooseMode {
        return;
    }
    let Some(tree) = screens.get("choose_mode").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    filled.0 = true;
    // Event badges belong to the backend's progression events (`ProgressionEventModeBadge`).
    for (_, e) in tree.named("ProgressionEventBadge") {
        set_display(&mut nodes, Some(e), false);
    }
    let offline: Vec<&str> = ui
        .file
        .modes
        .iter()
        .filter(|m| m.offline)
        .map(|m| m.mode.as_str())
        .collect();
    let locked_text = ui
        .texts
        .tables
        .get(LOCKED.0)
        .and_then(|t| t.get(&LOCKED.1))
        .map_or("To be unlocked", String::as_str);
    for (category, _, listed) in CATEGORIES {
        let list: &[&str] = if category == "Practice" {
            &offline
        } else {
            listed
        };
        let base = format!("{ITEMS}/{category}");
        // Cards by layout: small ones sit in pairs.
        let large = slots(tree, &format!("{base}/LargeButtons"));
        let medium = slots(tree, &format!("{base}/MediumButtons"));
        let small: Vec<(String, Entity)> = slots(tree, &format!("{base}/SmallButtons"))
            .iter()
            .flat_map(|(pair, _)| slots(tree, pair))
            .collect();
        for (_, e) in large.iter().chain(&medium).chain(&small) {
            set_display(&mut nodes, Some(*e), false);
        }
        let mut next = [0usize; 3];
        for &mode in list {
            let Some(ui_mode) = ui.file.modes.iter().find(|m| m.mode == mode) else {
                continue;
            };
            let pool = match ui_mode.layout {
                2 => &large,
                1 => &medium,
                _ => &small,
            };
            let i = &mut next[usize::from(ui_mode.layout.min(2))];
            let Some((card, e)) = pool.get(*i) else {
                warn!("mode select: no card left for {mode}");
                continue;
            };
            *i += 1;
            // The pair a small card sits in shows too.
            if let Some(pair) = card
                .rsplit_once('/')
                .map(|(p, _)| p)
                .and_then(|p| tree.get(p))
            {
                set_display(&mut nodes, Some(pair), true);
            }
            set_display(&mut nodes, Some(*e), true);
            let at = |p: &str| tree.get(&format!("{card}/Button/{p}"));
            set_text(
                &mut texts,
                &labels,
                at("TitleStripe/ModeText (TMP)"),
                &mode_display(&ui, mode),
            );
            if let (Some(img), Some(sprite)) = (at("ModeImg"), &ui_mode.sprite) {
                set_display(&mut nodes, Some(img), true);
                if let Ok(mut i) = images.get_mut(img) {
                    i.image = server.load(format!("ui/sprites/{sprite}.png"));
                }
            }
            let info = game.data.modes.mode(mode);
            set_display(
                &mut nodes,
                at("CustomGameLabel"),
                info.is_some_and(|m| m.is_custom_game),
            );
            let counted = info.is_some_and(counts) && playable(mode);
            set_display(&mut nodes, at("WinsCount"), counted);
            if counted {
                let template = ui
                    .texts
                    .entry("Change mode", crate::menu::WINS)
                    .unwrap_or("Wins: {0}");
                let wins = profile.stats.victories_in(&[mode]).to_string();
                set_text(
                    &mut texts,
                    &labels,
                    at("WinsCount/WinsText (TMP)"),
                    &crate::ui::text::format(template, &[&wins]),
                );
            }
            let open = playable(mode);
            set_display(&mut nodes, at("LockedModeLogin"), !open);
            if !open {
                set_text(
                    &mut texts,
                    &labels,
                    at("LockedModeLogin/StripeBg/Text (TMP)"),
                    locked_text,
                );
            }
            let mut c = commands.entity(*e);
            c.insert(Card(mode.to_owned()));
            if open {
                c.remove::<Disabled>();
            } else {
                c.insert(Disabled);
            }
        }
    }
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    cards: Query<&Card>,
    mut profile: ResMut<Profile>,
    mut flow: ResMut<Flow>,
) {
    let Some(tree) = screens.get("choose_mode").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    for c in clicked.read().filter(|c| c.screen == "choose_mode") {
        if let Some(card) = tree.get(&c.path).and_then(|e| cards.get(e).ok()) {
            if playable(&card.0) {
                profile.mode.clone_from(&card.0);
                flow.go(Screen::Lobby);
            }
        }
    }
}

pub struct ChooseModePlugin;

impl Plugin for ChooseModePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Filled>().add_systems(
            Update,
            (clicks, fill)
                .chain()
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}
