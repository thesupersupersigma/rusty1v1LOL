//! The Leaderboards screen (`LeaderboardsScreen` #8733, `LeaderboardsScreenManager`; `docs/port/backend.md` §12):
//! our backend's boards (`GET /leaderboards`) in the original's tabs, rows and own row, and the lobby's button
//! (`LeaderboardButton` #107739, `LeaderboardsLobbyButton`: logged in only). Offline the button stays hidden, as the
//! original's without a login.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rusty1v1_protocol::api::leaderboards::{Board, Category, Leaderboards};

use crate::account::{Account, Pending};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Label, Tree};

/// `LeaderboardPlacementDisplay._localPlayerPlacementColor`, `_defaultColor` (#114101, #47030).
const ME_COLOR: Color = Color::srgb(0.7058824, 0.27058825, 0.9960785);
const ROW_COLOR: Color = Color::srgb(0.15294118, 0.50980395, 0.9921569);

const ROOT: &str = "InfluencerCampaignLeaderboards/SafeContent";
const LIST: &str = "InfluencerCampaignLeaderboards/SafeContent/ContentCenterer/Leaderboards";
const MAINS: [&str; 2] = ["MainCategoryButton", "MainCategoryButton (1)"];
const SUBS: usize = 8;
pub const LOBBY_BUTTON: &str = "LeftLayoutHolder/LeftSidePanel/LeaderboardButton";

/// The nodes the menu features change (shared by `leaderboards.rs`, `events.rs`, `news.rs`).
#[derive(SystemParam)]
pub struct Paint<'w, 's> {
    pub nodes: Query<'w, 's, &'static mut Node>,
    pub texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    images: Query<'w, 's, &'static mut ImageNode>,
    /// Sprite-less images are drawn as a background colour (`ui/mod.rs`).
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
}

impl Paint<'_, '_> {
    pub fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }

    pub fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }

    pub fn tint(&mut self, e: Option<Entity>, c: Color) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.color != c {
                i.color = c;
            }
        } else if let Some(mut b) = e.and_then(|e| self.backgrounds.get_mut(e).ok()) {
            if b.0 != c {
                b.0 = c;
            }
        }
    }

    /// A background whose `AspectRatioFitter` (envelope parent) is not converted: it covers the screen instead.
    pub fn cover(&mut self, e: Option<Entity>) {
        if let Some(mut n) = e.and_then(|e| self.nodes.get_mut(e).ok()) {
            (n.left, n.top, n.right, n.bottom) = (Val::ZERO, Val::ZERO, Val::Auto, Val::Auto);
            (n.width, n.height) = (Val::Percent(100.0), Val::Percent(100.0));
            n.margin = UiRect::ZERO;
        }
    }

    /// A horizontal fill from the left over `v` of its parent (`Image.fillAmount`).
    pub fn fill(&mut self, e: Option<Entity>, v: f32) {
        if let Some(mut n) = e.and_then(|e| self.nodes.get_mut(e).ok()) {
            let right = Val::Percent((1.0 - v.clamp(0.0, 1.0)) * 100.0);
            if n.right != right {
                n.right = right;
            }
        }
    }
}

#[derive(Resource, Default)]
pub struct LeaderboardsView {
    boards: Option<Leaderboards>,
    pending: Option<Pending>,
    /// The board shown (`_lastLeaderboardDisplayed`).
    current: Option<String>,
    seen: Option<(Phase, Screen)>,
    dirty: bool,
}

/// The tabs as `InitButtons` lays them out: each `Main` board its own tab, each parent of `Sub` boards one tab (in
/// the order first seen), at most the scene's two. (tab text, the boards behind it).
pub fn tabs(l: &Leaderboards) -> Vec<(String, Vec<&Board>)> {
    let mut out: Vec<(String, Vec<&Board>)> = Vec::new();
    for b in &l.boards {
        let key = match b.category {
            Category::Main => b.name.clone(),
            Category::Sub => match &b.parent {
                Some(p) => p.clone(),
                None => continue,
            },
        };
        let full = out.len() >= MAINS.len();
        match out
            .iter_mut()
            .find(|t| t.0 == key && b.category == Category::Sub)
        {
            Some(t) => t.1.push(b),
            None if !full => out.push((key, vec![b])),
            None => {}
        }
    }
    out
}

