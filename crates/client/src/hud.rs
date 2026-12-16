//! The original's in-match HUD (`docs/port/ui.md` §3, §8): the converted "hud" screen (`NormalMap`
//! `MainCanvas/HudCanvas/Hud` #5114, `HudManager`) with its PC layout `WebProV1` #2152
//! (`WebHudLayoutManager`; `[off]` in the scene, `HudManager.InitializeHUDLayoutMode` turns on
//! `HUDMode.WebPro` without touch controls, `DEC/HudManager.cs:746-821`). It only reads the sim: the
//! hotbar and ammo, the building bar and materials, health and armor (`WebStatBars`), the crosshair per
//! weapon, the hit marker, the scopes, the kill feed, the player counters, the tips and the champion's ability
//! slot (`AbilitySlotUI`, Task 16).
//!
//! Below it, the port's own overlays (not the original's): the F1 controls help, edit-mode and build
//! messages, and the disconnected / respawning / capture-the-mouse banner.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::{RelativeCursorPosition, UiTransform};
use rusty1v1_data::combat::{CrosshairType, ScopeType, WeaponDef, WeaponType};
use rusty1v1_data::ui::UiNode;
use rusty1v1_protocol::session::Status;
use rusty1v1_sim::abilities::{AbilityEvent, Class, Slot};
use rusty1v1_sim::combat::{self, WeaponState};
use rusty1v1_sim::event::{DamageCause, Target};
use rusty1v1_sim::game::Phase;
use rusty1v1_sim::player::{Avatar, AvatarKind};
use rusty1v1_sim::SimEvent;
use std::collections::HashMap;

use crate::boot::Game;
use crate::cli::Without;
use crate::edit::Editor;
use crate::fx::Toast;
use crate::hud_fx::{self, Aim, Spread};
use crate::input::{Action, Grab, Keymap, BUILD_ORDER};
use crate::matchui::MatchUi;
use crate::scene::SceneSet;
use crate::sim::Sim;
use crate::ui::clip::{replace, Fade};
use crate::ui::radial::Radial;
use crate::ui::{Clickable, Label, Tree, Ui, ART};

// ---------------------------------------------------------------- what the original shows

/// The classic kit's icons (`EXP/Scripts/Equipment/Weapons/Data/Graphics/Default * graphics.asset`):
/// weapon id, `HotbarIcon`, `KillFeedIcon`, `KillFeedIconAngle`.
/// shortcut: only the classic kit and the BR weapons (`BR_ICONS`); other weapons get no hotbar icon and the
/// default kill feed icon, until a weapon's graphics asset is converted with it.
const ICONS: [(&str, &str, &str, f32); 4] = [
    (
        "lol.1v1.weapons.melee.defaultpickaxe",
        "Pickaxe_3",
        "pickaxe_2",
        0.0,
    ),
    (
        "lol.1v1.weapons.shotgun.default",
        "Default_Shotgun_Hotbar_Icon_1",
        "shotgun_1",
        45.0,
    ),
    (
        "lol.1v1.weapons.ar.default",
        "Default_Assault_Rifle_Hotbar_Icon_1",
        "rifle_1",
        45.0,
    ),
    (
        "lol.1v1.weapons.sniper.default",
        "Default_Sniper_Hotbar_Icon_1",
        "sniper_1",
        45.0,
    ),
];

/// The Battle Royale weapons' icons (Task 12): the same fields of `* N graphics.asset` (every tier of a
/// weapon shares them), by the id without its tier (`lol.1v1.weapons.ak_br_3` → `ak`). The sprites the asset
/// set does not have yet (`ignored/assets/ui/sprites`) load empty: see `docs/port/modes-br.md`.
const BR_ICONS: [(&str, &str, &str, f32); 15] = [
    ("melee.defaultpickaxe_br", "Pickaxe_3", "pickaxe_2", 0.0),
    (
        "melee.defaultpickaxe_loadout",
        "Pickaxe_3",
        "pickaxe_2",
        0.0,
    ),
    ("ak", "Default_Assault_Rifle_Hotbar_Icon_1", "rifle_1", 45.0),
    (
        "shotgun",
        "Default_Shotgun_Hotbar_Icon_1",
        "shotgun_1",
        45.0,
    ),
    ("sniper", "Default_Sniper_Hotbar_Icon_1", "sniper_1", 45.0),
    (
        "9mmpistol",
        "9mmPistol_Hotbar_Icon_1",
        "pistol-icon_0",
        45.0,
    ),
    (
        "autopistol",
        "Autopistol_Hotbar_Icon",
        "pistol-icon_0",
        45.0,
    ),
    ("autosniper", "AutoSniper_Hotbar_Icon_1", "sniper_1", 45.0),
    ("burstar", "BurstAR_HotbarIcon_1", "rifle_1", 45.0),
    (
        "doublebarrelshotgun",
        "SM_Wep_Rifle_Assault_01 icon",
        "shotgun_1",
        45.0,
    ),
    ("microsmg", "MicroSMG_Hotbar_Icon_1", "smg-icon_0", 45.0),
    ("revolver", "Deagle_Hotbar_Icon_1", "pistol-icon_0", 45.0),
    ("shorty", "Shorty_Hotbar_Icon_0", "shotgun_1", 45.0),
    (
        "tacticalsmg",
        "TacticalSMG_Hotbar_Icon_1",
        "smg-icon_0",
        45.0,
    ),
    (
        "healingitemmed",
        "HealthItem_Hotbar_Icon_1",
        DEFAULT_ICON,
        45.0,
    ),
];
/// `armoritemmed`'s (`Shield Potion graphics.asset`), apart: the table above is for one-tier names.
const ARMOR_ITEM_ICON: (&str, &str, &str, f32) = (
    "armoritemmed",
    "ArmorItem_Hotbar_Icon_1",
    DEFAULT_ICON,
    45.0,
);

/// A weapon's icons: (hotbar, kill feed, kill feed angle).
fn icons(id: &str) -> Option<(&'static str, &'static str, f32)> {
    if let Some(&(_, h, k, a)) = ICONS.iter().find(|x| x.0 == id) {
        return Some((h, k, a));
    }
    let short = id.trim_start_matches("lol.1v1.weapons.");
    let family = short.split("_br_").next().unwrap_or(short);
    BR_ICONS
        .iter()
        .chain([&ARMOR_ITEM_ICON])
        .find(|x| x.0 == family)
        .map(|&(_, h, k, a)| (h, k, a))
}

/// `KillFeedItem` #10795: `_fallDamageSprite`, `_defaultSprite` (suicide, unknown source).
const FALL_ICON: &str = "fallen-to-your-death";
/// `KillFeedItem._zoneSprite` (`DisplayKilledByZone`).
const ZONE_ICON: &str = "zone-effect-death";
const DEFAULT_ICON: &str = "death-notif";
/// `KillFeed` #5105 `FeedItemDisplayTime` and `KillFeedItem._disappearDuration`.
const FEED_TIME: f32 = hud_fx::FEED_SHOWN + hud_fx::FEED_GONE;
/// `HitMarkers` #3958 (`HitMarkerController`): `_normalFadeDuration`, `_critFadeDuration`,
/// `_normalHitColor`, `_critHitColor`; `_baseAlphaValue` 1, min = max scale 1 (no growth).
const HIT_FADE: f32 = 0.5;
const CRIT_FADE: f32 = 0.8;
const CRIT_COLOR: Color = Color::srgb(1.0, 0.0, 0.0);
/// `UIBar` #10371 / #3261: `_timeToChange` 5 s, both curves (0,0)→(1,1) with slopes 0 and 2, i.e. x².
const BAR_TIME: f32 = 5.0;
/// `WebProV1` `_selectedColor` / `_unselectedColor` (the slot and building `Outline`s).
const SELECTED: Color = Color::WHITE;
const UNSELECTED: Color = Color::NONE;
/// `HotbarSlot` `_ammoTextColor` / `_ammoEmptyTextColor`.
const AMMO_COLOR: Color = Color::WHITE;
const AMMO_EMPTY: Color = Color::srgb(1.0, 0.462_745_13, 0.462_745_13);
/// "Gameplay notifications hud" entries of `WebProV1`'s `_localizedEmoteString` and
/// `_localizedFreeMouseString`, with the Rewired actions they name (`_emoteInfo` 32, `_freeMouseInfo` 33).
const TIPS: &str = "Gameplay notifications hud";
const EMOTE_TIP: (u64, i32) = (9_774_960_753_143_808, 32);
const FREE_MOUSE_TIP: (u64, i32) = (9_774_958_161_063_936, 33);

/// The crosshair `HudManager.Crosshairs` lists for a `CrosshairType` (component ids resolved to their
/// objects in `RE/ui/NormalMap.nodes.jsonl`; SMG shares the AR one, `None` is the empty SniperCrossHair).
pub fn crosshair_node(t: CrosshairType) -> Option<&'static str> {
    Some(match t {
        CrosshairType::None => "SniperCrossHair",
        CrosshairType::Melee => "DefaultCrosshair",
        CrosshairType::AR | CrosshairType::SMG => "ARCrosshair",
        CrosshairType::Shotgun => "ShotgunCrosshair",
        CrosshairType::Pinpoint => "PinpointCrosshair",
        CrosshairType::Pistol => "PistolCrosshair",
        CrosshairType::Misc => "MiscCrosshair",
        CrosshairType::GrenadeLauncher => "GrenadeLauncherCrosshair",
        CrosshairType::RPG => "RPGCrosshair",
        CrosshairType::Flamethrower => "FlamethrowerCrosshair",
        CrosshairType::Seeker => "SeekerCrosshair",
        CrosshairType::Unknown(_) => return None,
    })
}

