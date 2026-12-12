//! The champion screens (Task 16, `docs/port/abilities.md` "Champions UI and client hooks (B4)", `docs/port/ui.md`
//! §3): `ChampionSelectionScreen` (the champions as cards), `ChampionOverviewScreen` (one champion: its abilities,
//! its skins, Select) and `ChampionAbilitiesInfoScreen` (the abilities in full and the ten level upgrades), the
//! lobby's `ChampionsLobbyButton` and the `ChampionsNavigationBar` under these screens and the locker. Code:
//! `DEC/Justplay/Champions/UI/*`, `DEC/UserChampions.cs`, `DEC/PlayerChampionService.cs`, `DEC/PlayerSkinService.cs`,
//! `DEC/ServerSkinsEntry.cs`.
//!
//! Every champion is owned. Its level is the signed-in account's (`wallet::Purse`, `UserChampions.GetChampionLevel`;
//! offline or not signed in: 0, Task 17, `abilities.md` §2): the cards and the overview show it with the champion's
//! shards against the next upgrade's cost (`ChampionShardProgressionBar`), the overview's Upgrade button with its
//! LOL coin price spends them (`ChampionUpgradeUI` → `POST /me/champions/upgrade`), and the abilities screens read
//! the level's numbers. Nothing is bought with money: shards and coins are earned (`backend.md` §10); no "Try". The
//! champion played is `Profile::champion`, sent in the `Hello`; signed in, the server keeps it with the profile
//! (`account.rs`, `backend.md`).
//!
//! **A champion wears only its own skins** (Task 17, `rusty1v1_protocol::api::champion_skins`: which skins are whose,
//! inferred from the skin ids, and `PlayerSkinManager.IsInvalidChampionSkin`). None is locked.
use bevy::prelude::*;
use rusty1v1_data::combat::{AbilitiesFile, AbilityDef, ChampionDef};
use rusty1v1_data::skins::{Skin, SkinsFile};
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::champion_skins as rule;
use rusty1v1_protocol::api::wallet::{Wallet, MAX_LEVEL};
use rusty1v1_protocol::api::Cosmetics;
use rusty1v1_sim::abilities::{Class, PASSIVE_LEVEL};

use crate::boot::Game;
use crate::character::{CharacterArt, Rigs};
use crate::locker::{drop_stage, idle_stage, show_skin, spawn_stage, Stage};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::skins::Skins;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Label, Tree, Ui, ART};
use crate::wallet::Purse;

/// What every champion id starts with (`ChampionData.ID`).
pub const ID_START: &str = "lol.1v1.champions.";
// ---------------------------------------------------------------- rules (pure)

/// `--champion` / `&champion=`: an id, an id without [`ID_START`] (`violet`, `tron`) or a name (`Jade Dragon`).
pub fn find<'a>(a: &'a AbilitiesFile, key: &str) -> Option<&'a ChampionDef> {
    let key = key.trim();
    a.champion(key)
        .or_else(|| a.champion(&format!("{ID_START}{key}")))
        .map(|(_, c)| c)
        .or_else(|| {
            a.champions
                .iter()
                .find(|c| name(c).eq_ignore_ascii_case(key))
        })
}

/// A champion's name: `ChampionProductData.DisplayName` comes from the backend, so the asset's name stands in
/// **(inferred)**, as skins' names do (`skins.md` §1).
pub fn name(c: &ChampionDef) -> &str {
    &c.asset
}

/// `UserChampions.EquippedChampion`: the selected one, else `GameProperties.DefaultChampion` (Quick).
pub fn equipped<'a>(a: &'a AbilitiesFile, profile: &Profile) -> &'a ChampionDef {
    profile
        .champion
        .as_deref()
        .and_then(|id| a.champion(id))
        .or_else(|| a.champion(&a.default_champion))
        .map(|(_, c)| c)
        .expect("validated: the default champion exists")
}

/// `ChampionsUtils.GetChampionBySkin` (`api::champion_skins`, inferred mapping).
pub fn champion_of_skin<'a>(a: &'a AbilitiesFile, skin: &str) -> Option<&'a ChampionDef> {
    rule::champion_of(a, skin)
}

/// `ChampionProductData.GetSkinsOrdered`: the champion's skins, owned first (all are), then available (unknown
/// here: all count), then by rarity, highest first; LINQ's `orderby` is stable, so `skins.ron`'s order otherwise.
pub fn skins<'a>(a: &'a AbilitiesFile, s: &'a SkinsFile, c: &'a ChampionDef) -> Vec<&'a Skin> {
    let mut list: Vec<&Skin> = rule::skins_of(a, s, &c.id).collect();
    list.sort_by_key(|k| std::cmp::Reverse(crate::locker::rarity(k) as usize));
    list
}

/// `ChampionProductData.DefaultSkin` **(inferred)**: its `.default` pack skin, else its only skin.
pub fn default_skin<'a>(
    a: &'a AbilitiesFile,
    s: &'a SkinsFile,
    c: &'a ChampionDef,
) -> Option<&'a Skin> {
    rule::default_of(a, s, &c.id)
}

/// `ServerSkinsEntry.GetEquippedChampionSkin`: the champion's equipped skin (one of its own,
/// `IsInvalidChampionSkin`), else its default.
pub fn champion_skin(data: &DataPack, profile: &Profile, c: &ChampionDef) -> String {
    let a = &data.abilities;
    profile
        .champion_skins
        .get(&c.id)
        .filter(|s| champion_of_skin(a, s).is_some_and(|x| x.id == c.id))
        .cloned()
        .or_else(|| default_skin(a, &data.skins, c).map(|k| k.id.clone()))
        .unwrap_or_else(|| data.skins.default.clone())
}

/// `ServerSkinsEntry.EquippedChampionSkin`: what the player wears (the lobby character, the locker's equipped
/// mark, the `Hello`): the played champion's skin.
pub fn worn(data: &DataPack, profile: &Profile) -> String {
    champion_skin(data, profile, equipped(&data.abilities, profile))
}

/// The local profile under the rule (v0.16.0's locker wore any skin with any champion): `api::champion_skins::fix`,
/// as the backend's migration does for accounts. Whether it changed.
pub fn fix_profile(data: &DataPack, p: &mut Profile) -> bool {
    let mut c = Cosmetics {
        skin: p.skin.clone(),
        champion: p.champion.clone(),
        champion_skins: Some(p.champion_skins.clone()),
        ..Default::default()
    };
    if !rule::fix(&data.abilities, &data.skins, &mut c) {
        return false;
    }
    (p.skin, p.champion) = (c.skin, c.champion);
    p.champion_skins = c.champion_skins.unwrap_or_default();
    true
}

/// `PlayerChampionService.SelectChampion`: the champion played; the character then wears that champion's skin
/// (`EquippedChampionSkin` → `PlayerSkinManager.UpdateEquippedSkin`).
pub fn select(data: &DataPack, profile: &mut Profile, champion: &str) {
    let Some((_, c)) = data.abilities.champion(champion) else {
        return;
    };
    profile.skin = Some(champion_skin(data, profile, c));
    profile.champion = Some(c.id.clone());
}

/// `PlayerSkinService.EquipSkin`: the skin becomes its champion's equipped skin; it is worn when that champion is
/// the one played.
pub fn equip_skin(data: &DataPack, profile: &mut Profile, skin: &str) {
    let Some(c) = champion_of_skin(&data.abilities, skin) else {
        return;
    };
    profile.champion_skins.insert(c.id.clone(), skin.to_owned());
    if equipped(&data.abilities, profile).id == c.id {
        profile.skin = Some(skin.to_owned());
    }
}

/// `UserChampions.GetChampionLevel`: the signed-in account's (`Purse`), else 0 (offline, not signed in: what the
/// server plays, `abilities.md` §2). Out of a match there is no kit to read.
pub fn level(wallet: Option<&Wallet>, c: &ChampionDef) -> u8 {
    wallet.map_or(0, |w| w.level(&c.id))
}

