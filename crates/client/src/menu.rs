//! The flow around matches, as the original's `MainMenu` scene runs it (`docs/port/ui.md` §2): the lobby
//! and its screens, Play into an offline room or the server's matchmaking queue with the loader on top,
//! the match, and back: Continue to the lobby, Play again into the queue once more. Gameplay is the
//! sim's and the server's; this only shows screens and sends intents.
use bevy::prelude::*;
use rusty1v1_protocol::session::Status;
use rusty1v1_sim::data::modes::ModeInfo;

use crate::boot::{Game, JoinFailed, MatchSetup};
use crate::profile::Profile;
use crate::sim::{Joining, Sim};
use crate::ui::nav::{Nav, Screen};
use crate::ui::{Canvas, Clicked, Label, TextField, Tree, Ui};

/// Where the flow is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// Loading the game (or a developer override plays without menus).
    Boot,
    Menu,
    /// Waiting for the server: in its queue, or joining a room (`LoaderUI`).
    Queue,
    Match,
}

#[derive(Resource)]
pub struct Flow {
    pub phase: Phase,
    pub nav: Nav,
    /// The mode of the match being played or queued for.
    pub mode: String,
    /// "Play again": press Play once the lobby is back, after this many seconds
    /// (`Connector.WaitAndPlayAgain`, 1 s).
    play_again: Option<f32>,
    /// Entities that existed before the match (everything else is the match's).
    before_match: Vec<Entity>,
    /// Shown screens changed: re-apply visibility.
    dirty: bool,
    /// The settings are open over the match (from the pause menu).
    over_match: bool,
}

impl Flow {
    /// Switches screens (a screen's own button).
    pub fn go(&mut self, to: Screen) {
        if self.nav.switch(to) {
            self.dirty = true;
        }
    }

    /// `ClearNavigationHistory` then a switch (`OnClickScreenSwitcher._clearHistory`, `SwitchToMainScreen`).
    pub fn clear_to(&mut self, to: Screen) {
        self.nav.home();
        self.nav.switch(to);
        self.dirty = true;
    }

    /// The pause menu's Settings: the menu's settings screen over the match, Back closes it.
    pub fn show_settings_over_match(&mut self, open: bool) {
        self.over_match = open;
        if open {
            self.nav.switch(Screen::Settings);
        } else {
            self.nav.home();
        }
        self.dirty = true;
    }
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            phase: Phase::Boot,
            nav: Nav::new(Screen::Lobby),
            mode: String::new(),
            play_again: None,
            before_match: Vec::new(),
            dirty: true,
            over_match: false,
        }
    }
}

/// The menu's screen roots, by `ui.ron` name.
#[derive(Resource, Default)]
pub struct Screens(pub Vec<(String, Entity)>);

impl Screens {
    pub fn get(&self, name: &str) -> Option<Entity> {
        self.0.iter().find(|s| s.0 == name).map(|s| s.1)
    }
}

/// Every converted screen of the menu scene, and which `Screen` shows it (`None`: always there, or
/// shown by other code).
const MENU_SCREENS: &[(&str, Option<Screen>)] = &[
    ("lobby_background", Some(Screen::Lobby)),
    ("lobby", Some(Screen::Lobby)),
    ("choose_mode_background", Some(Screen::ChooseMode)),
    ("choose_mode", Some(Screen::ChooseMode)),
    ("settings_background", Some(Screen::Settings)),
    ("settings", Some(Screen::Settings)),
    ("locker_background", Some(Screen::Locker)),
    ("locker", Some(Screen::Locker)),
    ("enter_name", Some(Screen::EnterName)),
    ("trophy_road_background", Some(Screen::TrophyRoad)),
    ("trophy_road", Some(Screen::TrophyRoad)),
    ("quests_background", Some(Screen::Quests)),
    ("quests", Some(Screen::Quests)),
    ("profile_background", Some(Screen::Profile)),
    ("profile", Some(Screen::Profile)),
    ("friends_background", Some(Screen::Friends)),
    ("friends", Some(Screen::Friends)),
    ("party_up_background", Some(Screen::PartyUp)),
    ("party_up", Some(Screen::PartyUp)),
    ("champion_selection", Some(Screen::ChampionSelection)),
    (
        "champion_overview_background",
        Some(Screen::ChampionOverview),
    ),
    ("champion_overview", Some(Screen::ChampionOverview)),
    (
        "champion_abilities_background",
        Some(Screen::ChampionAbilities),
    ),
    ("champion_abilities", Some(Screen::ChampionAbilities)),
    ("leaderboards_background", Some(Screen::Leaderboards)),
    ("leaderboards", Some(Screen::Leaderboards)),
    ("event_background", Some(Screen::ProgressionEvent)),
    ("event", Some(Screen::ProgressionEvent)),
    ("battle_pass", Some(Screen::BattlePass)),
    ("top_panel", None),
    ("loader", None),
];