/// Every crosshair object under `CrosshairContainer` #3758.
const CROSSHAIRS: [&str; 12] = [
    "SniperCrossHair",
    "DefaultCrosshair",
    "ARCrosshair",
    "ShotgunCrosshair",
    "PinpointCrosshair",
    "PistolCrosshair",
    "MiscCrosshair",
    "GrenadeLauncherCrosshair",
    "RPGCrosshair",
    "FlamethrowerCrosshair",
    "SeekerCrosshair",
    "SMGCrosshair",
];

/// Which crosshair is up: building = Melee (`HudManager.SelectBuilding`), a weapon its own
/// (`WeaponsController.cs:1360`), none while dead (`HudManager.OnPlayerDied` hides them all).
pub fn crosshair(a: &Avatar, kit: &[WeaponDef]) -> Option<&'static str> {
    if !a.alive {
        return None;
    }
    if a.building.is_some() {
        return crosshair_node(CrosshairType::Melee);
    }
    match a.weapons.get(usize::from(a.slot)) {
        Some(w) => crosshair_node(kit[w.def].crosshair_type),
        // `HudManager.Start`: `SetCrossHairs(Melee)`.
        None => crosshair_node(CrosshairType::Melee),
    }
}

/// A hotbar slot (`HudLayoutManager.InitializeWeapons` / `InitWeaponSlot`, `HotbarSlot`).
#[derive(Debug, Clone, PartialEq)]
pub struct SlotView {
    /// Slots past `MaxWeaponSlots` are hidden; an empty slot shows without an icon.
    pub shown: bool,
    pub icon: Option<&'static str>,
    pub selected: bool,
    /// The number under the icon and whether it is the empty colour (`SetAmmoText`).
    pub ammo: Option<(i32, bool)>,
    pub ammo_icon: bool,
}

pub fn slot_view(
    i: usize,
    max_slots: usize,
    weapon: Option<(&WeaponDef, &WeaponState)>,
    unlimited: bool,
    selected: bool,
) -> SlotView {
    let Some((def, w)) = weapon.filter(|_| i < max_slots) else {
        return SlotView {
            shown: i < max_slots,
            icon: None,
            selected: false,
            ammo: None,
            ammo_icon: false,
        };
    };
    // `ammo` = magazine with unlimited ammo, else magazine + reserve (`SetWeaponAmmo`, `InitWeaponSlot`).
    let n = if unlimited {
        w.magazine
    } else {
        w.magazine + w.reserve
    };
    SlotView {
        shown: true,
        icon: icons(&def.id).map(|i| i.0),
        selected,
        ammo: def.uses_ammo.then_some((n, n <= 0)),
        ammo_icon: def.uses_ammo && def.weapon_type != WeaponType::Recovery,
    }
}

/// `AmmoContainer` #4820 (`HudLayoutManager.SetWeaponAmmo`, `_hideRedundantButtons` on in `WebProV1`).
#[derive(Debug, Clone, PartialEq)]
pub struct AmmoView {
    /// `Container` #1836: on while a weapon is selected, off in build mode.
    pub shown: bool,
    pub magazine: Option<i32>,
    pub reserve: Option<i32>,
    pub infinity: bool,
    pub icon: bool,
}

pub fn ammo_view(
    building: bool,
    held: Option<(&WeaponDef, &WeaponState)>,
    unlimited: bool,
) -> AmmoView {
    let Some((def, w)) = held.filter(|_| !building) else {
        return AmmoView {
            shown: false,
            magazine: None,
            reserve: None,
            infinity: false,
            icon: false,
        };
    };
    let uses = def.uses_ammo;
    AmmoView {
        shown: true,
        magazine: uses.then_some(w.magazine),
        reserve: (uses && !unlimited).then_some(w.reserve),
        infinity: uses && unlimited,
        icon: uses,
    }
}

/// A `UIBar`'s two filled images: the fill jumps down and the red `DecreaseEffect` follows it; going up,
/// the fill follows and the effect is cut to it. Each eases by `Lerp(now, target, (t / 5)²)` per frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bar {
    pub fill: f32,
    pub decrease: f32,
    target: f32,
    value: Option<i32>,
    t: f32,
    rising: bool,
}

impl Bar {
    /// `UIBar.OnValueChanged` (the first value settles at once (inferred): `Initialize` runs when the
    /// player spawns, before anything is drawn).
    pub fn set(&mut self, value: i32, max: i32) {
        let target = if max > 0 {
            (value as f32 / max as f32).clamp(0.0, 1.0)
        } else {
            self.target
        };
        match self.value {
            None => {
                self.fill = target;
                self.decrease = target;
            }
            Some(old) if old != value => {
                self.rising = value > old;
                if !self.rising {
                    self.fill = target;
                }
                self.t = 0.0;
            }
            _ => {}
        }
        self.target = target;
        self.value = Some(value);
    }

    /// `UIBar.Update`.
    pub fn step(&mut self, dt: f32) {
        self.t += dt;
        let k = (self.t / BAR_TIME).clamp(0.0, 1.0).powi(2);
        if self.rising {
            self.fill += (self.target - self.fill) * k;
            self.decrease = self.decrease.min(self.target);
        } else {
            self.decrease += (self.target - self.decrease) * k;
        }
    }
}

/// One kill feed line (`KillFeed.AddItem`, `KillFeedItem.DisplayKill` / `DisplayFallDamage` /
/// `DisplaySuicide`).
#[derive(Debug, Clone, PartialEq)]
pub struct FeedLine {
    pub left: String,
    pub icon: String,
    /// `KillFeedIconAngle`: the icon turns clockwise by it.
    pub angle: f32,
    pub headshot: bool,
    pub right: Option<String>,
    pub age: f32,
}

/// `killer`: the killer's name and weapon id, `None` when nobody (or the victim) killed.
pub fn feed_line(
    victim: &str,
    killer: Option<(&str, Option<&str>)>,
    cause: DamageCause,
    headshot: bool,
) -> FeedLine {
    let line = |left: &str, icon: &str, angle, headshot, right: Option<&str>| FeedLine {
        left: left.to_owned(),
        icon: icon.to_owned(),
        angle,
        headshot,
        right: right.map(str::to_owned),
        age: 0.0,
    };
    match killer {
        Some((name, weapon)) => {
            let (icon, angle) = weapon
                .and_then(icons)
                .map_or((DEFAULT_ICON, 0.0), |(_, icon, a)| (icon, a));
            line(name, icon, angle, headshot, Some(victim))
        }
        // `OnKilledByNonPlayer`: "Zone", "FallDamage", else a suicide (`KillFeed.cs:45-56`).
        None if cause == DamageCause::Storm => line(victim, ZONE_ICON, 0.0, false, None),
        None if cause == DamageCause::Fall => line(victim, FALL_ICON, 0.0, false, None),
        None => line(victim, DEFAULT_ICON, 0.0, false, None),
    }
}

/// `KillFeedItem.SetIconByDamageSource` for an ability: its `AbilityUXData.Icon` when `Abilities.TryGetAbility` finds
/// it (registered; Poseidon's two are not, `combat.md` §6 Q2), else the default icon.
pub fn ability_feed_icon<'a>(
    icons: &'a std::collections::BTreeMap<String, String>,
    def: &rusty1v1_data::combat::AbilityDef,
) -> &'a str {
    icons
        .get(&def.id)
        .filter(|_| def.registered)
        .map_or(DEFAULT_ICON, String::as_str)
}

/// What `AbilitySlotUI` shows for one slot (`DEC/Justplay/Gameplay/Abilities/UI/AbilitySlotUI.cs`).
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityView {
    /// The animator's `AbilitySlotOnCooldown` (`OnCooldown` = `IsOnCooldown`, no stock left): the cooldown frame with
    /// `CeilToInt(CurrentCooldown)` seconds and the fill `CurrentCooldown / maxValue` (`CooldownCountdown`).
    pub cooldown: Option<(i32, f32)>,
    /// `AbilitySlotActivated` (`IsActivated`): not while on cooldown, the Any State transition to the cooldown
    /// state comes first (`AbilitySlotController.controller`).
    pub activated: bool,
    /// `_stocksContainer` (`MaxStock > 1`): the stock and, while one is missing, the refill
    /// `1 - CurrentCooldown / GetCooldown` (`UpdateAbilityStockUI`).
    pub stocks: Option<(u8, Option<f32>)>,
    /// `HandleDurationAbility`: `1 - passed / duration` while the ability lasts.
    pub duration: Option<f32>,
}

