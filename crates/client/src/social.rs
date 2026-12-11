//! Friends and party (Task 14 Part C.3, `docs/port/backend.md` §9.3, `docs/port/ui.md` §3), signed in only: the
//! original's Friends screen (`FriendsScreen`, `FriendDisplayItem`), Party Up screen, the lobby's party parts
//! (`UiManager.UpdatePartyState`: the party code, Leave, the members' names, Play for the leader only), the party
//! member menu (`PlayerPressedUiManager`: Add as Friend, KICK), the friends button and tooltip, and the
//! notifications: the toast (`UiManager.ShowToast`), the party invite popup (`FriendsManager.OnPartyInviteReceived`)
//! and the party error popup (`PartyPopup`). Everything comes from one poll of `GET /api/v1/social` every
//! [`POLL`] seconds (also the player's presence); a party member queues when the leader's Play shows in the poll.
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::RelativeCursorPosition;
use rusty1v1_protocol::api::social::{self as api, Friend, Invite, Status};

use crate::account::{Account, Pending};
use crate::boot::{Game, JoinFailed, MatchSetup};
use crate::menu::{set_display, set_shown, set_text, Flow, MenuSet, Phase, Screens};
use crate::profile::Profile;
use crate::sim::Joining;
use crate::ui::nav::Screen;
use crate::ui::{srgba, Canvas, Clickable, Clicked, Disabled, Label, TextField, Tree, Ui};

/// Seconds between polls (`docs/port/backend.md` §8: every 2-3 s).
pub const POLL: f32 = 2.0;
/// `UiManager._defaultToastDuration`.
const TOAST_SECONDS: f32 = 2.0;
/// `PartyNameContainers`' name tags (`NameContainer1`..`8`). shortcut: a party of more than 8 shows no names past
/// the 8th (the original's 16 characters each carried their own), add copies when parties that big are seen.
pub const NAME_TAGS: usize = 8;
/// `OnlineFriendsTooltip._cycleSeconds` in the scene.
const CYCLE_SECONDS: f32 = 7.0;
/// `GameProperties._onlineStatusColor`, `_offlineStatusColor`, `_unknownStatusColor`.
const ONLINE: [f32; 4] = [0.0, 0.811_764_7, 0.074_509_81, 1.0];
const OFFLINE: [f32; 4] = [0.674_509_8, 0.388_235_3, 0.349_019_62, 1.0];
const UNKNOWN: [f32; 4] = [0.528_301_9, 0.528_301_9, 0.528_301_9, 1.0];

const ROW: &str = "friend_row";
const CONTENTS: &str = "Content/ScrollRect/Contents";
/// The lobby's party panel (`UiManager._joinedPartyObject`) and Party Up button (`_joinPartyButton`).
const IN_PARTY: &str = "RightSidePanel/LayoutHolder/InPartyPanel";
const PARTY_UP: &str = "PartyUpButton";
const TOOLTIP: &str = "PartyUpButton/Content/Connected/Notifications/OnlineFriendsTooltip";
const PLAY: &str = "BottomPanel/PlayButtonParent/PlayButton";
const MODE_BUTTON: &str = "BottomPanel/ChangeModeButtonChapter2";
/// Screens of their own over the menu (not in `menu::MENU_SCREENS`).
const OVERLAYS: &[&str] = &[
    "party_names",
    "party_member",
    "confirmation",
    "party_popup",
    "toast",
];

/// `FriendEntryType`: the Friends screen's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Friends,
    Recent,
    Invites,
}

/// What the confirmation popup asks.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// "Party Invite": the inviter's name, Accept / Reject.
    Invite(Invite),
    /// "Warning!": remove this friend? Yes / No.
    Remove(Friend),
}

/// What to do with a request's answer.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    Nothing,
    /// A toast once it worked.
    Toast(String),
    /// Joined or made a party: back to the lobby (`PartyRoomConnector.OnJoinedRoom` → `SwitchToMainScreen`).
    Lobby,
    /// Errors go to the party popup (`PartyPopup`), not a toast.
    Join,
    /// The leader's Play went through: queue for the mode.
    Play(String),
}

#[derive(Resource, Default)]
pub struct Social {
    /// The last poll's answer (`None`: not signed in, or not polled yet).
    pub state: Option<api::Social>,
    poll: Option<Pending>,
    wait: f32,
    requests: Vec<(Pending, Then)>,
    tab: Tab,
    /// The party queue already acted on: (party code, seq).
    queue_seen: Option<(String, u64)>,
    /// This client queued because of the party's queue (a member follows the leader's Cancel).
    queued_by_party: bool,
    /// The mode last sent as the party's (leader).
    mode_sent: Option<String>,
    toast: Option<(String, f32)>,
    ask: Option<Ask>,
    /// The party popup's message.
    popup: Option<String>,
    /// The party member whose menu is open.
    member: Option<u64>,
    /// The friend whose row's options menu is open.
    options: Option<u64>,
    /// The Friends screen's rows: (tree name, friend id, entity) and what they were made from.
    rows: Vec<(String, u64, Entity)>,
    rows_key: Option<(Tab, Vec<(u64, String)>)>,
    cycle: f32,
    clickable_names: bool,
}

impl Social {
    pub fn in_party(&self) -> bool {
        self.party().is_some()
    }

    fn party(&self) -> Option<&api::Party> {
        self.state.as_ref()?.party.as_ref()
    }