/// Lobby parts that need the original's backend (`docs/port/ui.md` §3, §5): left out. The rank bar is
/// `progression.rs`'s (shown when signed in).
const LOBBY_HIDDEN: &[&str] = &[
    "TopLeftLayout/NewsButton",
    "TopLeftLayout/RetryConnection",
    // The left side keeps only the champions button (`ChampionsLobbyButton`, `champions.rs`).
    "LeftLayoutHolder/DownloadButtons",
    "LeftLayoutHolder/MobileLogin",
    "LeftLayoutHolder/LeftSidePanel/ShopButtonVariantChapter2",
    "LeftLayoutHolder/LeftSidePanel/HorizontalLayout",
    "LeftLayoutHolder/LeftSidePanel/LoadoutButton",
    // `LayoutHolder` itself stays: its `InPartyPanel` holds the team dropdown (`show`).
    "RightSidePanel/LayoutHolder/LobbyBanner",
    "RightSidePanel/LayoutHolder/AlbumEventButton Variant",
    "RightSidePanel/LayoutHolder/BottomRightLayout",
    // `FriendlyBattleLayout` is `social.rs`'s (shown in a party playing a custom game).
    "RightSidePanel/MenuLootBoxes",
    "BottomPanel/BattlePassButton",
    "BottomPanel/RvBoosterLobbyButton",
    "BottomPanel/PlayButtonParent/BattlePassXPBankUI",
    "TopInfoLayout/OnlinePlayers",
];

/// "Wins: {0}" of the `Change mode` table (`ChangeModeButton._winCountString`).
pub const WINS: u64 = 12801669228294144;

/// Top-panel parts for the backend (currencies). The friends button and the lobby's party parts are
/// `social.rs`'s (signed in only).
const TOP_HIDDEN: &[&str] = &["CurrenicesHolder"];

/// Modes this port can start (`docs/port/ui.md` §3), and the external ones (`external.rs`).
pub fn playable(modes: &crate::external::GameModes, mode: &str) -> bool {
    PLAYABLE.contains(&mode) || modes.get(mode).is_some()
}

/// The modes this version plays (`docs/port/modes-plan.md` §5): Practice, wave 1 (Task 11) and wave 2
/// (Task 12).
pub const PLAYABLE: &[&str] = &[
    "Practice",
    // Arena
    "1v1",
    "1v1_Competitive",
    "1v1_Custom",
    "2v2",
    "3v3",
    "4v4",
    "Teams_2v2",
    "FFA_Normal",
    "FreeForAll",
    "Deathmatch_Custom",
    "Arena",
    "Party",
    // Box
    "BoxFight_1v1",
    "BoxFight_1v1_Competitive",
    "BoxFight_Big",
    "BoxFight_Big_Custom",
    "BoxFight_Custom",
    "BoxFight_Teams_2v2",
    "MiniBoxFight_Custom",
    "1v1_Clash_Box",
    "2v2_Clash_Box",
    "3v3_Clash_Box",
    "4v4_Clash_Box",
    // Zone
    "BattleRoyale",
    "BattleRoyale_Custom",
    "BattleRoyale_Teams_2v2",
    "Teams_2v2_Competitive",
    "BattleRoyale_ZoneWars",
    "Zone_Custom",
    // Clash maps and CityMap Zone Wars (Task 12)
    "1v1_Clash",
    "1v1_Clash_Custom",
    "2v2_Clash",
    "3v3_Clash",
    "4v4_Clash",
    "Clash_Custom",
    "City_ZoneWars_Custom",
    "Teams_City_ZoneWars",
    // Battle Royale (Task 12)
    "Showdown",
    "Showdown_Custom",
    "Showdown_Duos",
    "Showdown_Trios",
    "Showdown_Squads",
    "ShowdownZeroBuilds",
    "ShowdownZeroBuilds_Duos",
    "Showdown_Offline",
    "Showdown_FTUE",
    "GrandBattleRoyale",
    "GrandBattleRoyale_Custom",
    "GrandBattleRoyale_Duos",
    "GrandBattleRoyaleZeroBuilds",
    "MiniBattleRoyale",
    "MiniBattleRoyale_Custom",
    "MiniBattleRoyale_Duos",
    "BattleRoyaleFirstMatch",
    "BotsPracticeMatch",
    "BotsPracticeMatchFTUE",
    "MiniBattleRoyaleBots",
    "MiniBattleRoyaleBotsTeams",
    // LOL Ball and DogTags (Task 12)
    "LOLBall",
    "LOLBall_Custom",
    "TeamDogTags",
    "TeamDogTags_Custom",
    // Zombies and Farm (Task 12)
    "Zombies",
    "Zombies_Co-op",
    "Zombies_Custom",
    "Farm",
    "Farm_2v2",
    "Farm_Custom",
    // Offline training (Task 12)
    "AimTrainer",
    "WeaponTest",
    "ShortTutorial",
    "LongTutorial",
];

/// The game server: the command line's (`--connect`), else the one set in the settings, else the server
/// that served this page (web, [`page_server`]) or this machine (native).
pub fn server_url(setup: &MatchSetup, profile: &Profile) -> String {
    if let Some(c) = &setup.connect {
        return c.clone();
    }
    let set = profile.server.trim();
    if !set.is_empty() {
        return if set.contains("://") {
            set.to_owned()
        } else {
            format!("ws://{set}")
        };
    }
    default_server()
}