/// `UserChampions.IsChampionAtMaxLevel`: `Level >= 10`.
fn maxed(level: u8) -> bool {
    level >= MAX_LEVEL
}

/// `UserChampions.CanChampionBeUpgraded`: below the top level with the shards and coins of the level's upgrade
/// (signed in only: there is nothing to spend otherwise).
pub fn upgradable(wallet: Option<&Wallet>, c: &ChampionDef) -> bool {
    wallet.is_some_and(|w| w.upgrade_cost(c).is_ok())
}

/// `ChampionShardProgressionBar.Display`: the fill (`shards / cost`, at most 1; 1 for a free level) and
/// `"{shards}/{cost}"` of `UpgradeCosts[level]`.
pub fn shard_bar(wallet: Option<&Wallet>, c: &ChampionDef) -> (f32, String) {
    let shards = wallet.map_or(0, |w| w.shards(&c.id));
    let cost = c
        .upgrade_costs
        .get(usize::from(level(wallet, c)))
        .map_or(0, |u| u.shards);
    let fill = if cost > 0 {
        (shards as f32 / cost as f32).min(1.0)
    } else {
        1.0
    };
    (fill, format!("{shards}/{cost}"))
}

/// `ChampionUpgradeUI.RefreshDisplay`'s `_lolCoinsCostTexts`: the level's LOL coin price, and whether the player
/// has that many (`HasEnoughCurrency`: neutral colour, else the not-enough red).
pub fn coin_price(wallet: Option<&Wallet>, c: &ChampionDef) -> (u32, bool) {
    let coins = c
        .upgrade_costs
        .get(usize::from(level(wallet, c)))
        .map_or(0, |u| u.coins);
    (coins, wallet.map_or(0, |w| w.coins) >= u64::from(coins))
}

/// `InventoryUISettings` (`EXP/Resources/InventoryUISettings.asset`): `_levelUpColor`, `_championSliderColor`,
/// `_neutralColor`, `_notEnoughCurrencyColor`.
const LEVEL_UP: Color = Color::srgb(0.427_451, 1.0, 0.0);
const CHAMPION_SLIDER: Color = Color::srgb(0.988_235_3, 0.478_431_37, 0.388_235_3);
const NEUTRAL: Color = Color::srgb(0.996_078_5, 0.996_078_5, 0.996_078_5);
const NOT_ENOUGH: Color = Color::srgb(0.925_490_2, 0.0, 0.172_549_02);

/// `ChampionAbilityDisplay.GetUnlockText`: "Unlocks at level {0}" (3 for a passive, 0 for an active).
pub fn unlock_text(def: &AbilityDef) -> String {
    format!(
        "Unlocks at level {}",
        if def.passive { PASSIVE_LEVEL } else { 0 }
    )
}

/// `Ability.Type.ToString()` (`AbilityType`).
pub fn kind(def: &AbilityDef) -> &'static str {
    if def.passive {
        "Passive"
    } else {
        "Active"
    }
}

/// C#'s `float.ToString()` (shortest round trip), what `string.Format` shows for a float argument.
fn num(v: f32) -> String {
    format!("{v}")
}

/// `Mathf.RoundToInt` (`Math.Round`: halves to even).
fn round_to_int(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// The arguments each ability's `GetDescription(level)` passes to `string.Format(DescriptionFormat, ...)`
/// (`DEC/Justplay/Gameplay/Abilities/<Class>.cs`); the unused abilities' formats are empty.
pub fn description_args(def: &AbilityDef, level: u8) -> Vec<String> {
    let v = |k: &str| def.value(level, k);
    let f = |k: &str| num(v(k));
    use Class::*;
    let Some(class) = Class::of(&def.class) else {
        return Vec::new();
    };
    match class {
        AquaCannon => vec![(v("Duration") as i32).to_string()],
        BarrierShockwave => vec![
            f("Duration"),
            round_to_int(v("DamageSoakedMultiplier") * 100.0).to_string(),
        ],
        BatSwarm => vec![f("Duration"), f("FlySpeedBonusPercent")],
        Combust => vec![f("HeatWaveRange"), f("HeatWaveDuration"), f("Cooldown")],
        Dash => vec![f("Distance"), f("Cooldown")],
        DragonsGrasp => vec![
            ((v("ProjectileData.Speed") * v("ProjectileData.Lifetime")).ceil() as i32).to_string(),
            f("ProjectileData.Speed"),
            f("Cooldown"),
        ],
        ElectroOrb => vec![f("ZoneSize"), f("ZoneSlowData.PercentageAmount")],
        Leap => vec![f("ReloadPercentage"), f("MaxStocks"), f("Cooldown")],
        RoyalDecree => vec![
            f("DetectionRadius"),
            round_to_int(v("HPMult") * 100.0).to_string(),
            f("Cooldown"),
        ],
        ShadowClone => vec![
            f("TeleportDistance"),
            f("InvisibilityDuration"),
            f("DecoyDuration"),
        ],
        Snowball => vec![
            num(v("SnowballHPMult") * 100.0),
            f("MovementForce"),
            f("Cooldown"),
        ],
        Ambush => vec![num(v("BonusDamageMultiplier") * 100.0)],
        CityOfGold => vec![f("BonusHPPercentage")],
        Conductivity => vec![f("HealPercentagePerSecond")],
        DeathFromAbove => vec![f("SlowDownDuration")],
        FrostyRecovery => vec![f("HealPercentage"), f("Cooldown")],
        InescapableHeat => vec![f("StatusData.PercentageAmount"), f("StatusData.Duration")],
        OceansFury => vec![
            ((v("HealthPercentTreshold") * 100.0) as i32).to_string(),
            ((v("OutgoingDamageIncreasePercentage") * 100.0) as i32).to_string(),
            ((v("IncomingDamageReductionPercentage") * 100.0) as i32).to_string(),
        ],
        OnTheRun => vec![f("SpeedMultiplier")],
        ProtectiveArmor => vec![
            f("StatusData.DamageReductionPercentage"),
            f("StatusData.LingerDuration"),
        ],
        SpiritualPresence => vec![
            f("StatusData.DamageReductionPercentage"),
            f("StatusData.Duration"),
        ],
        TheThirst => vec![f("DamageSiphonPercent")],
        Sprint | Slice | Electrostorm | SmokeCloud => Vec::new(),
    }
}

/// `Ability.GetDescription(level)` from its `DescriptionFormat` (a text of the asset pipeline).
pub fn description(def: &AbilityDef, format: &str, level: u8) -> String {
    let args = description_args(def, level);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    crate::ui::text::format(&crate::ui::text::plain(format), &refs)
}

/// `ChampionAbilityDisplay`: "Cooldown: {0}" with `ActiveAbility.GetCooldown(level)`, for active abilities only.
pub fn cooldown_text(def: &AbilityDef, level: u8) -> Option<String> {
    (!def.passive).then(|| format!("Cooldown: {}", num(def.value(level, "Cooldown"))))
}

/// `ChampionAbilityDisplay.IsAbilityUnlocked`: actives from level 0, passives from 3.
pub fn unlocked(def: &AbilityDef, level: u8) -> bool {
    !def.passive || level >= PASSIVE_LEVEL
}

/// `ChampionInfoDisplay` / `AbilityUpgradeCardDisplay`'s level texts: "Lvl. {0}" (the scene's formats differ only in
/// rich-text sizes, which are not drawn, `ui.md` §8.2).
pub fn level_text(level: u8) -> String {
    format!("Lvl. {level}")
}

/// `ChampionSelectionScreen._headerFormat` without its colour tag: owned of all.
pub fn header(owned: usize, all: usize) -> String {
    format!("Champions {}/{all}", owned.min(all))
}

/// The cards' order (`ChampionProductDataFactory.GetAllProductsOrdered`: owned first; the products' own order is the
/// backend's, so `abilities.ron`'s (by asset name) **(inferred)**).
pub fn order(a: &AbilitiesFile) -> Vec<&ChampionDef> {
    a.champions.iter().collect()
}

/// `BrowseToChampionByOffset`: the next or previous champion, wrapping. (The original's `% Count` of a negative
/// index goes to the last one too.)
pub fn browse(n: usize, at: usize, offset: i32) -> usize {
    if n == 0 {
        return 0;
    }
    let i = (at as i64 + i64::from(offset)) % n as i64;
    if i < 0 {
        n - 1
    } else {
        i as usize
    }
}

/// An ability's picture (`AbilityUXData.Icon`, `ui.ron` `ability_icons`).
pub fn icon<'a>(ui: &'a Ui, ability: &str) -> Option<&'a str> {
    ui.file.ability_icons.get(ability).map(String::as_str)
}