/// `full`: `GetCooldown(level)` (times the mode's multiplier); `max`: the cooldown when the countdown started
/// (`maxValue = CurrentCooldown` at `ActiveAbilityOnCooldown`); `duration`: (seconds left, `GetDuration`).
pub fn ability_view(s: &Slot, full: f32, max: f32, duration: Option<(f32, f32)>) -> AbilityView {
    let on_cooldown = s.on_cooldown();
    let ratio = |a: f32, b: f32| {
        if b > 0.0 {
            (a / b).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    AbilityView {
        cooldown: on_cooldown.then(|| (s.cooldown.ceil() as i32, ratio(s.cooldown, max))),
        activated: s.activated && !on_cooldown,
        stocks: (s.max_stock > 1).then(|| {
            let refill = (s.stock < s.max_stock).then(|| 1.0 - ratio(s.cooldown, full));
            (s.stock, refill)
        }),
        duration: duration.map(|(left, total)| ratio(left, total)),
    }
}

/// `AbilitySlotUsed` (`AbilityUsed` trigger): the outline grows to 1.33 and fades out over 0.33 s.
const USED_TIME: f32 = 1.0 / 3.0;

/// The ability slot of the PC layout (`WebProV1/Abilities`, `_slotIndex` 0 = `Ability1`).
const ABILITY: &str = "WebProV1/Abilities/AbilitiesParent/Slot1/Container";
/// The HUD's radially filled images that are drawn (`Image.Type` Filled, `Radial360`; `NormalMap.unity`: fill origin
/// 2 = top, `m_FillClockwise`): the ability slot's cooldown #8587 and duration #6017 (counter-clockwise), its stock
/// refill #4916 (clockwise), the revive ring #2650 (counter-clockwise); the crosshair's fire-cooldown ring #984 and
/// its fill #11991 (Task 20; counter-clockwise from the bottom, origin 0: `prepare` turns the ring half round).
/// Not drawn: the other channels' rings (not ported).
const RADIALS: [(&str, bool); 6] = [
    (COOLDOWN, false),
    ("CrosshairContainer/Cooldown/Image", false),
    (
        "WebProV1/Abilities/AbilitiesParent/Slot1/Container/CooldownFrame/CooldownImage",
        false,
    ),
    (
        "WebProV1/Abilities/AbilitiesParent/Slot1/Container/Duration",
        false,
    ),
    (
        "WebProV1/Abilities/AbilitiesParent/Slot1/Container/Stocks/Outline",
        true,
    ),
    ("ChannelActionUIController/Revive/FIllImage", false),
];

/// `HudManager.cooldownContainer` (`Cooldown` #984: a grey quarter of `thick_circle`; its child is `cooldownImage`).
const COOLDOWN: &str = "CrosshairContainer/Cooldown";

/// `ActionDisplay.UpdateDisplay`: the Rewired element of the action's first keyboard binding.
fn key_name(game: &Game, action: i32) -> String {
    game.data
        .input_actions
        .actions
        .iter()
        .find(|a| a.id == action)
        .and_then(|a| a.bindings.keyboard.first())
        .map(|b| b.split(['[', '{']).next().unwrap_or_default().to_owned())
        .unwrap_or_default()
}

/// Rewired action ids of the hotbar's `ActionKey`s (`Slot1`..`Slot6`) and building keys (Wall..Roof).
const SLOT_ACTIONS: [i32; 6] = [1, 21, 22, 27, 34, 35];
const BUILD_ACTIONS: [i32; 4] = [2, 3, 4, 5];

/// Preserve-aspect images (`m_PreserveAspect`): the sprite sits in a child, fitted into this node.
#[derive(Component)]
struct Fit(f32);

/// Width and height of a sprite of aspect `sprite` fitted into a box of aspect `boxed`, in percent.
pub fn fit_percent(boxed: f32, sprite: f32) -> (f32, f32) {
    if boxed > sprite {
        (100.0 * sprite / boxed, 100.0)
    } else {
        (100.0, 100.0 * boxed / sprite)
    }
}

// ---------------------------------------------------------------- state

/// The spawned screen and what the code put into it.
#[derive(Resource)]
struct Hud {
    root: Entity,
    tree: Entity,
    prepared: bool,
    /// The fitted image of each hotbar slot and kill feed icon.
    slot_icons: Vec<Entity>,
    feed_icons: Vec<Entity>,
    health: Bar,
    armor: Bar,
    /// Hit marker: seconds left, fade time, critical.
    marker: (f32, f32, bool),
    feed: Vec<FeedLine>,
    /// The ability slot's picture and duration frame (their images are off in the scene), the cooldown the
    /// countdown started from (`None`: not on cooldown) and the seconds left of the "used" pulse.
    ability_icon: Option<Entity>,
    ability_max: Option<f32>,
    ability_used: f32,
    /// Each crosshair's spread (`CrosshairController`: it keeps its size while another is up) with its converted
    /// node, and my shot not yet given to the crosshair in hand (its `SpreadOutTime`).
    spreads: HashMap<&'static str, (Spread, UiNode)>,
    fired: Option<f32>,
    /// The kill feed items' `Container`s as converted (the clips move them).
    feed_boxes: Vec<UiNode>,
}

#[derive(SystemParam)]
struct Parts<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, (&'static mut Text, &'static mut TextColor)>,
    labels: Query<'w, 's, &'static Label>,
    images: Query<'w, 's, &'static mut ImageNode>,
    transforms: Query<'w, 's, &'static mut UiTransform>,
    radials: Query<'w, 's, &'static mut Radial>,
}

impl Parts<'_, '_> {
    fn show(&mut self, e: Option<Entity>, on: bool) {
        crate::menu::set_display(&mut self.nodes, e, on);
    }

    /// A radially filled image's `fillAmount`.
    fn fill(&mut self, e: Option<Entity>, amount: f32) {
        if let Some(mut r) = e.and_then(|e| self.radials.get_mut(e).ok()) {
            if r.amount != amount {
                r.amount = amount;
            }
        }
    }

    fn text(&mut self, e: Option<Entity>, s: &str, color: Option<Color>) {
        let Some(label) = e.and_then(|e| self.labels.get(e).ok()) else {
            return;
        };
        if let Ok((mut t, mut c)) = self.texts.get_mut(label.0) {
            if t.0 != s {
                t.0 = s.to_owned();
            }
            if let Some(color) = color {
                c.set_if_neq(TextColor(color));
            }
        }
    }

    fn color(&mut self, e: Option<Entity>, color: Color) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.color != color {
                i.color = color;
            }
        }
    }

    fn image(&mut self, e: Entity, handle: &Handle<Image>) {
        if let Ok(mut i) = self.images.get_mut(e) {
            if i.image != *handle {
                i.image = handle.clone();
            }
        }
    }
}

/// `path/child`, or `path` itself for an empty child.
fn join(path: &str, child: &str) -> String {
    if child.is_empty() {
        path.to_owned()
    } else {
        format!("{path}/{child}")
    }
}

fn sprite(server: &AssetServer, name: &str) -> Handle<Image> {
    server.load(format!("{ART}/sprites/{name}.png"))
}

fn aspect(ui: &Ui, name: &str) -> f32 {
    ui.file
        .sprite(name)
        .map_or(1.0, |s| s.size[0] / s.size[1].max(1.0))
}

// ---------------------------------------------------------------- systems