/// The game's WebSocket next to the page (`rusty1v1-server --web-root`, `docs/port/deploy.md`): `https://host`
/// (the Cloudflare Tunnel) → `wss://host/ws`, `http://host:port` → `ws://host:port/ws`. `host` is the page's
/// `location.host` (with its port, if any); a page with no host (a file) plays on this machine.
// The web build's (natively only its tests use it).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn page_server(protocol: &str, host: &str) -> String {
    match (protocol, host) {
        (_, "") => format!("ws://127.0.0.1:{}", rusty1v1_protocol::DEFAULT_PORT),
        ("https:", h) => format!("wss://{h}/ws"),
        (_, h) => format!("ws://{h}/ws"),
    }
}

#[cfg(target_arch = "wasm32")]
fn default_server() -> String {
    let at = web_sys::window().map(|w| w.location());
    let protocol = at
        .as_ref()
        .and_then(|l| l.protocol().ok())
        .unwrap_or_default();
    let host = at.as_ref().and_then(|l| l.host().ok()).unwrap_or_default();
    page_server(&protocol, &host)
}

/// Native clients play on our server by default, through the Cloudflare Tunnel like the web build (brainstorm 1.27);
/// the settings' server field or `--server` picks another (`udp://host:port` for a self-hosted one over QUIC).
#[cfg(not(target_arch = "wasm32"))]
fn default_server() -> String {
    OUR_SERVER.into()
}

/// Our public server (the web build plays on its page's own server instead).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub const OUR_SERVER: &str = "wss://1v1.thesupersupersigma.com/ws";

