//! The Profile screen (`ProfileScreen` #147, `docs/port/ui.md` §3, `docs/port/backend.md` §9): the player's
//! panel (avatar, name, the pencil that renames in place) and six stats (`Categories`, `AchievementItem`s). The
//! lobby's profile panel opens it (`ProfilePanelHandler.SwitchToProfileScreen`). The stats are the account's
//! when signed in (the game server's, `account.rs` copies them into the profile) and the local profile's
//! offline; the original showed zeros without its servers and did not open the screen at all (inferred
//! deviation: our offline profile keeps stats, `ui.md` §7).
use bevy::prelude::*;
use rusty1v1_protocol::api::Stats;

use crate::account::Account;
use crate::menu::{set_display, set_text, Flow, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Label, TextField, Tree, Ui};

/// Where every name field stops and what a shown name is cut to (`ProfilePanelHandler.TruncateName`): 21, not
/// the original's `m_CharacterLimit: 12` (`EnterNameScreen` #60747, profile panels #24617, #57523), Super's decision.
pub const NAME_LIMIT: usize = rusty1v1_protocol::MAX_NAME;

const AVATAR: &str = "ProfilePanel/ProfileContainer/ProfileBg/AvatarBg";
const INPUT: &str = "ProfilePanel/ProfileContainer/InputField (TMP)";

/// The `_gameModeNames` of the scene's `VictoriesAmountItemHandler` / `VictoriesPercentageItemHandler`s.
const ONE_V_ONE: &[&str] = &["1v1_Competitive", "1v1_Clash"];
const SHOWDOWN: &[&str] = &["GrandBattleRoyale", "Showdown"];

/// What an `AchievementItem` shows (its handler).
enum Item {
    Victories(&'static [&'static str]),
    Percent(&'static [&'static str]),
    Kills,
    KillDeath,
}

/// `Categories`' six items in the scene's order: 1v1 Victories (#47), Showdown Victories (#43599), Total
/// Kills (#43591), 1v1 Victories % (#43609), Showdown Victories % (#43597), Kill/Death (#43590).
const ITEMS: [Item; 6] = [
    Item::Victories(ONE_V_ONE),
    Item::Victories(SHOWDOWN),
    Item::Kills,
    Item::Percent(ONE_V_ONE),
    Item::Percent(SHOWDOWN),
    Item::KillDeath,
];

/// `GeneralDataModel.GetStats` (`DEC/GeneralDataModel.cs:181-201`): every mode whose name **contains** one of
/// `modes` (so `1v1_Competitive` also counts `BoxFight_1v1_Competitive`).
fn sum(by_mode: &std::collections::BTreeMap<String, u32>, modes: &[&str]) -> u32 {
    modes
        .iter()
        .map(|m| {
            by_mode
                .iter()
                .filter(|(k, _)| k.contains(m))
                .map(|(_, n)| n)
                .sum::<u32>()
        })
        .sum()
}

/// `GetTextValue` of the item's handler (`DEC/VictoriesAmountItemHandler.cs`,
/// `VictoriesPercentageItemHandler.cs`, `TotalKillsItemHandler.cs`, `KDItemHandler.cs`).
fn value(item: &Item, s: &Stats) -> String {
    match item {
        Item::Victories(m) => sum(&s.victories, m).to_string(),
        Item::Percent(m) => {
            let (won, lost) = (sum(&s.victories, m), sum(&s.defeats, m));
            if won + lost == 0 {
                "0.0 %".into()
            } else {
                format!("{:.1} %", won as f32 / (won + lost) as f32 * 100.0)
            }
        }
        Item::Kills => s.total_kills.to_string(),
        Item::KillDeath => match (s.total_kills, s.total_deaths) {
            (0, _) => "0.0".into(),
            (k, 0) => format!("{k}.0"),
            (k, d) => format!("{:.1}", k as f32 / d as f32),
        },
    }
}