    /// The party's members, me first (`PartyRoomConnector.UpdatePartyMembersUI`); none outside a party.
    pub fn members(&self, me: Option<u64>) -> Vec<api::Player> {
        self.party().map(|p| order(p, me)).unwrap_or_default()
    }

    fn leads(&self, me: Option<u64>) -> bool {
        self.party().is_some_and(|p| Some(p.leader) == me)
    }

    /// Shows `s` in the menu's toast (`UiManager._toastMessage`) for a while.
    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), TOAST_SECONDS));
    }

    fn send(
        &mut self,
        account: &Account,
        profile: &Profile,
        path: &str,
        body: serde_json::Value,
        then: Then,
    ) {
        if let Some(p) = account.request(profile, "POST", path, Some(body.to_string())) {
            self.requests.push((p, then));
        }
    }
}

/// "{0}" of the original's tables (`Friends`, `Party up`), else its default string.
fn tr(ui: &Ui, table: &str, key: u64, default: &str) -> String {
    ui.texts.entry(table, key).unwrap_or(default).to_owned()
}

/// `FriendDisplayItem.FormatTimeSpan`: the largest whole unit.
pub fn ago(secs: u64) -> String {
    match secs {
        s if s >= 86_400 => format!("{}d", s / 86_400),
        s if s >= 3_600 => format!("{}h", s / 3_600),
        s if s >= 60 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// The rows a tab lists (`FriendsScreen.InitList`): friends (online first, the server sorts), recent players (not
/// kept: left out) or the friend requests.
fn entries(s: &api::Social, tab: Tab) -> Vec<Friend> {
    match tab {
        Tab::Friends => s.friends.clone(),
        Tab::Recent => Vec::new(),
        Tab::Invites => s
            .requests
            .iter()
            .map(|p| Friend {
                id: p.id,
                name: p.name.clone(),
                status: Status::Offline,
                last_online: None,
            })
            .collect(),
    }
}

/// Polls `/social` and reads the answers of the requests sent.
#[allow(clippy::too_many_arguments)]
fn poll(
    mut commands: Commands,
    mut social: ResMut<Social>,
    account: Res<Account>,
    profile: Res<Profile>,
    time: Res<Time>,
    mut flow: ResMut<Flow>,
    (game, setup, ui, purse): (
        Res<Game>,
        Res<MatchSetup>,
        Res<Ui>,
        Res<crate::wallet::Purse>,
    ),
) {
    if !account.signed_in() {
        if social.state.is_some() {
            *social = Social::default();
        }
        return;
    }
    let social = &mut *social;
    if let Some(p) = &social.poll {
        if let Some(answer) = p.take() {
            social.poll = None;
            if let Ok((200, body)) = answer {
                if let Ok(s) = serde_json::from_str::<api::Social>(&body) {
                    // `FriendsManager.OnPartyInviteDeclined`.
                    if !s.declined.is_empty() {
                        let t = tr(
                            &ui,
                            "Friends",
                            5_110_478_344_974_336,
                            "Invite has been declined",
                        );
                        social.toast(t);
                    }
                    social.state = Some(s);
                }
            }
        }
    }
    social.wait -= time.delta_secs();
    if social.poll.is_none() && social.wait <= 0.0 {
        social.wait = POLL;
        let playing = if flow.phase == Phase::Match {
            format!("?playing={}", flow.mode)
        } else {
            String::new()
        };
        social.poll = account.request(&profile, "GET", &format!("/social{playing}"), None);
    }
    let mut done = Vec::new();
    for (i, (p, _)) in social.requests.iter().enumerate() {
        if let Some(a) = p.take() {
            done.push((i, a));
        }
    }
    for (i, answer) in done.into_iter().rev() {
        let (_, then) = social.requests.remove(i);
        match answer {
            Ok((200, body)) => {
                if let Ok(s) = serde_json::from_str::<api::Social>(&body) {
                    social.state = Some(s);
                }
                match then {
                    Then::Toast(t) => social.toast(t),
                    Then::Lobby | Then::Join => {
                        flow.go(Screen::Lobby);
                    }
                    Then::Play(mode) => {
                        let party = social.party().cloned();
                        if let (Some(m), Some(p)) = (game.data.modes.mode(&mode), party) {
                            if let Some(q) = &p.queue {
                                social.queue_seen = Some((p.code.clone(), q.seq));
                            }
                            if flow.phase == Phase::Menu {
                                crate::menu::play(
                                    &mut commands,
                                    &mut flow,
                                    &game,
                                    &setup,
                                    &profile,
                                    m,
                                    &purse,
                                );
                            }
                        }
                    }
                    Then::Nothing => {}
                }
            }
            Ok((_, body)) => {
                let why = serde_json::from_str::<rusty1v1_protocol::api::ApiError>(&body)
                    .map(|e| e.error)
                    .unwrap_or(body);
                match then {
                    Then::Join => social.popup = Some(why),
                    // `PartyRoomConnector.HandlePartyPlayButton`: under the Play button.
                    Then::Play(_) => commands.insert_resource(JoinFailed(why)),
                    _ => social.toast(why),
                }
            }
            Err(e) => social.toast(e),
        }
    }
}

/// What the party asks of this client: a member takes the leader's mode and queues when the leader's Play shows
/// (`PartyStartGameMultiplayer` on every member), and leaves the queue when the leader cancels; the leader's mode
/// goes up (`OnGameModeChanged`); invites while not in the menu are declined (`OnPartyInviteReceived`).
#[allow(clippy::too_many_arguments)]
fn follow(
    mut commands: Commands,
    mut social: ResMut<Social>,
    account: Res<Account>,
    mut profile: ResMut<Profile>,
    mut flow: ResMut<Flow>,
    (game, setup, purse): (Res<Game>, Res<MatchSetup>, Res<crate::wallet::Purse>),
    joining: Option<ResMut<Joining>>,
) {
    let Some(state) = social.state.clone() else {
        return;
    };
    let me = account.me.as_ref().map(|m| m.id);
    // Invites: the popup in the menu, declined anywhere else.
    if let Some(inv) = state.invites.first() {
        if flow.phase == Phase::Menu && flow.nav.current() != Screen::EnterName {
            if social.ask.is_none() {
                social.ask = Some(Ask::Invite(inv.clone()));
            }
        } else {
            for i in &state.invites {
                let body = serde_json::json!({"code": i.code});
                social.send(&account, &profile, "/party/decline", body, Then::Nothing);
            }
            if let Some(s) = social.state.as_mut() {
                s.invites.clear();
            }
        }
    }
    let Some(party) = state.party else {
        social.queue_seen = None;
        return;
    };
    let leader = Some(party.leader) == me;
    if leader {
        if social.mode_sent.as_deref() != Some(profile.mode.as_str()) && party.mode != profile.mode
        {
            social.mode_sent = Some(profile.mode.clone());
            let body = serde_json::json!({"mode": profile.mode});
            social.send(&account, &profile, "/party/mode", body, Then::Nothing);
        }
    } else if !party.mode.is_empty() && profile.mode != party.mode {
        // `UpdatePartyGameMode`: the leader's mode is the member's (and its `LastUsedModeV2`).
        profile.mode.clone_from(&party.mode);
    }
    let seq = party.queue.as_ref().map(|q| (party.code.clone(), q.seq));
    // A party seen for the first time: its queue, if any, is not a new one.
    if social.queue_seen.as_ref().map(|s| &s.0) != Some(&party.code) {
        social.queue_seen = Some(seq.clone().unwrap_or((party.code.clone(), 0)));
        return;
    }
    if leader {
        return;
    }
    match (&party.queue, flow.phase) {
        (Some(q), Phase::Menu) if seq != social.queue_seen => {
            social.queue_seen = seq;
            if let Some(m) = game.data.modes.mode(&q.mode) {
                info!("party: queueing for {} with the leader", q.mode);
                crate::menu::play(&mut commands, &mut flow, &game, &setup, &profile, m, &purse);
                social.queued_by_party = true;
            }
        }
        // `GameStarter.OnPlayerLeftRoom`: the leader left the room, the members leave too.
        (None, Phase::Queue) if social.queued_by_party => {
            if let Some(mut j) = joining {
                j.leave();
            }
            commands.remove_resource::<Joining>();
            flow.phase = Phase::Menu;
            social.queued_by_party = false;
        }
        (_, Phase::Match) => social.queued_by_party = false,
        _ => {}
    }
}

/// Buttons of the social screens and overlays.
#[allow(clippy::too_many_arguments)]
fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut social: ResMut<Social>,
    account: Res<Account>,
    profile: Res<Profile>,
    mut flow: ResMut<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut fields: Query<&mut TextField>,
    (game, setup, purse): (Res<Game>, Res<MatchSetup>, Res<crate::wallet::Purse>),
    mut commands: Commands,
    ui: Res<Ui>,
) {
    let me = account.me.as_ref().map(|m| m.id);
    let field = |screen: &str, path: &str, fields: &mut Query<&mut TextField>| {
        let e = screens
            .get(screen)
            .and_then(|e| trees.get(e).ok())
            .and_then(|t| t.get(path))?;
        let mut f = fields.get_mut(e).ok()?;
        Some(std::mem::take(&mut f.value).trim().to_owned())
    };
    for c in clicked.read() {
        let (screen, name, path) = (c.screen.as_str(), c.name(), c.path.as_str());
        let social = &mut *social;
        match (screen, name) {
            ("top_panel", "FriendsButton") => flow.go(Screen::Friends),
            ("lobby", "Connected") => flow.go(Screen::PartyUp),
            ("lobby", "OnlineFriendsTooltip") => flow.go(Screen::Friends),
            ("lobby", "LeaveButton") if path.starts_with(IN_PARTY) => {
                social.send(
                    &account,
                    &profile,
                    "/party/leave",
                    serde_json::json!({}),
                    Then::Nothing,
                );
            }
            ("lobby", "PlayButton") if flow.phase == Phase::Menu && social.in_party() => {
                let mode = profile.mode.clone();
                match game.data.modes.mode(&mode) {
                    // Offline modes are played alone (the original's private party room for them: left out).
                    Some(m) if m.is_offline => crate::menu::play(
                        &mut commands,
                        &mut flow,
                        &game,
                        &setup,
                        &profile,
                        m,
                        &purse,
                    ),
                    Some(_) if crate::menu::playable(&mode) => {
                        let body = serde_json::json!({"mode": mode});
                        social.send(&account, &profile, "/party/play", body, Then::Play(mode));
                    }
                    _ => commands.insert_resource(JoinFailed(format!(
                        "{mode} is not playable in this version"
                    ))),
                }
            }
            ("loader", "CancelButton") if social.leads(me) => {
                social.send(
                    &account,
                    &profile,
                    "/party/cancel",
                    serde_json::json!({}),
                    Then::Nothing,
                );
            }
            // The Friends screen (`FriendsScreen`).
            ("friends", "InActive") => {
                social.tab = match path {
                    p if p.contains("RecentButton") => Tab::Recent,
                    p if p.contains("InvitesButton") => Tab::Invites,
                    _ => Tab::Friends,
                };
                social.options = None;
            }
            ("friends", "AddButton") => {
                // `FriendsScreen.AddFriend`: a toast at once, then the result's.
                if let Some(n) = field("friends", "Sidebar/InputField (TMP)", &mut fields) {
                    let sent = tr(&ui, "Friends", 5_109_316_388_548_608, "Friend request sent");
                    social.toast(sent);
                    let body = serde_json::json!({"name": n});
                    social.send(&account, &profile, "/friends/invite", body, Then::Nothing);
                }
            }
            (s, n) if s.starts_with(ROW) => {
                let Some(id) = social.rows.iter().find(|r| r.0 == s).map(|r| r.1) else {
                    continue;
                };
                let body = serde_json::json!({"id": id});
                match n {
                    "OptionsButton" => {
                        social.options = (social.options != Some(id)).then_some(id);
                    }
                    "RemoveButton" => {
                        social.options = None;
                        let f = social
                            .state
                            .as_ref()
                            .and_then(|st| st.friends.iter().find(|f| f.id == id).cloned());
                        social.ask = f.map(Ask::Remove);
                    }
                    "AcceptButton" => {
                        social.send(&account, &profile, "/friends/accept", body, Then::Nothing)
                    }
                    "RejectButton" => {
                        social.send(&account, &profile, "/friends/reject", body, Then::Nothing)
                    }
                    "InviteButton" => {
                        let full = social
                            .party()
                            .is_some_and(|p| p.members.len() >= api::PARTY_MAX_PLAYERS);
                        if full {
                            social.toast(tr(
                                &ui,
                                "Friends",
                                5_110_561_257_975_808,
                                "Party is full",
                            ));
                        } else {
                            let sent =
                                tr(&ui, "Friends", 5_110_422_141_300_736, "Party invite sent");
                            social.send(
                                &account,
                                &profile,
                                "/party/invite",
                                body,
                                Then::Toast(sent),
                            );
                        }
                    }
                    "JoinButton" => {
                        let code = social.state.as_ref().and_then(|st| {
                            st.friends
                                .iter()
                                .find(|f| f.id == id)
                                .and_then(|f| match &f.status {
                                    Status::Party { code, .. } => Some(code.clone()),
                                    _ => None,
                                })
                        });
                        if let Some(code) = code {
                            let body = serde_json::json!({"code": code});
                            social.send(&account, &profile, "/party/join", body, Then::Join);
                        }
                    }
                    _ => {}
                }
            }
            // Party Up.
            ("party_up", "CreatePartyButton") => {
                let body = serde_json::json!({"mode": profile.mode});
                social.send(&account, &profile, "/party/create", body, Then::Lobby);
            }
            ("party_up", "JoinPartyButton") => {
                let code = field("party_up", "Content/Party/InputField (TMP)", &mut fields)
                    .unwrap_or_default();
                // `PartyRoomConnector.JoinParty`: a code shorter than `_partyRoomNameLength` (5) is no party.
                if code.chars().count() < 5 {
                    social.popup = Some(tr(
                        &ui,
                        "Popup - party popup screen",
                        25_746_894_848,
                        "No such party",
                    ));
                } else {
                    let body = serde_json::json!({"code": code});
                    social.send(&account, &profile, "/party/join", body, Then::Join);
                }
            }
            ("party_up", "GoToFriends") => flow.go(Screen::Friends),
            // The lobby's party members and their menu.
            ("party_names", n) if n.starts_with("NameContainer") => {
                let i: usize = n["NameContainer".len()..].parse().unwrap_or(1);
                social.member = social
                    .party()
                    .and_then(|p| order(p, me).get(i - 1).map(|m| m.id))
                    .filter(|id| Some(*id) != me);
            }
            ("party_member", "ExitButton") => social.member = None,
            ("party_member", _) if path.contains("AddToFriendsButton") => {
                let name = social.party().and_then(|p| {
                    p.members
                        .iter()
                        .find(|m| Some(m.id) == social.member)
                        .map(|m| m.name.clone())
                });
                social.member = None;
                if let Some(n) = name {
                    let sent = tr(&ui, "Friends", 5_109_316_388_548_608, "Friend request sent");
                    let body = serde_json::json!({"name": n});
                    social.send(
                        &account,
                        &profile,
                        "/friends/invite",
                        body,
                        Then::Toast(sent),
                    );
                }
            }
            ("party_member", _) if path.contains("KickButton") => {
                if let Some(id) = social.member.take() {
                    let body = serde_json::json!({"id": id});
                    social.send(&account, &profile, "/party/kick", body, Then::Nothing);
                }
            }
            // The popups.
            ("confirmation", "ConfirmButton") => match social.ask.take() {
                Some(Ask::Invite(i)) => {
                    let body = serde_json::json!({"code": i.code});
                    social.send(&account, &profile, "/party/join", body, Then::Join);
                }
                Some(Ask::Remove(f)) => {
                    let body = serde_json::json!({"id": f.id});
                    social.send(&account, &profile, "/friends/remove", body, Then::Nothing);
                }
                None => {}
            },
            ("confirmation", "DenyButton" | "CloseBtn" | "Darkener") => {
                if let Some(Ask::Invite(i)) = social.ask.take() {
                    let body = serde_json::json!({"code": i.code});
                    social.send(&account, &profile, "/party/decline", body, Then::Nothing);
                }
                if let Some(s) = social.state.as_mut() {
                    s.invites.clear();
                }
            }
            ("party_popup", "CloseBtn" | "Darkener") => social.popup = None,
            _ => {}
        }
    }
}

/// `PartyRoomConnector.UpdatePartyMembersUI`: me first, then the others in the order they joined.
fn order(p: &api::Party, me: Option<u64>) -> Vec<api::Player> {
    let mut v: Vec<api::Player> = p
        .members
        .iter()
        .filter(|m| Some(m.id) == me)
        .cloned()
        .collect();
    v.extend(p.members.iter().filter(|m| Some(m.id) != me).cloned());
    v
}

/// Spawns the overlays once the menu is up.
fn spawn(
    mut commands: Commands,
    mut screens: ResMut<Screens>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    canvas: Single<Entity, With<Canvas>>,
) {
    if screens.get(OVERLAYS[0]).is_some() {
        return;
    }
    for name in OVERLAYS {
        if let Some(e) = ui.spawn(&mut commands, &server, name, *canvas, false) {
            screens.0.push(((*name).to_owned(), e));
        }
    }
}

/// Shows the state: the lobby's party parts, the friends button, the screens' contents and the overlays.
#[allow(clippy::too_many_arguments)]
fn paint(
    mut commands: Commands,
    mut social: ResMut<Social>,
    account: Res<Account>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    mut images: Query<&mut ImageNode>,
    disabled: Query<Has<Disabled>>,
    (ui, server, time): (Res<Ui>, Res<AssetServer>, Res<Time>),
    mut fonts: Query<&mut TextFont>,
    (game, profile): (Res<Game>, Res<Profile>),
    mut backgrounds: Query<&mut BackgroundColor>,
) {
    let signed = account.signed_in() && social.state.is_some();
    let me = account.me.as_ref().map(|m| m.id);
    let in_menu = matches!(flow.phase, Phase::Menu | Phase::Queue);
    let lobby_up = in_menu && flow.nav.current() == Screen::Lobby;
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    let state = social.state.clone().unwrap_or_default();
    let party = state.party.clone().filter(|_| signed);
    let leader = party.as_ref().is_some_and(|p| Some(p.leader) == me);
    let online: Vec<&Friend> = state
        .friends
        .iter()
        .filter(|f| f.status != Status::Offline)
        .collect();
    let mut text = |e: Option<Entity>, s: &str| set_text(&mut texts, &labels, e, s);
    // The top panel's friends button (`FriendsButton`; shown on screens with `ShowFriends`: the lobby).
    if let Some(top) = tree("top_panel") {
        set_display(&mut nodes, top.get("FriendsButton"), signed && lobby_up);
        text(
            top.get("FriendsButton/Button/Text (TMP)"),
            &online.len().to_string(),
        );
        let n = state.requests.len();
        set_display(
            &mut nodes,
            top.get("FriendsButton/Notification"),
            signed && n > 0,
        );
        text(
            top.get("FriendsButton/Notification/IconView/NotificationText (TMP)"),
            &n.to_string(),
        );
    }
    // The lobby (`UiManager.UpdatePartyState`, `HandlePlayButton`, `UpdateSwitchMode`).
    if let Some(lobby) = tree("lobby") {
        set_display(&mut nodes, lobby.get(PARTY_UP), signed && party.is_none());
        set_display(
            &mut nodes,
            lobby.get(&format!("{PARTY_UP}/Content/NotConnected")),
            false,
        );
        // `OnlineFriendsTooltip`: an online friend's name (in turn every 7 s), else "Play With Friends".
        social.cycle += time.delta_secs();
        let pick = online
            .get((social.cycle / CYCLE_SECONDS) as usize % online.len().max(1))
            .map(|f| f.name.clone());
        set_display(
            &mut nodes,
            lobby.get(&format!("{TOOLTIP}/FriendsOnlineHolder")),
            pick.is_some(),
        );
        set_display(
            &mut nodes,
            lobby.get(&format!("{TOOLTIP}/PlayWithFriendsHolder")),
            pick.is_none(),
        );
        text(
            lobby.get(&format!("{TOOLTIP}/FriendsOnlineHolder/Holder/Text (TMP)")),
            pick.as_deref().unwrap_or(""),
        );
        // TMP auto-size (18-72) in the tooltip's 216 x 56 text box, roughly: the size at which the text fits one
        // line (as `settings.rs` does it, **inferred** glyph widths).
        for (holder, label) in [
            ("FriendsOnlineHolder", pick.as_deref().unwrap_or("")),
            ("PlayWithFriendsHolder", "Play With Friends"),
        ] {
            let chars = label.chars().count().max(1) as f32;
            let size = (216.0 / (0.5 * chars)).min(56.0 / 1.2).clamp(18.0, 72.0);
            let at = lobby.get(&format!("{TOOLTIP}/{holder}/Holder/Text (TMP)"));
            if let Some(mut f) = at
                .and_then(|e| labels.get(e).ok())
                .and_then(|l| fonts.get_mut(l.0).ok())
            {
                if f.font_size != FontSize::Px(size) {
                    f.font_size = FontSize::Px(size);
                }
            }
        }
        if let Some(p) = &party {
            set_display(&mut nodes, lobby.get(IN_PARTY), true);
            set_display(
                &mut nodes,
                lobby.get(&format!("{IN_PARTY}/CodePanel")),
                true,
            );
            set_display(
                &mut nodes,
                lobby.get(&format!("{IN_PARTY}/LeaveButton")),
                true,
            );
            text(
                lobby.get(&format!("{IN_PARTY}/CodePanel/CodeText (TMP)")),
                &p.code,
            );
            // `_teamsDropdown.SetActive(ModeInfo.CanSelectTeamInLobby)`.
            let pick = game
                .data
                .modes
                .mode(&profile.mode)
                .is_some_and(rusty1v1_sim::game::can_select_team_in_lobby);
            set_display(
                &mut nodes,
                lobby.get(&format!("{IN_PARTY}/TeamSelectPanel")),
                pick,
            );
        }
        for path in [PLAY, MODE_BUTTON] {
            if let Some(e) = lobby.get(path) {
                let off = party.is_some() && !leader;
                if disabled.get(e).unwrap_or(false) != off {
                    if off {
                        commands.entity(e).insert(Disabled);
                    } else {
                        commands.entity(e).remove::<Disabled>();
                    }
                }
            }
        }
    }
    // The members' names where their characters stand (`PlayScreen/PartyNameContainers`, 8 of them; placed over
    // each character's head by `lobby_player.rs`).
    if let (Some(e), Some(names)) = (screens.get("party_names"), tree("party_names")) {
        set_shown(&mut commands, &mut nodes, e, party.is_some() && lobby_up);
        if !social.clickable_names {
            social.clickable_names = true;
            for i in 1..=8 {
                if let Some(n) = names.get(&format!("NameContainer{i}")) {
                    commands
                        .entity(n)
                        .insert((Clickable::default(), RelativeCursorPosition::default()));
                }
                // B-08: these unused containers' light blue (0.655, 0.784, 1) was faint over the sky. The
                // original's names are `PartyPlayer._playerName` (`PlayerData/DataUI/Name` #78566): white, in
                // `Blinker-Bold-Overlay SDF` (no outline). The dark shadow is ours, as the names here stand over
                // the sky rather than the characters **(inferred)**.
                if let Some(l) = names
                    .get(&format!("NameContainer{i}/NameText (TMP)"))
                    .and_then(|e| labels.get(e).ok())
                {
                    commands.entity(l.0).insert((
                        TextColor(Color::WHITE),
                        TextShadow {
                            offset: Vec2::splat(2.0),
                            color: Color::srgba(0.129, 0.165, 0.278, 0.9),
                        },
                    ));
                }
            }
        }
        let members = party.as_ref().map(|p| order(p, me)).unwrap_or_default();
        for i in 1..=NAME_TAGS {
            let at = |p: &str| names.get(&format!("NameContainer{i}{p}"));
            let m = members.get(i - 1);
            set_display(&mut nodes, at(""), m.is_some());
            // The badge has no art in the scene (these containers are unused there; the original's names and
            // "Leader" stand on the 3D characters, `PartyPlayer.UpdatePlayerData`): "Leader" goes after the name.
            set_display(&mut nodes, at("/LeaderBadge"), false);
            if let Some(m) = m {
                let lead = party.as_ref().is_some_and(|p| p.leader == m.id);
                let name = if lead {
                    let l = tr(&ui, "Party UI", 10_367_902_314_496, "Leader");
                    format!("{} ({l})", m.name)
                } else {
                    m.name.clone()
                };
                text(at("/NameText (TMP)"), &name);
            }
        }
    }
    // The member menu: Add as Friend (`FriendsManager.CanAddFriend`), KICK (the leader's).
    if let (Some(e), Some(t)) = (screens.get("party_member"), tree("party_member")) {
        let m = party
            .as_ref()
            .and_then(|p| p.members.iter().find(|m| Some(m.id) == social.member));
        set_shown(&mut commands, &mut nodes, e, m.is_some() && lobby_up);
        if let Some(m) = m {
            text(t.get("RankAndName/Name"), &m.name);
            let known = state.friends.iter().any(|f| f.id == m.id)
                || state.sent.iter().any(|s| s.id == m.id);
            set_display(
                &mut nodes,
                t.get("ButtonsContainer/AddToFriendsButton"),
                !known,
            );
            set_display(&mut nodes, t.get("ButtonsContainer/KickButton"), leader);
            set_display(&mut nodes, t.get("RankAndName/RankContainer"), false);
        }
    }
    // Party Up: logged in, so "Go to Friends" (`LoginStateChange`); no clipboard or share here.
    if let Some(t) = tree("party_up") {
        set_display(&mut nodes, t.get("Content/Friends/GoToFriends"), true);
        set_display(
            &mut nodes,
            t.get("Content/Friends/LoginToAddFriends"),
            false,
        );
        set_display(&mut nodes, t.get("Content/Party/CopyButton"), false);
        text(
            t.get("GameVersion/VersionText (TMP)"),
            &format!("Your game version: {}", env!("CARGO_PKG_VERSION")),
        );
    }
    friends_screen(
        &mut commands,
        &mut social,
        &state,
        &ui,
        &server,
        &tree,
        &|e| trees.get(e).ok(),
        &mut nodes,
        &mut text,
        &mut images,
        &mut backgrounds,
    );
    // The popups and the toast.
    let ask = social.ask.clone().filter(|_| in_menu);
    if let (Some(e), Some(t)) = (screens.get("confirmation"), tree("confirmation")) {
        set_shown(&mut commands, &mut nodes, e, ask.is_some());
        let f = |k: u64, d: &str| tr(&ui, "Friends", k, d);
        let (title, body, yes, no) = match &ask {
            Some(Ask::Invite(i)) => (
                f(5_110_340_461_424_640, "Party Invite"),
                i.from.name.clone(),
                f(5_523_946_025_938_944, "Accept"),
                f(5_523_985_393_676_288, "Reject"),
            ),
            Some(Ask::Remove(fr)) => (
                f(5_109_822_913_671_168, "Warning!"),
                crate::ui::text::format(
                    &f(
                        5_109_930_518_540_288,
                        "Are you sure you want to remove {0} from your friends list?",
                    ),
                    &[&fr.name],
                ),
                f(5_524_843_648_937_984, "Yes"),
                f(5_525_076_877_406_208, "No"),
            ),
            None => Default::default(),
        };
        text(t.get("Popup/Title/Text (TMP)"), &title);
        text(t.get("Popup/Text (TMP)"), &body);
        text(t.get("Popup/ButtonsHolder/ConfirmButton/Text"), &yes);
        text(t.get("Popup/ButtonsHolder/DenyButton/Text"), &no);
    }
    if let (Some(e), Some(t)) = (screens.get("party_popup"), tree("party_popup")) {
        set_shown(
            &mut commands,
            &mut nodes,
            e,
            social.popup.is_some() && in_menu,
        );
        text(
            t.get("Popup/Text (TMP)"),
            social.popup.as_deref().unwrap_or(""),
        );
    }
    if let Some((_, left)) = &mut social.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            social.toast = None;
        }
    }
    if let (Some(e), Some(t)) = (screens.get("toast"), tree("toast")) {
        set_shown(&mut commands, &mut nodes, e, social.toast.is_some());
        let s = social
            .toast
            .as_ref()
            .map(|t| t.0.clone())
            .unwrap_or_default();
        text(t.get("Holder/Text (TMP)"), &s);
    }
}