/// Shows or hides a whole screen: `MenuScreen.SetScreenActive` (the root GameObject of most screens is
/// inactive in the scene until then).
pub fn set_shown(commands: &mut Commands, nodes: &mut Query<&mut Node>, e: Entity, shown: bool) {
    commands.entity(e).insert(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    set_display(nodes, Some(e), shown);
}

/// Shows or hides a node of a tree (its `Display`).
pub fn set_display(nodes: &mut Query<&mut Node>, e: Option<Entity>, shown: bool) {
    let Some(mut n) = e.and_then(|e| nodes.get_mut(e).ok()) else {
        return;
    };
    let want = if shown { Display::Flex } else { Display::None };
    if n.display != want {
        n.display = want;
    }
}

/// Sets the text of a node with text.
pub fn set_text(texts: &mut Query<&mut Text>, labels: &Query<&Label>, e: Option<Entity>, s: &str) {
    let Some(label) = e.and_then(|e| labels.get(e).ok()) else {
        return;
    };
    if let Ok(mut t) = texts.get_mut(label.0) {
        if t.0 != s {
            t.0 = s.to_owned();
        }
    }
}

/// The menu comes up once the game and the layouts are loaded.
#[allow(clippy::too_many_arguments)]
fn open(
    mut commands: Commands,
    mut flow: ResMut<Flow>,
    setup: Res<MatchSetup>,
    ui: Option<Res<Ui>>,
    game: Option<Res<Game>>,
    server: Res<AssetServer>,
    canvas: Single<Entity, With<Canvas>>,
    profile: Res<Profile>,
) {
    if flow.phase != Phase::Boot || !setup.menus {
        return;
    }
    let (Some(ui), Some(_)) = (ui, game) else {
        return;
    };
    let mut screens = Screens::default();
    for &(name, _) in MENU_SCREENS {
        if let Some(e) = ui.spawn(&mut commands, &server, name, *canvas, false) {
            screens.0.push((name.to_owned(), e));
        }
    }
    commands.insert_resource(screens);
    flow.phase = Phase::Menu;
    // A first launch asks for a name (inferred: the PC original takes the Steam nickname).
    if profile.name.is_none() {
        flow.nav.switch(Screen::EnterName);
    }
    flow.dirty = true;
    info!("menu");
}

/// Applies what the navigation says: which screens show, the top panel's buttons, the hidden parts.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    mut flow: ResMut<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    profile: Res<Profile>,
    ui: Res<Ui>,
    game: Res<Game>,
    (mut images, server): (Query<&mut ImageNode>, Res<AssetServer>),
    mut colors: Query<&mut TextColor>,
    account: Res<crate::account::Account>,
) {
    if !flow.dirty && !profile.is_changed() && !account.is_changed() {
        return;
    }
    let in_menu = matches!(flow.phase, Phase::Menu | Phase::Queue);
    let over = flow.over_match && flow.phase == Phase::Match;
    let current = flow.nav.current();
    for &(name, screen) in MENU_SCREENS {
        let Some(e) = screens.get(name) else { continue };
        let shown = match screen {
            Some(Screen::Settings) if over => true,
            Some(s) => in_menu && s == current,
            None if name == "top_panel" => (in_menu && current != Screen::EnterName) || over,
            None => true,
        };
        set_shown(&mut commands, &mut nodes, e, shown);
    }
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    if let Some(top) = tree("top_panel") {
        let f = current.flags();
        set_display(&mut nodes, top.get("Navigation"), f.navigation);
        set_display(&mut nodes, top.get("Navigation/BackButton"), f.back);
        set_display(&mut nodes, top.get("Navigation/HomeButton"), f.home);
        set_display(&mut nodes, top.get("SettingsButton"), f.settings);
        for p in TOP_HIDDEN {
            set_display(&mut nodes, top.get(p), false);
        }
    }
    // A name the server refused (taken): its reason where the question is (inferred; the original's names
    // were not unique).
    if let Some(en) = tree("enter_name") {
        let ask = account.name_error.as_deref().unwrap_or("What's your name?");
        set_text(&mut texts, &labels, en.get("Content (TMP)"), ask);
    }
    if let Some(lobby) = tree("lobby") {
        for p in LOBBY_HIDDEN {
            set_display(&mut nodes, lobby.get(p), false);
        }
        crate::quests::lobby_button(&mut nodes, lobby, account.signed_in());
        // The locker button is switched off in this build (skins moved to the champion screens,
        // which need the backend); it is the way to the locker here (inferred).
        set_display(&mut nodes, lobby.get("LockerButton"), true);
        // `ProfilePanelHandler`: the nickname, else "Click to change name"; the avatar shows the equipped
        // skin's thumbnail (`OnNoUserInfo`: `_defaultAvatarImage.SetSpriteAsync(GetSkinOrDefault(
        // GetEquippedSkin()).ThumbnailPath)`), not the loading spinner.
        let avatar = "TopLeftLayout/ProfilePanel/ProfileContainer/ProfileBg/AvatarBg";
        let at = |p: &str| lobby.get(&format!("{avatar}/{p}"));
        let named = profile.name.is_some();
        set_display(&mut nodes, at("NameText (TMP)"), named);
        set_display(&mut nodes, at("PlaceholderNameText (TMP)"), !named);
        set_text(
            &mut texts,
            &labels,
            at("NameText (TMP)"),
            profile.name.as_deref().unwrap_or(""),
        );
        set_display(&mut nodes, at("Avatar"), false);
        set_display(&mut nodes, at("AvatarDefault"), true);
        skin_avatar(&mut images, at("AvatarDefault"), &game, &profile, &server);
        // The selected mode on the mode button (`ChangeModeButton.UpdateButton`), with its wins
        // (`ShowWinCount`: "Wins: {0}", for modes that count, `matchui::counts`).
        let button = "BottomPanel/ChangeModeButtonChapter2/Button";
        let counted = game
            .data
            .modes
            .mode(&profile.mode)
            .is_some_and(crate::matchui::counts);
        set_display(
            &mut nodes,
            lobby.get(&format!("{button}/WinsCount")),
            counted,
        );
        if counted {
            let wins = profile.stats.victories_in(&[profile.mode.as_str()]);
            let template = ui.texts.entry("Change mode", WINS).unwrap_or("Wins: {0}");
            set_text(
                &mut texts,
                &labels,
                lobby.get(&format!("{button}/WinsCount/WinsText (TMP)")),
                &crate::ui::text::format(template, &[&wins.to_string()]),
            );
        }
        // No mode art (B-05): `ChangeModeButton.UpdateButton` only swaps `_image`'s sprite, and that image
        // (`ModeImg` #120460) is inactive in the scene with nothing that activates it (no code, no event), so
        // the original's lobby button shows the mode's name on its panel. Showing it drew the card art cut
        // off at the button's left edge.
        set_display(&mut nodes, lobby.get(&format!("{button}/ModeImg")), false);
        let mode_name = mode_display(&ui, &profile.mode);
        set_text(
            &mut texts,
            &labels,
            lobby.get("BottomPanel/ChangeModeButtonChapter2/Button/TitleStripe/ModeText (TMP)"),
            &mode_name,
        );
        // The party room's team dropdown (`UiManager`: shown with `CanSelectTeamInLobby`). There are no
        // party rooms here, so it shows alone in the lobby (the rest of `InPartyPanel` hidden) and the pick
        // goes with the queue (`Hello::team`); without a pick the room gives the player its open team
        // **(inferred)**.
        let pick = game
            .data
            .modes
            .mode(&profile.mode)
            .filter(|m| rusty1v1_sim::game::can_select_team_in_lobby(m));
        let panel = "RightSidePanel/LayoutHolder/InPartyPanel";
        set_display(&mut nodes, lobby.get(panel), pick.is_some());
        for x in ["CodePanel", "LeaveButton"] {
            set_display(&mut nodes, lobby.get(&format!("{panel}/{x}")), false);
        }
        if let Some(m) = pick {
            let n = m.number_of_teams.max(1) as u8;
            let t = profile.team.unwrap_or(0) % n;
            let label = lobby.get(&format!(
                "{panel}/TeamSelectPanel/TeamDropdown/LabelBox/Label"
            ));
            set_text(&mut texts, &labels, label, &team_label(t));
            if let Some(mut c) = label
                .and_then(|e| labels.get(e).ok())
                .and_then(|l| colors.get_mut(l.0).ok())
            {
                // `DropdownColors.SetCaptionColor`: `PlayerColors.GetPlayerColorByIndex(value)`.
                c.0 = crate::arena_board::color(t as usize, false);
            }
        }
    }
    flow.dirty = false;
}

/// The team dropdown's item for a team (`DropdownColors`: `PlayerColors.GetAllLocalizedColorNames`, the colour
/// of that index, as "<colour> Team" in the scene's options).
fn team_label(t: u8) -> String {
    crate::arena_board::team_name(t as usize)
}

