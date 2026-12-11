//! The LOL Pass on the client (Task 17 B2, `docs/port/backend.md` §11): the lobby's battle pass button (`BPMenuBar`)
//! and the battle pass screen (`BattlePassScreen` #6917, `BattlePassScreenManager`, `TierItem`, `BattlepassItemDisplay`,
//! `BPProgressionDisplay`) from our backend (`/me/battle-pass`); a click on a reached tier's reward claims it, the
//! server alone decides. Only the free track: the premium one was bought (left out of the converted screen). Signed in
//! only, as the original's (`ScreenFeatureRequirements.Login`): offline the button stays hidden.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rusty1v1_protocol::api::battle_pass::{tier_xp, BattlePass, BattlePassClaim, TIERS};
use rusty1v1_protocol::api::wallet::{Reward, RewardType};

use crate::account::{Account, Pending};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::social::Social;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Label, Scroll, Tree, Ui};
use crate::wallet::Purse;

const LOBBY: &str = "BottomPanel/BattlePassButton/Buttons/BattlePassButtonEnabled";
const GRID: &str = "Content/RewardsMask/Grid";
const ITEM: &str = "Content/RewardsMask/Grid/TierItem";
const TO_NEXT: &str = "ToNextTier/Background";
const TIMER: &str = "Content/MenuOverlay/BgPanels/Timer/Timer";
/// `_defaultLocalizedNotEnoughXpMessage`'s default.
const NOT_ENOUGH_XP: &str = "Earn more XP to unlock this tier";

#[derive(Resource, Default)]
pub struct Pass {
    /// As the server last said (`None`: offline, signed out or not fetched yet).
    pub me: Option<BattlePass>,
    /// When `me` came (`Time::elapsed_secs_f64`), for the season's countdown.
    at: f64,
    pending: Option<Pending>,
    /// A claim is on its way: its answer pays into the wallet.
    claiming: bool,
    /// Where the menus were at the last fetch: a fetch whenever that changes.
    seen: Option<(Phase, Screen)>,
    /// The screen's tier items (copies of the scene's first one).
    items: Vec<Entity>,
    open: bool,
    jump: bool,
}

/// The sprite of a reward (`ProductDataDisplay`'s icon for what this port gives).
pub fn icon(r: &Reward) -> &'static str {
    match r.kind {
        RewardType::LOLCoins => "lol-coin",
        RewardType::LOLTokens => "lol-token",
        RewardType::Spin | RewardType::FreeSpins => "free-spin-icon-p1",
        RewardType::Blueprints => "BluePrints_Icon_Champion",
        _ => "xp-icon",
    }
}

/// A reward in words: "150 LOL coins", "25 Quick shards", "1 spin".
pub fn describe(r: &Reward) -> String {
    let n = r.amount;
    match r.kind {
        RewardType::LOLCoins => format!("{n} LOL coins"),
        RewardType::LOLTokens => format!("{n} LOL tokens"),
        RewardType::Spin | RewardType::FreeSpins => {
            format!("{n} spin{}", if n == 1 { "" } else { "s" })
        }
        RewardType::Blueprints => {
            let champion = r.product.as_deref().unwrap_or("");
            let name = champion.rsplit('.').next().unwrap_or(champion);
            let mut c = name.chars();
            let name = c
                .next()
                .map_or(String::new(), |f| f.to_uppercase().chain(c).collect());
            format!("{n} {name} shards")
        }
        RewardType::BPExp => format!("{n} XP"),
        _ => n.to_string(),
    }
}

/// `"{0}d {1}h"` (`_timerDaysTextFormat`) a day or more before the end, else `H:M:S` (`GetFormattedTimeSpan`).
fn season_left(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 86_400 {
        format!("{}d {}h", s / 86_400, s / 3600 % 24)
    } else {
        format!("{}:{}:{}", s / 3600, s / 60 % 60, s % 60)
    }
}

fn fetch(
    mut pass: ResMut<Pass>,
    mut purse: ResMut<Purse>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
    time: Res<Time>,
) {
    if let Some(answer) = pass.pending.as_ref().and_then(Pending::take) {
        pass.pending = None;
        match answer {
            Ok((200, body)) => match serde_json::from_str::<BattlePass>(&body) {
                Ok(bp) => {
                    pass.me = Some(bp);
                    pass.at = time.elapsed_secs_f64();
                    if std::mem::take(&mut pass.claiming) {
                        purse.refresh();
                    } else {
                        // Fresh numbers (the screen asks on opening): scroll to them (`ResetView(true)`).
                        pass.jump = true;
                    }
                }
                Err(e) => warn!("battle pass: {e}"),
            },
            other => warn!("battle pass: {other:?}"),
        }
        pass.claiming = false;
    }
    if !account.signed_in() {
        pass.me = None;
        pass.seen = None;
        return;
    }
    let key = (flow.phase, flow.nav.current());
    if pass.seen != Some(key) && pass.pending.is_none() && flow.phase == Phase::Menu {
        pass.seen = Some(key);
        pass.pending = account.request(&profile, "GET", "/me/battle-pass", None);
    }
}

