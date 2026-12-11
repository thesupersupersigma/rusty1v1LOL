//! The signed-in player's wallet on the client (Task 17, `docs/port/backend.md` §10): `GET /me/wallet` (LOL coins,
//! tokens, each champion's shards and level, spins), fetched once signed in and again back from a match (what the
//! game server wrote), and [`Purse::send`] for the requests that change it (a champion upgrade, a feature's claim),
//! whose answer is the new wallet. Offline (or not signed in) it is `None`: champions show level 0, the default.
use bevy::prelude::*;
use rusty1v1_protocol::api::wallet::Wallet;

use crate::account::{Account, Pending};
use crate::menu::{Flow, Phase};
use crate::profile::Profile;
use crate::ui::Ui;

#[derive(Resource, Default)]
pub struct Purse {
    /// As the server last said (`None`: offline, not signed in, or not fetched yet).
    pub me: Option<Wallet>,
    /// The last request's error (`{"error": ...}` of a `409`, or the transport's), for a screen to show.
    pub error: Option<String>,
    pending: Option<Pending>,
    asked: bool,
    last_phase: Option<Phase>,
    /// The account the wallet is of: another one (a recovery code) fetches again.
    account: Option<u64>,
}

// The champion screens and the battle pass, spins and events use these (Task 17 Part B); the master drops the allow.
#[allow(dead_code)]
impl Purse {
    /// The level the account plays `champion` at (`UserChampions.GetChampionLevel`: 0 when unknown).
    pub fn level(&self, champion: &str) -> u8 {
        self.me.as_ref().map_or(0, |w| w.level(champion))
    }

    /// Sends a request whose `200` answer is the whole new wallet (`POST /me/champions/upgrade`, ...). `false`: not
    /// signed in or one is already on its way.
    pub fn send(
        &mut self,
        account: &Account,
        profile: &Profile,
        method: &'static str,
        path: &str,
        body: String,
    ) -> bool {
        if self.pending.is_some() || !account.signed_in() {
            return false;
        }
        self.error = None;
        self.pending = account.request(profile, method, path, Some(body));
        self.pending.is_some()
    }

    /// A request is on its way.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Fetch again (a feature's claim that paid into it through another endpoint).
    pub fn refresh(&mut self) {
        self.asked = false;
    }
}

/// Asks the server once signed in, and again back from a match; takes the answers of [`Purse::send`].
fn fetch(mut p: ResMut<Purse>, account: Res<Account>, profile: Res<Profile>, flow: Res<Flow>) {
    if p.last_phase == Some(Phase::Match) && flow.phase == Phase::Menu {
        p.asked = false;
    }
    p.last_phase = Some(flow.phase);
    let id = account.me.as_ref().map(|m| m.id);
    if p.account != id {
        // Signed in as someone else without passing through signed-out (`Account::recover`): not their wallet.
        (p.account, p.me, p.asked, p.pending) = (id, None, false, None);
    }
    if let Some(answer) = p.pending.as_ref().and_then(Pending::take) {
        p.pending = None;
        match answer {
            Ok((200, body)) => p.me = serde_json::from_str(&body).ok().or(p.me.take()),
            Ok((_, body)) => {
                p.error = Some(
                    serde_json::from_str::<rusty1v1_protocol::api::ApiError>(&body)
                        .map_or(body, |e| e.error),
                )
            }
            Err(e) => p.error = Some(e),
        }
    }
    if !account.signed_in() {
        p.me = None;
    } else if !p.asked && p.pending.is_none() {
        p.asked = true;
        p.pending = account.request(&profile, "GET", "/me/wallet", None);
    }
}

pub struct WalletPlugin;

impl Plugin for WalletPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Purse>().add_systems(
            Update,
            fetch
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Ui>),
        );
    }
}
