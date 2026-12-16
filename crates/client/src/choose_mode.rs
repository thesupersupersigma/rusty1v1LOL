//! The mode select screen (`ChangeModesScreen`, `ModeMenuManager`, `ChangeModeButton`; `docs/port/ui.md`
//! §3): four categories of mode cards in a row, tabs that jump to them, a card picks the mode and goes
//! back to the lobby (`ChangeModeButton.cs:336-367`). Which modes the online categories list comes from
//! the original's remote config (`GameModesV5`), which is not on disk; this port lists a set of the
//! original's modes there (inferred) and lets only the ones it can play be picked (`menu::playable`).
use bevy::prelude::*;

use crate::external::GameModes;
use crate::matchui::counts;
use crate::menu::{mode_display, playable, set_display, set_text, Flow, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Disabled, Label, Tree, Ui};

/// (category node, its tab, the modes listed). Practice lists `ModesMenuSettings._offlineModeUis`
/// (`ModeMenuManager.SetCategoryModes` falls back to them without remote config). The online lists are the
/// original's remote config (`GameModesV5`), not on disk: here (inferred) Trophy = the modes with
/// `IsCompetitive`, Custom = those with `IsCustomGame`, Casual = the others, each with the modes this
/// version plays (`docs/port/modes-plan.md`).
const CATEGORIES: [(&str, &str, &[&str]); 4] = [
    (
        "Competitive",
        "CompButton",
        &[
            "1v1_Competitive",
            "1v1_Clash_Box",
            "2v2_Clash_Box",
            "3v3_Clash_Box",
            "4v4_Clash_Box",
            "BoxFight_1v1_Competitive",
            "Teams_2v2_Competitive",
            // Wave 2 (Task 12).
            "Showdown",
            "Showdown_Duos",
            "Showdown_Trios",
            "Showdown_Squads",
            "ShowdownZeroBuilds",
            "ShowdownZeroBuilds_Duos",
            "GrandBattleRoyale",
            "GrandBattleRoyale_Duos",
            "GrandBattleRoyaleZeroBuilds",
            "MiniBattleRoyale",
            "MiniBattleRoyale_Duos",
            "BattleRoyaleFirstMatch",
            "MiniBattleRoyaleBots",
            "MiniBattleRoyaleBotsTeams",
            "1v1_Clash",
            "2v2_Clash",
            "3v3_Clash",
            "4v4_Clash",
            "LOLBall",
            "TeamDogTags",
        ],
    ),
    (
        "Casual",
        "CasualButton",
        &[
            "BoxFight_1v1",
            "2v2",
            "3v3",
            "4v4",
            "FFA_Normal",
            "Arena",
            "BoxFight_Teams_2v2",
            "BoxFight_Big",
            "BattleRoyale",
            "BattleRoyale_Teams_2v2",
            "BattleRoyale_ZoneWars",
            // Wave 2 (Task 12).
            "Teams_City_ZoneWars",
            "Zombies_Co-op",
            "Farm",
            "Farm_2v2",
        ],
    ),
    ("Practice", "PracticeButton", &[]),
    (
        "Custom",
        "CustomButton",
        &[
            "1v1",
            "1v1_Custom",
            "Deathmatch_Custom",
            "BoxFight_Custom",
            "MiniBoxFight_Custom",
            "BoxFight_Big_Custom",
            "BattleRoyale_Custom",
            "Zone_Custom",
            // Wave 2 (Task 12).
            "Showdown_Custom",
            "GrandBattleRoyale_Custom",
            "MiniBattleRoyale_Custom",
            "1v1_Clash_Custom",
            "Clash_Custom",
            "City_ZoneWars_Custom",
            "LOLBall_Custom",
            "TeamDogTags_Custom",
            "Zombies_Custom",
            "Farm_Custom",
        ],
    ),
];

const ITEMS: &str = "Content/Items/Content";
/// "To be unlocked" (the `Locker` table): the stripe of a mode this version cannot play yet, on the
/// card's lock overlay (inferred use; the original locks cards for login or parties).
const LOCKED: (&str, u64) = ("99b7569e4a621624ea34206fead8240e", 15667141177344);

/// A filled card: which mode it starts.
#[derive(Component)]
struct Card(String);

/// Whether the cards are filled, and the extra cards made for categories with more modes than the
/// scene has cards: (category, layout, root of the copy).
#[derive(Resource, Default)]
struct Filled(bool, Vec<(String, u8, Entity)>);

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

/// The card slots of one layout in a category: (tree, card path in it, card), scene cards first.
type Slots = Vec<(Entity, String, Entity)>;