// ---------------------------------------------------------------- state

/// What the screens show.
#[derive(Resource, Default)]
pub struct Champions {
    /// The champion of the overview and abilities screens (an index of `abilities.ron` `champions`).
    pub shown: usize,
    /// The skins panel is open (`ChampionSkinsDisplay.SetState`), and the skin picked in it (`_selectedSkin`).
    pub skins_open: bool,
    pub picked: Option<String>,
    /// Repaint the screens.
    pub dirty: bool,
}

const CARDS: &str = "Holder/HorizontalLayout/ChampionsList/Viewport/Content";
const SKIN_ITEMS: &str = "Holder/SkinsOverlay/BottomPanel/SkinsList/Viewport/Content";
const OVERVIEW_INFO: &str = "Holder/HeroPanel/DetailsPanel/InfoPanel/HeroLevelProgression";
/// `ChampionSelectionScreen._championCards` (12), `ChampionSkinsDisplay._skinItems` (13), `_upgradeDisplays` (10).
const CARD_COUNT: usize = 12;
const SKIN_ITEM_COUNT: usize = 13;
const UPGRADES: usize = 10;

/// A pre-built copy's name: `Name`, `Name (1)`, `Name (2)`...
fn nth(name: &str, i: usize) -> String {
    if i == 0 {
        name.to_owned()
    } else {
        format!("{name} ({i})")
    }
}

/// `ChampionsNavigationBar` tabs (`_navBarItems`: `ChampionSelection`, `ChampionsOverview`, `Loadout`, `Locker`).
const TABS: [(&str, Option<Screen>); 4] = [
    ("ChampionsTab", Some(Screen::ChampionSelection)),
    ("OverviewTab (1)", Some(Screen::ChampionOverview)),
    // Loadouts are off (brainstorm 1.16): hidden.
    ("LoadoutTab (2)", None),
    ("LockerTab (3)", Some(Screen::Locker)),
];

/// `ChampionsNavigationBar.RefreshState`: the current screen's tab active, the others inactive, no new badges.
pub fn nav_bar(nodes: &mut Query<&mut Node>, tree: &Tree, base: &str, current: Screen) {
    set_display(nodes, tree.get(base), true);
    for (tab, screen) in TABS {
        let at = |p: &str| tree.get(&format!("{base}/{tab}{p}"));
        set_display(nodes, at(""), screen.is_some());
        let on = screen == Some(current);
        set_display(nodes, at("/Active"), on);
        set_display(nodes, at("/Inactive"), !on);
        set_display(nodes, at("/Inactive/NewBadge"), false);
    }
}

/// A nav bar tab's screen, from a click on its `Inactive` button.
fn tab_of(path: &str) -> Option<Screen> {
    TABS.iter()
        .find(|(t, _)| path.contains(&format!("BottomAnchor/{t}/")))
        .and_then(|(_, s)| *s)
}

// ---------------------------------------------------------------- systems

#[allow(clippy::too_many_arguments)]
fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut flow: ResMut<Flow>,
    mut state: ResMut<Champions>,
    mut profile: ResMut<Profile>,
    game: Res<Game>,
    (mut purse, account): (ResMut<Purse>, Res<crate::account::Account>),
) {
    let data = &game.data;
    let n = data.abilities.champions.len();
    let before = flow.nav.current();
    let mut darkener = false;
    let mut item = false;
    for c in clicked.read() {
        let name = c.name();
        match c.screen.as_str() {
            // `ChampionsLobbyButton` (`OnClickScreenSwitcher` → `ChampionSelection`).
            "lobby"
                if c.path
                    .starts_with("LeftLayoutHolder/LeftSidePanel/ChampionsButton") =>
            {
                flow.go(Screen::ChampionSelection);
            }
            "champion_selection" | "champion_overview" | "locker" if tab_of(&c.path).is_some() => {
                match tab_of(&c.path) {
                    // `ShowEquippedChampionOverview` (`ClearNavigationHistory` first).
                    Some(Screen::ChampionOverview) => {
                        let id = &equipped(&data.abilities, &profile).id;
                        state.shown = data.abilities.champion(id).map_or(0, |(i, _)| i);
                        flow.clear_to(Screen::ChampionOverview);
                    }
                    // `OnClickScreenSwitcher` with `_clearHistory` (nothing when it is the current screen:
                    // `ValidateCanMoveToScreen`).
                    Some(s) if s != flow.nav.current() => flow.clear_to(s),
                    Some(_) => {}
                    None => {}
                }
            }
            "champion_selection" if name.starts_with("ChampionCard") => {
                // `ChampionCard.OnClick` → `ShowChampionOverviewScreen`.
                let k = (0..CARD_COUNT).find(|&k| nth("ChampionCard", k) == name);
                if let Some(c) = k.and_then(|k| order(&data.abilities).get(k).copied()) {
                    state.shown = data.abilities.champion(&c.id).map_or(0, |(i, _)| i);
                    flow.go(Screen::ChampionOverview);
                }
            }
            "champion_overview" => match name {
                "SelectButton" => {
                    // `SelectChampion`: select, then `SwitchToMainScreen`.
                    let id = data.abilities.champions[state.shown.min(n - 1)].id.clone();
                    select(data, &mut profile, &id);
                    flow.clear_to(Screen::Lobby);
                }
                "ArrowLeftButton" | "ArrowRightButton" => {
                    let off = if name == "ArrowLeftButton" { -1 } else { 1 };
                    finish_skins(data, &mut state, &mut profile);
                    state.shown = browse(n, state.shown, off);
                }
                "DetailsPanel" => {
                    finish_skins(data, &mut state, &mut profile);
                    flow.go(Screen::ChampionAbilities);
                }
                // `ChampionUpgradeUI.UpgradeClicked` (the active button shows only when it can be upgraded): one
                // level, the server spends the shards and coins and answers the new wallet. One request at a time
                // (the original batched them, `FlushUpgrades`). Its sound (`_upgradeSoundClip`) is not ported.
                "UpgradeButonActive" => {
                    let c = &data.abilities.champions[state.shown.min(n - 1)];
                    if upgradable(purse.me.as_ref(), c) && !purse.busy() {
                        let body = serde_json::to_string(
                            &rusty1v1_protocol::api::wallet::ChampionUpgrade {
                                champion: c.id.clone(),
                            },
                        )
                        .expect("serializes");
                        purse.send(&account, &profile, "POST", "/me/champions/upgrade", body);
                    }
                }
                "ChangeSkinButton" => state.skins_open = true,
                "Darkener" => darkener = true,
                _ if name.starts_with("ChampionSkinThumbnail") => {
                    item = true;
                    let c = &data.abilities.champions[state.shown.min(n - 1)];
                    let list = skins(&data.abilities, &data.skins, c);
                    let k = (0..SKIN_ITEM_COUNT).find(|&k| nth("ChampionSkinThumbnail", k) == name);
                    if let Some(s) = k.and_then(|k| list.get(k)) {
                        state.picked = Some(s.id.clone());
                    }
                }
                _ => {}
            },
            _ => {}
        }
        state.dirty = true;
    }
    // The darkener behind the list closes it (`SetState(false)`), unless the click was on an item.
    if darkener && !item {
        finish_skins(data, &mut state, &mut profile);
    }
    let now = flow.nav.current();
    if now != before {
        // Leaving the overview equips the picked skin (`ChampionSkinsDisplay.OnDisable`).
        if before == Screen::ChampionOverview {
            finish_skins(data, &mut state, &mut profile);
        }
        state.dirty = true;
    }
}