/// The tier a click on a tier item's free reward is for (`battle_pass_tier<i>`, `FreeItem`).
fn clicked_tier(c: &Clicked) -> Option<usize> {
    let i = c.screen.strip_prefix("battle_pass_tier")?.parse().ok()?;
    c.path.starts_with("FreeItem").then_some(i)
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut pass: ResMut<Pass>,
    mut flow: ResMut<Flow>,
    mut social: ResMut<Social>,
    account: Res<Account>,
    profile: Res<Profile>,
) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            ("lobby", "BattlePassButtonNoNotifications" | "BattlePassButtonWithNotifications")
                if account.signed_in() =>
            {
                flow.go(Screen::BattlePass)
            }
            // The quests tab (`TabsTop/QuestsButton`).
            ("battle_pass", "Inactive") if c.path.contains("QuestsButton") => {
                flow.go(Screen::Quests)
            }
            _ => {}
        }
        let Some(tier) = clicked_tier(c) else {
            continue;
        };
        let Some(t) = pass.me.as_ref().and_then(|bp| bp.tiers.get(tier)) else {
            continue;
        };
        // `BattlePassScreenManager.OnItemPressed`: claim what can be; a locked item says why.
        if t.claimable() {
            if pass.pending.is_none() {
                let body = serde_json::to_string(&BattlePassClaim { tiers: vec![tier] }).ok();
                pass.pending = account.request(&profile, "POST", "/me/battle-pass/claim", body);
                pass.claiming = pass.pending.is_some();
            }
        } else if !t.claimed {
            social.toast(NOT_ENOUGH_XP);
        }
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
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
}

impl Look<'_, '_> {
    fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }
    fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }
    /// No image drawn (a sprite, or a sprite-less image's colour).
    fn clear(&mut self, e: Option<Entity>) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.color != Color::NONE {
                i.color = Color::NONE;
            }
        }
        if let Some(mut b) = e.and_then(|e| self.backgrounds.get_mut(e).ok()) {
            if b.0 != Color::NONE {
                b.0 = Color::NONE;
            }
        }
    }
    fn sprite(&mut self, e: Option<Entity>, h: Handle<Image>) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.image != h {
                i.image = h;
                i.color = Color::WHITE;
            }
        }
    }
    /// A slider's fill or a `UIBar`'s filling, from the left: stretched over `v` of its parent.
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

/// The lobby's button (`BPMenuBar.UpdateContent`): with or without the earned rewards' notification, the next
/// tier's number and the bar to it. Runs after the menu, which hides the bar's buttons whenever it redraws.
fn lobby(pass: Res<Pass>, screens: Res<Screens>, trees: Query<&Tree>, mut look: Look) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let at = |p: &str| lobby.get(&format!("{LOBBY}/{p}"));
    let Some(bp) = &pass.me else {
        look.show(at("BattlePassButtonNoNotifications"), false);
        look.show(at("BattlePassButtonWithNotifications"), false);
        return;
    };
    let n = bp.claimable();
    let (on, off) = if n > 0 {
        (
            "BattlePassButtonWithNotifications",
            "BattlePassButtonNoNotifications",
        )
    } else {
        (
            "BattlePassButtonNoNotifications",
            "BattlePassButtonWithNotifications",
        )
    };
    look.show(at(on), true);
    look.show(at(off), false);
    let base = if n > 0 {
        format!("{on}/background/Gradient")
    } else {
        format!("{on}/background")
    };
    let b = |p: &str| at(&format!("{base}/{p}"));
    // The season's art (`LobbyButtonImage`) was remote: not drawn.
    look.show(b("BattlePassImage"), false);
    look.text(
        at(&format!(
            "{on}/background/Notification/NotificationText (TMP)"
        )),
        &n.to_string(),
    );
    let (next, fill, text) = to_next(bp.xp);
    look.text(
        b("TierBar/Content/NextTier/TierText (TMP)"),
        &next.to_string(),
    );
    look.show(b("TierBar/Content/NextTier"), true);
    look.text(b("TierBar/Content/BarLayout/Text (TMP)"), &text);
    look.fill(b("TierBar/Content/Filling"), fill);
}