/// A profile panel's avatar: the equipped skin's thumbnail (`ProfilePanelHandler`, `SkinProductData.ThumbnailPath`;
/// `skins.ron` `thumbnail`, cut into `ui/skins/` like the locker's items).
pub fn skin_avatar(
    images: &mut Query<&mut ImageNode>,
    e: Option<Entity>,
    game: &Game,
    profile: &Profile,
    server: &AssetServer,
) {
    let skins = &game.data.skins;
    let Some(skin) = skins.by_id(&crate::champions::worn(&game.data, profile)) else {
        return;
    };
    let path = format!("{}/skins/{}.png", crate::ui::ART, skin.thumbnail);
    if let Some(mut img) = e.and_then(|e| images.get_mut(e).ok()) {
        if img
            .image
            .path()
            .is_none_or(|p| p.path().to_str() != Some(path.as_str()))
        {
            img.image = server.load(path);
        }
    }
}

/// A mode's name as the mode cards show it (`ModesMenuSettings`' display names).
pub fn mode_display(ui: &Ui, mode: &str) -> String {
    ui.texts
        .modes
        .get(mode)
        .cloned()
        .unwrap_or_else(|| mode.to_owned())
}

/// Starts the selected mode: offline at once, online through the server's queue.
#[allow(clippy::too_many_arguments)]
pub fn play(
    commands: &mut Commands,
    flow: &mut Flow,
    game: &Game,
    setup: &MatchSetup,
    profile: &Profile,
    mode: &ModeInfo,
    purse: &crate::wallet::Purse,
    external: Option<&crate::external::ExternalMode>,
) {
    let name = profile.name.clone().unwrap_or_else(|| setup.name.clone());
    let skin = setup
        .cli_skin
        .as_deref()
        .and_then(|k| game.data.skins.find(k))
        .map_or_else(
            // The played champion's skin (the server holds every player to the same rule, Task 17).
            || crate::champions::worn(&game.data, profile),
            |s| s.id.clone(),
        );
    let champion = setup
        .cli_champion
        .as_deref()
        .or(profile.champion.as_deref())
        .unwrap_or_default();
    flow.mode = external.map_or_else(|| mode.mode_name.clone(), |e| e.id.clone());
    // An external mode plays its base row's rules in its own world, offline (`external.rs`).
    let setup_world = external.map(|e| {
        let mut s = rusty1v1_sim::WorldSetup::default();
        (e.world)(&mut s);
        s
    });
    let joining = if mode.is_offline || external.is_some() {
        match Joining::offline(
            &game.data,
            &mode.mode_name,
            setup.seed.unwrap_or(0),
            None,
            setup.netsim,
            &name,
            (
                &skin,
                profile.pickaxe.as_deref().unwrap_or_default(),
                champion,
            ),
            setup_world,
        ) {
            Ok(mut j) => {
                // The signed-in account's champion levels, as last fetched (Task 17).
                j.set_levels(
                    purse
                        .me
                        .as_ref()
                        .map(|w| w.levels.clone())
                        .unwrap_or_default(),
                );
                j
            }
            Err(e) => {
                commands.insert_resource(JoinFailed(e));
                return;
            }
        }
    } else {
        let url = server_url(setup, profile);
        info!("queueing for {} at {url} as {name:?}", mode.mode_name);
        Joining::online(
            // A LAN server's guest signs in with its token; behind Access the browser's cookie does.
            crate::net::connect(&crate::account::with_token(&url, profile)),
            &game.data,
            &name,
            (
                &skin,
                profile.pickaxe.as_deref().unwrap_or_default(),
                champion,
            ),
            &url,
            &mode.mode_name,
            profile
                .team
                .filter(|_| rusty1v1_sim::game::can_select_team_in_lobby(mode)),
            None,
        )
    };
    commands.insert_resource(joining);
    flow.phase = Phase::Queue;
    flow.dirty = true;
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    mut commands: Commands,
    mut clicked: MessageReader<Clicked>,
    mut flow: ResMut<Flow>,
    mut profile: ResMut<Profile>,
    game: Res<Game>,
    setup: Res<MatchSetup>,
    fields: Query<&TextField>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    joining: Option<ResMut<Joining>>,
    mut exit: MessageWriter<AppExit>,
    mut account: ResMut<crate::account::Account>,
    social: Res<crate::social::Social>,
    purse: Res<crate::wallet::Purse>,
    modes: Res<crate::external::GameModes>,
) {
    let mut joining = joining;
    for c in clicked.read() {
        let before = flow.nav.current();
        match (c.screen.as_str(), c.name()) {
            ("top_panel", "BackButton") => {
                flow.nav.back();
            }
            ("top_panel", "HomeButton") => {
                flow.nav.home();
            }
            ("top_panel", "SettingsButton") => {
                flow.nav.switch(Screen::Settings);
            }
            // In a party the leader's Play goes through the backend first (`social.rs`).
            ("lobby", "PlayButton") if flow.phase == Phase::Menu && !social.in_party() => {
                let mode = profile.mode.clone();
                let info = modes.info(&game.data, &mode);
                match info.filter(|_| playable(&modes, &mode)) {
                    // Still signing in: Play as soon as that is done (`play_again`, with the loader).
                    Some(m) if account.settling() && !m.is_offline => {
                        flow.mode = mode;
                        flow.play_again = Some(0.0);
                        flow.dirty = true;
                    }
                    Some(m) => {
                        let ext = modes.get(&mode);
                        play(
                            &mut commands,
                            &mut flow,
                            &game,
                            &setup,
                            &profile,
                            m,
                            &purse,
                            ext,
                        )
                    }
                    None => commands.insert_resource(JoinFailed(format!(
                        "{mode} is not playable in this version"
                    ))),
                }
            }
            ("lobby", "LabelBox" | "ArrowBox") if c.path.contains("TeamDropdown") => {
                // The dropdown's next team (`PartyRoomConnector.OnPlayerTeamChanged`).
                if let Some(m) = game.data.modes.mode(&profile.mode) {
                    let n = m.number_of_teams.max(1) as u8;
                    profile.team = Some(profile.team.map_or(0, |t| (t + 1) % n));
                }
            }
            ("lobby", "ChangeModeButtonChapter2") => {
                flow.nav.switch(Screen::ChooseMode);
            }
            ("lobby", "Button") if c.path.starts_with("LockerButton") => {
                flow.nav.switch(Screen::Locker);
            }
            ("lobby", "ProfilePanel") => {
                // `ProfilePanelHandler.SwitchToProfileScreen` (`profile_screen.rs`).
                flow.nav.switch(Screen::Profile);
            }
            ("lobby", "QuestsButton") if account.signed_in() => {
                flow.nav.switch(Screen::Quests);
            }
            ("lobby", "LeaderboardButton") if account.signed_in() => {
                flow.nav.switch(Screen::Leaderboards);
            }
            ("lobby", "QuitButton") => {
                exit.write(AppExit::Success);
            }
            ("enter_name", "Ok (Button)") => {
                let typed = screens
                    .get("enter_name")
                    .and_then(|e| trees.get(e).ok())
                    .and_then(|t| t.get("InputField (TMP)"))
                    .and_then(|e| fields.get(e).ok())
                    .map(|f| f.value.trim().to_owned())
                    .unwrap_or_default();
                if let Some(name) = rusty1v1_protocol::clean_name(&typed) {
                    // Signed in, the server takes it (unique, filtered) or says why not (`account.rs`).
                    if account.signed_in() {
                        account.rename(name);
                    } else {
                        profile.name = Some(name);
                    }
                    flow.nav.switch(Screen::Lobby);
                }
            }
            ("enter_name", "Skip (Button)") => {
                flow.nav.switch(Screen::Lobby);
            }
            ("loader", "CancelButton") => {
                if let Some(j) = joining.as_mut() {
                    j.leave();
                }
                commands.remove_resource::<Joining>();
                flow.phase = Phase::Menu;
                flow.play_again = None;
            }
            _ => {}
        }
        if flow.nav.current() != before {
            flow.dirty = true;
        }
    }
}