/// Where a card node is: its tree and its path there (`""` = the tree's root).
fn at_card(trees: &Query<&Tree>, tree: Entity, card: &str, p: &str) -> Option<Entity> {
    let path = if card.is_empty() {
        p.to_owned()
    } else {
        format!("{card}/{p}")
    };
    trees.get(tree).ok()?.get(&path)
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
    modes: Res<GameModes>,
) {
    if filled.0 && !profile.is_changed() || flow.nav.current() != Screen::ChooseMode {
        return;
    }
    let Some(screen) = screens.get("choose_mode") else {
        return;
    };
    let Ok(tree) = trees.get(screen) else {
        return;
    };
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
    // A mode's row of the screen's settings; an external mode's is its base row's (Task 26).
    let row = |mode: &str| {
        let name = modes.get(mode).map_or(mode, |e| e.base.as_str());
        ui.file.modes.iter().find(|m| m.mode == name)
    };
    // An external mode's card is a small one, whatever its base row's (the small card's art fits any picture).
    let layout_of = |mode: &str| {
        row(mode).map(|m| {
            if modes.get(mode).is_some() {
                0
            } else {
                m.layout
            }
        })
    };
    // Each category's cards: its own modes, then the external ones in it.
    let with_external = |category: &str, own: &[&str]| -> Vec<String> {
        let own = own.iter().map(|m| (*m).to_owned());
        own.chain(modes.in_category(category).map(|m| m.id.clone()))
            .collect()
    };
    // First pass: categories with more modes of a layout than the scene has cards get copies of that
    // layout's card (a pair for small cards) in its grid; they are filled on the next frame.
    if filled.1.is_empty() {
        let mut made = false;
        for (category, _, listed) in CATEGORIES {
            let listed = with_external(category, listed);
            let base = format!("{ITEMS}/{category}");
            for (layout, grid, unit, per) in [
                (2u8, "LargeButtons", "ChangeModeButton", 1usize),
                (1, "MediumButtons", "ChangeModeButton", 1),
                (0, "SmallButtons", "ButtonPair", 2),
            ] {
                let have = slots(tree, &format!("{base}/{grid}")).len() * per;
                let want = listed
                    .iter()
                    .filter(|m| layout_of(m) == Some(layout))
                    .count();
                let Some(parent) = tree.get(&format!("{base}/{grid}")) else {
                    continue;
                };
                let group = ui
                    .node("choose_mode", &format!("{base}/{grid}"))
                    .and_then(|n| n.layout.clone());
                for k in 0..want.saturating_sub(have).div_ceil(per) {
                    let name = format!("choose_mode/{category}/{grid}/extra{k}");
                    if let Some(e) = ui.spawn_copy(
                        &mut commands,
                        &server,
                        "choose_mode",
                        &format!("{base}/{grid}/{unit}"),
                        parent,
                        group.as_ref(),
                        &name,
                    ) {
                        filled.1.push((category.to_owned(), layout, e));
                        made = true;
                    }
                }
            }
        }
        if made {
            return;
        }
    }
    filled.0 = true;
    for (category, _, listed) in CATEGORIES {
        let list = with_external(
            category,
            if category == "Practice" {
                &offline
            } else {
                listed
            },
        );
        let base = format!("{ITEMS}/{category}");
        let scene = |grid: &str| -> Slots {
            slots(tree, &format!("{base}/{grid}"))
                .into_iter()
                .map(|(p, e)| (screen, p, e))
                .collect()
        };
        let extra = |layout: u8| -> Slots {
            let mut v = Vec::new();
            for (_, _, root) in filled.1.iter().filter(|x| x.0 == category && x.1 == layout) {
                let Ok(t) = trees.get(*root) else { continue };
                if layout == 0 {
                    // A copied pair: its two cards, in the scene's order.
                    for p in ["ChangeModeButton", "ChangeModeButton (1)"] {
                        v.extend(t.get(p).map(|e| (*root, p.to_owned(), e)));
                    }
                } else {
                    v.push((*root, String::new(), *root));
                }
            }
            v
        };
        // Cards by layout: small ones sit in pairs.
        let mut large = scene("LargeButtons");
        large.extend(extra(2));
        let mut medium = scene("MediumButtons");
        medium.extend(extra(1));
        let mut small: Slots = slots(tree, &format!("{base}/SmallButtons"))
            .iter()
            .flat_map(|(pair, _)| slots(tree, pair))
            .map(|(p, e)| (screen, p, e))
            .collect();
        small.extend(extra(0));
        for (_, _, e) in large.iter().chain(&medium).chain(&small) {
            set_display(&mut nodes, Some(*e), false);
        }
        let mut next = [0usize; 3];
        for mode in list.iter().map(String::as_str) {
            let Some(ui_mode) = row(mode) else {
                continue;
            };
            let external = modes.get(mode);
            let pool = match layout_of(mode).unwrap_or(ui_mode.layout) {
                2 => &large,
                1 => &medium,
                _ => &small,
            };
            let i = &mut next[usize::from(layout_of(mode).unwrap_or(ui_mode.layout).min(2))];
            let Some((t, card, e)) = pool.get(*i) else {
                warn!("mode select: no card left for {mode}");
                continue;
            };
            *i += 1;
            if external.is_some() {
                // Where `--auto` clicks it.
                let tree = trees.get(*t).map_or("?", |t| t.screen.as_str());
                info!("mode select: {mode} is the card {tree}/{card}");
            }
            // The pair a small card sits in shows too (a copied pair is its tree's root).
            let pair = match card.rsplit_once('/') {
                Some((p, _)) => at_card(&trees, *t, "", p),
                None if *t != screen => Some(*t),
                None => None,
            };
            set_display(&mut nodes, pair, true);
            set_display(&mut nodes, Some(*e), true);
            let at = |p: &str| at_card(&trees, *t, card, &format!("Button/{p}"));
            set_text(
                &mut texts,
                &labels,
                at("TitleStripe/ModeText (TMP)"),
                &mode_display(&ui, mode),
            );
            let art = external.and_then(|e| e.card_art.clone());
            let art = art.or_else(|| {
                (ui_mode.sprite.as_ref()).map(|s| server.load(format!("ui/sprites/{s}.png")))
            });
            if let (Some(img), Some(art)) = (at("ModeImg"), art) {
                set_display(&mut nodes, Some(img), true);
                if let Ok(mut i) = images.get_mut(img) {
                    i.image = art;
                }
            }
            // A copied card's event badge (the scene's are hidden above).
            set_display(
                &mut nodes,
                at_card(&trees, *t, card, "ProgressionEventBadge"),
                false,
            );
            let info = modes.info(&game.data, mode);
            set_display(
                &mut nodes,
                at("CustomGameLabel"),
                info.is_some_and(|m| m.is_custom_game),
            );
            // An external mode's wins are not kept apart from its base row's: none shown.
            let counted = info.is_some_and(counts) && playable(&modes, mode) && external.is_none();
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
            let open = playable(&modes, mode);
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

#[allow(clippy::too_many_arguments)]
fn clicks(
    mut clicked: MessageReader<Clicked>,
    cards: Query<&Card>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut scrolls: Query<&mut crate::ui::Scroll>,
    places: Query<(&ComputedNode, &bevy::ui::UiGlobalTransform)>,
    mut nodes: Query<&mut Node>,
    mut profile: ResMut<Profile>,
    mut flow: ResMut<Flow>,
    modes: Res<GameModes>,
) {
    // Cards of the scene and their copies (`choose_mode/...` trees); the tabs (`ModeMenuManager`'s nav
    // buttons) scroll the list to their category's left edge (inferred: the original scrolls to the
    // category's position plus the layout's spacing and padding).
    for c in clicked
        .read()
        .filter(|c| c.screen.starts_with("choose_mode"))
    {
        let tree = screens.get("choose_mode").and_then(|e| trees.get(e).ok());
        if let Some((category, _, _)) = CATEGORIES
            .iter()
            .find(|(_, tab, _)| c.path.starts_with(&format!("Content/BottomTabs/{tab}")))
        {
            let items = tree.and_then(|t| t.get("Content/Items"));
            let target = tree.and_then(|t| t.get(&format!("{ITEMS}/{category}")));
            if let (Some(items), Some(target)) = (items, target) {
                if let Ok(mut s) = scrolls.get_mut(items) {
                    let left = |e: Entity| {
                        places.get(e).ok().map(|(n, g)| {
                            (g.translation.x - n.size().x / 2.0) * n.inverse_scale_factor()
                        })
                    };
                    if let (Some(a), Some(b)) = (left(s.content()), left(target)) {
                        s.scroll_x(b - a);
                    }
                }
            }
            // `ModeMenuManager.Update`: every other tab shows its inactive look (set on the click
            // here, not from the scroll position).
            for (cat, tab, _) in CATEGORIES {
                let off = tree.and_then(|t| t.get(&format!("Content/BottomTabs/{tab}/InActive")));
                set_display(&mut nodes, off, cat != *category);
            }
            continue;
        }
        if let Ok(card) = cards.get(c.entity) {
            if playable(&modes, &card.0) {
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