/// `ChampionSkinsDisplay.SetState(false)` / `OnDisable`: the picked skin is equipped (`EquipSelectedSkin`), the panel
/// closes.
fn finish_skins(data: &DataPack, state: &mut Champions, profile: &mut Profile) {
    if let Some(s) = state.picked.take() {
        equip_skin(data, profile, &s);
    }
    state.skins_open = false;
    state.dirty = true;
}

/// What painting needs.
#[derive(bevy::ecs::system::SystemParam)]
struct Paint<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    images: Query<'w, 's, &'static mut ImageNode>,
    transforms: Query<'w, 's, &'static mut bevy::ui::UiTransform>,
    colors: Query<'w, 's, &'static mut TextColor>,
    server: Res<'w, AssetServer>,
}

impl Paint<'_, '_> {
    fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }

    fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }

    fn text_color(&mut self, e: Option<Entity>, c: Color) {
        let label = e.and_then(|e| self.labels.get(e).ok());
        if let Some(mut tc) = label.and_then(|l| self.colors.get_mut(l.0).ok()) {
            tc.set_if_neq(TextColor(c));
        }
    }

    /// Puts the picture at `path` (under the asset folder) into the node's image.
    fn image(&mut self, e: Option<Entity>, path: String) {
        if let Some(mut img) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if img
                .image
                .path()
                .is_none_or(|p| p.path().to_str() != Some(path.as_str()))
            {
                img.image = self.server.load(path);
            }
        }
    }

    /// A filled image (`Image.fillAmount`, horizontal from the left): stretched over `v` of its parent (as
    /// `progression.rs`).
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

    fn color(&mut self, e: Option<Entity>, c: Color) {
        if let Some(mut img) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if img.color != c {
                img.color = c;
            }
        }
    }
}

fn sprite_path(name: &str) -> String {
    format!("{ART}/sprites/{name}.png")
}

fn thumbnail_path(s: &Skin) -> String {
    format!("{ART}/skins/{}.png", s.thumbnail)
}

/// `ChampionInfoDisplay.Display`: name, "Lvl. n", the level bar's segments (`i < level`).
#[allow(clippy::too_many_arguments)]
fn info(
    p: &mut Paint,
    tree: &Tree,
    name_at: &str,
    level_at: &str,
    bar: &str,
    c: &ChampionDef,
    level: u8,
) {
    p.text(tree.get(name_at), name(c));
    p.text(tree.get(level_at), &level_text(level));
    for i in 0..10 {
        let seg = tree.get(&format!("{bar}/{}", nth("fill-object", i)));
        p.show(seg, i < usize::from(level));
    }
}

/// `ChampionShardProgressionBar.Display` under `root` (`ProgressBar/Background/Fill`, `ProgressBar/Text (TMP)`):
/// the level-up colour when it can be upgraded, else the champion slider's.
fn shards(p: &mut Paint, tree: &Tree, root: &str, wallet: Option<&Wallet>, c: &ChampionDef) {
    let (fill, text) = shard_bar(wallet, c);
    let bar = tree.get(&format!("{root}/ProgressBar/Background/Fill"));
    p.fill(bar, fill);
    p.color(
        bar,
        if upgradable(wallet, c) {
            LEVEL_UP
        } else {
            CHAMPION_SLIDER
        },
    );
    p.text(tree.get(&format!("{root}/ProgressBar/Text (TMP)")), &text);
}

/// `ChampionAbilityDisplay.Init` (the parts a display has: `name`, `kind`, `description`, `cooldown` are paths or
/// `None`).
#[allow(clippy::too_many_arguments)]
fn ability(
    p: &mut Paint,
    ui: &Ui,
    tree: &Tree,
    def: Option<&AbilityDef>,
    root: &str,
    parts: [Option<&str>; 6],
    level: u8,
) {
    let [name_at, icon_at, kind_at, desc_at, cd_at, lock_at] = parts;
    let at = |x: Option<&str>| x.and_then(|x| tree.get(&format!("{root}/{x}")));
    p.show(tree.get(root), def.is_some());
    let Some(def) = def else { return };
    let texts = ui.texts.abilities.get(&def.id);
    p.text(
        at(name_at),
        texts.map_or(def.asset.as_str(), |t| t.0.as_str()),
    );
    p.text(at(kind_at), kind(def));
    if let Some(t) = texts {
        p.text(at(desc_at), &description(def, &t.1, level));
    }
    if let Some(cd) = cd_at {
        let text = cooldown_text(def, level);
        // `_cooldownGameObject`: the layout around the text.
        let layout = cd.rsplit_once('/').map_or(cd, |(l, _)| l);
        p.show(at(Some(layout)), text.is_some());
        p.text(at(Some(cd)), text.as_deref().unwrap_or(""));
    }
    if let Some(i) = icon(ui, &def.id) {
        p.image(at(icon_at), sprite_path(i));
    }
    p.show(at(lock_at), !unlocked(def, level));
    // `_unlockText`: the text beside the lock holder.
    if let Some(lock) = lock_at {
        let text = format!(
            "{}/Text (TMP)",
            lock.rsplit_once('/').map_or(lock, |(l, _)| l)
        );
        let text = if lock.ends_with("LockIcon") {
            text
        } else {
            format!("{lock}/Text (TMP)")
        };
        p.text(at(Some(&text)), &unlock_text(def));
    }
}

/// The champion's active and passive (`ChampionData.ActiveAbility` / `PassiveAbility`).
fn abilities_of<'a>(a: &'a AbilitiesFile, c: &ChampionDef) -> [Option<&'a AbilityDef>; 2] {
    let by = |id: &Option<String>| id.as_deref().and_then(|i| a.by_id(i)).map(|(_, d)| d);
    [by(&c.active), by(&c.passive)]
}