/// The loader over everything while queueing or joining: "Matchmaking..." with `players/max` and
/// Cancel for an online queue, "Loading..." otherwise (`LoaderUI`).
#[allow(clippy::too_many_arguments)]
fn loader(
    flow: Res<Flow>,
    joining: Option<Res<Joining>>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    ui: Res<Ui>,
) {
    let Some(tree) = screens.get("loader").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let waiting = flow.phase == Phase::Queue || flow.play_again.is_some();
    set_display(&mut nodes, tree.get("Loader"), waiting);
    if !waiting {
        return;
    }
    let status = joining.as_ref().map(|j| j.status().clone());
    let (text, counter, cancel) = match &status {
        Some(Status::Queued { players, max }) => (
            "Matchmaking...".to_owned(),
            format!("{players}/{max}"),
            true,
        ),
        Some(Status::Playing) => (
            "Get ready! Starting game...".to_owned(),
            String::new(),
            false,
        ),
        _ => ("Loading...".to_owned(), String::new(), joining.is_some()),
    };
    let at = |p: &str| tree.get(&format!("Loader/Content/{p}"));
    let _ = &ui;
    set_text(&mut texts, &labels, at("LoadingText (TMP)"), &text);
    set_text(
        &mut texts,
        &labels,
        at("ConnectionObjects/CounterText (TMP)"),
        &counter,
    );
    set_display(&mut nodes, at("ConnectionObjects/CancelButton"), cancel);
    set_display(&mut nodes, at("AutostartText (TMP)"), false);
}

/// The three loader circles turn (`loader-p-1..3`).
fn spin(
    time: Res<Time>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut t: Query<&mut bevy::ui::UiTransform>,
) {
    let Some(tree) = screens.get("loader").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    for (name, speed) in [("Circle1", 1.0), ("Circle2", -1.5), ("Circle3", 2.0)] {
        if let Some(mut x) = tree
            .get(&format!("Loader/Content/{name}"))
            .and_then(|e| t.get_mut(e).ok())
        {
            x.rotation = Rot2::radians(time.elapsed_secs() * speed * 3.0);
        }
    }
}

