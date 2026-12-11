//! The event screen (`SpecialEventScreen` #1184, `ProgressionEventScreen`; `docs/port/backend.md` §12): the week's
//! progression event from our backend (`GET /me/events`): its tiers with their rewards, the player's XP on the bars,
//! claims sent to the server (which alone decides what is reached), the info tooltip with the ways to earn XP, the
//! countdown, and the lobby's button (`ProgressionEventButton` #95510: time left, a badge while a tier waits).
//! Signed in only, as the original's (`GetEventModel` needs a login, `FirebaseManager.UserExists` for XP).
//!
//! The event's art was downloaded from the live servers (`XPSprite`, `EventScreen.Logo`, `BannerImage`,
//! `BackgroundImage`, `LobbyButton`, each tier's `ImageModel`; `RemoteImagesCacher`). Drawn instead: the scene's own
//! background and lobby icon, the event's name where the logo was, the coin and token sprites of
//! `ProgressionEventItemDisplay` for the rewards; the XP icon is left out.
use bevy::prelude::*;
use rusty1v1_protocol::api::events::{Event, EventClaim};
use rusty1v1_protocol::api::wallet::RewardType;

use crate::account::{Account, Pending};
use crate::leaderboards::Paint;
use crate::menu::{Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Tree};

const CONTENT: &str = "SafeContent/ContentCenterer/Content";
const ITEMS: &str = "SafeContent/ContentCenterer/Content/ItemsScroll/Viewport/Content";
const LAST: &str = "SafeContent/ContentCenterer/Content/EventTierItemMilestone";
const TOOLTIP: &str = "SafeContent/Title/InfoButtonLayout/EventInfoTooltip";
pub const LOBBY_HOLDER: &str = "RightSidePanel/LayoutHolder/ProgressionEventsHolder";
const LOBBY_BUTTON: &str =
    "RightSidePanel/LayoutHolder/ProgressionEventsHolder/ProgressionEventButton";
/// `ProgressionEventLobbyButton._eventEndedText`.
const ENDED: &str = "Ended";

#[derive(Resource, Default)]
pub struct EventView {
    event: Option<Event>,
    /// When `event` came (`Time::elapsed_secs_f64`), for the countdowns.
    at: f64,
    pending: Option<Pending>,
    seen: Option<(Phase, Screen)>,
    info: bool,
    dirty: bool,
}

/// `ProgressionEventScreen._itemsDisplay`: `EventTierItem1`, `EventTierItem2`, `EventTierItem1 (1)`, ...
pub fn item(i: usize) -> String {
    let (pair, n) = (i / 2, i % 2 + 1);
    if pair == 0 {
        format!("EventTierItem{n}")
    } else {
        format!("EventTierItem{n} ({pair})")
    }
}

/// `TimeSpan.ToString("d'd 'h'h 'm'm'")` (`TimerTextUpdater._timePattern` of the screen and the lobby button).
pub fn span(secs: i64) -> String {
    let s = secs.max(0);
    format!("{}d {}h {}m", s / 86_400, s / 3600 % 24, s / 60 % 60)
}

/// `ProgressionEventsTierItem.InitProgressBar`: the fill of tier `i`'s bar at `xp` (from the previous tier's XP).
pub fn bar(e: &Event, i: usize, xp: u32) -> (f32, bool) {
    let from = if i == 0 { 0 } else { e.tiers[i - 1].xp };
    let to = e.tiers[i].xp;
    let f = ((xp as f32 - from as f32) / (to - from).max(1) as f32).clamp(0.0, 1.0);
    (f, xp >= from && xp <= to)
}

/// The tier a click on its claim button asks for, if the server's state says it is claimable.
fn claim_of(e: &Event, path: &str) -> Option<EventClaim> {
    (0..e.tiers.len())
        .find(|&i| path.starts_with(&format!("{ITEMS}/{}/Item/ItemHolder/ClaimButton", item(i))))
        .filter(|&i| e.claimable(i))
        .map(|tier| EventClaim {
            occurrence: e.occurrence.clone(),
            tier,
        })
}

fn fetch(
    mut view: ResMut<EventView>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
    time: Res<Time>,
    mut purse: ResMut<crate::wallet::Purse>,
) {
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        match answer {
            Ok((200, body)) => match serde_json::from_str::<Event>(&body) {
                Ok(e) => {
                    // A claim paid into the wallet: fetch it again.
                    if view
                        .event
                        .as_ref()
                        .is_some_and(|o| o.claimed.len() < e.claimed.len())
                    {
                        purse.refresh();
                    }
                    view.event = Some(e);
                    view.at = time.elapsed_secs_f64();
                    view.dirty = true;
                }
                Err(e) => warn!("event: {e}"),
            },
            Ok((status, body)) => warn!("event: {status} {body}"),
            Err(e) => warn!("event: {e}"),
        }
    }
    if !account.signed_in() {
        if view.event.take().is_some() {
            view.dirty = true;
        }
        return;
    }
    // Whenever the menus move (back from a match, opening the screen), and when the week turns over.
    let key = (flow.phase, flow.nav.current());
    let over = view
        .event
        .as_ref()
        .is_some_and(|e| left(e, view.at, time.elapsed_secs_f64()) <= 0);
    if view.seen != Some(key) || over {
        view.seen = Some(key);
        view.dirty = true;
        if flow.phase == Phase::Menu && view.pending.is_none() {
            view.pending = account.request(&profile, "GET", "/me/events", None);
        }
    }
}