#[allow(clippy::too_many_arguments)]
fn paint(
    flow: Res<Flow>,
    mut state: ResMut<Champions>,
    profile: Res<Profile>,
    game: Res<Game>,
    ui: Res<Ui>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut p: Paint,
    purse: Res<Purse>,
    mut last: Local<(Option<Screen>, Option<Wallet>)>,
) {
    let screen = Some(flow.nav.current());
    let tree = |n: &str| screens.get(n).and_then(|e| trees.get(e).ok());
    // The trees arrive a frame after the screens (commands): paint once they are there.
    if (!state.dirty && !profile.is_changed() && last.0 == screen && last.1 == purse.me)
        || tree("lobby").is_none()
    {
        return;
    }
    state.dirty = false;
    *last = (screen, purse.me.clone());
    let wallet = purse.me.as_ref();
    let data = &game.data;
    let a = &data.abilities;
    let current = flow.nav.current();
    let mine = equipped(a, &profile);
    let n = a.champions.len();
    if n == 0 {
        return;
    }
    let shown = &a.champions[state.shown.min(n - 1)];

    // The lobby's button: shown (the original only signed in; here every player has a champion, inferred); its
    // level-up badge when some champion can be upgraded (`HandleLevelUpBadge`), no new badge (nothing new to see).
    if let Some(t) = tree("lobby") {
        let b = "LeftLayoutHolder/LeftSidePanel/ChampionsButton/Button";
        p.show(
            t.get("LeftLayoutHolder/LeftSidePanel/ChampionsButton"),
            true,
        );
        let any = a.champions.iter().any(|c| upgradable(wallet, c));
        for (x, on) in [
            ("UpgradeBadge", any),
            ("Nofication", false),
            ("NewBadge", false),
            ("PressOnPlayIndicator", false),
        ] {
            p.show(t.get(&format!("{b}/{x}")), on);
        }
    }

    if let Some(t) = tree("champion_selection").filter(|_| current == Screen::ChampionSelection) {
        let list = order(a);
        p.text(t.get("Holder/TitleBg/TitleText (TMP)"), &header(n, n));
        // `InitFeaturedBanner`: remote config, off.
        p.show(t.get("Holder/HorizontalLayout/PromoZoneElement"), false);
        for k in 0..CARD_COUNT {
            let card = format!("{CARDS}/{}", nth("ChampionCard", k));
            let at = |x: &str| t.get(&format!("{card}/{x}"));
            p.show(t.get(&card), k < list.len());
            let Some(c) = list.get(k) else { continue };
            let level = level(wallet, c);
            info(
                &mut p,
                t,
                &format!("{card}/Holder/Info/Panel/NameText (TMP)"),
                &format!("{card}/Holder/Info/Panel/Text (TMP)"),
                &format!("{card}/Holder/Info/HeroLevelProgression/Background/Fill"),
                c,
                level,
            );
            if let Some(s) = default_skin(a, &data.skins, c) {
                p.image(at("Holder/ChampionMask/Champion"), thumbnail_path(s));
            }
            // `ChampionCard.Init` for an owned champion: the level, the shard bar below the top level, the
            // upgrade badge when it can be upgraded, the max-level state at the top.
            p.text(
                at("Holder/Info/HeroLevelProgression/LevelPanel/Text (TMP)"),
                &level.to_string(),
            );
            p.show(at("Holder/Info/HeroLevelProgression"), true);
            p.show(at("Holder/Info/Panel/Text (TMP)"), true);
            p.show(at("Holder/Info/HeroUpgradeProgress"), !maxed(level));
            shards(
                &mut p,
                t,
                &format!("{card}/Holder/Info/HeroUpgradeProgress"),
                wallet,
                c,
            );
            p.show(at("Holder/UpgradeBadge (1)"), upgradable(wallet, c));
            p.show(at("Holder/SelectedState"), c.id == mine.id);
            p.show(at("Holder/LockedState"), false);
            p.show(at("Holder/Info/MaxLevelState"), maxed(level));
            p.show(at("NewBadge"), false);
        }
        nav_bar(&mut p.nodes, t, "Holder/BottomAnchor", current);
    }

    let skin_list = skins(a, &data.skins, shown);
    let equipped_skin = champion_skin(data, &profile, shown);
    let level = level(wallet, shown);
    if let Some(t) = tree("champion_overview").filter(|_| current == Screen::ChampionOverview) {
        let at = |x: &str| t.get(x);
        info(
            &mut p,
            t,
            "Holder/HeroPanel/NormalHeader/HeroNameText (TMP)",
            &format!("{OVERVIEW_INFO}/LevelPanel/Text (TMP)"),
            &format!("{OVERVIEW_INFO}/Background/Fill"),
            shown,
            level,
        );
        p.text(
            at("Holder/HeroPanel/SpecialHeader/HeroNameText (TMP)"),
            name(shown),
        );
        // `InitHeader`: the skin shown (picked in the panel, else equipped); a `Special` skin (backend data: the
        // Mythic ones here, inferred) uses the special header; its name shows unless it is the default skin.
        let skin_id = state
            .picked
            .clone()
            .unwrap_or_else(|| equipped_skin.clone());
        let skin = data.skins.by_id(&skin_id);
        let special = skin.is_some_and(|s| s.rarity == Some(rusty1v1_data::skins::Rarity::Mythic));
        p.show(at("Holder/HeroPanel/NormalHeader"), !special);
        p.show(at("Holder/HeroPanel/SpecialHeader"), special);
        let default = default_skin(a, &data.skins, shown).map(|s| s.id.as_str());
        let header = if special {
            "SpecialHeader"
        } else {
            "NormalHeader"
        };
        let skin_name = at(&format!("Holder/HeroPanel/{header}/SkinName"));
        p.show(
            skin_name,
            skin.is_some_and(|s| Some(s.id.as_str()) != default),
        );
        p.text(skin_name, skin.map_or("", |s| s.name.as_str()));
        // `InitChampionData`: the active and passive displays; Select unless it is the champion played, no Try (owned).
        let [active, passive] = abilities_of(a, shown);
        let panel = [
            Some("Panel/VerticalLayout/AbilityLayout/NameText (TMP)"),
            Some("Panel/AbilityIcon"),
            Some("Panel/VerticalLayout/DescriptionText (TMP)"),
            None,
            None,
            Some("Panel/LockedState"),
        ];
        let layout = "Holder/HeroPanel/DetailsPanel/AbilityLayout";
        ability(
            &mut p,
            &ui,
            t,
            active,
            &format!("{layout}/AbilityPanel"),
            panel,
            level,
        );
        ability(
            &mut p,
            &ui,
            t,
            passive,
            &format!("{layout}/AbilityPanel (1)"),
            panel,
            level,
        );
        p.show(at(&format!("{layout}/AbilityPanel (2)")), false);
        let selected = shown.id == mine.id;
        p.show(at("Holder/BottomButtons/TryButton"), false);
        p.show(at("Holder/BottomButtons/SelectButton"), !selected);
        p.show(at("Holder/BottomButtons/SelectedButton"), selected);
        // `ChampionUpgradeUI.RefreshDisplay` (owned): the level-up badge and the active Upgrade button when it can
        // be upgraded, else the inactive one; both carry the level's LOL coin price, red when short; the max-level
        // state at the top; the shard bar below it; no "find in" (owned), no tutorial mock button.
        let up = "Holder/HeroPanel/UpradeComponent";
        let can = upgradable(wallet, shown);
        p.show(
            at("Holder/HeroPanel/DetailsPanel/InfoPanel/UpgradeBadge"),
            can,
        );
        p.show(at("Holder/HeroPanel/HeroUpgradeProgress"), !maxed(level));
        shards(
            &mut p,
            t,
            "Holder/HeroPanel/HeroUpgradeProgress",
            wallet,
            shown,
        );
        for (x, on) in [
            ("UpgradeButonActive", can),
            ("UpgradeButonInactive", !can),
            ("UnlockButonCurrency", false),
            ("UnlockButonFind", false),
            ("MockButtonActive", false),
            ("MaxedButton", maxed(level)),
        ] {
            p.show(at(&format!("{up}/{x}")), on);
        }
        let (coins, enough) = coin_price(wallet, shown);
        for b in ["UpgradeButonActive", "UpgradeButonInactive"] {
            let e = at(&format!("{up}/{b}/UpgradeLayout/Text (TMP)"));
            p.text(e, &coins.to_string());
            p.text_color(e, if enough { NEUTRAL } else { NOT_ENOUGH });
        }
        // `ChampionSkinsDisplay.InitButtonPreview`: the equipped skin and the next one, with more than one skin.
        p.show(at("Holder/ChangeSkinButton"), skin_list.len() > 1);
        if skin_list.len() > 1 {
            let i = skin_list
                .iter()
                .position(|s| s.id == equipped_skin)
                .unwrap_or(0);
            let next = skin_list[(i + 1) % skin_list.len()];
            let now = data.skins.by_id(&equipped_skin).unwrap_or(skin_list[0]);
            for (item, s) in [("HeroSkinThumbnail", now), ("HeroSkinThumbnail (1)", next)] {
                skin_item(
                    &mut p,
                    t,
                    &format!("Holder/ChangeSkinButton/{item}"),
                    s,
                    None,
                );
            }
            // `Badge`: a skin badge is backend data.
            p.show(at("Holder/ChangeSkinButton/Badge"), false);
        }
        // The panel (`ChampionSkinsDisplay`, its animator's `IsOpen`): the darkener and the list.
        p.show(at("Holder/SkinsOverlay/Darkener"), state.skins_open);
        p.show(at("Holder/SkinsOverlay/BottomPanel"), state.skins_open);
        let picked = state
            .picked
            .clone()
            .unwrap_or_else(|| equipped_skin.clone());
        for k in 0..SKIN_ITEM_COUNT {
            let item = format!("{SKIN_ITEMS}/{}", nth("ChampionSkinThumbnail", k));
            p.show(at(&item), k < skin_list.len());
            if let Some(s) = skin_list.get(k) {
                skin_item(&mut p, t, &item, s, Some(s.id == picked));
            }
        }
        nav_bar(&mut p.nodes, t, "Holder/BottomAnchor", current);
    }

    if let Some(t) = tree("champion_abilities").filter(|_| current == Screen::ChampionAbilities) {
        let i = "Holder/HeroDefaultInfo/HeroInfoLayout";
        info(
            &mut p,
            t,
            &format!("{i}/DescriptionLayout/HeroNameText (TMP)"),
            &format!("{i}/DescriptionLayout/HeroLevelProgression/LevelPanel/Text (TMP)"),
            &format!("{i}/DescriptionLayout/HeroLevelProgression/Background/Fill"),
            shown,
            level,
        );
        let [active, passive] = abilities_of(a, shown);
        let parts = [
            Some("Holder/VerticalLayout/AbilityText (TMP)"),
            Some("Holder/Icon"),
            None,
            Some("Holder/VerticalLayout/DescriptionText (TMP)"),
            Some("Holder/VerticalLayout/CooldownLayout/CooldownText (TMP) "),
            Some("SuperAbilityState/LockedState (1)/LockIcon"),
        ];
        let layout = "Holder/AbilityInfoLayout";
        ability(
            &mut p,
            &ui,
            t,
            active,
            &format!("{layout}/HeroAbilityInfoDefault"),
            parts,
            level,
        );
        ability(
            &mut p,
            &ui,
            t,
            passive,
            &format!("{layout}/HeroAbilityInfoDefault (1)"),
            parts,
            level,
        );
        // `AbilityUpgradeCardDisplay.Display(champion, i)`: level i + 1's upgrade, its ability's icon, unlocked up to
        // the champion's level (`championLevel > displayedLevel`).
        let upgrades = ui.texts.champions.get(&shown.id);
        for k in 0..UPGRADES {
            let card = format!(
                "Holder/AbilityScrollist/Viewport/Content/HeroUpgradeInfoCard ({})",
                k + 1
            );
            let at = |x: &str| t.get(&format!("{card}/{x}"));
            let up = upgrades.and_then(|u| u.get(k));
            p.text(
                at("HeroUpgradeInfoPanel/ItemHolder/Background/Text (TMP)"),
                &up.map_or(String::new(), |u| crate::ui::text::plain(&u.1)),
            );
            p.text(
                at("ProgressBar/Background/Text (TMP)"),
                &level_text(k as u8 + 1),
            );
            let done = usize::from(level) > k;
            p.show(at("ProgressBar/Background/Fill"), done);
            p.show(at("HeroUpgradeInfoPanel/ItemHolder/LockedState"), !done);
            p.show(at("ProgressNumber/Locked"), !done);
            let def = match up.map(|u| u.0) {
                Some(1) => passive,
                Some(_) => active,
                None => None,
            };
            if let Some(i) = def.and_then(|d| icon(&ui, &d.id)) {
                p.image(
                    at("HeroUpgradeInfoPanel/ItemHolder/Background/IconBg/Icon[optional]"),
                    sprite_path(i),
                );
            }
        }
    }
}

