//! Trophies and the rank road on the client (Task 14 Part C.1, `docs/port/backend.md` §9.1): the account's
//! `GET /me/progression` (the game server writes it), the lobby's rank bar (`RankRoadMainMenuDisplay`,
//! `RankBarDisplay`) and the trophy road (`AccountRoadScreenDisplay`, `AccountRoadItem`). Both need a signed-in
//! player, as the original's (`IsUsingLocalUserRankRoad` hides the bar; the screen needs a login): offline they stay
//! hidden. The result screens' trophies are drawn in `matchui.rs` with [`Progress`] and the shared rules.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rusty1v1_protocol::api::progression::{bar, main_rank, rank_at, table, Progression};

use crate::account::{Account, Pending};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{srgba, Clicked, Label, Scroll, Tree, Ui};

/// The signed-in player's progression, as the server last said (`None`: offline or not fetched yet).
#[derive(Resource, Default)]
pub struct Progress {
    pub me: Option<Progression>,
    pending: Option<Pending>,
    asked: bool,
    last_phase: Option<Phase>,
}

/// The rank icon of a trophy count (`RankData.Icon`).
pub fn icon(server: &AssetServer, xp: i32) -> Handle<Image> {
    let t = table();
    let d = t.division(&t.tiers[rank_at(t, xp)].division);
    server.load(format!(
        "ui/sprites/{}.png",
        d.map_or("rank01L01", |d| d.sprite.as_str())
    ))
}

/// `+3` / `-3` (`RankRoadResultScreen`, `FFALeaderboardManager`).
pub fn signed(n: i32) -> String {
    format!("{}{}", if n < 0 { "-" } else { "+" }, n.abs())
}

/// Asks the server once signed in, and again back from a match (the trophies it wrote).
fn fetch(mut p: ResMut<Progress>, account: Res<Account>, profile: Res<Profile>, flow: Res<Flow>) {
    if p.last_phase == Some(Phase::Match) && flow.phase == Phase::Menu {
        p.asked = false;
    }
    p.last_phase = Some(flow.phase);
    if let Some(answer) = p.pending.as_ref().and_then(Pending::take) {
        p.pending = None;
        match answer {
            Ok((200, body)) => p.me = serde_json::from_str(&body).ok(),
            other => warn!("progression: {other:?}"),
        }
    }
    if !account.signed_in() {
        p.me = None;
    } else if !p.asked && p.pending.is_none() {
        p.asked = true;
        p.pending = account.request(&profile, "GET", "/me/progression", None);
    }
}

/// The nodes this module changes.
#[derive(SystemParam)]
struct Look<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    images: Query<'w, 's, &'static mut ImageNode>,
    transforms: Query<'w, 's, &'static mut bevy::ui::UiTransform>,
}

impl Look<'_, '_> {
    fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }
    fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }
    fn tint(&mut self, e: Option<Entity>, c: [f32; 4]) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            i.color = srgba(c);
        }
    }
    fn sprite(&mut self, e: Option<Entity>, h: Handle<Image>) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.image != h {
                i.image = h;
            }
        }
    }
    /// A slider's fill or a filled image, horizontal from the left: stretched over `v` of its parent.
    fn fill(&mut self, e: Option<Entity>, v: f32) {
        let Some(e) = e else { return };
        if let Ok(mut n) = self.nodes.get_mut(e) {
            (n.left, n.right) = (Val::ZERO, Val::Percent((1.0 - v.clamp(0.0, 1.0)) * 100.0));
            (n.top, n.bottom) = (Val::ZERO, Val::ZERO);
            (n.width, n.height, n.margin) = (Val::Auto, Val::Auto, UiRect::ZERO);
        }
        if let Ok(mut t) = self.transforms.get_mut(e) {
            t.translation = bevy::ui::Val2::ZERO;
        }
    }
}

const BAR: &str = "TopLeftLayout/RankBar";

/// `RankRoadMainMenuDisplay.RefreshDisplay` → `RankBarDisplay.Display`: the rank icon, `trophies/next` and the bar;
/// no reward counter (there are no rewards), no FTUE look. A click opens the trophy road (`OnClickScreenSwitcher`).
fn lobby_bar(
    p: Res<Progress>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut look: Look,
    server: Res<AssetServer>,
    mut clicked: MessageReader<Clicked>,
    mut flow: ResMut<Flow>,
) {
    if clicked
        .read()
        .any(|c| c.screen == "lobby" && c.name() == "RankBar")
    {
        flow.go(Screen::TrophyRoad);
    }
    let Some(lobby) = screens
        .and_then(|s| s.get("lobby"))
        .and_then(|e| trees.get(e).ok())
    else {
        return;
    };
    let at = |x: &str| lobby.get(&format!("{BAR}/{x}"));
    look.show(lobby.get(BAR), p.me.is_some());
    let Some(me) = &p.me else { return };
    for x in [
        "RankBarFTUE",
        "Content/NotificationParent",
        "MillestonesTooltip",
    ] {
        look.show(at(x), false);
    }
    let (fill, text) = bar(table(), me.trophies);
    look.sprite(at("Content/RankSprite"), icon(&server, me.trophies));
    look.text(at("Content/RankTextContainer/RankText (TMP)"), &text);
    look.fill(at("Content/RankSlider/Fill"), fill);
}

const ITEM: &str = "Scroll View/Viewport/Content/ARTierItem";
const CONTENT: &str = "Scroll View/Viewport/Content";
const MAIN: &str = "RankUnlockableItem";

/// The trophy road's tier items (copies of the scene's first one) and whether to jump to the current rank.
#[derive(Resource, Default)]
struct Road {
    items: Vec<Entity>,
    jump: bool,
    open: bool,
}