/// The first node named `name` under `e` (the six `Category` items share their paths, so the tree's path map
/// only knows the first).
fn find(
    e: Entity,
    name: &str,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<Entity> {
    if names.get(e).is_ok_and(|n| n.as_str() == name) {
        return Some(e);
    }
    children
        .get(e)
        .ok()?
        .iter()
        .find_map(|c| find(c, name, children, names))
}

/// The name field is open (`StartEditName` until `OnEndNameEdit`), and the name it started from.
#[derive(Default)]
struct Editing(Option<String>);

#[allow(clippy::too_many_arguments)]
fn screen(
    mut clicked: MessageReader<Clicked>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut fields: Query<&mut TextField>,
    (mut nodes, mut texts, labels): (Query<&mut Node>, Query<&mut Text>, Query<&Label>),
    (children, names): (Query<&Children>, Query<&Name>),
    mut profile: ResMut<Profile>,
    mut account: ResMut<Account>,
    keys: Res<ButtonInput<KeyCode>>,
    (ui, mut fonts): (Res<Ui>, Query<&mut TextFont>),
    (mut images, game, server): (
        Query<&mut ImageNode>,
        Res<crate::boot::Game>,
        Res<AssetServer>,
    ),
    mut editing: Local<Editing>,
) {
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    // Every name field stops at the name limit.
    for (screen, path) in [("profile", INPUT), ("enter_name", "InputField (TMP)")] {
        if let Some(mut f) = tree(screen)
            .and_then(|t| t.get(path))
            .and_then(|e| fields.get_mut(e).ok())
        {
            if f.max != NAME_LIMIT {
                f.max = NAME_LIMIT;
            }
        }
    }
    let Some(t) = tree("profile") else { return };
    let field = t.get(INPUT);
    for c in clicked.read().filter(|c| c.screen == "profile") {
        // The pencil (`EditButton` → `StartEditName`): the field over the name, filled with it, selected.
        // The panel's own click is `SwitchToProfileScreen`: already here.
        if c.name() == "EditButton" {
            if let Some(mut f) = field.and_then(|e| fields.get_mut(e).ok()) {
                f.value = profile.name.clone().unwrap_or_default();
                f.focused = true;
                editing.0 = Some(f.value.clone());
            }
        }
    }
    // `OnEndNameEdit`: Enter, a click elsewhere or leaving the screen ends it; Escape gives the old text back
    // (`TMP_InputField`'s restore on escape). The server filters and keeps names unique when signed in
    // (`PUT /me/name`; a refusal opens the name screen with the reason, `account.rs`); offline the name is the
    // device's (inferred: offline renames, the original needed a login, `EditName`'s `LimitedFeatureButton`).
    if let (Some(old), Some(mut f)) = (&editing.0, field.and_then(|e| fields.get_mut(e).ok())) {
        let here = flow.nav.current() == Screen::Profile;
        if f.submitted || !f.focused || !here {
            let typed = if keys.just_pressed(KeyCode::Escape) {
                old.clone()
            } else {
                std::mem::take(&mut f.value)
            };
            f.focused = false;
            // Empty: nothing is sent (`Connector.OnPlayerNameChanged` skips it) and the name stays.
            if let Some(name) = rusty1v1_protocol::clean_name(&typed) {
                if profile.name.as_deref() != Some(name.as_str()) {
                    if account.signed_in() {
                        account.rename(name);
                    } else {
                        profile.name = Some(name);
                    }
                }
            }
            editing.0 = None;
        }
    }
    if flow.nav.current() != Screen::Profile {
        return;
    }
    let at = |p: &str| t.get(&format!("{AVATAR}/{p}"));
    // `ProfilePanelHandler.SetName`: the (truncated) name, else "Click to change name"; both hidden under the
    // open field.
    let open = editing.0.is_some();
    let name: Option<String> = profile
        .name
        .as_ref()
        .map(|n| n.chars().take(NAME_LIMIT).collect());
    set_display(&mut nodes, field, open);
    // The field's text is TMP auto-sized (20..60) to its small box.
    let text = format!("{INPUT}/Text Area/Text");
    let typed = field
        .and_then(|e| fields.get(e).ok())
        .map(|f| f.value.clone());
    if let (Some(n), Some(typed)) = (ui.node("profile", &text), typed) {
        if let Some(range) = n.text.as_ref().and_then(|t| t.auto_size) {
            let size = crate::settings::fit_size(&format!("{typed}|"), n.rect.size.into(), range);
            crate::settings::fit(&mut fonts, &labels, t.get(&text), size);
        }
    }
    set_display(&mut nodes, at("NameText (TMP)"), !open && name.is_some());
    set_display(
        &mut nodes,
        at("PlaceholderNameText (TMP)"),
        !open && name.is_none(),
    );
    set_text(
        &mut texts,
        &labels,
        at("NameText (TMP)"),
        name.as_deref().unwrap_or(""),
    );
    // As the lobby's panel: the equipped skin's thumbnail (`menu::skin_avatar`).
    set_display(&mut nodes, at("Avatar"), false);
    set_display(&mut nodes, at("AvatarDefault"), true);
    crate::menu::skin_avatar(&mut images, at("AvatarDefault"), &game, &profile, &server);
    // Google linking: not here. `MobileLogin` (phone sign-in, mobile only) carries the recovery code's sign-in
    // instead (`recovery`).
    set_display(&mut nodes, t.get("ProfilePanel/GooglePlayLogin"), false);
    // `DebugInfo.OnEnable`: "Version: <version>"; its ID row shows the recovery code (`recovery`), no copy button.
    set_text(
        &mut texts,
        &labels,
        t.get("Debug/VersionText (TMP)"),
        &match crate::account::recovery_code(&profile, account.base()) {
            // With a recovery code (`recovery`): what the ID below it is for.
            Some(_) if account.signed_in() => {
                format!("Version: {} ({HINT})", env!("CARGO_PKG_VERSION"))
            }
            _ => format!("Version: {}", env!("CARGO_PKG_VERSION")),
        },
    );
    set_display(&mut nodes, t.get("Debug/CopyUidButton"), false);
    // `AchievementItem.UpdateValue` for each item, in the scene's order.
    let Some(categories) = t.get("Categories").and_then(|e| children.get(e).ok()) else {
        return;
    };
    for (item, category) in ITEMS.iter().zip(categories.iter()) {
        let amount = find(category, "AmountText (TMP)", &children, &names);
        set_text(&mut texts, &labels, amount, &value(item, &profile.stats));
    }
}

/// The recovery code (`docs/port/backend.md` §3), in the original's places for an account on this screen: the code
/// where `DebugInfo` shows the user id (`Debug/ID` #110 and its text, "ID:"; what it is for after the version), and
/// signing in with a code where the
/// panel's sign-in buttons are (`ProfilePanel/MobileLogin/Login` #81463, Google and Apple on phones): a copy of
/// the panel's name field (`InputField (TMP)` #57523) and of the screen's `Logout` button (#99724) as "Sign in".
/// Signed in only (a code is this device's token on this server). No copy button: no clipboard here.
const LOGIN: &str = "ProfilePanel/MobileLogin/Login";
const CODE_FIELD: &str = "profile_code_field";
const CODE_BUTTON: &str = "profile_code_button";
const HINT: &str = "save your ID to sign in on another device";
const ASK: &str = "Code from another device";

#[derive(Default)]
struct Recovery {
    /// The profile tree the copies were made for, the field and the button.
    root: Option<Entity>,
    field: Option<Entity>,
    button: Option<Entity>,
}

/// Where in `Login` (855 × 66) a copy goes: `from`..`to` of its width.
fn part_of_row(from: f32, to: f32) -> rusty1v1_data::ui::UiRect {
    rusty1v1_data::ui::UiRect {
        anchor_min: [from, 0.0],
        anchor_max: [to, 1.0],
        pos: [0.0, 0.0],
        size: [0.0, 0.0],
        pivot: [0.5, 0.5],
        scale: [1.0, 1.0],
        rotation: 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn recovery(
    mut commands: Commands,
    mut clicked: MessageReader<Clicked>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut fields: Query<&mut TextField>,
    (mut nodes, mut texts, labels): (Query<&mut Node>, Query<&mut Text>, Query<&Label>),
    mut profile: ResMut<Profile>,
    mut account: ResMut<Account>,
    (ui, server): (Res<Ui>, Res<AssetServer>),
    mut state: Local<Recovery>,
) {
    let Some(root) = screens.get("profile") else {
        return;
    };
    let Ok(t) = trees.get(root) else { return };
    if state.root != Some(root) {
        let Some(login) = t.get(LOGIN) else { return };
        state.root = Some(root);
        // The name field it copies is all but invisible (it lies over the name): the stat boxes' look
        // (`Categories/Category/TextField` #59) and their titles' pale blue for the empty field's text.
        let look = ui
            .node("profile", "Categories/Category/TextField")
            .and_then(|n| n.image.clone());
        state.field = ui.spawn_part(
            &mut commands,
            &server,
            "profile",
            INPUT,
            CODE_FIELD,
            login,
            |n| {
                n.active = true;
                n.rect = part_of_row(0.0, 0.66);
                if look.is_some() {
                    n.image = look;
                }
                // The text fills the field; the empty field asks for a code, at the field's text size.
                for c in &mut n.children {
                    for g in &mut c.children {
                        g.rect = part_of_row(0.03, 0.97);
                        if let Some(text) = &mut g.text {
                            text.size = text.size.max(30.0);
                            if g.name == "Placeholder" {
                                text.color = [0.667, 0.773, 0.878, 1.0];
                            }
                        }
                    }
                }
            },
        );
        state.button = ui.spawn_part(
            &mut commands,
            &server,
            "profile",
            "Logout",
            CODE_BUTTON,
            login,
            |n| {
                n.active = true;
                n.rect = part_of_row(0.69, 1.0);
            },
        );
    }
    let field = state.field.and_then(|e| trees.get(e).ok());
    let button = state.button.and_then(|e| trees.get(e).ok());
    let code = account
        .signed_in()
        .then(|| crate::account::recovery_code(&profile, account.base()))
        .flatten();
    // `MobileLogin` (phones only in the original) carries the code sign-in here.
    set_display(
        &mut nodes,
        t.get("ProfilePanel/MobileLogin"),
        code.is_some(),
    );
    for p in ["Google", "Apple"] {
        set_display(&mut nodes, t.get(&format!("{LOGIN}/{p}")), false);
    }
    set_display(&mut nodes, t.get("Debug/ID"), code.is_some());
    set_display(&mut nodes, t.get("Debug/ID/Button"), false);
    if let Some(code) = &code {
        set_text(&mut texts, &labels, t.get("Debug/ID/Text (TMP)"), code);
    }
    // The empty field asks for a code, or says why the last one did not work.
    if let Some(f) = field {
        let ask = account.recover_error.as_deref().unwrap_or(ASK);
        set_text(&mut texts, &labels, f.get("Text Area/Placeholder"), ask);
    }
    if let Some(b) = button {
        set_text(
            &mut texts,
            &labels,
            b.get("Button/LogoutText (TMP)"),
            "Sign in",
        );
    }
    // `Account::recover` on the button or Enter; the field empties (its placeholder shows a refusal).
    let pressed = clicked.read().any(|c| c.screen == CODE_BUTTON);
    let Some(mut f) = state.field.and_then(|e| fields.get_mut(e).ok()) else {
        return;
    };
    // A code with its dashes is 32 characters.
    f.max = 40;
    if (pressed || f.submitted)
        && flow.nav.current() == Screen::Profile
        && !f.value.trim().is_empty()
    {
        let typed = std::mem::take(&mut f.value);
        f.focused = false;
        account.recover(&mut profile, &typed);
    }
}

pub struct ProfileScreenPlugin;

impl Plugin for ProfileScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (screen, recovery)
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> Stats {
        let mut s = Stats::default();
        for (mode, won, lost) in [
            ("1v1_Competitive", 3, 1),
            ("BoxFight_1v1_Competitive", 1, 0),
            ("1v1_Clash", 1, 2),
            ("Showdown_Duos", 2, 0),
            ("1v1", 9, 9),
        ] {
            s.victories.insert(mode.into(), won);
            s.defeats.insert(mode.into(), lost);
        }
        s
    }

    #[test]
    fn the_items_count_as_the_originals_handlers() {
        let s = stats();
        let shown: Vec<String> = ITEMS.iter().map(|i| value(i, &s)).collect();
        // 1v1: 3 + 1 (contains) + 1 won, 1 + 0 + 2 lost; the custom `1v1` is not one of the names.
        assert_eq!(shown[0], "5");
        assert_eq!(shown[1], "2");
        assert_eq!(shown[2], "0");
        assert_eq!(shown[3], "62.5 %");
        assert_eq!(shown[4], "100.0 %");
        assert_eq!(shown[5], "0.0");
        let empty = Stats::default();
        assert_eq!(value(&ITEMS[3], &empty), "0.0 %");
        let mut kd = Stats {
            total_kills: 7,
            ..Default::default()
        };
        assert_eq!(value(&Item::KillDeath, &kd), "7.0");
        kd.total_deaths = 3;
        assert_eq!(value(&Item::KillDeath, &kd), "2.3");
        assert_eq!(value(&Item::Kills, &kd), "7");
    }
}