/// `ChampionSkinItem.Init` / `RefreshState`: thumbnail, rarity colour, name, never locked; `selected`: the
/// equipped mark (`_isSelected & owned`), `None` for the previews, which keep the scene's.
fn skin_item(p: &mut Paint, t: &Tree, item: &str, s: &Skin, selected: Option<bool>) {
    let at = |x: &str| t.get(&format!("{item}/{x}"));
    p.image(at("ShadowBg/Mask/Skin"), thumbnail_path(s));
    p.color(
        at("ShadowBg/RarityBackground"),
        crate::locker::rarity_color(crate::locker::rarity(s)),
    );
    p.text(at("ShadowBg/SkinNameText (TMP)"), &s.name);
    p.show(at("ShadowBg/LockedState"), false);
    p.show(at("ShadowBg/PromoUI"), false);
    if let Some(on) = selected {
        p.show(at("ShadowBg/EquippedState"), on);
    }
}

/// Once the screens are there: what the conversion cannot express.
/// * The skins panel's `Darkener` closes it (its `Button` → `SetState(false)`); it has no
///   `ButtonBehaviourOnAction`, so no button was converted: made clickable.
/// * The selection's list is 1100 wide (`ChampionsList`'s `LayoutElement` preferred width, the group sized to it by
///   its `ContentSizeFitter`) and centred (pivot 0.5): the layout gave it its minimum width at the left.
/// * The selection's `Background` covers the screen at 2:1 (`AspectRatioFitter` Envelope Parent), which the
///   layout does not do.
/// * The upgrade cards' icons have no sprite in the scene (drawn as plain white): they get an image to fill.
/// * The overview's ability panels' `LockedState` (the passive's lock and "Unlocks at level 3", Task 17) covers its
///   `Panel` (stretched, the scene's rect) instead of taking a place in the panel's row, which put it off screen:
///   its lock and text then sit at the panel's right and bottom as placed in the scene.
fn prepare(
    mut commands: Commands,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut transforms: Query<&mut bevy::ui::UiTransform>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let tree = |n: &str| screens.get(n).and_then(|e| trees.get(e).ok());
    let (Some(o), Some(s), Some(d)) = (
        tree("champion_overview"),
        tree("champion_selection"),
        tree("champion_abilities"),
    ) else {
        return;
    };
    for k in 1..=UPGRADES {
        let icon = format!(
            "Holder/AbilityScrollist/Viewport/Content/HeroUpgradeInfoCard ({k})/HeroUpgradeInfoPanel/ItemHolder/Background/IconBg/Icon[optional]"
        );
        if let Some(e) = d.get(&icon) {
            commands
                .entity(e)
                .remove::<BackgroundColor>()
                .insert(ImageNode::default());
        }
    }
    // The grid's fixed 3 columns: 50 + 3 × 310 + 2 × 40 + 50 = 1110 wide (`GridLayoutGroup`), plus a pixel so the
    // scaled cells' rounding does not wrap the third one.
    if let Some(mut n) = s.get(CARDS).and_then(|e| nodes.get_mut(e).ok()) {
        (n.width, n.min_width) = (Val::Px(1112.0), Val::Px(1112.0));
    }
    for k in ["AbilityPanel", "AbilityPanel (1)", "AbilityPanel (2)"] {
        let at = format!("Holder/HeroPanel/DetailsPanel/AbilityLayout/{k}/Panel/LockedState");
        if let Some(mut n) = o.get(&at).and_then(|e| nodes.get_mut(e).ok()) {
            n.position_type = PositionType::Absolute;
            (n.left, n.right, n.top, n.bottom) = (Val::ZERO, Val::ZERO, Val::ZERO, Val::ZERO);
            (n.width, n.height) = (Val::Auto, Val::Auto);
        }
    }
    if let Some(e) = o.get("Holder/SkinsOverlay/Darkener") {
        commands.entity(e).insert((
            crate::ui::Clickable::default(),
            bevy::ui::RelativeCursorPosition::default(),
        ));
    }
    if let Some(mut n) = s
        .get("Holder/HorizontalLayout")
        .and_then(|e| nodes.get_mut(e).ok())
    {
        (n.left, n.right, n.width) = (Val::Px(0.0), Val::Px(0.0), Val::Auto);
        n.justify_content = JustifyContent::Center;
    }
    if let Some(mut n) = s
        .get("Holder/HorizontalLayout/ChampionsList")
        .and_then(|e| nodes.get_mut(e).ok())
    {
        (n.width, n.min_width, n.flex_grow) = (Val::Px(1100.0), Val::Px(1100.0), 0.0);
    }
    if let Some(e) = s.get("Background") {
        if let Ok(mut n) = nodes.get_mut(e) {
            (n.left, n.top, n.width, n.height) = (
                Val::Percent(50.0),
                Val::Px(0.0),
                Val::Auto,
                Val::Percent(100.0),
            );
            n.aspect_ratio = Some(2.0);
        }
        if let Ok(mut tr) = transforms.get_mut(e) {
            tr.translation = bevy::ui::Val2::new(Val::Percent(-50.0), Val::Px(0.0));
        }
    }
    *done = true;
}