/// The scene's row of place `i` (from 0): `Row1`, `Row2`, `Row1 (1)`, `Row2 (1)`, ...
pub fn row(i: usize) -> String {
    let (pair, second) = (i / 2, i % 2 == 1);
    let n = if second { 2 } else { 1 };
    if pair == 0 {
        format!("Row{n}")
    } else {
        format!("Row{n} ({pair})")
    }
}

fn fetch(
    mut view: ResMut<LeaderboardsView>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
) {
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        match answer {
            Ok((200, body)) => match serde_json::from_str::<Leaderboards>(&body) {
                Ok(l) => {
                    view.boards = Some(l);
                    view.dirty = true;
                }
                Err(e) => warn!("leaderboards: {e}"),
            },
            Ok((status, body)) => warn!("leaderboards: {status} {body}"),
            Err(e) => warn!("leaderboards: {e}"),
        }
    }
    if !account.signed_in() {
        if view.boards.take().is_some() {
            view.dirty = true;
        }
        return;
    }
    // Each time the screen opens (`LeaderboardsManager.RefreshLeaderboardsData`, the original's on closing it).
    let key = (flow.phase, flow.nav.current());
    if view.seen != Some(key) {
        view.seen = Some(key);
        if key == (Phase::Menu, Screen::Leaderboards) && view.pending.is_none() {
            view.pending = account.request(&profile, "GET", "/leaderboards", None);
        }
        view.dirty = true;
    }
}

fn clicks(mut clicked: MessageReader<Clicked>, mut view: ResMut<LeaderboardsView>) {
    for c in clicked.read() {
        if c.screen != "leaderboards" {
            continue;
        }
        let boards = view.boards.clone();
        let Some(l) = &boards else { continue };
        let tabs = tabs(l);
        let mut pick = None;
        for (i, m) in MAINS.iter().enumerate() {
            if c.path.contains(&format!("Leaderboad-tabs/{m}/")) {
                pick = tabs.get(i).and_then(|t| t.1.first()).map(|b| b.id.clone());
            }
        }
        let current = view.current.clone();
        let sub_tab = tabs.iter().find(|t| {
            t.1.iter()
                .any(|b| Some(&b.id) == current.as_ref() && b.category == Category::Sub)
        });
        for j in 0..SUBS {
            let name = sub_name(j);
            if c.path.contains(&format!("Subcategory-tabs/{name}/")) {
                pick = sub_tab.and_then(|t| t.1.get(j)).map(|b| b.id.clone());
            }
        }
        if pick.is_some() {
            view.current = pick;
            view.dirty = true;
        }
    }
}