/// `FriendsScreen.RefreshUI`: the tabs, the header ("Online (n)"), the invites badge and the list of
/// `FriendDisplayItem`s (a copy of the scene's row each).
#[allow(clippy::too_many_arguments)]
fn friends_screen<'a>(
    commands: &mut Commands,
    social: &mut Social,
    state: &api::Social,
    ui: &Ui,
    server: &AssetServer,
    tree: &dyn Fn(&str) -> Option<&'a Tree>,
    row: &dyn Fn(Entity) -> Option<&'a Tree>,
    nodes: &mut Query<&mut Node>,
    text: &mut dyn FnMut(Option<Entity>, &str),
    images: &mut Query<&mut ImageNode>,
    backgrounds: &mut Query<&mut BackgroundColor>,
) {
    let Some(t) = tree("friends") else { return };
    let tab = social.tab;
    for (name, which) in [
        ("FriendsButton", Tab::Friends),
        ("RecentButton", Tab::Recent),
        ("InvitesButton", Tab::Invites),
    ] {
        set_display(
            nodes,
            t.get(&format!("Content/Tabs/{name}/Active")),
            tab == which,
        );
    }
    let invites = state.requests.len();
    set_display(
        nodes,
        t.get("Content/Tabs/InvitesButton/Notification"),
        invites > 0,
    );
    text(
        t.get("Content/Tabs/InvitesButton/Notification/Text"),
        &invites.to_string(),
    );
    let online = state
        .friends
        .iter()
        .filter(|f| f.status != Status::Offline)
        .count();
    let f = |k: u64, d: &str| tr(ui, "Friends", k, d);
    let (header, n, empty) = match tab {
        Tab::Friends => (
            f(5_525_582_270_066_688, "Online ({0})"),
            online,
            f(5_525_731_079_778_304, "No Friends"),
        ),
        Tab::Recent => (
            f(5_525_667_255_054_336, "Recent ({0})"),
            0,
            f(5_525_988_589_072_384, "No Recent Players"),
        ),
        Tab::Invites => (
            f(5_525_692_953_554_944, "Invites ({0})"),
            invites,
            f(5_525_805_046_329_344, "You have no invites"),
        ),
    };
    text(
        t.get("Content/Bar/Text"),
        &crate::ui::text::format(&header, &[&n.to_string()]),
    );
    let list = entries(state, tab);
    set_display(
        nodes,
        t.get("Content/ScrollRect/EmptyListText"),
        list.is_empty(),
    );
    text(t.get("Content/ScrollRect/EmptyListText"), &empty);
    // shortcut: the list's `Mask` hides its own white graphic (`m_ShowMaskGraphic` 0), which the converter does not
    // carry yet; cleared here until `ui.ron` has it.
    if let Some(mut b) = t
        .get("Content/ScrollRect")
        .and_then(|x| backgrounds.get_mut(x).ok())
    {
        if b.0.alpha() > 0.0 {
            b.0 = Color::NONE;
        }
    }
    // The sidebar: no clipboard (Copy my id, paste) and no link invites (mobile only, `Awake`).
    for p in [
        "Sidebar/CopyUidButton",
        "Sidebar/PasteButton",
        "Sidebar/InviteButton",
    ] {
        set_display(nodes, t.get(p), false);
    }
    let key = (
        tab,
        list.iter()
            .map(|f| (f.id, f.name.clone()))
            .collect::<Vec<_>>(),
    );
    if social.rows_key.as_ref() != Some(&key) {
        social.rows_key = Some(key);
        for (_, _, e) in social.rows.drain(..) {
            commands.entity(e).try_despawn();
        }
        let Some(content) = t.get(CONTENTS) else {
            return;
        };
        let layout = ui
            .file
            .screen("friends")
            .and_then(|s| crate::ui::subtree(&s.root, CONTENTS))
            .and_then(|n| n.layout.as_ref());
        for fr in &list {
            let name = format!("{ROW}:{}", fr.name);
            if let Some(e) = ui.spawn_copy(
                commands,
                server,
                "friends",
                &format!("{CONTENTS}/FriendItem"),
                content,
                layout,
                &name,
            ) {
                social.rows.push((name, fr.id, e));
            }
        }
    }
    // Each row (`FriendDisplayItem.SetUserDetails`, `SetOptionButtons`).
    let my_party = state.party.as_ref().map(|p| p.code.clone());
    for (_, id, e) in &social.rows {
        set_display(nodes, Some(*e), true);
        let Some(fr) = list.iter().find(|f| f.id == *id) else {
            continue;
        };
        let Some(r) = row(*e) else { continue };
        text(r.get("Nickname"), &fr.name);
        let friends = tab == Tab::Friends;
        let status = match (&fr.status, friends) {
            (_, false) | (Status::Offline, true) => String::new(),
            (Status::Online, _) => f(6_949_848_827_981_824, "In lobby"),
            (Status::Party { .. }, _) => f(6_949_932_793_753_600, "In party"),
            (Status::Playing { mode }, _) => crate::ui::text::format(
                &f(6_950_008_026_984_448, "Playing {0}"),
                &[&crate::menu::mode_display(ui, mode)],
            ),
        };
        text(r.get("StatusText"), &status);
        let offline = fr.status == Status::Offline;
        set_display(
            nodes,
            r.get("LastOnline"),
            friends && offline && fr.last_online.is_some(),
        );
        let last = crate::ui::text::format(
            &f(6_949_760_005_206_016, "Last online: {0} ago"),
            &[&ago(fr.last_online.unwrap_or(0))],
        );
        text(r.get("LastOnline"), &last);
        // `AvatarDisplay.Init(skin, status colour)`: the status bar by the portrait.
        let color = match (friends, offline) {
            (false, _) => UNKNOWN,
            (true, false) => ONLINE,
            (true, true) => OFFLINE,
        };
        set_display(nodes, r.get("Avatar/StatusBar"), true);
        if let Some(mut img) = r
            .get("Avatar/StatusBar")
            .and_then(|x| images.get_mut(x).ok())
        {
            if img.color != srgba(color) {
                img.color = srgba(color);
            }
        }
        let at = |p: &str| r.get(&format!("LayoutGroup/{p}"));
        set_display(nodes, at("OptionsButton"), friends);
        set_display(
            nodes,
            at("InviteButton"),
            friends && fr.status == Status::Online,
        );
        set_display(nodes, at("RejectButton"), tab == Tab::Invites);
        set_display(nodes, at("AcceptButton"), tab == Tab::Invites);
        set_display(nodes, at("AddButton"), tab == Tab::Recent);
        let (full, join) = match &fr.status {
            Status::Party { code, players } if friends => {
                let full = *players as usize >= api::PARTY_MAX_PLAYERS;
                (full, !full && my_party.as_ref() != Some(code))
            }
            _ => (false, false),
        };
        set_display(nodes, at("Full"), full);
        set_display(nodes, at("JoinButton"), join);
        set_display(nodes, r.get("OptionsMenu"), social.options == Some(*id));
    }
}

pub struct SocialPlugin;

impl Plugin for SocialPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Social>().add_systems(
            Update,
            (spawn, poll, follow, clicks, paint)
                .chain()
                .after(MenuSet)
                .run_if(resource_exists::<Screens>)
                .run_if(resource_exists::<Ui>)
                .run_if(resource_exists::<Game>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_online_is_the_largest_unit() {
        assert_eq!(ago(5), "5s");
        assert_eq!(ago(61), "1m");
        assert_eq!(ago(7_200), "2h");
        assert_eq!(ago(3 * 86_400 + 5), "3d");
    }

    #[test]
    fn the_party_lists_me_first() {
        let p = api::Party {
            code: "01234".into(),
            leader: 1,
            members: [1, 2, 3]
                .map(|id| api::Player {
                    id,
                    name: format!("p{id}"),
                    skin: None,
                })
                .to_vec(),
            mode: String::new(),
            queue: None,
        };
        let ids: Vec<u64> = order(&p, Some(2)).iter().map(|m| m.id).collect();
        assert_eq!(ids, [2, 1, 3]);
    }
}