/// A failed join or queue goes back to the lobby with the reason under the Play button
/// (`UiManager.ShowPlayErrorText`).
#[allow(clippy::too_many_arguments)]
fn failed(
    mut commands: Commands,
    failed: Option<Res<JoinFailed>>,
    mut flow: ResMut<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    clicked: MessageReader<Clicked>,
) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let label = lobby.get("BottomPanel/PlayButtonParent/PlayButton/ErrorLabel");
    if let Some(f) = failed {
        flow.phase = Phase::Menu;
        flow.play_again = None;
        flow.dirty = true;
        set_display(&mut nodes, label, true);
        set_text(
            &mut texts,
            &labels,
            lobby.get("BottomPanel/PlayButtonParent/PlayButton/ErrorLabel/ErrorText (TMP)"),
            &f.0,
        );
        commands.remove_resource::<JoinFailed>();
    } else if !clicked.is_empty() {
        set_display(&mut nodes, label, false);
    }
}

/// Joined: the match takes the screen.
fn started(world: &mut World) {
    let queued = world
        .get_resource::<Flow>()
        .is_some_and(|f| f.phase == Phase::Queue);
    if !queued || !world.contains_resource::<Sim>() {
        return;
    }
    let before: Vec<Entity> = world.query::<Entity>().iter(world).collect();
    let mut flow = world.resource_mut::<Flow>();
    flow.phase = Phase::Match;
    flow.dirty = true;
    flow.before_match = before;
    info!("match: {}", flow.mode);
}

/// Leaves the match for the lobby (Continue, Exit) or for the queue again (Play again).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    ToLobby,
    PlayAgain,
}