/// The screen for this match: a root of its own (the match's entities, gone with it, `menu::leave`),
/// under the pause menu and the result screen. Spawned again for a new `Sim`, or once the layouts load.
fn spawn(
    mut commands: Commands,
    sim: Res<Sim>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    hud: Option<Res<Hud>>,
    trees: Query<(), With<Tree>>,
) {
    if !sim.is_added() && hud.is_some_and(|h| trees.contains(h.tree)) {
        return;
    }
    let root = commands
        .spawn((
            Name::new("Hud"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(5),
        ))
        .id();
    let Some(tree) = ui.spawn(&mut commands, &server, "hud", root, true) else {
        return;
    };
    commands.insert_resource(Hud {
        root,
        tree,
        prepared: false,
        slot_icons: Vec::new(),
        feed_icons: Vec::new(),
        health: Bar::default(),
        armor: Bar::default(),
        marker: (0.0, 0.0, false),
        feed: Vec::new(),
        ability_icon: None,
        ability_max: None,
        ability_used: 0.0,
        spreads: HashMap::new(),
        fired: None,
        feed_boxes: Vec::new(),
    });
}

/// Paths of the nodes of `n` as `ui::Ui::spawn` names them.
fn walk<'a>(n: &'a UiNode, path: String, out: &mut Vec<(String, &'a UiNode)>) {
    for c in &n.children {
        let p = if path.is_empty() {
            c.name.clone()
        } else {
            format!("{path}/{}", c.name)
        };
        out.push((p.clone(), c));
        walk(c, p, out);
    }
}

const WEB: &str = "WebProV1";
const SLOTS: &str = "WebProV1/Weapons/WeaponsParent";
const BUILDINGS: &str = "WebProV1/Buildings/BuildingParent";
const BARS: &str = "WebProV1/DuosHolder/WebStatBars/BarHolder";
const FEED: &str = "KillFeed/Viewport/KillFeedContent";
const FEED_ITEMS: [&str; 3] = ["KillFeedItem", "KillFeedItem (1)", "KillFeedItem (2)"];

/// What the original sets up once (`HudManager.Awake` / `InitializeHUDLayoutMode`, the layout's
/// `InitializeWeapons` / `InitializeBuildings`, `ActionDisplay.Start`, `WebHudLayoutManager.Start`).
#[allow(clippy::too_many_arguments)]
fn prepare(
    mut commands: Commands,
    mut hud: ResMut<Hud>,
    ui: Res<Ui>,
    game: Res<Game>,
    server: Res<AssetServer>,
    trees: Query<&Tree>,
    clickable: Query<(Entity, &crate::ui::UiPart), With<Clickable>>,
    without: Res<Without>,
    mut parts: Parts,
) {
    if hud.prepared {
        return;
    }
    let Ok(tree) = trees.get(hud.tree) else {
        return;
    };
    hud.prepared = true;
    let at = |p: &str| tree.get(p);
    // `_webControls` on, `_mobileControls` (left out of the conversion) off.
    parts.show(at(WEB), true);
    let mut nodes = Vec::new();
    if let Some(screen) = ui.file.screen("hud") {
        walk(&screen.root, String::new(), &mut nodes);
    }
    for (path, n) in &nodes {
        // `PlatformVisibility`: every one in NormalMap shows on PC exactly when its name ends in "Web"
        // (the `*Web` copies have `_showOnPC`, the others only phone flags).
        if n.scripts.iter().any(|s| s == "PlatformVisibility") && !n.name.ends_with("Web") {
            parts.show(at(path), false);
        }
    }
    for (path, clockwise) in RADIALS {
        if let Some(e) = at(path) {
            commands.entity(e).insert(Radial {
                // The cooldown ring's back is a quarter (`m_FillAmount` 0.25).
                amount: if path == COOLDOWN { 0.25 } else { 1.0 },
                clockwise,
            });
        }
    }
    // `m_FillOrigin` 0 (bottom) where `Radial` starts at the top: the ring (a circle) turned half round.
    if let Some(mut t) = at(COOLDOWN).and_then(|e| parts.transforms.get_mut(e).ok()) {
        t.rotation = Rot2::degrees(180.0);
    }
    // `ActionDisplay`: a key text, so no controller glyph.
    for (_, e) in tree.named("ControllerKeyImage") {
        parts.show(Some(e), false);
    }
    for (path, on) in [
        // `HUDEffect`s (vignette, speed lines...): `hud_fx.rs` plays their clips (Task 20), off without them.
        // The kill indicator plays only on events not ported; the minimap is off unless `IsMinimapVisible`
        // and the map has one (`Minimap.Start`).
        ("HUDEffects", without.on("hud-fx")),
        ("CrosshairContainer/KillIndicator", false),
        ("WebProV1/Minimap", false),
        // `AbilitySlotUI._hideIfEmpty`: the ability slot shows with a champion (`update`); no champion has an
        // ultimate.
        ("WebProV1/Abilities", false),
        ("WebProV1/UltimateSlotUI", false),
        // `SetPlayerAvatar`: the avatar only with `ShowTeammateHud`.
        (&format!("{BARS}/Avatar"), false),
        ("SniperScope", false),
        ("RedDotScope", false),
    ] {
        parts.show(at(path), on);
    }
    // The HUD's buttons (key hints) are not pressed in the match.
    for (e, part) in &clickable {
        if part.root == hud.tree {
            commands
                .entity(e)
                .remove::<(Clickable, RelativeCursorPosition)>();
        }
    }
    // Key hints.
    for (i, action) in SLOT_ACTIONS.into_iter().enumerate() {
        let p = format!("{SLOTS}/Slot{}/Container/ActionKey/WText (TMP)", i + 1);
        parts.text(at(&p), &key_name(&game, action), None);
        // No weapon levels in the classic kit (`LevelCap` 1).
        parts.show(
            at(&format!("{SLOTS}/Slot{}/Container/LevelText (TMP)", i + 1)),
            false,
        );
    }
    for (kind, action) in ["Wall", "Floor", "Ramp", "Roof"].iter().zip(BUILD_ACTIONS) {
        let p = format!("{BUILDINGS}/{kind}/Container/ActionKey/WText (TMP)");
        parts.text(at(&p), &key_name(&game, action), None);
    }
    for (tip, path) in [
        (EMOTE_TIP, "WebProV1/EmoteTipText"),
        (FREE_MOUSE_TIP, "WebProV1/FreeMouseText (TMP)"),
    ] {
        if let Some(t) = ui.texts.entry(TIPS, tip.0) {
            let s = crate::ui::text::format(&crate::ui::text::plain(t), &[&key_name(&game, tip.1)]);
            parts.text(at(path), &s, None);
        }
    }
    // Fitted images: hotbar icons, scopes, kill feed icons.
    let fitted = |commands: &mut Commands, at: Option<Entity>, name: Option<&str>| {
        let at = at?;
        commands
            .entity(at)
            .remove::<ImageNode>()
            .insert(Fit(name.map_or(1.0, |n| aspect(&ui, n))));
        let image = ImageNode {
            image: name.map(|n| sprite(&server, n)).unwrap_or_default(),
            image_mode: NodeImageMode::Stretch,
            ..default()
        };
        Some(
            commands
                .spawn((
                    image,
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ChildOf(at),
                ))
                .id(),
        )
    };
    hud.slot_icons = (1..=6)
        .filter_map(|i| {
            fitted(
                &mut commands,
                at(&format!("{SLOTS}/Slot{i}/Container/Image")),
                None,
            )
        })
        .collect();
    for (p, s) in [
        ("SniperScope", "Sniper scope"),
        ("RedDotScope", "Red dot scope"),
    ] {
        fitted(&mut commands, at(p), Some(s));
    }
    hud.ability_icon = fitted(&mut commands, at(&format!("{ABILITY}/Image")), None);
    // `_durationImage` is disabled in the scene (`HandleDurationAbility` enables it): no image was converted.
    if let Some(e) = at(&format!("{ABILITY}/Duration")) {
        commands
            .entity(e)
            .insert(ImageNode::new(sprite(&server, "frame-br")));
    }
    hud.feed_icons = FEED_ITEMS
        .iter()
        .filter_map(|item| {
            let p = format!("{FEED}/{item}/Container/KillVariant/Container/FirstIcon");
            fitted(&mut commands, at(&p), None)
        })
        .collect();
}

/// `Fit`: the child takes the sprite's aspect inside the node's box, centred.
fn fit(boxes: Query<(&Fit, &ComputedNode, &Children)>, mut nodes: Query<&mut Node>) {
    for (f, c, kids) in &boxes {
        let s = c.size();
        if s.x <= 0.0 || s.y <= 0.0 {
            continue;
        }
        let (w, h) = fit_percent(s.x / s.y, f.0);
        for k in kids {
            if let Ok(mut n) = nodes.get_mut(*k) {
                let want = (
                    Val::Percent(w),
                    Val::Percent(h),
                    Val::Percent((100.0 - w) / 2.0),
                    Val::Percent((100.0 - h) / 2.0),
                );
                if (n.width, n.height, n.left, n.top) != want {
                    (n.width, n.height, n.left, n.top) = want;
                }
            }
        }
    }
}

/// Hits and kills, before `fx` takes the frame's events (`SceneSet::Frame`).
fn events(sim: Res<Sim>, hud: Option<ResMut<Hud>>, ui: Option<Res<Ui>>) {
    let Some(mut hud) = hud else { return };
    let w = sim.world();
    let name = |id: u32| {
        sim.roster()
            .iter()
            .find(|r| r.player == id)
            .map_or_else(|| format!("Player {id}"), |r| r.name.clone())
    };
    for e in &sim.events {
        match *e {
            // `WeaponEffects.PlayHitHUDEffects`: my non-melee hits on an enemy.
            SimEvent::Hit {
                shooter,
                slot,
                target: Target::Avatar(_),
                headshots,
                ..
            } if shooter == sim.me => {
                let def = w
                    .avatar(shooter)
                    .and_then(|a| a.weapons.get(usize::from(slot)))
                    .map(|s| &w.cfg.kit[s.def]);
                if def.is_some_and(|d| !combat::is_melee(d)) {
                    let crit = headshots > 0;
                    let fade = if crit { CRIT_FADE } else { HIT_FADE };
                    hud.marker = (fade, fade, crit);
                }
            }
            // `HudManager.OnPlayerDied`: not in offline modes; players only (dummies are not). A zombie has
            // no `PlayerInfo` (`bot::has_player_info`): its own death throws in `KillFeedItem.DisplayKill` /
            // `OnKilledByNonPlayer` (`deadPlayer.PlayerInfo.Nickname`, `KillFeedItem.cs:171`, `KillFeed.cs:52-63`)
            // before the line shows, and a zombie killer is no killer (`HudManager.cs:709-715`): the
            // victim's name alone, the default icon (`DisplaySuicide`, the zombie pickaxe is not "Zone" or
            // "FallDamage").
            SimEvent::Killed {
                victim,
                killer,
                cause,
                headshot,
            } if !w.cfg.mode.is_offline
                && rusty1v1_sim::bot::has_player_info(w, victim)
                && w.avatar(victim)
                    .is_some_and(|a| a.kind == AvatarKind::Human) =>
            {
                let killer =
                    killer.filter(|&k| k != victim && rusty1v1_sim::bot::has_player_info(w, k));
                let killer = killer.map(|k| {
                    let weapon = match cause {
                        DamageCause::Weapon { slot } => w
                            .avatar(k)
                            .and_then(|a| a.weapons.get(usize::from(slot)))
                            .map(|s| w.cfg.kit[s.def].id.as_str()),
                        // An ability's icon is set below.
                        DamageCause::Fall
                        | DamageCause::Storm
                        | DamageCause::Explosion
                        | DamageCause::Bleed
                        | DamageCause::Ability { .. } => None,
                    };
                    (name(k), weapon)
                });
                let mut line = feed_line(
                    &name(victim),
                    killer.as_ref().map(|(n, wpn)| (n.as_str(), *wpn)),
                    cause,
                    headshot,
                );
                // An ability's kill: its icon (`SetIconByDamageSource`, the ability id as damage source).
                if let (Some(_), DamageCause::Ability { ability }, Some(ui)) = (&killer, cause, &ui)
                {
                    if let Some(def) = w.cfg.abilities.abilities.get(usize::from(ability)) {
                        line.icon = ability_feed_icon(&ui.file.ability_icons, def).to_owned();
                        line.angle = 0.0;
                    }
                }
                hud.feed.push(line);
                // Three `FeedItems`, reused oldest first, the newest last (`GetNextFeedItem`).
                let extra = hud.feed.len().saturating_sub(FEED_ITEMS.len());
                hud.feed.drain(..extra);
            }
            // `WeaponsController.ExecuteFireWeapon`: my shot spreads the crosshair in hand.
            SimEvent::ShotFired { player, slot, .. }
            | SimEvent::ProjectileFired { player, slot, .. }
                if player == sim.me =>
            {
                let def = w
                    .avatar(player)
                    .and_then(|a| a.weapons.get(usize::from(slot)))
                    .map(|s| &w.cfg.kit[s.def]);
                hud.fired = def.map(|d| combat::level(d).spread.spread_out_time);
            }
            // `OnAbilityUsed`: the slot's `AbilityUsed` trigger.
            SimEvent::Ability {
                player,
                what: AbilityEvent::Used { slot: 0 },
            } if player == sim.me => hud.ability_used = USED_TIME,
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    hud: Option<ResMut<Hud>>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    time: Res<Time>,
    state: Res<MatchUi>,
    keymap: Option<Res<Keymap>>,
    without: Res<Without>,
    trees: Query<&Tree>,
    mut visibility: Query<&mut Visibility>,
    mut fits: Query<&mut Fit>,
    mut parts: Parts,
) {
    let Some(mut hud) = hud else { return };
    let Ok(tree) = trees.get(hud.tree) else {
        return;
    };
    let at = |p: &str| tree.get(p);
    // `MainCanvasManager.SetVisibility(false)` under the pause menu and the result screen.
    if let Ok(mut v) = visibility.get_mut(hud.root) {
        v.set_if_neq(
            if state.paused || state.result || state.spectating.is_some() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        );
    }
    let w = sim.world();
    let Some(a) = w.avatar(sim.me) else { return };
    let (cfg, dt) = (&w.cfg, time.delta_secs());
    let mode = &cfg.mode;
    let unlimited = mode.is_weapon_ammo_unlimited;
    let held = (a.building.is_none())
        .then(|| a.weapons.get(usize::from(a.slot)))
        .flatten()
        .map(|s| (&cfg.kit[s.def], s));

    // Hotbar.
    let max_slots = mode.max_weapon_slots.max(0) as usize;
    for i in 0..6 {
        let slot = |p: &str| at(&join(&format!("{SLOTS}/Slot{}", i + 1), p));
        let weapon = a.weapons.get(i).map(|s| (&cfg.kit[s.def], s));
        // `InitWeaponSlot`: a sniper is hidden where the mode does not allow it.
        let allowed = weapon
            .is_none_or(|(d, _)| d.weapon_type != WeaponType::SniperRifle || mode.allow_sniper);
        let v = slot_view(
            i,
            max_slots,
            weapon,
            unlimited,
            a.building.is_none() && usize::from(a.slot) == i,
        );
        parts.show(slot(""), v.shown && allowed);
        parts.color(
            slot("Container/Outline"),
            if v.selected { SELECTED } else { UNSELECTED },
        );
        if let Some(&icon) = hud.slot_icons.get(i) {
            parts.show(Some(icon), v.icon.is_some());
            if let Some(name) = v.icon {
                parts.image(icon, &sprite(&server, name));
                if let Some(mut f) = slot("Container/Image").and_then(|e| fits.get_mut(e).ok()) {
                    let want = aspect(&ui, name);
                    if f.0 != want {
                        f.0 = want;
                    }
                }
            }
        }
        parts.show(slot("Container/AmmoContainer/Text (TMP)"), v.ammo.is_some());
        if let Some((n, empty)) = v.ammo {
            let color = if empty { AMMO_EMPTY } else { AMMO_COLOR };
            parts.text(
                slot("Container/AmmoContainer/Text (TMP)"),
                &n.to_string(),
                Some(color),
            );
        }
        parts.show(slot("Container/AmmoContainer/AmmoIcon"), v.ammo_icon);
    }

    // Building bar (`ToggleBuildingButtonsVisibility`, `SelectBuilding`) and materials (`BuildingAmmo`).
    parts.show(at("WebProV1/Buildings"), !mode.builds_disabled);
    for (kind, name) in BUILD_ORDER.iter().zip(["Wall", "Floor", "Ramp", "Roof"]) {
        let on = a.building == Some(*kind);
        parts.color(
            at(&format!("{BUILDINGS}/{name}/Container/Outline")),
            if on { SELECTED } else { UNSELECTED },
        );
    }
    parts.show(
        at("WebProV1/BuildingAmmo"),
        !mode.builds_disabled && !mode.is_building_ammo_unlimited,
    );
    parts.text(
        at("WebProV1/BuildingAmmo/BuildingAmmoText"),
        &a.materials.to_string(),
        None,
    );

    // Ammo.
    let v = ammo_view(a.building.is_some(), held, unlimited);
    let ammo = |p: &str| at(&join("WebProV1/AmmoContainer/Container", p));
    parts.show(ammo(""), v.shown);
    parts.show(ammo("MagazineText"), v.magazine.is_some());
    parts.show(ammo("Separator"), v.magazine.is_some());
    parts.show(ammo("AmmoText"), v.reserve.is_some());
    parts.show(ammo("Infinity"), v.infinity);
    parts.show(ammo("AmmoText/AmmoIcon"), v.icon);
    if let Some(m) = v.magazine {
        parts.text(ammo("MagazineText"), &m.to_string(), None);
    }
    if let Some(r) = v.reserve {
        parts.text(ammo("AmmoText"), &r.to_string(), None);
    }

    // Health and armor (`WebStatBars`).
    hud.health.set(a.health, a.max_health);
    hud.armor.set(a.armor, a.max_armor);
    hud.health.step(dt);
    hud.armor.step(dt);
    let texture = ui
        .file
        .sprite("play-button")
        .map_or(Vec2::ONE, |s| Vec2::from(s.size));
    // Downed (Battle Royale teams, `HudManager.ToggleDownedHud`): the downed bar (`DownedBarHud`, the downed
    // health) stands in for health and armor.
    let downed = a.downed.is_some();
    for (bar, on) in [
        ("HealthBar", !downed),
        ("ArmorBar", !downed),
        ("DownedBar", downed),
    ] {
        parts.show(at(&format!("{BARS}/BarsHolder/{bar}")), on);
    }
    for (bar, fill_name, b, value) in [
        ("HealthBar", "Health", hud.health, a.health),
        ("ArmorBar", "Armor", hud.armor, a.armor),
        ("DownedBar", "Health", hud.health, a.health),
    ] {
        let p = |x: &str| at(&format!("{BARS}/BarsHolder/{bar}/{x}"));
        parts.text(p("IconTextHolder/Text (TMP)"), &value.to_string(), None);
        // Filled, horizontal, from the left (`m_FillMethod` 0, `m_FillOrigin` 0): a cut of the sprite.
        for (e, f) in [(p(fill_name), b.fill), (p("DecreaseEffect"), b.decrease)] {
            let Some(e) = e else { continue };
            if let Ok(mut n) = parts.nodes.get_mut(e) {
                let right = Val::Percent((1.0 - f) * 100.0);
                if n.right != right {
                    n.right = right;
                }
            }
            if let Ok(mut i) = parts.images.get_mut(e) {
                let rect = Some(Rect::new(0.0, 0.0, texture.x * f.max(1e-4), texture.y));
                if i.rect != rect {
                    i.rect = rect;
                }
            }
        }
    }

    // The revive channel (`ChannelActionUIController` → `ChannelActionUI` of `PlayerChannelType.Revive`): on the
    // reviver and on the one revived (`ChannelReviveRemote`), "{time left:0.0}s" (`ChannelActionUI.UpdateUI`;
    // fill `1 - timeLeft / totalTime`).
    let reviving = w.avatars.iter().find_map(|x| {
        let (r, t) = x.downed?.revive?;
        (x.id == sim.me || r == sim.me).then_some(t)
    });
    let revive = |p: &str| at(&join("ChannelActionUIController/Revive", p));
    parts.show(revive(""), reviving.is_some());
    if let Some(t) = reviving {
        let left = t as f32 * cfg.dt;
        parts.text(revive("TimerText (TMP)"), &format!("{left:.1}s"), None);
        let total = cfg.player.health.time_to_revive.max(cfg.dt);
        parts.fill(revive("FIllImage"), 1.0 - left / total);
    }

    // Crosshair, scope (`HudManager.SetCrossHairs`, `ActivateScope`: the crosshair's alpha goes to 0).
    let scoped = sim.scoped();
    let chosen = crosshair(a, &cfg.kit);
    for name in CROSSHAIRS {
        parts.show(
            at(&format!("CrosshairContainer/{name}")),
            !scoped && chosen == Some(name),
        );
    }
    let scope_type = held.map(|(d, _)| d.zoom.scope_type);
    for i in 0..2 {
        let node = at(["SniperScope", "RedDotScope"][i]);
        let on = scoped && scope_type == Some([ScopeType::Sniper, ScopeType::RedDot][i]);
        parts.show(node, on);
        if let (true, Some((d, _))) = (on, held) {
            // `localScale = percentage` of the zoom: how far the camera has come from its normal to
            // its zoomed distance (`CameraManager.GetZoomPercentage`, `DEC/CameraManager.cs:195-198`).
            let span = d.zoom.distance - cfg.player.camera.distance;
            let pct = if span != 0.0 {
                ((a.aim.zoom.distance - cfg.player.camera.distance) / span).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if let Some(mut t) = node.and_then(|n| parts.transforms.get_mut(n).ok()) {
                let s = Vec2::splat(pct);
                if t.scale != s {
                    t.scale = s;
                }
            }
        }
    }

    // The fire-cooldown ring of a gradual-reload weapon (`SyncCooldown`, `UpdateCooldown`; shown again when the
    // weapon is taken out mid-wait, `WeaponsController.cs:1364-1367`; inferred: the equip delay counts as the wait,
    // the sim keeps both in one timer).
    let ring = held
        .and_then(|(d, s)| {
            let gradual = combat::level(d).ammo.is_reload_gradual;
            hud_fx::cooldown_fill(gradual, s.cooldown, combat::fire_interval(d))
        })
        .filter(|_| without.on("hud-fx"));
    parts.show(at(COOLDOWN), ring.is_some());
    parts.fill(at("CrosshairContainer/Cooldown/Image"), ring.unwrap_or(0.0));

    // Hit marker.
    let (left, fade, crit) = hud.marker;
    let alpha = if fade > 0.0 {
        (left / fade).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let color = if crit { CRIT_COLOR } else { Color::WHITE }.with_alpha(alpha);
    for corner in ["TopLeft", "TopRight", "BottomLeft", "BottomRight"] {
        for web in ["", "Web"] {
            parts.color(
                at(&format!("CrosshairContainer/HitMarkers/{corner}{web}")),
                color,
            );
        }
    }
    hud.marker.0 = (left - dt).max(0.0);

    // The ability slot (`AbilitySlotUI`, slot 0 = `Ability1`).
    let kit = rusty1v1_sim::abilities::kit(w, sim.me);
    let slot = kit.and_then(|k| {
        k.slots
            .first()
            .filter(|s| s.ability.is_some())
            .map(|s| (k, s))
    });
    parts.show(at("WebProV1/Abilities"), slot.is_some());
    if let Some((k, s)) = slot {
        let def = &cfg.abilities.abilities[usize::from(s.ability.unwrap_or_default())];
        let full = def.value(k.level, "Cooldown") * mode.ability_cooldown_multiplier;
        hud.ability_max = s
            .on_cooldown()
            .then(|| hud.ability_max.unwrap_or(s.cooldown));
        let duration = Class::of(&def.class)
            .and_then(Class::duration_key)
            .zip(s.ends.filter(|_| s.activated))
            .map(|(key, end)| {
                (
                    end.saturating_sub(w.tick) as f32 * cfg.dt,
                    def.value(k.level, key),
                )
            });
        let v = ability_view(s, full, hud.ability_max.unwrap_or(full), duration);
        let a = |p: &str| at(&join(ABILITY, p));
        if let (Some(icon), Some(name)) = (hud.ability_icon, ui.file.ability_icons.get(&def.id)) {
            parts.image(icon, &sprite(&server, name));
            if let Some(mut f) = a("Image").and_then(|e| fits.get_mut(e).ok()) {
                let want = aspect(&ui, name);
                if f.0 != want {
                    f.0 = want;
                }
            }
        }
        // The radial fills (`RADIALS`).
        parts.fill(
            a("CooldownFrame/CooldownImage"),
            v.cooldown.map_or(0.0, |c| c.1),
        );
        parts.fill(a("Duration"), v.duration.unwrap_or(0.0));
        parts.fill(
            a("Stocks/Outline"),
            v.stocks.and_then(|s| s.1).unwrap_or(1.0),
        );
        parts.show(a("CooldownFrame"), v.cooldown.is_some());
        if let Some((secs, _)) = v.cooldown {
            parts.text(a("CooldownFrame/CooldownText"), &secs.to_string(), None);
        }
        parts.show(a("Activated"), v.activated);
        parts.show(a("Duration"), v.duration.is_some());
        parts.show(a("Stocks"), v.stocks.is_some());
        if let Some((n, refill)) = v.stocks {
            parts.text(a("Stocks/AmountText"), &n.to_string(), None);
            parts.show(a("Stocks/Outline"), refill.is_some());
        }
        parts.show(a("Disabled"), false);
        // `ActionDisplay`: the key of `Ability1` in the player's bindings.
        if let Some(k) = &keymap {
            parts.text(
                a("ActionKey/WText (TMP)"),
                &k.label(Action::Ability(0)),
                None,
            );
        }
        // `AbilitySlotUsed`: the outline pulse.
        let used = hud.ability_used;
        parts.show(a("Outline"), used > 0.0);
        if used > 0.0 {
            let k = 1.0 - used / USED_TIME;
            if let Some(mut tr) = a("Outline").and_then(|e| parts.transforms.get_mut(e).ok()) {
                tr.scale = Vec2::splat(1.0 + 0.33 * k);
            }
            parts.color(a("Outline"), Color::WHITE.with_alpha(1.0 - k));
        }
        hud.ability_used = (used - dt).max(0.0);
    } else {
        hud.ability_max = None;
    }

    // Kill feed.
    for l in &mut hud.feed {
        l.age += dt;
    }
    hud.feed.retain(|l| l.age < FEED_TIME);
    for (k, item) in FEED_ITEMS.iter().enumerate() {
        let p = |x: &str| at(&format!("{FEED}/{item}{x}"));
        let line = hud.feed.get(k).cloned();
        parts.show(p(""), line.is_some());
        let Some(line) = line else { continue };
        parts.show(p("/Container/KillVariant"), true);
        parts.text(
            p("/Container/KillVariant/KillerNameText"),
            &line.left,
            Some(Color::WHITE),
        );
        parts.show(
            p("/Container/KillVariant/DeadPlayerName"),
            line.right.is_some(),
        );
        parts.text(
            p("/Container/KillVariant/DeadPlayerName"),
            line.right.as_deref().unwrap_or(""),
            Some(Color::WHITE),
        );
        parts.show(
            p("/Container/KillVariant/Container/SecondIcon"),
            line.headshot,
        );
        if let Some(&icon) = hud.feed_icons.get(k) {
            parts.image(icon, &sprite(&server, &line.icon));
            if let Ok(mut t) = parts.transforms.get_mut(icon) {
                let r = Rot2::degrees(line.angle);
                if t.rotation != r {
                    t.rotation = r;
                }
            }
            let first = p("/Container/KillVariant/Container/FirstIcon");
            if let Some(mut f) = first.and_then(|e| fits.get_mut(e).ok()) {
                let want = aspect(&ui, &line.icon);
                if f.0 != want {
                    f.0 = want;
                }
            }
        }
    }

    // Player counters (`PlayersCounterHUD.Awake`: only without `CanSeePlayerList`; nobody spectates).
    parts.show(at("WebProV1/PlayerCounter"), !mode.can_see_player_list);
    let counter = |p: &str| at(&format!("WebProV1/PlayerCounter/{p}"));
    parts.show(counter("PlayersSpectatingYouCounter"), false);
    let alive = w
        .avatars
        .iter()
        .filter(|x| x.alive && x.kind == AvatarKind::Human)
        .count();
    let kills = sim
        .roster()
        .iter()
        .find(|r| r.player == sim.me)
        .map_or(0, |r| r.kills);
    parts.text(
        counter("PlayersAliveCounter/CounterText (TMP)"),
        &alive.to_string(),
        None,
    );
    parts.text(
        counter("PlayersKilledCounter/CounterText (TMP)"),
        &kills.to_string(),
        None,
    );

    // Tips (`WebHudLayoutManager.UpdateTipsText`): emotes until the game starts, the free cursor after
    // it only where the hotbar can be rearranged.
    let started = w
        .game
        .as_ref()
        .is_none_or(|g| !matches!(g.phase, Phase::Waiting | Phase::Starting { .. }));
    parts.show(at("WebProV1/EmoteTipText"), !started);
    parts.show(
        at("WebProV1/FreeMouseText (TMP)"),
        started && mode.is_weapon_hotbar_adjustable,
    );
}

/// A converted node without its children (the base a moved node is placed from).
fn bare(ui: &Ui, path: &str) -> Option<UiNode> {
    let n = ui.node("hud", path)?;
    Some(UiNode {
        children: Vec::new(),
        ..n.clone()
    })
}

/// What moves on the HUD (Task 20, switch `hud-fx`): the crosshair in hand spreading and dimming
/// (`CrosshairController`), the kill feed items sliding in and fading out (`KillFeedItem.controller`).
#[allow(clippy::too_many_arguments)]
fn animate(
    sim: Res<Sim>,
    mut hud: ResMut<Hud>,
    ui: Res<Ui>,
    time: Res<Time>,
    without: Res<Without>,
    trees: Query<&Tree>,
    mut nodes: Query<(&mut Node, &mut UiTransform)>,
    mut fade: Fade,
) {
    if !without.on("hud-fx") {
        return;
    }
    let Ok(tree) = trees.get(hud.tree) else {
        return;
    };
    let w = sim.world();
    let Some(a) = w.avatar(sim.me) else { return };
    let cfg = &w.cfg;
    let hud = &mut *hud;
    let held = (a.building.is_none())
        .then(|| a.weapons.get(usize::from(a.slot)))
        .flatten()
        .map(|s| (&cfg.kit[s.def], s));
    let fired = hud.fired.take();
    if let Some(name) = crosshair(a, &cfg.kit) {
        let path = format!("CrosshairContainer/{name}");
        let def = ui.file.crosshairs.iter().find(|c| c.node == name);
        if let (Some(e), Some(def)) = (tree.get(&path), def) {
            if !hud.spreads.contains_key(name) {
                if let Some(n) = bare(&ui, &path) {
                    hud.spreads
                        .insert(name, (Spread::new(Vec2::from(n.rect.size)), n));
                }
            }
            if let Some((spread, node)) = hud.spreads.get_mut(name) {
                if let Some(t) = fired {
                    spread.fired(t);
                }
                // `UpdateCrosshairState`: only with a weapon in hand; a scoped weapon moves its scope instead.
                let aim = held.filter(|(d, _)| !d.zoom.has_scope).map(|(d, _)| {
                    let (now, to) = (a.aim.zoom, rusty1v1_sim::camera::Zoom::of(&d.zoom));
                    // `CameraManager.IsZoomed`: the camera has arrived (`Mathf.Approximately` on the three).
                    let there = (now.distance - to.distance).abs() < 1e-4
                        && (now.right_offset - to.right_offset).abs() < 1e-4
                        && (now.fov_deg - to.fov_deg).abs() < 1e-3;
                    match (a.aim.aiming, there) {
                        (false, _) => Aim::Hip,
                        (true, false) => Aim::ZoomingIn,
                        (true, true) => Aim::Zoomed,
                    }
                });
                spread.step(def, aim, time.delta_secs());
                if node.rect.size != spread.size.to_array() {
                    node.rect.size = spread.size.to_array();
                    if let Ok((mut n, mut t)) = nodes.get_mut(e) {
                        replace(&mut n, &mut t, node, None);
                    }
                }
            }
            let alpha = held.map_or(1.0, |(d, s)| {
                let gradual = combat::level(d).ammo.is_reload_gradual;
                hud_fx::crosshair_alpha(s.reload_ticks.is_some(), gradual, s.reserve)
            });
            fade.group(e, alpha);
        }
    }
    // The kill feed: each line's item at its age.
    if hud.feed_boxes.is_empty() {
        hud.feed_boxes = FEED_ITEMS
            .iter()
            .filter_map(|item| bare(&ui, &format!("{FEED}/{item}/Container")))
            .collect();
    }
    for (k, item) in FEED_ITEMS.iter().enumerate() {
        let (Some(line), Some(node)) = (hud.feed.get(k), hud.feed_boxes.get_mut(k)) else {
            continue;
        };
        let Some(e) = tree.get(&format!("{FEED}/{item}/Container")) else {
            continue;
        };
        let (pos, alpha) = hud_fx::feed_pose(&ui.file.clips, line.age);
        if node.rect.pos != pos.to_array() {
            node.rect.pos = pos.to_array();
            if let Ok((mut n, mut t)) = nodes.get_mut(e) {
                replace(&mut n, &mut t, node, None);
            }
        }
        fade.group(e, alpha);
    }
}

// ---------------------------------------------------------------- the port's own overlays

#[derive(Component, Clone, Copy, PartialEq)]
enum Note {
    Message,
    Banner,
    Help,
}

const PANEL: Color = Color::srgba(0.04, 0.05, 0.08, 0.62);

fn note(note: Note, value: &str, size: f32) -> impl Bundle {
    (
        note,
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            padding: UiRect::all(px(6)),
            ..default()
        },
        BackgroundColor(PANEL),
    )
}

/// Full-width strip whose children are centred.
fn strip(top: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn help(keymap: &Keymap) -> String {
    let k = |a| keymap.label(a);
    let all = |a: [Action; 4]| a.map(|a| keymap.label(a)).join("/");
    format!(
        "{} move, {} jump, {} crouch\n{} shoot / place, {} aim / reset edit\n{} pickaxe, {} shotgun, {} rifle, {} sniper\n{} reload / rotate ramp\n{} wall/floor/ramp/roof, wheel cycles\n{} edit: drag over tiles, again to confirm\n{} open / close a door (walking in opens it)\nclick captures the mouse, {} releases it\nF1 hides this",
        all([Action::Forward, Action::Left, Action::Back, Action::Right]),
        k(Action::Jump),
        k(Action::Crouch),
        k(Action::Fire),
        k(Action::Aim),
        k(Action::Slot(0)),
        k(Action::Slot(1)),
        k(Action::Slot(2)),
        k(Action::Slot(3)),
        k(Action::Reload),
        all(BUILD_ORDER.map(Action::Build)),
        k(Action::Edit),
        k(Action::Interact),
        k(Action::Release),
    )
}

fn notes_setup(mut commands: Commands, keymap: Res<Keymap>) {
    // Hidden until F1: the original shows no help.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            right: px(8),
            top: px(8),
            ..default()
        })
        .with_children(|c| {
            c.spawn((note(Note::Help, &help(&keymap), 14.0), Visibility::Hidden));
        });
    commands.spawn(strip(percent(24))).with_children(|row| {
        row.spawn(note(Note::Message, "", 20.0));
    });
    commands.spawn(strip(percent(62))).with_children(|row| {
        row.spawn(note(Note::Banner, "", 24.0));
    });
}

/// What a note should read; `None` hides it.
fn note_text(
    which: Note,
    sim: &Sim,
    editor: &Editor,
    toast: &Toast,
    grab: &Grab,
    state: &MatchUi,
) -> Option<String> {
    let a = sim.world().avatar(sim.me)?;
    let cfg = &sim.world().cfg;
    Some(match which {
        Note::Message => {
            if let Some(e) = &editor.0 {
                let p = sim.world().pieces.get(&e.piece)?;
                let def = cfg.piece(p.kind)?;
                let shape = def
                    .edit_patterns
                    .iter()
                    .find(|x| x.mask == e.mask)
                    .and_then(|x| def.options.get(usize::from(x.option)));
                let shape = shape.map_or("no such shape", |o| o.name.as_str());
                if toast.left > 0.0 {
                    format!("Editing {:?}: {shape}\n{}", p.kind, toast.text)
                } else {
                    format!("Editing {:?}: {shape}", p.kind)
                }
            } else if toast.left > 0.0 {
                toast.text.clone()
            } else {
                return None;
            }
        }
        Note::Banner => {
            if let Status::Closed(why) = sim.status() {
                format!(
                    "Disconnected from {}: {why}",
                    sim.server.as_deref().unwrap_or("the game")
                )
            } else if !a.alive && cfg.mode.respawn_on_death {
                "You died. Respawning...".into()
            } else if !a.alive {
                // No respawn (1v1): the match screens say how it ended.
                return None;
            } else if !grab.captured && !sim.scripted() && !state.paused && !state.result {
                "Click to capture the mouse".into()
            } else {
                return None;
            }
        }
        Note::Help => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn notes(
    sim: Res<Sim>,
    editor: Res<Editor>,
    grab: Res<Grab>,
    time: Res<Time>,
    state: Res<MatchUi>,
    keys: Res<ButtonInput<KeyCode>>,
    mut toast: ResMut<Toast>,
    mut q: Query<(&Note, &mut Text, &mut Visibility)>,
) {
    for (which, mut text, mut v) in &mut q {
        if *which == Note::Help {
            if keys.just_pressed(KeyCode::F1) {
                *v = if *v == Visibility::Hidden {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
            continue;
        }
        let shown = match note_text(*which, &sim, &editor, &toast, &grab, &state) {
            Some(s) => {
                if text.0 != s {
                    text.0 = s;
                }
                true
            }
            None => false,
        };
        v.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    toast.left -= time.delta_secs();
}

/// The HUD's parts each part of [`crate::external::HudMask`] switches off (Task 26).
const MASK_HEALTH: &[&str] = &[
    "WebProV1/HealthBar",
    "WebProV1/DuosHolder",
    "WebProV1/BuildingAmmo",
];
const MASK_WEAPONS: &[&str] = &[
    "WebProV1/Weapons",
    "WebProV1/Buildings",
    "WebProV1/AmmoContainer",
    "WebProV1/Abilities",
    "WebProV1/UltimateSlotUI",
    "CrosshairContainer",
];
const MASK_STORM: &[&str] = &["WebProV1/Minimap", "ZoneMessage", "InsideZoneWarning"];
const MASK_SCOREBOARD: &[&str] = &["KillFeed", "WebProV1/PlayerCounter"];

/// An external mode's [`crate::external::HudMask`]: what it switches off stays off, whatever `update` showed
/// this frame; the team scores and the scoreboard (`arena_hud.rs`) too.
fn mask(
    view: Res<crate::external::LiveEventView>,
    hud: Res<Hud>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
) {
    let m = view.hud;
    let Ok(tree) = trees.get(hud.tree) else {
        return;
    };
    for (off, paths) in [
        (m.health, MASK_HEALTH),
        (m.weapons, MASK_WEAPONS),
        (m.storm, MASK_STORM),
        (m.scoreboard, MASK_SCOREBOARD),
    ] {
        for p in paths.iter().filter(|_| off) {
            crate::menu::set_display(&mut nodes, tree.get(p), false);
        }
    }
    if m.scoreboard {
        let boards = trees
            .iter()
            .filter(|t| matches!(t.screen.as_str(), "team_scores" | "scoreboard"));
        for root in boards.map(|t| t.get("")).collect::<Vec<_>>() {
            crate::menu::set_display(&mut nodes, root, false);
        }
    }
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, notes_setup.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                spawn
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            )
            .add_systems(Update, events.in_set(SceneSet::Sync))
            .add_systems(
                Update,
                (prepare, update, animate, fit, mask)
                    .chain()
                    .in_set(SceneSet::Draw)
                    .run_if(resource_exists::<Hud>)
                    .run_if(resource_exists::<Ui>),
            )
            .add_systems(Update, notes.in_set(SceneSet::Draw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit() -> Vec<WeaponDef> {
        let data = crate::sim::tests::data();
        data.weapons
            .starting_weapons
            .iter()
            .map(|id| data.weapons.by_id(id).unwrap().clone())
            .collect()
    }

    fn state(def: &WeaponDef, magazine: i32, reserve: i32) -> WeaponState {
        let mut s = WeaponState::new(0, def, false, 100.0);
        s.magazine = magazine;
        s.reserve = reserve;
        s
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn hotbar_slots_show_icon_ammo_and_selection() {
        let kit = kit();
        let (pick, ar) = (&kit[0], &kit[2]);
        let v = slot_view(0, 4, Some((pick, &state(pick, 0, 0))), true, true);
        assert_eq!(
            v,
            SlotView {
                shown: true,
                icon: Some("Pickaxe_3"),
                selected: true,
                ammo: None,
                ammo_icon: false,
            }
        );
        let v = slot_view(2, 4, Some((ar, &state(ar, 21, 90))), true, false);
        assert_eq!(v.ammo, Some((21, false)), "unlimited: the magazine");
        assert!(v.ammo_icon && !v.selected);
        assert_eq!(v.icon, Some("Default_Assault_Rifle_Hotbar_Icon_1"));
        let v = slot_view(2, 4, Some((ar, &state(ar, 0, 30))), false, false);
        assert_eq!(v.ammo, Some((30, false)), "limited: magazine + reserve");
        let v = slot_view(2, 4, Some((ar, &state(ar, 0, 0))), false, false);
        assert_eq!(v.ammo, Some((0, true)), "empty colour");
        assert!(
            !slot_view(4, 4, None, true, false).shown,
            "past MaxWeaponSlots"
        );
        let empty = slot_view(3, 4, None, true, false);
        assert!(empty.shown && empty.icon.is_none());
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_ammo_box_follows_set_weapon_ammo() {
        let kit = kit();
        let (pick, ar) = (&kit[0], &kit[2]);
        let s = state(ar, 21, 90);
        let v = ammo_view(false, Some((ar, &s)), true);
        assert_eq!(
            (v.magazine, v.reserve, v.infinity, v.icon),
            (Some(21), None, true, true)
        );
        let v = ammo_view(false, Some((ar, &s)), false);
        assert_eq!((v.reserve, v.infinity), (Some(90), false));
        let v = ammo_view(false, Some((pick, &state(pick, 0, 0))), true);
        assert!(
            v.shown && v.magazine.is_none() && !v.infinity && !v.icon,
            "melee: nothing"
        );
        assert!(!ammo_view(true, Some((ar, &s)), true).shown, "build mode");
    }

    #[test]
    fn bars_jump_down_then_ease_the_red_part() {
        let mut b = Bar::default();
        b.set(100, 100);
        assert_eq!((b.fill, b.decrease), (1.0, 1.0));
        b.set(40, 100);
        assert_eq!(b.fill, 0.4, "the fill drops at once");
        assert_eq!(b.decrease, 1.0);
        b.step(2.5);
        assert!(
            (b.decrease - (1.0 - 0.6 * 0.25)).abs() < 1e-5,
            "{}",
            b.decrease
        );
        for _ in 0..10 {
            b.step(1.0);
        }
        assert!((b.decrease - 0.4).abs() < 1e-5);
        b.set(80, 100);
        b.step(5.0);
        assert!((b.fill - 0.8).abs() < 1e-5, "rising: the fill eases up");
        assert!(b.decrease <= 0.8);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn crosshairs_per_weapon() {
        let kit = kit();
        let mut a = Avatar::new(0, AvatarKind::Human, Vec3::ZERO, 0.0);
        a.weapons = kit
            .iter()
            .enumerate()
            .map(|(i, d)| WeaponState::new(i, d, false, 100.0))
            .collect();
        a.building = None;
        let names: Vec<_> = (0..4)
            .map(|s| {
                a.slot = s;
                crosshair(&a, &kit)
            })
            .collect();
        assert_eq!(
            names,
            [
                Some("DefaultCrosshair"),
                Some("ShotgunCrosshair"),
                Some("ARCrosshair"),
                Some("SniperCrossHair")
            ]
        );
        a.building = Some(BUILD_ORDER[0]);
        assert_eq!(crosshair(&a, &kit), Some("DefaultCrosshair"));
        a.alive = false;
        assert_eq!(crosshair(&a, &kit), None);
    }

    #[test]
    fn the_ability_slot_counts_down_from_a_kit() {
        // A 3-stock slot with one used: 2 left; the refill ring shows the part done, cooldown 6 s with 4.5 s to go:
        // 1 - 4.5 / 6 = 0.25.
        let s = Slot {
            ability: Some(0),
            cooldown: 4.5,
            reuse: 0.0,
            stock: 2,
            max_stock: 3,
            activated: false,
            ends: None,
        };
        let v = ability_view(&s, 6.0, 6.0, None);
        assert_eq!(v.cooldown, None, "a stock left: not on cooldown");
        assert_eq!(v.stocks, Some((2, Some(0.25))));
        // No stock left with 2.2 s to go of a countdown that started at 4: ceil 2.2 = 3, fill 2.2 / 4 = 0.55.
        let s = Slot {
            stock: 0,
            cooldown: 2.2,
            ..s
        };
        let v = ability_view(&s, 6.0, 4.0, None);
        assert_eq!(v.cooldown.map(|c| c.0), Some(3));
        assert!((v.cooldown.unwrap().1 - 0.55).abs() < 1e-6);
        // A one-stock duration ability running: activated, the duration frame at 1.5 / 6 = 0.25 left, no stocks.
        let s = Slot {
            ability: Some(0),
            cooldown: 0.0,
            reuse: 0.0,
            stock: 1,
            max_stock: 1,
            activated: true,
            ends: Some(100),
        };
        let v = ability_view(&s, 20.0, 20.0, Some((1.5, 6.0)));
        assert_eq!(
            (v.activated, v.stocks, v.duration),
            (true, None, Some(0.25))
        );
        // Activated and on cooldown (a stock ability out of stocks): the cooldown state wins.
        let s = Slot {
            stock: 0,
            cooldown: 5.0,
            ..s
        };
        assert!(!ability_view(&s, 20.0, 20.0, None).activated);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn kill_feed_lines() {
        let l = feed_line(
            "Friend",
            Some(("Super", Some("lol.1v1.weapons.ar.default"))),
            DamageCause::Weapon { slot: 2 },
            true,
        );
        assert_eq!(
            (
                l.left.as_str(),
                l.icon.as_str(),
                l.angle,
                l.headshot,
                l.right.as_deref()
            ),
            ("Super", "rifle_1", 45.0, true, Some("Friend"))
        );
        let l = feed_line("Friend", None, DamageCause::Fall, false);
        assert_eq!(
            (l.left.as_str(), l.icon.as_str(), l.right),
            ("Friend", FALL_ICON, None)
        );
        let l = feed_line(
            "Friend",
            Some(("Super", Some("lol.1v1.weapons.scar"))),
            DamageCause::Weapon { slot: 1 },
            false,
        );
        assert_eq!(l.icon, DEFAULT_ICON);
        assert_eq!(fit_percent(2.0, 1.0), (50.0, 100.0));
        let data = crate::sim::tests::data();
        let def = |id: &str| data.abilities.by_id(id).unwrap().1;
        let icons = [
            ("lol.1v1.abilities.dash", "Quick_Active_0"),
            ("lol.1v1.abilities.aqua_cannon", "Poseidon_Active"),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .into();
        let dash = def("lol.1v1.abilities.dash");
        assert_eq!(ability_feed_icon(&icons, dash), "Quick_Active_0");
        // Aqua Cannon is not in the `Abilities` registry: `TryGetAbility` fails, the default icon shows.
        let aqua = def("lol.1v1.abilities.aqua_cannon");
        assert_eq!(ability_feed_icon(&icons, aqua), DEFAULT_ICON);
        assert_eq!(fit_percent(1.0, 2.0), (100.0, 50.0));
    }
}