/// `AccountRoadScreenDisplay.InitTrophyRoadItems` + `AccountRoadItem.SetDataInternal`: one item per rank: its
/// icon and colour, `<DIVISION> <n>`, the trophies it needs, the bar to the next rank with the player's trophies
/// on it; then `JumpToCurrentRank`. The rewards and the sub-tier display are not converted (no rewards here).
#[allow(clippy::too_many_arguments)]
fn road(
    mut commands: Commands,
    p: Res<Progress>,
    mut road: ResMut<Road>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut look: Look,
    (ui, server, flow): (Res<Ui>, Res<AssetServer>, Res<Flow>),
    (mut scrolls, sizes): (Query<&mut Scroll>, Query<&ComputedNode>),
) {
    let Some(tree) = screens
        .and_then(|s| s.get("trophy_road"))
        .and_then(|e| trees.get(e).ok())
    else {
        return;
    };
    let t = table();
    if road.items.is_empty() {
        let Some(content) = tree.get(CONTENT) else {
            return;
        };
        let layout = ui
            .node("trophy_road", CONTENT)
            .and_then(|n| n.layout.clone());
        look.show(tree.get(ITEM), false);
        // `ContentSizeFitter` (horizontal): the list is as wide as its items, so it can scroll (the converted
        // stretched rect would stay the view's width).
        if let Ok(mut n) = look.nodes.get_mut(content) {
            (n.right, n.width) = (Val::Auto, Val::Auto);
        }
        for i in 0..t.tiers.len() {
            let name = format!("trophy_road/tier{i}");
            if let Some(e) = ui.spawn_copy(
                &mut commands,
                &server,
                "trophy_road",
                ITEM,
                content,
                layout.as_ref(),
                &name,
            ) {
                road.items.push(e);
            }
        }
        return;
    }
    let open = flow.nav.current() == Screen::TrophyRoad;
    if open && !road.open {
        road.jump = true;
    }
    road.open = open;
    if !open {
        return;
    }
    let xp = p.me.as_ref().map_or(0, |m| m.trophies);
    for (i, tier) in t.tiers.iter().enumerate() {
        let Some(item) = road.items.get(i).and_then(|e| trees.get(*e).ok()) else {
            continue;
        };
        let at = |x: &str| item.get(&format!("{MAIN}/{x}"));
        let d = t.division(&tier.division);
        let last = i + 1 == t.tiers.len();
        let next = t.tiers[(i + 1).min(t.tiers.len() - 1)].xp;
        look.sprite(
            at("ARUnlockebleItem/ItemHolder/RankIcon"),
            icon(&server, tier.xp),
        );
        if let Some(d) = d {
            look.tint(at("ARUnlockebleItem/ItemHolder/ItemBg"), d.rank_color);
            look.tint(item.get("BG"), d.bg_color);
        }
        // `RankSwitchBG`: a new rank shows the previous one's colour behind it.
        let prev = if i > 0 {
            t.division(&t.tiers[i - 1].division)
        } else {
            d
        };
        if let Some(prev) = prev {
            look.tint(item.get("RankSwitchBG"), prev.bg_color);
        }
        look.text(
            at("ARUnlockebleItem/ItemHolder/ItemBg/RankTitleHolder/Text (TMP)"),
            &format!("{} {}", tier.division, main_rank(t, i)),
        );
        look.text(at("ARTierBar/TrophyThresholdText"), &tier.xp.to_string());
        let reached = xp >= next;
        let within = !reached && xp >= tier.xp;
        let fill = if reached {
            1.0
        } else if within {
            (xp - tier.xp) as f32 / (next - tier.xp) as f32
        } else {
            0.0
        };
        look.fill(at("ARTierBar/Content/Filling"), fill);
        let tip = at("ARTierBar/TrophyRoadTooltipHolder");
        look.show(tip, within);
        if within {
            look.text(
                at("ARTierBar/TrophyRoadTooltipHolder/TrophyRoadTooltip/Holder/bg/AmountText (TMP)"),
                &xp.to_string(),
            );
            if let Some(mut n) = tip.and_then(|e| look.nodes.get_mut(e).ok()) {
                n.left = Val::Percent(fill * 100.0);
            }
        }
        look.show(at("ARTierBar/Content"), !last);
    }
    // `JumpToCurrentRank`: the item before the next rank at the left edge (no rewards to scroll to); the
    // original slides there in `_jumpTime` (0.5 s), this jumps (shortcut: no slide).
    let width = road
        .items
        .first()
        .and_then(|e| sizes.get(*e).ok())
        .map_or(0.0, |n| n.size().x * n.inverse_scale_factor());
    // Once the list is laid out (the scroll is clamped to its width).
    let laid = tree
        .get(CONTENT)
        .and_then(|e| sizes.get(e).ok())
        .is_some_and(|n| n.size().x * n.inverse_scale_factor() >= width * t.tiers.len() as f32);
    if road.jump && width > 0.0 && laid {
        road.jump = false;
        let to = (rank_at(t, xp) + 1).min(t.tiers.len() - 1);
        if let Some(mut s) = tree
            .get("Scroll View")
            .and_then(|e| scrolls.get_mut(e).ok())
        {
            s.scroll_x(width * to.saturating_sub(1) as f32);
        }
    }
}

pub struct ProgressionPlugin;

impl Plugin for ProgressionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Progress>()
            .init_resource::<Road>()
            .add_systems(
                Update,
                (fetch, lobby_bar, road)
                    .chain()
                    .after(crate::menu::MenuSet)
                    .run_if(resource_exists::<Ui>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_are_signed_like_the_original() {
        assert_eq!(
            (signed(3), signed(0), signed(-4)),
            ("+3".into(), "+0".into(), "-4".into())
        );
    }
}
