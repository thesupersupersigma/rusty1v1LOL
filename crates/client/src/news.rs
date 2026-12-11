//! The lobby's news banners (`Banner` #14923, `NewsBannerController`; `docs/port/backend.md` §12): the banners of the
//! server's news file (`GET /news`) in the scene's six slots, one at a time, changing every `_changeBannerInterval`
//! (7 s) or by the picker under them (`ScrollItemPicker`), with the shown one's message in the strip. A banner whose
//! id is in `NewsBannerData.asset` draws its sprite and does its click action; any other is a text banner (ours).
//!
//! Shown as the original's `ShouldShowBanners`: the file's `show_banner`, not in a party, connected. Offline there
//! are none: the original's lobby showed them only while connected (`NetworkManager.IsConnected`) and from remote
//! config, and ours come from the server; so the banner stays hidden, as in Task 10.
use bevy::prelude::*;
use rusty1v1_protocol::api::news::{Banner, News, MAX_BANNERS};

use crate::account::{Account, Pending};
use crate::leaderboards::Paint;
use crate::menu::{Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Tree, Ui};

const ROOT: &str = "RightSidePanel/Banner";
const CONTENT: &str = "RightSidePanel/Banner/Container/Scroll View/Viewport/Content";
const STRIPE: &str = "RightSidePanel/Banner/Container/Scroll View/Viewport/BottomStripe";
/// `ScrollViewSnapper._changeBannerInterval` (#23420).
const INTERVAL: f64 = 7.0;
/// `ScrollItemPicker._activeColor`, `_inactiveColor` (#62762).
const PICKED: Color = Color::WHITE;
const UNPICKED: Color = Color::srgb(0.4627451, 0.4627451, 0.4627451);
/// A text banner's panel **(inferred)**: the leaderboard rows' blue (`LeaderboardPlacementDisplay._defaultColor`).
const TEXT_BANNER: Color = Color::srgb(0.15294118, 0.50980395, 0.9921569);

/// `NewsBannerActionOnClick` (`DEC/NewsBannerActionOnClick.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnClick {
    None,
    NavigateToStore,
    NavigateToModesMenu,
    // The asset uses no battle-pass banner; the variant is the original's.
    #[allow(dead_code)]
    NavigateToBattlePass,
}

/// `Resources/newsbanner/NewsBannerData.asset`: id → sprite (`ui/sprites/`) and click action.
pub const BANNERS: &[(&str, &str, OnClick)] = &[
    ("news.1v1.arena", "1v1 Arena", OnClick::None),
    ("news.1v1.comp", "1v1 comp", OnClick::None),
    ("news.1v1.other_comp", "City-map-3", OnClick::None),
    ("news.1v1.justfall", "banner-borderless", OnClick::None),
    (
        "news.1v1.justbuild",
        "banner-borderless_justbuild",
        OnClick::None,
    ),
    (
        "news.1v1.halloween.2021",
        "banner-halloween2021",
        OnClick::NavigateToModesMenu,
    ),
    ("news.1v1.pcVersion", "banner-pc-version", OnClick::None),
    (
        "news.1v1.christmas.2021",
        "banner-christmas2021",
        OnClick::NavigateToStore,
    ),
];

/// The screen a click opens: the asset's action, then `MoveToScreen` (`ConfigBannerUi` adds both listeners). The
/// store is not in this port (no shop): nothing.
pub fn target(b: &Banner) -> Option<Screen> {
    let action = BANNERS
        .iter()
        .find(|x| x.0 == b.id)
        .map_or(OnClick::None, |x| x.2);
    let by_action = match action {
        OnClick::NavigateToModesMenu => Some(Screen::ChooseMode),
        OnClick::NavigateToBattlePass => Some(Screen::BattlePass),
        OnClick::None | OnClick::NavigateToStore => None,
    };
    let by_name = match b.screen.as_str() {
        "Lobby" => Some(Screen::Lobby),
        "Profile" => Some(Screen::Profile),
        "Settings" => Some(Screen::Settings),
        "Locker" => Some(Screen::Locker),
        "ChooseMode" => Some(Screen::ChooseMode),
        "Party" => Some(Screen::PartyUp),
        "Quests" => Some(Screen::Quests),
        "BattlePass" => Some(Screen::BattlePass),
        "TrophyRoad" => Some(Screen::TrophyRoad),
        "Friends" => Some(Screen::Friends),
        "Leaderboards" => Some(Screen::Leaderboards),
        "ProgressionEvent" => Some(Screen::ProgressionEvent),
        "ChampionSelection" => Some(Screen::ChampionSelection),
        _ => None,
    };
    by_name.or(by_action)
}