/// Tears the match down: the server hears we left, the match's entities and state go.
fn leave(world: &mut World) {
    let Some(how) = world.resource_mut::<Messages<Leave>>().drain().last() else {
        return;
    };
    if let Some(mut sim) = world.remove_resource::<Sim>() {
        sim.leave();
    }
    world.remove_resource::<crate::scene::Avatars>();
    // The per-match state of the drawing modules starts over (they set up again on the next `Sim`).
    world.insert_resource(crate::pieces::PieceViews::default());
    world.insert_resource(crate::net::Tags::default());
    world.insert_resource(crate::edit::Editor::default());
    world.insert_resource(crate::fx::Toast::default());
    world.insert_resource(crate::fx::Tracers::default());
    world.insert_resource(crate::character::Cues::default());
    world.insert_resource(crate::character::Rigs::default());
    world.insert_resource(crate::scene::Hidden::default());
    world.insert_resource(crate::input::Controls::default());
    // An external mode's view and holds end with its match.
    world.insert_resource(crate::external::LiveEventView::default());
    world.insert_resource(crate::external::MatchGate::default());
    let keep: std::collections::HashSet<Entity> = world
        .resource::<Flow>()
        .before_match
        .iter()
        .copied()
        .collect();
    // New root entities are the match's; resources are entities too and stay.
    let roots: Vec<Entity> = world
        .query_filtered::<Entity, (Without<ChildOf>, Without<bevy::ecs::resource::IsResource>)>()
        .iter(world)
        .filter(|e| !keep.contains(e))
        .collect();
    for e in roots {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
    let mut flow = world.resource_mut::<Flow>();
    flow.phase = Phase::Menu;
    flow.over_match = false;
    flow.nav.home();
    flow.dirty = true;
    flow.before_match.clear();
    if how == Leave::PlayAgain {
        flow.play_again = Some(1.0);
    }
    info!(
        "back to the lobby{}",
        if how == Leave::PlayAgain {
            ", playing again"
        } else {
            ""
        }
    );
}

/// "Play again": the lobby with the loader on, then Play after 1 s (`Connector.WaitAndPlayAgain`).
fn play_again(
    mut commands: Commands,
    time: Res<Time>,
    mut flow: ResMut<Flow>,
    game: Res<Game>,
    setup: Res<MatchSetup>,
    profile: Res<Profile>,
    (account, purse, modes): (
        Res<crate::account::Account>,
        Res<crate::wallet::Purse>,
        Res<crate::external::GameModes>,
    ),
) {
    let Some(left) = flow.play_again else { return };
    let left = left - time.delta_secs();
    if left > 0.0 || account.settling() {
        flow.play_again = Some(left);
        return;
    }
    flow.play_again = None;
    // Signed in without a name (the name screen asks): no queue until there is one.
    if account.me.as_ref().is_some_and(|m| m.name.is_none()) {
        flow.dirty = true;
        return;
    }
    let mode = flow.mode.clone();
    if let Some(m) = modes.info(&game.data, &mode) {
        let ext = modes.get(&mode);
        play(
            &mut commands,
            &mut flow,
            &game,
            &setup,
            &profile,
            m,
            &purse,
            ext,
        );
    }
}

/// The menu's systems (the test driver clicks before them).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MenuSet;

/// Draws every screen of the UI over the game, or over black when there is no game.
#[derive(Component)]
struct UiCamera;

fn camera(mut commands: Commands) {
    commands.spawn((
        UiCamera,
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        bevy::ui::IsDefaultUiCamera,
        // The same multisampling as the game's camera (`scene.rs`): cameras that differ do not share
        // the window's image, and the UI camera, which does not clear during a match, would show its own.
        if cfg!(target_arch = "wasm32") {
            Msaa::Off
        } else {
            Msaa::Sample4
        },
    ));
}

/// The UI camera clears the window when no match draws it.
fn clear(mut cam: Query<&mut Camera, With<UiCamera>>, sim: Option<Res<Sim>>) {
    for mut c in &mut cam {
        let clears = !matches!(c.clear_color, ClearColorConfig::None);
        if clears == sim.is_some() {
            c.clear_color = if sim.is_some() {
                ClearColorConfig::None
            } else {
                ClearColorConfig::Custom(Color::BLACK)
            };
        }
    }
}

/// The boot screen (`InitialScene`'s `LoadingScreen`, `LoadingScreenManager`): the art loading behind a bar,
/// "Downloading Assets" then "Starting Game" (`LoadingScreenManager.cs:222-233, 364-379, 544`), until the
/// menu (or a developer override's match) takes over. The percentage beside the bar is a legacy `Text`,
/// which the converter does not carry.
#[derive(Resource)]
struct BootScreen(Entity);

/// The boot screen's texts (table `Loading screen`, `e4742c3d…`).
const BOOT_TEXTS: &str = "e4742c3d0fea4934e9895565174a7972";
const DOWNLOADING: u64 = 9798726873088;
const STARTING: u64 = 3257823031296;

#[allow(clippy::too_many_arguments)]
fn boot_screen(
    mut commands: Commands,
    flow: Res<Flow>,
    ui: Option<Res<Ui>>,
    screen: Option<Res<BootScreen>>,
    sim: Option<Res<Sim>>,
    server: Res<AssetServer>,
    canvas: Single<Entity, With<Canvas>>,
    progress: Option<Res<crate::boot::LoadProgress>>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
) {
    let Some(ui) = ui else { return };
    let booting = flow.phase == Phase::Boot && sim.is_none();
    match (screen, booting) {
        (None, true) => {
            if let Some(e) = ui.spawn(&mut commands, &server, "boot_loading", *canvas, true) {
                commands.insert_resource(BootScreen(e));
            }
        }
        (Some(s), false) => {
            commands.entity(s.0).despawn();
            commands.remove_resource::<BootScreen>();
        }
        (Some(s), true) => {
            let Ok(tree) = trees.get(s.0) else { return };
            let p = progress.map_or(0.0, |p| p.0).clamp(0.0, 1.0);
            if let Some(mut n) = tree
                .get("BG/Loading/LoadingFill")
                .and_then(|e| nodes.get_mut(e).ok())
            {
                n.right = Val::Percent((1.0 - p) * 100.0);
            }
            let key = if p < 1.0 { DOWNLOADING } else { STARTING };
            if let Some(t) = ui.texts.tables.get(BOOT_TEXTS).and_then(|t| t.get(&key)) {
                set_text(&mut texts, &labels, tree.get("BG/Text (TMP)"), t);
            }
        }
        (None, false) => {}
    }
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Flow>()
            .add_message::<Leave>()
            .add_systems(Startup, camera)
            .add_systems(Update, (open, clear, boot_screen).in_set(MenuSet))
            .add_systems(
                Update,
                (clicks, failed, loader, spin, play_again, show)
                    .chain()
                    .in_set(MenuSet)
                    .run_if(resource_exists::<Screens>),
            )
            .add_systems(Update, started)
            .add_systems(Last, leave);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_names_its_server() {
        assert_eq!(
            page_server("https:", "1v1.example.test"),
            "wss://1v1.example.test/ws"
        );
        assert_eq!(page_server("https:", "h.test:8443"), "wss://h.test:8443/ws");
        assert_eq!(
            page_server("http:", "10.0.0.5:9800"),
            "ws://10.0.0.5:9800/ws"
        );
        assert_eq!(page_server("http:", "localhost"), "ws://localhost/ws");
        assert_eq!(page_server("file:", ""), "ws://127.0.0.1:9800");
    }

    #[test]
    fn the_server_is_the_flag_else_the_setting_else_ours() {
        let setup = MatchSetup::default();
        let mut p = Profile::default();
        assert_eq!(server_url(&setup, &p), OUR_SERVER);
        p.server = "udp://203.0.113.5:9800".into();
        assert_eq!(server_url(&setup, &p), "udp://203.0.113.5:9800");
        p.server = "10.0.0.5:9800".into();
        assert_eq!(server_url(&setup, &p), "ws://10.0.0.5:9800");
        p.server = "wss://example.test/game".into();
        assert_eq!(server_url(&setup, &p), "wss://example.test/game");
        let flag = MatchSetup {
            connect: Some("ws://h:1".into()),
            ..MatchSetup::default()
        };
        assert_eq!(server_url(&flag, &p), "ws://h:1");
        let modes = crate::external::GameModes::default();
        let playable = |m| playable(&modes, m);
        assert!(playable("1v1") && playable("Practice") && playable("BoxFight_1v1"));
        assert!(
            playable("Showdown") && !playable("Gulag"),
            "Gulag: its scene is not in the build"
        );
    }
}