/// `BPProgressionDisplay.UpdateXPProgressionBar`: the next tier, the fill and `xp/length` within the tier, or
/// "Complete" past the last (`_xpProgressionCompleteString`, inferred text).
fn to_next(xp: u32) -> (usize, f32, String) {
    let next = (0..TIERS).find(|&t| xp < tier_xp(t)).unwrap_or(TIERS - 1);
    let (from, len) = (tier_xp(next - 1), tier_xp(next) - tier_xp(next - 1));
    let v = xp.saturating_sub(from) as f32 / len as f32;
    let text = if v >= 1.0 {
        "Complete".to_owned()
    } else {
        format!("{}/{len}", xp - from)
    };
    (next, v.min(1.0), text)
}

/// The screen (`BattlePassScreenManager.SetGrid` → `TierItem.InitBar` + `BattlepassItemDisplay.Init`, then
/// `ScrollToTierItem`), the season's countdown and the XP to the next tier.
#[allow(clippy::too_many_arguments)]
fn screen(
    mut commands: Commands,
    mut pass: ResMut<Pass>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut look: Look,
    (ui, server, flow, time): (Res<Ui>, Res<AssetServer>, Res<Flow>, Res<Time>),
    (mut scrolls, sizes): (Query<&mut Scroll>, Query<&ComputedNode>),
) {
    let Some(tree) = screens.get("battle_pass").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    if pass.items.is_empty() {
        let Some(grid) = tree.get(GRID) else { return };
        let layout = ui.node("battle_pass", GRID).and_then(|n| n.layout.clone());
        look.show(tree.get(ITEM), false);
        // The grid's `ContentSizeFitter`: as wide as its items, so it scrolls.
        if let Ok(mut n) = look.nodes.get_mut(grid) {
            (n.right, n.width) = (Val::Auto, Val::Auto);
        }
        for i in 0..TIERS {
            let name = format!("battle_pass_tier{i}");
            if let Some(e) = ui.spawn_copy(
                &mut commands,
                &server,
                "battle_pass",
                ITEM,
                grid,
                layout.as_ref(),
                &name,
            ) {
                pass.items.push(e);
            }
        }
        return;
    }
    let open = flow.nav.current() == Screen::BattlePass;
    if open && !pass.open {
        pass.jump = true;
        // The background's `AspectRatioFitter` (envelope parent) is not converted: it covers the screen. The rewards'
        // mask does not show its graphic; the season's banner (`BPBanner`, remote art) and the progress background
        // (`BGProgressIndicator`) are left out.
        if let Some(mut n) = tree
            .get("MenuBackground")
            .and_then(|e| look.nodes.get_mut(e).ok())
        {
            (n.left, n.top, n.width, n.height) = (
                Val::ZERO,
                Val::ZERO,
                Val::Percent(100.0),
                Val::Percent(100.0),
            );
        }
        look.clear(tree.get("Content/RewardsMask"));
        look.show(tree.get("Content/SeasonalImgHolder"), false);
        look.show(tree.get("Content/RewardsMask/MovingBackground"), false);
    }
    pass.open = open;
    let Some(bp) = pass.me.clone().filter(|_| open) else {
        return;
    };
    let left = bp.ends as i64 - bp.now as i64 - (time.elapsed_secs_f64() - pass.at) as i64;
    look.text(tree.get(TIMER), &season_left(left));
    let (next, fill, text) = to_next(bp.xp);
    look.text(
        tree.get(&format!("{TO_NEXT}/NextTier/TierText (TMP)")),
        &next.to_string(),
    );
    look.text(
        tree.get(&format!(
            "{TO_NEXT}/XPProgressionSlider/XPProgressionText (TMP)"
        )),
        &text,
    );
    look.fill(
        tree.get(&format!("{TO_NEXT}/XPProgressionSlider/Background/Fill")),
        fill,
    );
    // The quests tab: inactive here (`ChallengesDependantVisibility`'s tabs).
    look.show(
        tree.get("Content/MenuOverlay/TabsTop/LolPassButton/Active"),
        true,
    );
    look.show(
        tree.get("Content/MenuOverlay/TabsTop/LolPassButton/Inactive"),
        false,
    );
    for (i, t) in bp.tiers.iter().enumerate() {
        let Some(item) = pass.items.get(i).and_then(|e| trees.get(*e).ok()) else {
            continue;
        };
        let at = |p: &str| item.get(p);
        // `TierItem.InitBar`: the bar from the last tier to this one, off for a free tier 0.
        let last = if i > 0 { bp.tiers[i - 1].xp } else { 0 };
        look.show(at("TierBar"), !(i == 0 && t.xp == 0));
        if t.xp > last {
            let v = bp.xp.saturating_sub(last) as f32 / (t.xp - last) as f32;
            look.fill(at("TierBar/Content/Filling"), v);
            look.fill(at("TierBar/Content/DecreaseEffect"), v);
        }
        let achieved = t.xp <= bp.xp;
        let final_tier = i + 1 == bp.tiers.len();
        look.show(at("TierNumber/AchivedUI/AcheivedBackground"), achieved);
        look.show(
            at("TierNumber/NotAchivedUI/NotAcheivedBackground"),
            !achieved,
        );
        look.show(at("TierNumber/FinalTierUI"), final_tier);
        for (p, on) in [
            (
                "TierNumber/AchivedUI/AchievedText (TMP)",
                achieved && !final_tier,
            ),
            (
                "TierNumber/NotAchivedUI/NotAchievedText (TMP)",
                !achieved && !final_tier,
            ),
        ] {
            look.text(at(p), &i.to_string());
            look.show(at(p), on);
        }
        // `BattlepassItemDisplay.Init` (free track): the reward, claimed / claimable / locked.
        let r = |p: &str| at(&format!("FreeItem/ItemHolder/{p}"));
        let reward = t.rewards.first();
        look.show(at("FreeItem"), reward.is_some());
        let Some(reward) = reward else { continue };
        look.sprite(
            r("Mask/DefaultImage"),
            server.load(format!("ui/sprites/{}.png", icon(reward))),
        );
        look.text(r("Details/Text (TMP)"), &reward.amount.to_string());
        look.show(r("Claimed"), t.claimed);
        look.show(r("ClaimButton"), t.claimable());
        // Masks that do not show their graphic (`m_ShowMaskGraphic` 0; the converter draws it) and the rarity
        // background (`BattlePassBackgroundSetter`, by product: none here): not drawn.
        for p in [
            "BackgroundMaskHolder",
            "Mask",
            "BackgroundMaskHolder/Background",
        ] {
            look.clear(r(p));
        }
        look.show(r("LockedPremiumBackground"), false);
        look.show(r("UnlockedPremiumBackground"), false);
    }
    // `ScrollToTierItem(GetTierItem(achieved - 1))`: that tier `_cellSizeScrollOffsetRatio` (1.5) cells from the
    // left edge; the original slides there, this jumps (shortcut: no slide).
    let width = pass
        .items
        .first()
        .and_then(|e| sizes.get(*e).ok())
        .map_or(0.0, |n| n.size().x * n.inverse_scale_factor());
    let laid = tree
        .get(GRID)
        .and_then(|e| sizes.get(e).ok())
        .is_some_and(|n| n.size().x * n.inverse_scale_factor() >= width * TIERS as f32);
    if pass.jump && width > 0.0 && laid {
        pass.jump = false;
        let reached = bp.tier() as f32;
        if let Some(mut s) = tree
            .get("Content/RewardsMask")
            .and_then(|e| scrolls.get_mut(e).ok())
        {
            s.scroll_x(width * (reached - 1.5).max(0.0));
        }
    }
}

pub struct BattlePassPlugin;

impl Plugin for BattlePassPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pass>().add_systems(
            Update,
            (fetch, clicks, lobby, screen)
                .chain()
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>)
                .run_if(resource_exists::<Ui>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewards_in_words_and_the_bar_to_the_next_tier() {
        assert_eq!(
            describe(&Reward::new(RewardType::LOLCoins, 150)),
            "150 LOL coins"
        );
        assert_eq!(describe(&Reward::new(RewardType::Spin, 1)), "1 spin");
        assert_eq!(
            describe(&Reward::shards("lol.1v1.champions.quick", 25)),
            "25 Quick shards"
        );
        // 2500 XP: tier 2 reached, 500 of the 1000 to tier 3.
        assert_eq!(to_next(2500), (3, 0.5, "500/1000".into()));
        assert_eq!(to_next(0), (1, 0.0, "0/1000".into()));
        // At the end: complete.
        assert_eq!(to_next(30_000), (30, 1.0, "Complete".into()));
        assert_eq!(season_left(2 * 86_400 + 5 * 3600 + 9), "2d 5h");
        assert_eq!(season_left(3600 + 62), "1:1:2");
    }
}