/// The scene's slot `i`: `Button`, `Button (1)`, ...
fn slot(i: usize) -> String {
    if i == 0 {
        "Button".into()
    } else {
        format!("Button ({i})")
    }
}

#[derive(Resource, Default)]
pub struct NewsView {
    news: Option<News>,
    pending: Option<Pending>,
    asked: bool,
    last_phase: Option<Phase>,
    /// The banner shown and since when (`Time::elapsed_secs_f64`).
    shown: usize,
    since: f64,
    dirty: bool,
}

/// A text banner's title (spawned once per slot).
#[derive(Component)]
struct Title(usize);

fn fetch(
    mut view: ResMut<NewsView>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
) {
    // Asked again whenever the menu comes back (the original's controller asked on each `MainMenu` load).
    if view.last_phase == Some(Phase::Match) && flow.phase == Phase::Menu {
        view.asked = false;
    }
    view.last_phase = Some(flow.phase);
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        match answer {
            Ok((200, body)) => match serde_json::from_str::<News>(&body) {
                Ok(n) => {
                    view.news = Some(n);
                    view.shown = 0;
                    view.dirty = true;
                }
                Err(e) => warn!("news: {e}"),
            },
            Ok((status, body)) => warn!("news: {status} {body}"),
            Err(e) => warn!("news: {e}"),
        }
    }
    if !account.signed_in() {
        if view.news.take().is_some() {
            view.dirty = true;
        }
    } else if !view.asked && view.pending.is_none() {
        view.asked = true;
        view.pending = account.request(&profile, "GET", "/news", None);
    }
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut view: ResMut<NewsView>,
    mut flow: ResMut<Flow>,
    time: Res<Time>,
) {
    for c in clicked.read() {
        if c.screen != "lobby" || !c.path.starts_with(ROOT) {
            continue;
        }
        let Some(n) = view.news.clone() else { continue };
        for (i, b) in n.banners.iter().take(MAX_BANNERS).enumerate() {
            // The picker (`ScrollItemPicker.SnapToItem`).
            if c.path == format!("{STRIPE}/NewsItemPickerButtons/NewsItemPicker{}", i + 1) {
                (view.shown, view.since, view.dirty) = (i, time.elapsed_secs_f64(), true);
            }
            if c.path == format!("{CONTENT}/{}", slot(i)) {
                if let Some(s) = target(b) {
                    flow.go(s);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut view: ResMut<NewsView>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut p: Paint,
    server: Res<AssetServer>,
    ui: Res<Ui>,
    time: Res<Time>,
    social: Res<crate::social::Social>,
    account: Res<Account>,
    titles: Query<(Entity, &Title)>,
) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let count = view
        .news
        .as_ref()
        .map_or(0, |n| n.banners.len().min(MAX_BANNERS));
    // `ScrollViewSnapper`'s change of banner every interval (the slide is not animated here).
    let now = time.elapsed_secs_f64();
    if count > 1 && now - view.since >= INTERVAL {
        (view.shown, view.since, view.dirty) = ((view.shown + 1) % count, now, true);
    }
    if !std::mem::take(&mut view.dirty) && !social.is_changed() && !account.is_changed() {
        return;
    }
    let on = account.signed_in()
        && !social.in_party()
        && view
            .news
            .as_ref()
            .is_some_and(|n| n.show_banner && count > 0);
    p.show(lobby.get(ROOT), on);
    // The scene pins the banner 524 px past the screen's right edge (`p=(524,17)` on the right side panel's corner):
    // this build showed news through the PSF carousel instead. Here it sits in view, under the right side's buttons
    // **(inferred)**.
    if let Some(mut n) = lobby.get(ROOT).and_then(|e| p.nodes.get_mut(e).ok()) {
        let m = UiRect {
            left: Val::Px(-24.0),
            top: Val::Px(300.0),
            ..default()
        };
        if n.margin != m {
            n.margin = m;
        }
    }
    let Some(news) = view.news.clone().filter(|_| on) else {
        return;
    };
    // Loaded: no spinner (`_loadingUi`).
    p.show(lobby.get(&format!("{ROOT}/LoaderImage")), false);
    let shown = view.shown.min(count - 1);
    let mut spawned = [false; MAX_BANNERS];
    for (_, t) in &titles {
        spawned[t.0] = true;
    }
    for (i, done) in spawned.into_iter().enumerate() {
        let base = format!("{CONTENT}/{}", slot(i));
        p.show(lobby.get(&base), i == shown);
        let Some(b) = news.banners.get(i) else {
            continue;
        };
        let image = lobby.get(&format!("{base}/Banner"));
        let sprite = BANNERS.iter().find(|x| x.0 == b.id).map(|x| x.1);
        // The slot's `Image` has no sprite in the scene (drawn as a plain colour): the banner's sprite goes in an
        // `ImageNode`, a text banner is the plain panel.
        if let Some(e) = image {
            let (art, panel) = match sprite {
                Some(s) => (
                    ImageNode::new(server.load(format!("ui/sprites/{s}.png"))),
                    Color::NONE,
                ),
                None => (ImageNode::default().with_color(Color::NONE), TEXT_BANNER),
            };
            commands.entity(e).insert((art, BackgroundColor(panel)));
        }
        // A text banner's title, over its panel.
        let text = if sprite.is_none() {
            b.title.clone()
        } else {
            String::new()
        };
        if !done {
            if let Some(parent) = image {
                commands.spawn((
                    Title(i),
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        padding: UiRect::all(Val::Px(12.0)),
                        ..default()
                    },
                    Text::new(text.clone()),
                    TextFont {
                        font: ui.font("Blinker-Bold SDF").into(),
                        font_size: bevy::text::FontSize::Px(34.0),
                        ..default()
                    },
                    TextLayout::justify(Justify::Center),
                    ChildOf(parent),
                ));
            }
        }
    }
    for (e, t) in &titles {
        let b = news.banners.get(t.0);
        let s = b
            .filter(|b| !BANNERS.iter().any(|x| x.0 == b.id))
            .map_or(String::new(), |b| b.title.clone());
        if let Ok(mut text) = p.texts.get_mut(e) {
            if text.0 != s {
                text.0 = s;
            }
        }
        p.show(Some(e), t.0 == shown);
    }
    // `UpdateNewsMessage`: the strip shows the shown banner's message, hidden when it has none.
    let message = &news.banners[shown].message;
    p.show(
        lobby.get(&format!("{STRIPE}/NewsMessageParent")),
        !message.is_empty(),
    );
    p.text(
        lobby.get(&format!("{STRIPE}/NewsMessageParent/NewsMessage")),
        message,
    );
    // `ScrollItemPicker.Init`: a picker per banner when there are two or more.
    for i in 0..MAX_BANNERS {
        let picker = lobby.get(&format!(
            "{STRIPE}/NewsItemPickerButtons/NewsItemPicker{}",
            i + 1
        ));
        p.show(picker, count > 1 && i < count);
        p.tint(picker, if i == shown { PICKED } else { UNPICKED });
    }
}

pub struct NewsPlugin;

impl Plugin for NewsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(NewsView {
            dirty: true,
            ..default()
        })
        .add_systems(
            Update,
            (fetch, clicks, draw)
                .chain()
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn banner(id: &str, screen: &str) -> Banner {
        Banner {
            id: id.into(),
            screen: screen.into(),
            ..Default::default()
        }
    }

    #[test]
    fn clicks_do_the_assets_action_or_move_to_the_screen() {
        assert_eq!(target(&banner("news.1v1.arena", "")), None);
        assert_eq!(
            target(&banner("news.1v1.halloween.2021", "")),
            Some(Screen::ChooseMode)
        );
        // The store is not in this port.
        assert_eq!(target(&banner("news.1v1.christmas.2021", "")), None);
        assert_eq!(
            target(&banner("mine", "Leaderboards")),
            Some(Screen::Leaderboards)
        );
        assert_eq!(target(&banner("mine", "Shop")), None);
        assert_eq!(
            target(&banner("mine", "BattlePass")),
            Some(Screen::BattlePass)
        );
        assert_eq!(slot(0), "Button");
        assert_eq!(slot(5), "Button (5)");
    }
}
