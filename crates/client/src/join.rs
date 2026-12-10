//! Join by address (Task 15 B1, native only: the web build plays on its page's server). A "Join server" button on the
//! lobby opens a popup where the player types a server, `udp://host:port` (QUIC), `ws://host:port` or `host:port`; Join
//! makes it the server the menus play on (`Profile::server`, the settings' Server field: the same value, shown there
//! too) and presses Play, so the player queues on that server (`docs/port/selfhost.md`). The account follows the
//! server by itself (`account.rs`); Play waits until it has signed in there (`menu.rs`, `play_again`).
//!
//! No screen of the original joins a server by address (Photon picked the region, `docs/map/network.md`), so this is our
//! addition, drawn with the original's widgets **(inferred)**: the popup is a copy of `ConfirmationPopup` #70112 (title,
//! text, Yes / No, close button, darkener), its field and the lobby button copies of Party Up's party-code field
//! `InputField (TMP)` #302 and `JoinPartyButton` #270 (`RE/ui/MainMenu.tree.txt`), the original's own "type a code and
//! join" pair. The button sits where the original lobby had its login buttons (`LeftLayoutHolder` #23025, hidden here).
use bevy::prelude::*;
use rusty1v1_data::ui::UiRect as Rect;

use crate::account::{api_base, Account};
use crate::boot::MatchSetup;
use crate::menu::{server_url, set_display, set_shown, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Canvas, Clicked, Label, TextField, Tree, Ui};

const BUTTON: &str = "join_button";
const POPUP: &str = "join";
const FIELD: &str = "join_field";
const INPUT: &str = "InputField (TMP)";
const PLAY: &str = "BottomPanel/PlayButtonParent/PlayButton";
const HINT: &str = "Type the server's address:\nudp://host:9800, ws://host:9800 or host:9800";

/// The address a player typed as the server URL the menus play on: `udp://` (QUIC), `ws://`, `wss://`, or a bare
/// `host[:port]` (WebSocket, like the settings' field, `menu::server_url`). `udp://` and bare addresses without a port
/// get the server's default one; `ws://` / `wss://` keep the URL's own default (80 / 443).
pub fn parse(typed: &str) -> Result<String, &'static str> {
    let t = typed.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return Err("Type the server's address, e.g. udp://host:9800");
    }
    let (scheme, rest, bare) = match t.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r, false),
        None => ("ws".to_owned(), t, true),
    };
    if !matches!(scheme.as_str(), "udp" | "ws" | "wss") {
        return Err("Start the address with udp://, ws:// or wss://");
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    // `host:port`, `[v6]:port`; a bare IPv6 address without brackets has no port to find.
    let port = host
        .rsplit_once(':')
        .filter(|(h, _)| h.ends_with(']') || !h.contains(':'));
    let name = port.map_or(host, |p| p.0);
    if name.is_empty() || name == "[]" {
        return Err("Type the server's address, e.g. udp://host:9800");
    }
    let port = match port {
        Some((_, p)) => match p.parse::<u16>() {
            Ok(n) if n > 0 => format!(":{n}"),
            _ => return Err("The port must be a number from 1 to 65535"),
        },
        None if bare || scheme == "udp" => format!(":{}", rusty1v1_protocol::DEFAULT_PORT),
        None => String::new(),
    };
    Ok(format!("{scheme}://{name}{port}{tail}"))
}

#[derive(Resource, Default)]
struct Join {
    button: Option<Entity>,
    popup: Option<Entity>,
    /// The field's holder: `ui.rs` finds a field's text below its own path, so the field is not a tree's root.
    field: Option<Entity>,
    open: bool,
    /// Why the typed address was refused.
    error: Option<&'static str>,
    /// Joined: press Play once the account is on the new server.
    play: bool,
}

/// Spawns the button on the lobby and the popup (hidden) once the menu is up.
fn spawn(
    mut commands: Commands,
    mut join: ResMut<Join>,
    screens: Res<Screens>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    canvas: Single<Entity, With<Canvas>>,
) {
    let Some(lobby) = screens.get("lobby").filter(|_| join.button.is_none()) else {
        return;
    };
    let party = "Content/Party";
    // At `LeftLayoutHolder`'s place (top left, under the profile panel), three quarters of the party button's size.
    join.button = ui.spawn_part(
        &mut commands,
        &server,
        "party_up",
        &format!("{party}/JoinPartyButton"),
        BUTTON,
        lobby,
        |n| {
            n.rect = Rect {
                anchor_min: [0.0, 1.0],
                anchor_max: [0.0, 1.0],
                pos: [36.19, -190.3],
                size: [340.3, 86.27],
                pivot: [0.0, 1.0],
                ..n.rect
            };
            for t in n.children.iter_mut().flat_map(|b| &mut b.children) {
                t.rect.size = [303.75, 53.78];
            }
        },
    );
    let Some(popup) = ui.spawn_copy(
        &mut commands,
        &server,
        "confirmation",
        "",
        *canvas,
        None,
        POPUP,
    ) else {
        return;
    };
    commands.entity(popup).insert(Visibility::Hidden);
    join.popup = Some(popup);
    // Below the popup's text (#70116, centred 88 units above the middle), above its buttons; the popup is 1390 wide.
    join.field = ui.spawn_part(
        &mut commands,
        &server,
        "party_up",
        &format!("{party}/InputField (TMP)"),
        FIELD,
        popup,
        |n| {
            let mut field = n.clone();
            field.rect = Rect {
                anchor_min: [0.0, 0.0],
                anchor_max: [1.0, 1.0],
                pos: [0.0, 0.0],
                size: [0.0, 0.0],
                ..n.rect
            };
            n.name = "Holder".into();
            (n.image, n.input, n.scripts) = (None, false, Vec::new());
            n.children = vec![field];
            n.rect.pos = [0.0, -70.0];
            n.rect.size = [900.0, 115.03];
        },
    );
}