/// Its own render layer and rig id (the locker's is 7, Clash's 8 and 9, the lobby's 10).
const LAYER: usize = 11;
const RIG: u32 = u32::MAX - 4;

#[derive(Resource)]
struct ChampionStage {
    stage: Stage,
    picture: Entity,
    screen: Screen,
}

/// `LoadoutPlayerViewController.ShowSkin`: the champion's skin (the one picked in the panel, else its equipped one)
/// on a stage drawn into `PlayerRender` of the screen's background. Where the original's camera stands is set at
/// run time; the locker preview's framing is used **(inferred)**.
#[allow(clippy::too_many_arguments)]
fn stage(
    mut commands: Commands,
    flow: Res<Flow>,
    state: Res<Champions>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    held: Option<ResMut<ChampionStage>>,
    profile: Res<Profile>,
    game: Res<Game>,
    mut skins: ResMut<Skins>,
    art: Option<Res<CharacterArt>>,
    mut rigs: ResMut<Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let current = flow.nav.current();
    let background = match current {
        Screen::ChampionOverview => Some("champion_overview_background"),
        Screen::ChampionAbilities => Some("champion_abilities_background"),
        _ => None,
    }
    .filter(|_| matches!(flow.phase, Phase::Menu | Phase::Queue));
    if let Some(h) = &held {
        if background.is_none() || h.screen != current {
            drop_stage(&mut commands, &h.stage, &mut rigs);
            commands.entity(h.picture).try_despawn();
            commands.remove_resource::<ChampionStage>();
            return;
        }
    }
    let Some(background) = background else { return };
    let Some(mut held) = held else {
        let parent = screens
            .get(background)
            .and_then(|e| trees.get(e).ok())
            .and_then(|t| t.get("LobbyBackground/PlayerRender"));
        let Some(parent) = parent else { return };
        let image = images.add(Image::new_target_texture(
            crate::locker::TEXTURE_SIZE,
            crate::locker::TEXTURE_SIZE,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        let stage = spawn_stage(&mut commands, image.clone(), LAYER, RIG);
        let frame = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                ChildOf(parent),
            ))
            .id();
        commands.spawn((
            Node {
                height: Val::Percent(100.0),
                aspect_ratio: Some(1.0),
                flex_shrink: 0.0,
                ..default()
            },
            ImageNode::new(image),
            ChildOf(frame),
        ));
        commands.insert_resource(ChampionStage {
            stage,
            picture: frame,
            screen: current,
        });
        return;
    };
    let data = &game.data;
    let n = data.abilities.champions.len();
    let Some(c) = data
        .abilities
        .champions
        .get(state.shown.min(n.saturating_sub(1)))
    else {
        return;
    };
    let skin = state
        .picked
        .clone()
        .filter(|_| current == Screen::ChampionOverview)
        .unwrap_or_else(|| champion_skin(data, &profile, c));
    show_skin(
        &mut commands,
        &mut held.stage,
        &mut skins,
        art.as_deref(),
        &mut rigs,
        &server,
        &skin,
    );
    idle_stage(
        &held.stage,
        art.as_deref(),
        &mut rigs,
        time.delta_secs(),
        &mut players,
    );
}

/// Once the game's data is there: the local profile under the champion-skin rule ([`fix_profile`]), saved when it
/// changed. Signed in, the account's look (already migrated by the server) replaces it anyway.
fn migrate_profile(game: Res<Game>, mut profile: ResMut<Profile>, mut done: Local<bool>) {
    if !std::mem::replace(&mut *done, true)
        && fix_profile(&game.data, profile.bypass_change_detection())
    {
        info!("profile: brought under the champion-skin rule");
        profile.set_changed();
    }
}

pub struct ChampionsPlugin;

