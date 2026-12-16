//! The account dialog (`docs/port/backend.md` §3b, Super's decision 2026-12-15): sign in with Google, Discord or
//! GitHub, link more, unlink, delete the account, and the server's privacy page. The original put its Google/Apple
//! sign-in on the Profile screen (`ProfilePanel/GooglePlayLogin`, `MobileLogin/Login`, phones only) and its deletion
//! behind a popup with a countdown and a typed word (`DeleteAccountPopup`, in no scene of this build); here an
//! "Account" button on the Profile screen (a copy of its `Logout`, #99724, at the header's right) opens a copy of
//! `ConfirmationPopup` (#70112, as the recovery code's dialog) with a row per provider the server has on, and the
//! deletion asks twice. The provider buttons follow each brand's rules: Google's official "Sign in with Google"
//! button, Discord's white mark on Blurple, GitHub's white mark on its dark grey (`src/brand/`, LICENSING.md).
//! A provider already linked to another account opens the dialog's choice anywhere in the menus.
use bevy::asset::{embedded_asset, embedded_path, AssetPath};
use bevy::prelude::*;

use crate::account::{provider_name, Account, Job, PROVIDERS};
use crate::menu::{set_display, set_shown, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::{Canvas, Clicked, Label, Tree, Ui};

const BUTTON: &str = "profile_account_button";
const POPUP: &str = "account_popup";
const PRIVACY: &str = "account_privacy";
/// Brand rows: `account_<provider>`; unlink rows: `account_unlink_<provider>`.
const ROW: &str = "account_";
const UNLINK: &str = "account_unlink_";

#[derive(Debug, Clone, PartialEq, Default)]
enum View {
    #[default]
    Closed,
    Main,
    /// "Unlink <p>?" for the account's last provider.
    UnlinkLast(String),
    /// The two steps of "Delete account".
    Delete(u8),
    Conflict,
}

#[derive(Default)]
struct State {
    root: Option<Entity>,
    button: Option<Entity>,
    popup: Option<Entity>,
    privacy: Option<Entity>,
    /// Per provider: (its brand button, its unlink button, dressed with the brand's art).
    rows: Vec<(String, Entity, Entity, bool)>,
    view: View,
}

/// A row of the popup (1390 × 914): 405 × 90 (Google's button's 4.5 : 1), `y` from its centre.
fn row_rect(y: f32) -> rusty1v1_data::ui::UiRect {
    rusty1v1_data::ui::UiRect {
        anchor_min: [0.5, 0.5],
        anchor_max: [0.5, 0.5],
        pos: [0.0, y],
        size: [405.0, 90.0],
        pivot: [0.5, 0.5],
        scale: [1.0, 1.0],
        rotation: 0.0,
    }
}

/// The brand's background (sRGB): Google's button is its own image on white, Discord's Blurple, GitHub's grey.
fn brand_color(p: &str) -> [f32; 4] {
    match p {
        "discord" => [0.345, 0.396, 0.949, 1.0],
        "github" => [0.141, 0.161, 0.184, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

/// What the dialog says.
fn text(view: &View, acc: &Account, profile: &Profile) -> (String, String) {
    let name = profile.name.as_deref().unwrap_or("this account");
    let code = crate::account::shown_code(acc, profile);
    let keep = match &code {
        Some(c) => format!("its recovery code: {c}"),
        None => "its recovery code (Profile, \"New recovery code\")".into(),
    };
    match view {
        View::Main | View::Closed => {
            let mut lines = Vec::new();
            if !acc.signed_in() && acc.providers.is_empty() {
                lines.push("No connection to the server: signing in needs it.".to_owned());
            } else if !acc.signed_in() {
                lines.push("Sign in to play your account on this device.".into());
            } else if acc.providers.is_empty() {
                lines.push("This server has no sign-in providers: your recovery code is your way in.".into());
            } else {
                let links = acc.me.as_ref().map(|m| m.links.clone()).unwrap_or_default();
                lines.push(if links.is_empty() {
                    "Link a sign-in to play this account on any device. Your progress stays.".into()
                } else {
                    let names: Vec<&str> = links.iter().map(|l| provider_name(l)).collect();
                    format!("Signed in with {}.", names.join(", "))
                });
            }
            match (acc.job(), &acc.notice) {
                (Some(Job::SignIn), _) => lines.push("Finish signing in in your browser...".into()),
                (Some(_), _) => lines.push("One moment...".into()),
                (None, Some(Ok(t))) => lines.push(t.clone()),
                (None, Some(Err(e))) => lines.push(format!("Not done: {e}")),
                (None, None) => {}
            }
            ("Account".into(), lines.join("\n"))
        }
        View::UnlinkLast(p) => (
            format!("Unlink {}", provider_name(p)),
            format!(
                "Unlink {}? It is this account's last sign-in: on another device, only {keep} gets you in.",
                provider_name(p)
            ),
        ),
        View::Delete(0) => (
            "Delete account".into(),
            format!(
                "Delete \"{name}\" and everything in it: stats, trophies, quests, battle pass, friends, party and \
                 sign-ins? Friends lose you from their lists. This cannot be undone."
            ),
        ),
        View::Delete(_) => (
            "Delete account".into(),
            format!("Really delete \"{name}\"? Last chance: nothing can bring it back."),
        ),
        View::Conflict => {
            let c = acc.conflict.clone().unwrap_or_default();
            (
                "Already linked".into(),
                format!(
                    "That {} sign-in belongs to another account, \"{}\". Use that account on this device? This \
                     device's current account stays reachable with {keep}.",
                    provider_name(&c.provider),
                    c.name.as_deref().unwrap_or("no name yet"),
                ),
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dialog(
    mut commands: Commands,
    mut clicked: MessageReader<Clicked>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    (mut nodes, mut texts, labels): (Query<&mut Node>, Query<&mut Text>, Query<&Label>),
    profile: Res<Profile>,
    mut account: ResMut<Account>,
    (ui, server): (Res<Ui>, Res<AssetServer>),
    canvas: Single<Entity, With<Canvas>>,
    mut state: Local<State>,
) {
    let Some(root) = screens.get("profile") else {
        return;
    };
    if state.root != Some(root) {
        state.root = Some(root);
        // The header's right, left of Home.
        state.button = ui.spawn_part(
            &mut commands,
            &server,
            "profile",
            "Logout",
            BUTTON,
            root,
            |n| {
                n.active = true;
                n.rect.anchor_min = [1.0, 1.0];
                n.rect.anchor_max = [1.0, 1.0];
                n.rect.pivot = [1.0, 1.0];
                n.rect.pos = [-250.0, -45.0];
                n.rect.size = [300.0, 90.0];
            },
        );
        // The popup with its text higher and its buttons lower, to make room for the provider rows.
        state.popup = ui.spawn_part(
            &mut commands,
            &server,
            "confirmation",
            "",
            POPUP,
            *canvas,
            |n| {
                let Some(p) = n.children.iter_mut().find(|c| c.name == "Popup") else {
                    return;
                };
                for c in &mut p.children {
                    match c.name.as_str() {
                        "Text (TMP)" => {
                            c.rect.pos = [0.0, 215.0];
                            c.rect.size = [-160.0, 165.0];
                            if let Some(t) = &mut c.text {
                                t.size = t.size.min(36.0);
                                t.auto_size = Some([20.0, 36.0]);
                            }
                        }
                        "ButtonsHolder" => c.rect.pos = [0.0, 140.0],
                        _ => {}
                    }
                }
            },
        );
        if let Some(p) = state.popup {
            commands.entity(p).insert(Visibility::Hidden);
        }
        state.rows.clear();
    }
    let get =
        |e: Option<Entity>, path: &str| e.and_then(|e| trees.get(e).ok()).and_then(|t| t.get(path));
    // The rows and the privacy button go into the popup once it is there.
    if let (true, Some(inner)) = (state.privacy.is_none(), get(state.popup, "Popup")) {
        state.privacy = ui.spawn_part(
            &mut commands,
            &server,
            "profile",
            "Logout",
            PRIVACY,
            inner,
            |n| {
                n.active = true;
                n.rect.anchor_min = [0.0, 1.0];
                n.rect.anchor_max = [0.0, 1.0];
                n.rect.pivot = [0.0, 0.5];
                n.rect.pos = [40.0, -76.0];
                n.rect.size = [240.0, 70.0];
            },
        );
    }
    if let Some(inner) = get(state.popup, "Popup").filter(|_| state.rows.len() != PROVIDERS.len()) {
        state.rows.clear();
        for (i, p) in PROVIDERS.iter().enumerate() {
            let rect = row_rect(70.0 - 100.0 * i as f32);
            let brand = ui.spawn_part(
                &mut commands,
                &server,
                "profile",
                "Logout",
                &format!("{ROW}{p}"),
                inner,
                |n| {
                    n.active = true;
                    n.rect = rect;
                    if let Some(b) = &mut n.button {
                        b.hover = None;
                    }
                    for c in &mut n.children {
                        if let Some(img) = &mut c.image {
                            img.sprite = None;
                            img.color = brand_color(p);
                        }
                        // The text right of the mark.
                        for t in &mut c.children {
                            t.rect.anchor_min = [0.24, 0.0];
                            t.rect.anchor_max = [0.97, 1.0];
                            t.rect.pos = [0.0, 0.0];
                            t.rect.size = [0.0, 0.0];
                            if let Some(text) = &mut t.text {
                                text.size = 32.0;
                                text.auto_size = Some([18.0, 32.0]);
                                text.color = [1.0, 1.0, 1.0, 1.0];
                                text.shadow = None;
                            }
                        }
                    }
                },
            );
            let unlink = ui.spawn_part(
                &mut commands,
                &server,
                "profile",
                "Logout",
                &format!("{UNLINK}{p}"),
                inner,
                |n| {
                    n.active = true;
                    n.rect = rect;
                },
            );
            if let (Some(b), Some(u)) = (brand, unlink) {
                state.rows.push(((*p).to_owned(), b, u, false));
            }
        }
    }
    // Each brand's art, once its tree is there: Google's whole button; the others' marks left of the text.
    for (p, b, _, dressed) in &mut state.rows {
        let Some(button) = get(Some(*b), "Button") else {
            continue;
        };
        if *dressed {
            continue;
        }
        *dressed = true;
        let path = match p.as_str() {
            "google" => embedded_path!("brand/google.png"),
            "discord" => embedded_path!("brand/discord.png"),
            _ => embedded_path!("brand/github.png"),
        };
        let art: Handle<Image> =
            server.load(AssetPath::from_path_buf(path).with_source("embedded"));
        if p == "google" {
            commands.entity(button).insert(ImageNode::new(art));
            set_display(&mut nodes, get(Some(*b), "Button/LogoutText (TMP)"), false);
        } else {
            commands.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(5.0),
                    top: Val::Percent(22.0),
                    height: Val::Percent(56.0),
                    ..default()
                },
                ImageNode::new(art),
                ChildOf(button),
            ));
        }
    }

    let in_menus = flow.phase == Phase::Menu;
    // A conflict opens the choice wherever the player is in the menus (the web page came back from the provider).
    if account.conflict.is_some() && state.view != View::Conflict && in_menus {
        state.view = View::Conflict;
    }
    // A result that arrives with the dialog closed (a sign-in, after the web page came back) opens it.
    if state.view == View::Closed && account.notice.is_some() && in_menus {
        state.view = View::Main;
    }
    let links = account
        .me
        .as_ref()
        .map(|m| m.links.clone())
        .unwrap_or_default();
    // A real click on a button of the popup also lands on the darkener behind it: that one only counts alone.
    let clicks: Vec<&Clicked> = clicked.read().collect();
    let alone = clicks.len() == 1;
    for c in clicks
        .into_iter()
        .filter(|c| alone || c.name() != "Darkener")
    {
        let screen = c.screen.as_str();
        match (screen, c.name(), state.view.clone()) {
            (BUTTON, ..) => state.view = View::Main,
            (PRIVACY, ..) => {
                if let Some(u) = account.privacy_url() {
                    crate::oauth::open_page(&u);
                }
            }
            (POPUP, "CloseBtn" | "Darkener", View::Conflict)
            | (POPUP, "DenyButton", View::Conflict) => {
                account.stay();
                state.view = View::Main;
            }
            (POPUP, "ConfirmButton", View::Conflict) => {
                account.use_other();
                state.view = View::Main;
            }
            (POPUP, "CloseBtn" | "Darkener", _) | (POPUP, "ConfirmButton", View::Main) => {
                account.notice = None;
                state.view = View::Closed;
            }
            (POPUP, "DenyButton", View::Main) if account.signed_in() => {
                state.view = View::Delete(0)
            }
            (POPUP, "DenyButton", View::Delete(0)) => state.view = View::Delete(1),
            (POPUP, "DenyButton", View::Delete(_)) => {
                account.delete(&profile);
                state.view = View::Main;
            }
            (POPUP, "DenyButton", View::UnlinkLast(p)) => {
                account.unlink(&profile, &p);
                state.view = View::Main;
            }
            (POPUP, "ConfirmButton", _) => state.view = View::Main,
            (s, ..) if s.starts_with(UNLINK) && state.view == View::Main => {
                let p = &s[UNLINK.len()..];
                if links.len() == 1 {
                    state.view = View::UnlinkLast(p.to_owned());
                } else {
                    account.unlink(&profile, p);
                }
            }
            (s, ..) if state.view == View::Main => {
                // A brand row (`account_<provider>`); the popup's own names were matched above.
                if let Some(p) = s.strip_prefix(ROW).filter(|p| PROVIDERS.contains(p)) {
                    account.sign_in(&profile, p);
                }
            }
            _ => {}
        }
    }
    // It covers the menus (its darkener), so only leaving them closes it: a result may open it over any screen.
    if !in_menus {
        state.view = View::Closed;
    }
    set_display(
        &mut nodes,
        state.button,
        account.signed_in() || !account.base().is_empty(),
    );
    let mut put = |e, s: &str| set_text(&mut texts, &labels, e, s);
    put(get(state.button, "Button/LogoutText (TMP)"), "Account");
    put(get(state.privacy, "Button/LogoutText (TMP)"), "Privacy");
    let Some(popup) = state.popup else { return };
    let open = state.view != View::Closed;
    set_shown(&mut commands, &mut nodes, popup, open);
    if !open {
        return;
    }
    let (title, body) = text(&state.view, &account, &profile);
    put(get(state.popup, "Popup/Title/Text (TMP)"), &title);
    put(get(state.popup, "Popup/Text (TMP)"), &body);
    let (deny, confirm) = match &state.view {
        View::Main => ("Delete account", "Done"),
        View::UnlinkLast(_) => ("Unlink", "Cancel"),
        View::Delete(0) => ("Delete", "Cancel"),
        View::Delete(_) => ("Delete forever", "Keep it"),
        View::Conflict => ("Stay here", "Use that account"),
        View::Closed => ("", ""),
    };
    put(
        get(state.popup, "Popup/ButtonsHolder/DenyButton/Text"),
        deny,
    );
    put(
        get(state.popup, "Popup/ButtonsHolder/ConfirmButton/Text"),
        confirm,
    );
    let busy = account.job().is_some();
    set_display(
        &mut nodes,
        get(state.popup, "Popup/ButtonsHolder/DenyButton"),
        !busy && (state.view != View::Main || account.signed_in()),
    );
    let main = state.view == View::Main;
    for (p, b, u, _) in &state.rows {
        // Not signed in (no guest account here) but the server answered: a sign-in makes or finds the account.
        let on = main && !busy && account.providers.contains(p);
        let linked = links.contains(p);
        set_display(&mut nodes, Some(*b), on && !linked);
        set_display(&mut nodes, Some(*u), on && linked);
        let label = format!("Unlink {}", provider_name(p));
        set_text(
            &mut texts,
            &labels,
            get(Some(*u), "Button/LogoutText (TMP)"),
            &label,
        );
        let label = format!("Sign in with {}", provider_name(p));
        if p != "google" {
            set_text(
                &mut texts,
                &labels,
                get(Some(*b), "Button/LogoutText (TMP)"),
                &label,
            );
        }
    }
    set_display(
        &mut nodes,
        state.privacy,
        main && account.privacy_url().is_some(),
    );
}

pub struct AccountDialogPlugin;

impl Plugin for AccountDialogPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "brand/google.png");
        embedded_asset!(app, "brand/discord.png");
        embedded_asset!(app, "brand/github.png");
        app.add_systems(
            Update,
            dialog
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_says_what_will_happen() {
        let mut acc = Account::default();
        let p = Profile {
            name: Some("Super".into()),
            ..Default::default()
        };
        let (_, t) = text(&View::Main, &acc, &p);
        assert!(t.contains("No connection"), "{t}");
        let (_, t) = text(&View::Delete(0), &acc, &p);
        assert!(
            t.contains("\"Super\"") && t.contains("cannot be undone"),
            "{t}"
        );
        assert!(text(&View::Delete(1), &acc, &p).1.contains("Last chance"));
        assert!(text(&View::UnlinkLast("github".into()), &acc, &p)
            .1
            .contains("last sign-in"));
        acc.conflict = Some(rusty1v1_protocol::api::OAuthConflict {
            provider: "discord".into(),
            name: Some("Owner".into()),
            login: "x".into(),
        });
        let (title, t) = text(&View::Conflict, &acc, &p);
        assert_eq!(title, "Already linked");
        assert!(
            t.contains("Discord") && t.contains("\"Owner\"") && t.contains("recovery code"),
            "{t}"
        );
    }
}