/// The popup's text field.
fn field(join: &Join, trees: &Query<&Tree>) -> Option<Entity> {
    trees.get(join.field?).ok()?.get(INPUT)
}

/// The lobby button, the popup's buttons and Enter in its field.
fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut join: ResMut<Join>,
    mut fields: Query<&mut TextField>,
    trees: Query<&Tree>,
    mut profile: ResMut<Profile>,
) {
    let input = field(&join, &trees);
    let mut submit = input
        .and_then(|e| fields.get(e).ok())
        .is_some_and(|f| f.submitted);
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            (BUTTON, _) => {
                join.open = true;
                join.error = None;
                if let Some(mut f) = input.and_then(|e| fields.get_mut(e).ok()) {
                    f.value.clear();
                    f.max = f.max.max(200);
                    f.focused = true;
                }
            }
            (POPUP, "CloseBtn" | "Darkener" | "DenyButton") => join.open = false,
            (POPUP, "ConfirmButton") => submit = true,
            _ => {}
        }
    }
    if !(submit && join.open) {
        return;
    }
    let typed = input
        .and_then(|e| fields.get(e).ok())
        .map(|f| f.value.clone())
        .unwrap_or_default();
    match parse(&typed) {
        Ok(url) => {
            info!("join: {url}");
            profile.server = url;
            join.open = false;
            join.play = true;
        }
        Err(why) => join.error = Some(why),
    }
}

/// Presses Play once the account has moved to the joined server (`account.rs` does when the server changes), so the
/// game connection carries that server's token.
fn play(
    mut join: ResMut<Join>,
    mut clicked: MessageWriter<Clicked>,
    account: Res<Account>,
    profile: Res<Profile>,
    setup: Res<MatchSetup>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
) {
    if !join.play || api_base(&server_url(&setup, &profile)).as_deref() != Some(account.base()) {
        return;
    }
    let Some(e) = screens
        .get("lobby")
        .and_then(|l| trees.get(l).ok())
        .and_then(|t| t.get(PLAY))
    else {
        return;
    };
    join.play = false;
    clicked.write(Clicked {
        screen: "lobby".into(),
        path: PLAY.into(),
        entity: e,
    });
}

/// The button on the lobby (not in a party: the party plays where its leader is), the popup over the menu only.
#[allow(clippy::too_many_arguments)]
fn paint(
    mut commands: Commands,
    mut join: ResMut<Join>,
    flow: Res<Flow>,
    social: Res<crate::social::Social>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
) {
    let in_menu = flow.phase == Phase::Menu && flow.nav.current() == Screen::Lobby;
    join.open &= in_menu;
    set_display(&mut nodes, join.button, in_menu && !social.in_party());
    if let Some(e) = join.popup {
        set_shown(&mut commands, &mut nodes, e, join.open);
    }
    let get = |tree: Option<Entity>, path: &str| {
        tree.and_then(|e| trees.get(e).ok())
            .and_then(|t| t.get(path))
    };
    let mut text = |e, s: &str| set_text(&mut texts, &labels, e, s);
    text(get(join.button, "Button/ButtonText (TMP)"), "Join server");
    text(get(join.popup, "Popup/Title/Text (TMP)"), "Join a server");
    text(
        get(join.popup, "Popup/Text (TMP)"),
        join.error.unwrap_or(HINT),
    );
    text(
        get(join.popup, "Popup/ButtonsHolder/ConfirmButton/Text"),
        "Join",
    );
    text(
        get(join.popup, "Popup/ButtonsHolder/DenyButton/Text"),
        "Cancel",
    );
    text(
        get(join.field, &format!("{INPUT}/Text Area/Placeholder")),
        "udp://host:9800",
    );
}

pub struct JoinPlugin;

impl Plugin for JoinPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Join>().add_systems(
            Update,
            (
                spawn
                    .run_if(resource_exists::<Screens>)
                    .run_if(resource_exists::<Ui>),
                (clicks, play, paint)
                    .chain()
                    .run_if(resource_exists::<Screens>),
            )
                .chain()
                .before(crate::menu::MenuSet),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn addresses_become_server_urls() {
        assert_eq!(
            parse(" udp://10.0.0.5:9800 ").unwrap(),
            "udp://10.0.0.5:9800"
        );
        assert_eq!(
            parse("udp://example.test").unwrap(),
            "udp://example.test:9800"
        );
        assert_eq!(parse("UDP://h:1").unwrap(), "udp://h:1");
        assert_eq!(
            parse("example.test:9900").unwrap(),
            "ws://example.test:9900"
        );
        assert_eq!(parse("example.test").unwrap(), "ws://example.test:9800");
        assert_eq!(parse("ws://h:9800/ws").unwrap(), "ws://h:9800/ws");
        assert_eq!(parse("ws://h").unwrap(), "ws://h");
        assert_eq!(
            parse("wss://1v1.example.test/ws").unwrap(),
            "wss://1v1.example.test/ws"
        );
        assert_eq!(parse("udp://[::1]:9800").unwrap(), "udp://[::1]:9800");
        assert_eq!(parse("[::1]").unwrap(), "ws://[::1]:9800");
    }

    #[test]
    fn bad_addresses_are_refused() {
        for bad in [
            "",
            "   ",
            "http://h:9800",
            "udp://",
            "udp://:9800",
            "h:0",
            "h:99999",
            "h:port",
            "my server",
            "ws:///ws",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
