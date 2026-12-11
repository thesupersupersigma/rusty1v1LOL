//! Daily spins on the client (Task 17 B2, `docs/port/backend.md` §11): the lobby's free prizes button
//! (`FreePrizesButtonHolder` #65953, `MainMenuFreeItemButton`), shown while the signed-in player has a spin
//! (`ShouldShowButton`: logged in and `_hasAnySpinsLeft`); a click spins (`POST /me/spins/spin`), the server picks
//! the slice and pays it, the toast says what it was. The original's spin screen (`DailySpinDisplayPopup`, a popup
//! prefab, and the roulette `RouletteSpinHandler` plays in the store's results screens) is not in the lobby scene's
//! tree: not converted. Offline the button stays hidden.
use bevy::prelude::*;
use rusty1v1_protocol::api::spins::{SpinResult, Spins};

use crate::account::{Account, Pending};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::social::Social;
use crate::ui::{Clicked, Label, Tree};
use crate::wallet::Purse;

const ROW: &str = "LeftLayoutHolder/LeftSidePanel/HorizontalLayout";
const HOLDER: &str = "LeftLayoutHolder/LeftSidePanel/HorizontalLayout/FreePrizesButtonHolder";

#[derive(Resource, Default)]
pub struct SpinsView {
    pub me: Option<Spins>,
    pending: Option<Pending>,
    spinning: bool,
    seen: Option<Phase>,
    /// When the free spin comes back (`Time::elapsed_secs_f64`), to ask again then (`OnTimerFinished`).
    refresh_at: Option<f64>,
}

fn fetch(
    mut view: ResMut<SpinsView>,
    mut purse: ResMut<Purse>,
    mut social: ResMut<Social>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        let spun = std::mem::take(&mut view.spinning);
        let state = match answer {
            Ok((200, body)) if spun => serde_json::from_str::<SpinResult>(&body)
                .map(|r| {
                    social.toast(format!(
                        "You won {}!",
                        crate::battle_pass::describe(&r.reward)
                    ));
                    purse.refresh();
                    r.spins
                })
                .ok(),
            Ok((200, body)) => serde_json::from_str::<Spins>(&body).ok(),
            other => {
                warn!("spins: {other:?}");
                None
            }
        };
        if let Some(s) = state {
            view.refresh_at = s
                .next_free
                .map(|t| now + t.saturating_sub(s.now) as f64 + 1.0);
            view.me = Some(s);
        }
    }
    if !account.signed_in() {
        (view.me, view.seen) = (None, None);
        return;
    }
    // The free spin's time came (`OnTimerFinished`), or the wallet's spins changed (a battle pass tier paid one).
    let due = view.refresh_at.is_some_and(|t| now >= t)
        || purse
            .me
            .as_ref()
            .zip(view.me.as_ref())
            .is_some_and(|(w, s)| w.spins != s.earned && !purse.busy());
    if (view.seen != Some(flow.phase) || due) && view.pending.is_none() && flow.phase == Phase::Menu
    {
        view.seen = Some(flow.phase);
        view.refresh_at = None;
        view.pending = account.request(&profile, "GET", "/me/spins", None);
    }
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut view: ResMut<SpinsView>,
    account: Res<Account>,
    profile: Res<Profile>,
) {
    for c in clicked.read() {
        let can = view.me.as_ref().is_some_and(|s| s.available() > 0);
        if c.screen == "lobby" && c.name() == "Button_FreePrizes" && can && view.pending.is_none() {
            view.pending = account.request(&profile, "POST", "/me/spins/spin", Some("{}".into()));
            view.spinning = view.pending.is_some();
        }
    }
}

/// The button (`MainMenuFreeItemButton`): only the free prizes button of its row; the RV badge and video icon
/// off (no ads), the "Free" label on. Runs after the menu, which hides the row whenever it redraws.
#[allow(clippy::too_many_arguments)]
fn lobby(
    view: Res<SpinsView>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let n = view.me.as_ref().map_or(0, Spins::available);
    set_display(&mut nodes, lobby.get(ROW), n > 0);
    if n == 0 {
        return;
    }
    let at = |p: &str| lobby.get(&format!("{HOLDER}/Button_FreePrizes/{p}"));
    set_display(
        &mut nodes,
        lobby.get(&format!("{ROW}/PsfPoButtonHolder (1)")),
        false,
    );
    set_display(&mut nodes, lobby.get(HOLDER), true);
    set_display(&mut nodes, at("Spin/Image_VideoIcon"), false);
    set_display(&mut nodes, at("Notifications"), true);
    set_display(&mut nodes, at("Notifications/NotificationVideo"), false);
    set_display(&mut nodes, at("Notifications/ItemStatusNotification"), true);
    // The label counts the spins when there is more than one (inferred: the original showed "Free").
    let label = if n > 1 {
        format!("x{n}")
    } else {
        "Free".into()
    };
    set_text(
        &mut texts,
        &labels,
        at("Notifications/ItemStatusNotification/NotificationText (TMP)"),
        &label,
    );
}

pub struct SpinsPlugin;

impl Plugin for SpinsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpinsView>().add_systems(
            Update,
            (fetch, clicks, lobby)
                .chain()
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}