impl Plugin for ChampionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Champions>()
            .add_systems(
                Update,
                migrate_profile
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<Profile>),
            )
            .add_systems(
                Update,
                (prepare, clicks, paint, stage)
                    .chain()
                    .after(crate::menu::MenuSet)
                    .run_if(resource_exists::<Screens>)
                    .run_if(resource_exists::<Ui>)
                    .run_if(resource_exists::<Game>)
                    .run_if(resource_exists::<Skins>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> DataPack {
        crate::sim::tests::data()
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn champions_are_found_by_id_short_id_or_name() {
        let d = data();
        let a = &d.abilities;
        assert_eq!(find(a, "lol.1v1.champions.violet").unwrap().asset, "Violet");
        assert_eq!(find(a, "tron").unwrap().asset, "Electro");
        assert_eq!(find(a, "jade dragon").unwrap().id, "lol.1v1.champions.jade");
        assert!(find(a, "nope").is_none());
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn every_skin_but_the_plain_ones_has_a_champion_and_every_champion_a_skin() {
        let d = data();
        let a = &d.abilities;
        let without: Vec<&str> = d
            .skins
            .skins
            .iter()
            .filter(|s| champion_of_skin(a, &s.id).is_none())
            .map(|s| s.id.as_str())
            .collect();
        // The plain default and the two zombies (the Zombies mode's) belong to no champion.
        assert_eq!(
            without,
            [
                "Default",
                "lol.1v1.playerskins.pack.13",
                "lol.1v1.playerskins.pack.16"
            ]
        );
        for c in &a.champions {
            let list = skins(a, &d.skins, c);
            assert!(!list.is_empty(), "{} has no skin", c.id);
            assert!(default_skin(a, &d.skins, c).is_some());
        }
        let quick = find(a, "quick").unwrap();
        assert_eq!(skins(a, &d.skins, quick).len(), 10);
        assert_eq!(
            default_skin(a, &d.skins, quick).unwrap().id,
            "lol.1v1.playerskins.pack.quick.default"
        );
        let caesar = find(a, "caesar").unwrap();
        assert_eq!(
            default_skin(a, &d.skins, caesar).unwrap().id,
            "lol.1v1.playerskins.pack.65"
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn selecting_a_champion_wears_its_skin_and_skins_equip_per_champion() {
        let d = data();
        let mut p = Profile::default();
        assert_eq!(equipped(&d.abilities, &p).id, "lol.1v1.champions.quick");
        // Violet's dark skin, equipped while Quick is played: kept for Violet, Quick's look unchanged.
        equip_skin(&d, &mut p, "lol.1v1.playerskins.pack.violet.dark");
        assert_eq!(p.skin, None);
        select(&d, &mut p, "lol.1v1.champions.violet");
        assert_eq!(p.champion.as_deref(), Some("lol.1v1.champions.violet"));
        assert_eq!(
            p.skin.as_deref(),
            Some("lol.1v1.playerskins.pack.violet.dark")
        );
        // Now a Violet skin is worn at once.
        equip_skin(&d, &mut p, "lol.1v1.playerskins.pack.violet.rainbow");
        assert_eq!(
            p.skin.as_deref(),
            Some("lol.1v1.playerskins.pack.violet.rainbow")
        );
        // A champion with nothing equipped wears its default skin.
        select(&d, &mut p, "lol.1v1.champions.sentinel");
        assert_eq!(
            p.skin.as_deref(),
            Some("lol.1v1.playerskins.pack.sentinel.default")
        );
        // Unknown ids change nothing.
        select(&d, &mut p, "lol.1v1.champions.nope");
        equip_skin(&d, &mut p, "Default");
        assert_eq!(p.champion.as_deref(), Some("lol.1v1.champions.sentinel"));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn descriptions_take_the_level_10_numbers() {
        let d = data();
        let a = &d.abilities;
        let dash = a.by_id("lol.1v1.abilities.dash").unwrap().1;
        // `DashAbility.GetDescription`: Distance, Cooldown at level 10.
        let (dist, cd) = (dash.value(10, "Distance"), dash.value(10, "Cooldown"));
        assert_eq!(
            description_args(dash, 10),
            [format!("{dist}"), format!("{cd}")]
        );
        assert_eq!(
            description(dash, "Dash quickly {0}m.\\n\\nCharges: 3", 10),
            format!("Dash quickly {dist}m.\n\nCharges: 3")
        );
        assert_eq!(cooldown_text(dash, 10), Some(format!("Cooldown: {cd}")));
        let thirst = a.by_id("lol.1v1.abilities.the_thirst").unwrap().1;
        assert_eq!(cooldown_text(thirst, 10), None);
        assert!(unlocked(thirst, 3) && !unlocked(thirst, 2));
        // Every key a description reads exists in the ability's level data.
        for def in &a.abilities {
            for (i, arg) in description_args(def, 10).iter().enumerate() {
                assert!(!arg.is_empty(), "{} arg {i}", def.id);
            }
        }
        let keys = [
            ("lol.1v1.abilities.dragons_grasp", "ProjectileData.Speed"),
            ("lol.1v1.abilities.dragons_grasp", "ProjectileData.Lifetime"),
            (
                "lol.1v1.abilities.electro_orb",
                "ZoneSlowData.PercentageAmount",
            ),
            (
                "lol.1v1.abilities.inescapable_heat",
                "StatusData.PercentageAmount",
            ),
            (
                "lol.1v1.abilities.protective_armor",
                "StatusData.LingerDuration",
            ),
            ("lol.1v1.abilities.oceans_fury", "HealthPercentTreshold"),
            ("lol.1v1.abilities.royal_decree", "HPMult"),
        ];
        for (id, k) in keys {
            assert!(
                a.by_id(id).unwrap().1.levels[10].contains_key(k),
                "{id} has no {k}"
            );
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_screens_show_the_accounts_level_shards_and_price() {
        let d = data();
        let violet = find(&d.abilities, "violet").unwrap();
        // Offline / not signed in: level 0, nothing earned, the first upgrade's cost (25 shards, 300 coins).
        assert_eq!(level(None, violet), 0);
        assert_eq!(shard_bar(None, violet), (0.0, "0/25".into()));
        assert_eq!(coin_price(None, violet), (300, false));
        assert!(!upgradable(None, violet));
        // Level 2 (`UpgradeCosts[2]` = 100 shards, 1200 coins) with 60 shards and 5000 coins: 60/100 = 0.6 of the
        // bar, the price affordable, but not upgradable (shards short).
        let mut w = Wallet {
            coins: 5000,
            ..Default::default()
        };
        w.levels.insert(violet.id.clone(), 2);
        w.shards.insert(violet.id.clone(), 60);
        assert_eq!(level(Some(&w), violet), 2);
        assert_eq!(shard_bar(Some(&w), violet), (0.6, "60/100".into()));
        assert_eq!(coin_price(Some(&w), violet), (1200, true));
        assert!(!upgradable(Some(&w), violet));
        // 150 shards: the bar full (at most 1), upgradable; another champion stays at 0.
        w.shards.insert(violet.id.clone(), 150);
        assert_eq!(shard_bar(Some(&w), violet).0, 1.0);
        assert!(upgradable(Some(&w), violet));
        let quick = find(&d.abilities, "quick").unwrap();
        assert_eq!(
            (level(Some(&w), quick), upgradable(Some(&w), quick)),
            (0, false)
        );
        // Coins short: not upgradable, the price red.
        w.coins = 1199;
        assert_eq!(coin_price(Some(&w), violet), (1200, false));
        assert!(!upgradable(Some(&w), violet));
        // The top level: `UpgradeCosts[10]` is free (0 shards: a full bar), never upgradable, maxed.
        w.levels.insert(violet.id.clone(), 10);
        w.coins = 1_000_000;
        assert_eq!(shard_bar(Some(&w), violet), (1.0, "150/0".into()));
        assert!(!upgradable(Some(&w), violet) && maxed(level(Some(&w), violet)));
        // The passive unlocks at 3 (`IsAbilityUnlocked`).
        let passive = d
            .abilities
            .by_id(violet.passive.as_deref().unwrap())
            .unwrap()
            .1;
        assert!(!unlocked(passive, 2) && unlocked(passive, 3));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn an_old_local_profile_is_brought_under_the_rule() {
        let d = data();
        // v0.16.0: Quick played in the Ninja (Shadow's) from the locker.
        let mut p = Profile {
            skin: Some("lol.1v1.playerskins.pack.69".into()),
            ..Profile::default()
        };
        assert!(fix_profile(&d, &mut p));
        assert_eq!(p.champion.as_deref(), Some("lol.1v1.champions.shadow"));
        assert_eq!(worn(&d, &p), "lol.1v1.playerskins.pack.69");
        assert!(!fix_profile(&d, &mut p), "once is enough");
        // A new profile is left alone.
        let mut p = Profile::default();
        assert!(!fix_profile(&d, &mut p));
        assert_eq!(p, Profile::default());
        // A champion's equipped skin that is not its own is not worn.
        p.champion_skins.insert(
            "lol.1v1.champions.quick".into(),
            "lol.1v1.playerskins.pack.69".into(),
        );
        assert_eq!(worn(&d, &p), d.skins.default);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn unlock_texts() {
        let d = data();
        let thirst = d.abilities.by_id("lol.1v1.abilities.the_thirst").unwrap().1;
        let dash = d.abilities.by_id("lol.1v1.abilities.dash").unwrap().1;
        assert_eq!(unlock_text(thirst), "Unlocks at level 3");
        assert_eq!(unlock_text(dash), "Unlocks at level 0");
        assert!(unlocked(dash, 0) && !unlocked(thirst, 0));
    }

    #[test]
    fn numbers_format_like_csharp() {
        assert_eq!(num(15.0), "15");
        assert_eq!(num(2.5), "2.5");
        assert_eq!(round_to_int(2.5), 2);
        assert_eq!(round_to_int(3.5), 4);
        assert_eq!(level_text(10), "Lvl. 10");
        assert_eq!(header(11, 11), "Champions 11/11");
        assert_eq!(header(12, 11), "Champions 11/11");
    }

    #[test]
    fn browsing_wraps_both_ways() {
        assert_eq!(browse(11, 0, -1), 10);
        assert_eq!(browse(11, 10, 1), 0);
        assert_eq!(browse(11, 4, 1), 5);
        assert_eq!(browse(0, 0, 1), 0);
    }

    #[test]
    fn tabs_name_their_screens() {
        assert_eq!(
            tab_of("Holder/BottomAnchor/OverviewTab (1)/Inactive"),
            Some(Screen::ChampionOverview)
        );
        assert_eq!(
            tab_of("SafeArea/BottomAnchor/LockerTab (3)/Inactive"),
            Some(Screen::Locker)
        );
        assert_eq!(tab_of("Holder/BottomAnchor/LoadoutTab (2)/Inactive"), None);
        assert_eq!(nth("ChampionCard", 0), "ChampionCard");
        assert_eq!(nth("ChampionCard", 3), "ChampionCard (3)");
    }
}