fn sub_name(j: usize) -> String {
    if j == 0 {
        "SubCategoryButton".into()
    } else {
        format!("SubCategoryButton ({j})")
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut view: ResMut<LeaderboardsView>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut p: Paint,
    account: Res<Account>,
    profile: Res<Profile>,
    server: Res<AssetServer>,
) {
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    let (Some(lobby), Some(t)) = (tree("lobby"), tree("leaderboards")) else {
        return;
    };
    if !std::mem::take(&mut view.dirty) {
        return;
    }
    // `LeaderboardsLobbyButton.SetVisibility`: enabled boards and a logged-in player.
    p.show(lobby.get(LOBBY_BUTTON), account.signed_in());
    // `LeaderboardsTimerDisplay`: no event end, no timer; no placement rewards to claim, no badge (**(inferred)**: the
    // scene leaves it on, no code of the button sets it).
    p.show(
        lobby.get(&format!("{LOBBY_BUTTON}/Holder/TimerRibbon")),
        false,
    );
    p.show(
        lobby.get(&format!("{LOBBY_BUTTON}/Holder/Notification")),
        false,
    );
    // The background's `AspectRatioFitter` is not converted: it covers the screen (as quests.rs).
    p.cover(tree("leaderboards_background").and_then(|b| b.get("MenuBackground")));
    // The event banner (`LeaderboardsScreenBanner`, a downloaded image) and the timer (an event's end): none here.
    p.show(t.get(&format!("{ROOT}/SeasonalImgHolder/Image")), false);
    p.show(t.get(&format!("{ROOT}/reward banner")), false);
    // The influencer skin's shop button (`GetInfluencerSkinButton`): no shop, no influencer boards.
    p.show(
        t.get(&format!("{ROOT}/GoToInfluencersIShoptemButton")),
        false,
    );
    // The list's `Mask` hides its own graphic (`m_ShowMaskGraphic` 0).
    p.tint(t.get(&format!("{LIST}/DarkFrame/scroll-list")), Color::NONE);
    p.show(t.get(&format!("{ROOT}/Title/Timer")), false);
    let boards = view.boards.clone();
    let Some(l) = &boards else {
        for i in 0..rows_in(t) {
            p.show(
                t.get(&format!(
                    "{LIST}/DarkFrame/scroll-list/Viewport/Content/{}",
                    row(i)
                )),
                false,
            );
        }
        p.show(
            t.get(&format!("{LIST}/docking-panel/LeaderboardsRow")),
            false,
        );
        return;
    };
    let tabs = tabs(l);
    let board = view
        .current
        .as_ref()
        .and_then(|id| l.boards.iter().find(|b| &b.id == id))
        .or_else(|| tabs.first().and_then(|t| t.1.first().copied()));
    let Some(board) = board else { return };
    view.current = Some(board.id.clone());
    // Tabs (`LeaderboardMainCategoryButton.Display`, `SetActiveState`).
    let tab_of = |b: &Board| tabs.iter().position(|t| t.1.iter().any(|x| x.id == b.id));
    let on = tab_of(board);
    for (i, m) in MAINS.iter().enumerate() {
        let base = format!("{LIST}/Leaderboad-tabs/{m}");
        let tab = tabs.get(i);
        p.show(t.get(&base), tab.is_some());
        if let Some((name, _)) = tab {
            p.text(t.get(&format!("{base}/Inactive/Text")), name);
            p.text(t.get(&format!("{base}/Active/Text")), name);
        }
        p.show(t.get(&format!("{base}/Active")), on == Some(i));
    }
    // Sub tabs (`InitSubCategoryButtons`): the shown board's parent's boards, the name on the active one
    // (`SetActiveState`). The original's picture was the board's skin (`DisplayButtonIcon`, a `Skin` filter); ours
    // have none, so an icon of the game's own **(inferred)**: the leaderboard medal, the kill feed's elimination icon (`death-notif`).
    let subs: Vec<&Board> = match board.category {
        Category::Sub => on.map(|i| tabs[i].1.clone()).unwrap_or_default(),
        Category::Main => Vec::new(),
    };
    for j in 0..SUBS {
        let base = format!("{LIST}/Leaderboad-tabs/Subcategory-tabs/{}", sub_name(j));
        let b = subs.get(j);
        p.show(t.get(&base), b.is_some());
        let Some(b) = b else { continue };
        p.show(t.get(&format!("{base}/Active")), b.id == board.id);
        p.text(
            t.get(&format!("{base}/Active/NameDisplay/NickText (TMP)")),
            &b.name,
        );
        let icon = match b.id.as_str() {
            "victories" => Some("medal-leaderboards"),
            "kills" => Some("death-notif"),
            _ => None,
        };
        let image = t.get(&format!("{base}/Holder/Image"));
        p.show(image, icon.is_some());
        if let Some(icon) = icon {
            p.cover(image);
            // The scene's `Image` has no sprite (a plain colour): the icon goes in an `ImageNode`.
            if let Some(e) = image {
                let art = ImageNode::new(server.load(format!("ui/sprites/{icon}.png")));
                commands
                    .entity(e)
                    .insert((art, BackgroundColor(Color::NONE)));
            }
        }
    }
    // `LeaderboardListDisplay.Display`.
    p.text(t.get(&format!("{ROOT}/Title/Title")), &board.title);
    p.text(
        t.get(&format!("{ROOT}/Title/Sub-Title")),
        &board.description,
    );
    for i in 0..rows_in(t) {
        let base = format!("{LIST}/DarkFrame/scroll-list/Viewport/Content/{}", row(i));
        let place = board.top.get(i);
        p.show(t.get(&base), place.is_some());
        let Some(place) = place else { continue };
        p.text(t.get(&format!("{base}/Placement/6")), &(i + 1).to_string());
        p.text(t.get(&format!("{base}/PlayerName")), &place.name);
        p.text(
            t.get(&format!("{base}/PlacementAmount/295")),
            &place.points.to_string(),
        );
        p.tint(t.get(&base), if place.me { ME_COLOR } else { ROW_COLOR });
        // Placement rewards were remote config: none here (`docs/port/backend.md` §12).
        p.show(t.get(&format!("{base}/Reward")), false);
    }
    // The own row: "{0} (You)", the points, the place. The original showed a place only within the listed ones
    // (`TryGetUserPlacement`); ours is the place on the whole board, which the server knows.
    let own = format!("{LIST}/docking-panel/LeaderboardsRow");
    p.show(t.get(&own), true);
    p.show(t.get(&format!("{own}/Placement")), board.rank.is_some());
    p.text(
        t.get(&format!("{own}/Placement/6")),
        &board.rank.map_or(String::new(), |r| r.to_string()),
    );
    let name = profile.name.as_deref().unwrap_or("");
    p.text(
        t.get(&format!("{own}/PlayerName")),
        &format!("{name} (You)"),
    );
    p.text(
        t.get(&format!("{own}/PlacementAmount/295")),
        &board.points.to_string(),
    );
    p.show(t.get(&format!("{own}/Reward")), false);
}

/// The pre-built rows the converted screen has.
fn rows_in(t: &Tree) -> usize {
    (0..rusty1v1_protocol::api::leaderboards::TOP)
        .take_while(|&i| {
            t.get(&format!(
                "{LIST}/DarkFrame/scroll-list/Viewport/Content/{}",
                row(i)
            ))
            .is_some()
        })
        .count()
}

pub struct LeaderboardsPlugin;

impl Plugin for LeaderboardsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LeaderboardsView {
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
    use rusty1v1_protocol::api::leaderboards::Placement;

    fn board(id: &str, category: Category, parent: Option<&str>) -> Board {
        Board {
            id: id.into(),
            name: id.to_uppercase(),
            title: String::new(),
            description: String::new(),
            category,
            parent: parent.map(Into::into),
            top: vec![Placement {
                name: "A".into(),
                points: 1,
                me: false,
            }],
            rank: None,
            points: 0,
        }
    }

    #[test]
    fn tabs_like_init_buttons() {
        let l = Leaderboards {
            boards: vec![
                board("trophies", Category::Main, None),
                board("victories", Category::Sub, Some("Stats")),
                board("kills", Category::Sub, Some("Stats")),
                board("extra", Category::Main, None),
            ],
        };
        let t = tabs(&l);
        let names: Vec<_> = t.iter().map(|t| (t.0.as_str(), t.1.len())).collect();
        // Two tabs in the scene: the third (`extra`) has no button.
        assert_eq!(names, [("TROPHIES", 1), ("Stats", 2)]);
    }

    #[test]
    fn rows_in_scene_order() {
        assert_eq!(row(0), "Row1");
        assert_eq!(row(1), "Row2");
        assert_eq!(row(2), "Row1 (1)");
        assert_eq!(row(49), "Row2 (24)");
    }
}