/// Seconds to the event's end.
fn left(e: &Event, at: f64, now: f64) -> i64 {
    e.end as i64 - e.now as i64 - (now - at) as i64
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut view: ResMut<EventView>,
    mut flow: ResMut<Flow>,
    account: Res<Account>,
    profile: Res<Profile>,
) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            ("lobby", "ProgressionEventButton") if view.event.is_some() => {
                // `ProgressionEventLobbyButton.OnClick` → `ShowProgressionEventScreen`.
                flow.go(Screen::ProgressionEvent);
            }
            ("event", "PlayButton") => {
                // `OnPlayButtonPressed`.
                flow.go(Screen::ChooseMode);
            }
            ("event", "InfoButton" | "PressArea") => {
                view.info = c.name() == "InfoButton" && !view.info;
                view.dirty = true;
            }
            ("event", _) => {
                let claim = view.event.as_ref().and_then(|e| claim_of(e, &c.path));
                if let (None, Some(claim)) = (&view.pending, claim) {
                    let body = serde_json::to_string(&claim).ok();
                    view.pending = account.request(&profile, "POST", "/me/events/claim", body);
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut view: ResMut<EventView>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut p: Paint,
    server: Res<AssetServer>,
    time: Res<Time>,
    social: Res<crate::social::Social>,
) {
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    let (Some(lobby), Some(t)) = (tree("lobby"), tree("event")) else {
        return;
    };
    // The countdowns, every frame (`TimerTextUpdater`).
    if let Some(e) = &view.event {
        let secs = left(e, view.at, time.elapsed_secs_f64());
        let lobby_text = if secs > 0 { span(secs) } else { ENDED.into() };
        p.text(
            lobby.get(&format!(
                "{LOBBY_BUTTON}/Holder/TimerRibbon/TimerText (TMP)"
            )),
            &lobby_text,
        );
        if flow.nav.current() == Screen::ProgressionEvent {
            let text = if secs > 0 {
                span(secs)
            } else {
                "Times Up!".into()
            };
            p.text(t.get("SafeContent/SeasonalImgHolder/Timer/Timer"), &text);
        }
    }
    if !std::mem::take(&mut view.dirty) && !social.is_changed() {
        return;
    }
    // The lobby button (`ProgressionEventLobbyButtonsHandler`: one per session event; the second stays off).
    let on = view.event.is_some();
    p.show(lobby.get(LOBBY_HOLDER), on);
    p.show(lobby.get(LOBBY_BUTTON), on);
    p.show(
        lobby.get(&format!("{LOBBY_HOLDER}/ProgressionEventButton (1)")),
        false,
    );
    p.cover(tree("event_background").and_then(|b| b.get("MenuBackground")));
    let Some(e) = view.event.clone() else { return };
    let n = e.claimable_count();
    p.show(
        lobby.get(&format!("{LOBBY_BUTTON}/Holder/Notification")),
        n > 0,
    );
    // The downloaded logo and banner: the event's name instead (the scene's `Title`, off), no banner art.
    p.show(t.get("SafeContent/SeasonalImgHolder/Image"), false);
    p.tint(t.get("SafeContent/SeasonalImgHolder"), Color::NONE);
    p.show(t.get("SafeContent/Title/Title"), true);
    p.text(t.get("SafeContent/Title/Title"), &e.name);
    p.text(t.get("SafeContent/Title/infoText"), &e.info);
    // Nothing is sold (`EventScreenData.show_monetization_button` off).
    p.show(
        t.get(&format!("{CONTENT}/ProgressionEventMonetizationButton")),
        false,
    );
    let coins = server.load("ui/sprites/coins-2.png");
    let tokens = server.load("ui/sprites/lol-token-pack-1.png");
    // `ProgressionEventItemDisplay.Init` (`displayCurrencyName` off): the amount and the currency's sprite.
    let reward = |p: &mut Paint, cmd: &mut Commands, base: &str, tier: usize| {
        let r = e.tiers[tier].rewards.first();
        let display = format!("{base}/RewardHolder/ItemReward");
        // `ProgressionEventItemDisplayVariations.Reset`: the skin and pickaxe displays off (with their masks, whose
        // graphic Unity does not draw, `m_ShowMaskGraphic` 0).
        p.show(t.get(&format!("{base}/RewardHolder/SkinHolder")), false);
        p.show(t.get(&format!("{base}/RewardHolder/PickaxeHolder")), false);
        let sprite = match r.map(|r| r.kind) {
            Some(RewardType::LOLCoins) => Some(coins.clone()),
            Some(RewardType::LOLTokens) => Some(tokens.clone()),
            _ => None,
        };
        p.show(t.get(&display), sprite.is_some());
        // The last tier's display has no sprite in the scene (a plain colour): the sprite goes in an `ImageNode`.
        if let (Some(s), Some(d)) = (sprite, t.get(&display)) {
            cmd.entity(d)
                .insert((ImageNode::new(s), BackgroundColor(Color::NONE)));
        }
        let amount = r.map_or(String::new(), |r| r.amount.to_string());
        p.text(t.get(&format!("{base}/Text (TMP)")), &amount);
    };
    // `DisplayRewards`: one item per tier, as many as the scene has.
    for i in 0..10 {
        let base = format!("{ITEMS}/{}", item(i));
        p.show(t.get(&base), i < e.tiers.len());
        if i >= e.tiers.len() {
            continue;
        }
        let holder = format!("{base}/Item/ItemHolder");
        reward(&mut p, &mut commands, &holder, i);
        p.show(t.get(&format!("{holder}/ClaimButton")), e.claimable(i));
        p.show(t.get(&format!("{holder}/Claimed")), e.claimed.contains(&i));
        p.show(
            t.get(&format!("{holder}/ClaimedFX")),
            e.claimed.contains(&i),
        );
        p.text(
            t.get(&format!("{base}/AmountHolder/AmountText (TMP)")),
            &e.tiers[i].xp.to_string(),
        );
        p.show(t.get(&format!("{base}/AmountHolder/EventCurrency")), false);
        let (fill, here) = bar(&e, i, e.xp);
        p.fill(
            t.get(&format!("{base}/Bar/Content/Background/Filling")),
            fill,
        );
        // The XP tooltip over the bar being filled (`InitXpToolTip`), at the fill's end.
        let tip = format!("{base}/EventTooltip");
        p.show(t.get(&tip), here);
        if let Some(mut n) = t.get(&tip).and_then(|e| p.nodes.get_mut(e).ok()) {
            n.left = Val::Percent(fill * 100.0);
        }
        p.text(
            t.get(&format!("{tip}/Holder/bg/AmountText (TMP)")),
            &e.xp.to_string(),
        );
        p.show(t.get(&format!("{tip}/Holder/bg/Icon")), false);
    }
    // `DisplayLastRewardButton`: the last tier's XP and reward.
    if let Some(last) = e.tiers.len().checked_sub(1) {
        p.text(
            t.get(&format!("{LAST}/Holder/ItemHolder/LastTierXPText")),
            &e.tiers[last].xp.to_string(),
        );
        p.show(t.get(&format!("{LAST}/Holder/ItemHolder/XPSprite")), false);
        reward(
            &mut p,
            &mut commands,
            &format!("{LAST}/Holder/ItemHolder"),
            last,
        );
    }
    // The info tooltip (`ProgressionEventsInfoToolTip.Init` per action with a challenge text).
    p.show(t.get(TOOLTIP), view.info);
    p.text(
        t.get(&format!("{TOOLTIP}/Holder/TitleText (TMP)")),
        &e.header,
    );
    for i in 0..8 {
        let row = if i == 0 {
            format!("{TOOLTIP}/Holder/bg/EventRowRow1")
        } else {
            format!("{TOOLTIP}/Holder/bg/EventRowRow1 ({i})")
        };
        let a = e.actions.get(i).filter(|a| !a.text.is_empty());
        p.show(t.get(&row), a.is_some());
        let Some(a) = a else { continue };
        p.text(t.get(&format!("{row}/Text (TMP)")), &a.text);
        p.text(
            t.get(&format!("{row}/CurrencyAmountHolder/Text (TMP)")),
            &format!("+{}", a.xp),
        );
        p.show(
            t.get(&format!("{row}/CurrencyAmountHolder/eventTriggerIcon")),
            false,
        );
        p.show(t.get(&format!("{row}/CurrencyAmountHolder/Icon")), false);
    }
}

pub struct EventsPlugin;

impl Plugin for EventsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(EventView {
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
    use rusty1v1_protocol::api::events::current;

    #[test]
    fn bars_and_timers_like_the_original() {
        let mut e = current(0);
        // Tiers at 50 and 125: at 80 XP the first bar is full, the second (50 → 125) holds 30/75 = 0.4 and the tooltip.
        assert_eq!(bar(&e, 0, 80), (1.0, false));
        assert_eq!(bar(&e, 1, 80), (0.4, true));
        assert_eq!(bar(&e, 2, 80), (0.0, false));
        assert_eq!(span(6 * 86_400 + 3 * 3600 + 12 * 60 + 59), "6d 3h 12m");
        assert_eq!(span(-1), "0d 0h 0m");
        assert_eq!(item(0), "EventTierItem1");
        assert_eq!(item(3), "EventTierItem2 (1)");
        assert_eq!(item(9), "EventTierItem2 (4)");
        e.xp = 60;
        let click = |e: &Event, i| {
            claim_of(
                e,
                &format!(
                    "{ITEMS}/{}/Item/ItemHolder/ClaimButton/ClaimButton",
                    item(i)
                ),
            )
        };
        assert_eq!(click(&e, 0).map(|c| c.tier), Some(0));
        assert_eq!(click(&e, 1), None, "not reached");
        e.claimed = vec![0];
        assert_eq!(click(&e, 0), None, "claimed");
    }
}
