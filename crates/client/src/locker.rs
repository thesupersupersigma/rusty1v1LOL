//! The Locker (`docs/port/ui.md` §3, `LockerScreenHolder/LockerScreen` #79492, `DEC/Locker/**`): the
//! category buttons, the skins as the original's list items, the item details, and the animated
//! character in the selected skin turning under a drag. Equip sets [`Profile::skin`] / [`Profile::pickaxe`],
//! which `menu::play` sends when joining, or a slot of [`Profile::emotes`] (the in-match wheel, `emote_view.rs`).
//! Drawing and the profile only: the client decides no gameplay.
//!
//! Decisions and differences:
//! * **The Skins category is switched on.** In this build its button (`Button_Category_Skins` #43218) is
//!   off and the screen opens on `Special` (the Pickaxes button, `_defaultCategory: 4`): skins moved to
//!   the champion screens, which need the backend. Here the locker opens on Skins and lists the skins of the
//!   champion played (a champion wears only its own, Task 17: `api::champion_skins`; the original's
//!   `GetAllSkins` listed every skin, and equipping one made it its own champion's equipped skin, worn only when
//!   that champion is played (`PlayerSkinService.EquipSkin`, `MenuPlayer.OnSkinEquipped`): listing the played
//!   champion's skins is that rule without equips that change nothing on screen **(inferred)**), every one owned.
//! * **Pickaxes** (`SpecialCategoryController`: the weapon skins of type `Melee`), **Emotes** and **Stickers**
//!   (`EmotesCategoryController` with `_emoteType` Dance / Sticker) list `locker.ron` (Task 13), every item owned
//!   **(inferred**: ownership is the backend's). A pickaxe is equipped like a skin (select, then press again;
//!   `EquipProduct`). Emotes and stickers: a click selects and plays one; Customize (`EmoteMenuController.
//!   _customizeButton`) or a second click on it (`OnScrollerItemEquipPressed` → `EnableCustomizations`) opens the
//!   wheel (`LockerChoiceWheel/WheelContainer`, the preview and details hidden); there a selected item goes into the
//!   clicked slot (`OnEmoteSlotClicked` → `EquipEmote(id, slot)`; the slot that holds it already only clears the
//!   selection); Back leaves (`OnExitCustomizationClicked`). Drag and drop, swapping two slots and the highlight
//!   animations are not ported.
//! * The 3D preview: a pickaxe is shown in the character's hand (the original shows the weapon alone,
//!   `WeaponSkinsPreviewController`) **(inferred)**; an emote plays on the character (`EmotePreviewPresenter`); a
//!   sticker plays its `Sticker` hold with the picture beside the head (`_menuSticker`'s place is not converted)
//!   **(inferred)**.
//! * Rarity: the build has it only in the backend's data; a skin without one (`None` in `skins.ron`)
//!   draws and sorts as `Common`, `RarityType`'s first value **(inferred)**.
//! * The champion tabs under the screen (`BottomAnchor`, `ChampionsNavigationBar`): Champions, Overview and Locker
//!   (`champions.rs`, Task 16); Loadout hidden (loadouts are off).
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::ui::RelativeCursorPosition;
use bevy::world_serialization::WorldInstanceReady;
use rusty1v1_data::combat::AbilitiesFile;
use rusty1v1_data::locker::EmoteKind;
use rusty1v1_data::skins::{Rarity, Skin, SkinsFile};
use rusty1v1_data::DataPack;
use rusty1v1_protocol::api::champion_skins;
use rusty1v1_sim::EntityId;

use crate::boot::Game;
use crate::character::{self, CharacterArt, Rigs};
use crate::menu::{set_display, set_text, Flow, MenuSet, Phase, Screens};
use crate::profile::Profile;
use crate::skins::{Pick, Skins};
use crate::ui::nav::Screen;
use crate::ui::{subtree, Clickable, Clicked, Label, Scroll, Tree, Ui};

/// `LockerScrollerController._itemsPerRow` (#79492's `LockerScreenController`).
const PER_ROW: usize = 4;
/// The trees of the list's copies (`ui.ron`: the `Row`, `ScrollerItem` and `LockerRowPlaceHolder`
/// prefabs); an item's tree is `locker_item:<skin id>`.
const ROW: &str = "locker_row";
const ITEM: &str = "locker_item";
const PLACEHOLDER: &str = "locker_placeholder";

/// Paths in the `locker` tree.
const SCROLL: &str = "SafeArea/RightPanelHolder/ItemsHolder/Scroll View";
const CONTENT: &str = "SafeArea/RightPanelHolder/ItemsHolder/Scroll View/Content";
const CATEGORY: &str = "SafeArea/CategoryHolder";
const FILTER: &str = "SafeArea/RightPanelHolder/ItemsFilterHolder";
const DETAILS: &str = "SafeArea/LeftPanelHolder/ItemDetailsHolder";
const TEXTURE: &str = "SafeArea/ProductHolder/PlayerTexture";

/// The emote menu (`LockerUI.EmoteMenuController`) and its slots (`WheelOption_<i>`).
const EMOTE_MENU: &str = "SafeArea/LockerChoiceWheel";
const SLOTS: &str = "SafeArea/LockerChoiceWheel/WheelContainer/Wheel/Frames";

/// A locker category (`Locker.CategoryType`: Skins, Special = pickaxes, Emotes, Stickers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    Skins,
    Pickaxes,
    Emotes,
    Stickers,
}

/// The category buttons (`CategoryButtonsUIController._buttons`).
const CATEGORIES: [(&str, Category); 4] = [
    ("Button_Category_Skins", Category::Skins),
    ("Button_Category_Pickaxes", Category::Pickaxes),
    ("Button_Category_Emotes", Category::Emotes),
    ("Button_Category_Stickers", Category::Stickers),
];

impl Category {
    fn emotes(self) -> Option<EmoteKind> {
        match self {
            Category::Emotes => Some(EmoteKind::Dance),
            Category::Stickers => Some(EmoteKind::Sticker),
            _ => None,
        }
    }

    /// `ScrollerViewItem._productImages` by `ProductType`: Skin (0), WeaponSkin (13), the default for the rest.
    fn picture_node(self) -> &'static str {
        match self {
            Category::Skins => "Image_BG/Skin_Sprite",
            Category::Pickaxes => "Image_BG/Pickaxe_Sprite",
            _ => "Image_BG/Image_Sprite",
        }
    }
}

/// One item of a category's list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// The picture's asset path.
    pub picture: String,
    pub rarity: Rarity,
}

/// A category's list in the original's order, of `filter`'s rarity. Skins: [`items`] of `champion`; the others in
/// `locker.ron`'s order (`GetAllProducts`; with one rarity the rarity sort keeps it).
pub fn entries(data: &DataPack, cat: Category, filter: Filter, champion: &str) -> Vec<Entry> {
    let all: Vec<Entry> = match cat {
        Category::Skins => items(&data.abilities, &data.skins, champion, None)
            .into_iter()
            .map(|s| Entry {
                id: s.id.clone(),
                name: s.name.clone(),
                picture: format!("ui/skins/{}.png", s.thumbnail),
                rarity: rarity(s),
            })
            .collect(),
        Category::Pickaxes => data
            .locker
            .pickaxes
            .iter()
            .map(|p| Entry {
                id: p.id.clone(),
                name: p.name.clone(),
                picture: crate::emote_view::thumbnail(&p.thumbnail),
                rarity: Rarity::Common,
            })
            .collect(),
        Category::Emotes | Category::Stickers => data
            .locker
            .emotes
            .iter()
            .filter(|e| Some(e.kind) == cat.emotes())
            .map(|e| Entry {
                id: e.id.clone(),
                name: e.name.clone(),
                picture: crate::emote_view::thumbnail(&e.thumbnail),
                rarity: Rarity::Common,
            })
            .collect(),
    };
    all.into_iter()
        .filter(|e| filter.is_none_or(|f| e.rarity == f))
        .collect()
}

/// The equipped pickaxe: the profile's, else the default (`WeaponSkinManager._defaultSkinPack`).
pub fn pickaxe<'a>(data: &'a DataPack, profile: &Profile) -> &'a str {
    &data
        .locker
        .resolve_pickaxe(profile.pickaxe.as_deref().unwrap_or_default())
        .id
}

/// `IsProductEquipped` in a category.
pub fn is_equipped(data: &DataPack, profile: &Profile, cat: Category, id: &str) -> bool {
    match cat {
        Category::Skins => crate::champions::worn(data, profile) == id,
        Category::Pickaxes => pickaxe(data, profile) == id,
        Category::Emotes | Category::Stickers => crate::emote_view::slots(&data.locker, profile)
            .iter()
            .any(|s| s == id),
    }
}

/// `LocalProductsData._rarityDefinitions`, by `RarityType` (`EXP/Resources/LocalProductsData.asset`
/// lines 3547-3559): an item's background and the details' colour (`ProductData.GetRarityColor`).
const RARITY_COLORS: [[f32; 3]; 6] = [
    [0.505_882_4, 0.505_882_4, 0.639_215_7],
    [0.462_745_1, 0.772_549, 0.0],
    [0.287_735_82, 0.641_103_6, 1.0],
    [0.558_016_24, 0.231_132_09, 1.0],
    [0.945_098_1, 0.635_294_14, 0.0],
    [0.776_470_66, 0.035_294_12, 0.019_607_844],
];
/// `RarityTypeExtensions.GetLocalizedString`: `Products rarity` / `rarity_common` .. `rarity_mythic`.
const RARITY_NAMES: [u64; 6] = [
    145104203776,
    211827191808,
    265002577920,
    312364658688,
    359034679296,
    366374711296,
];
/// `SkinsCategoryController.GetProductTypeName`: `Products skins` / `skin_rarity_title` ("{0} Skin").
const SKIN_TITLE: u64 = 14233530368;
/// `ProductFilterButtonsUIController`'s `HighlightedGraphic` colours (#79492: default, highlighted).
const FILTER_COLORS: [[f32; 3]; 2] = [
    [0.133_333_34, 0.164_705_89, 0.278_431_4],
    [0.458_823_53, 0.745_098_05, 0.898_039_2],
];

/// A rarity filter (`RarityCategoryFilterType`); `None` is `All`.
pub type Filter = Option<Rarity>;

/// The filter buttons (`Button_Filter_*`) and what they show.
const FILTERS: [(&str, Filter); 5] = [
    ("Button_Filter_All", None),
    ("Button_Filter_Rare", Some(Rarity::Rare)),
    ("Button_Filter_Epic", Some(Rarity::Epic)),
    ("Button_Filter_Legendary", Some(Rarity::Legendary)),
    ("Button_Filter_Mythic", Some(Rarity::Mythic)),
];

/// A skin's rarity as the locker uses it: unknown is `Common` **(inferred)**.
pub fn rarity(s: &Skin) -> Rarity {
    s.rarity.unwrap_or(Rarity::Common)
}

pub(crate) fn rarity_color(r: Rarity) -> Color {
    let [red, g, b] = RARITY_COLORS[r as usize];
    Color::srgb(red, g, b)
}

/// The list in the original's order (`CategoryController.GetScrollerItemsOfCategory`,
/// `DEC/Locker/Category/CategoryController.cs:130-144`): `champion`'s skins of the filter, its default skin first
/// (the original's `GameProperties._lockerDefaultSkins` = `[quick.default]`, Quick's: here the shown champion's
/// **(inferred)**), then the rest by rarity; LINQ's `orderby` is stable, so equal rarities keep skins.ron's order.
/// All are owned here, so there are no locked items after them.
pub fn items<'a>(
    a: &'a AbilitiesFile,
    skins: &'a SkinsFile,
    champion: &'a str,
    filter: Filter,
) -> Vec<&'a Skin> {
    let default = champion_skins::default_of(a, skins, champion).map(|s| s.id.as_str());
    let mut list: Vec<&Skin> = champion_skins::skins_of(a, skins, champion)
        .filter(|s| filter.is_none_or(|f| rarity(s) == f))
        .collect();
    list.sort_by_key(|s| (Some(s.id.as_str()) != default, rarity(s) as usize));
    list
}

/// Which rarity filters show (`CategoryController.HandleFilterButtonActivation`, `:146-165`): the ones
/// some item of the category has. `All` always shows.
pub fn filter_shown(data: &DataPack, cat: Category, filter: Filter, champion: &str) -> bool {
    filter.is_none_or(|f| {
        entries(data, cat, None, champion)
            .iter()
            .any(|e| e.rarity == f)
    })
}

/// The locker's state (`LockerScreenController`, `CategoryController`, `LockerScrollerController`).
#[derive(Resource, Default)]
pub struct Locker {
    open: bool,
    category: Category,
    filter: Filter,
    /// The selected item (`_selectedItem`): a second click on it equips.
    selected: Option<String>,
    /// The emote wheel is being customized (`EmotesCategoryController._isInCustomizationMode`).
    customizing: bool,
    /// The item of the details (`SetUIPreview`; `None`: hidden, `DisableProductDetails`) and the skin of the 3D
    /// preview (`ShowPreview`).
    details: Option<String>,
    preview: String,
    /// What the preview shows on the character besides its skin (a pickaxe, an emote, a sticker), and how often
    /// it was asked to start it (an emote plays again on each click).
    item: Option<String>,
    plays: u32,
    /// The list must be filled again; `true`: scrolled back to the top too.
    refill: Option<bool>,
    /// The items' look changed.
    paint: bool,
    rows: Vec<Entity>,
    /// `PlayerTexture`, where the preview is drawn.
    texture: Option<Entity>,
    /// The items in the list: (skin id, tree root).
    items: Vec<(String, Entity)>,
    /// The champion played when it opened: whose skins the Skins category lists.
    champion: String,
}

impl Locker {
    /// `OnEnable` → `SwitchCategory(Skins)`, and a category button (`SwitchCategory`) →
    /// `CategoryController.Show` (`:47-63`): filter All, nothing selected; the details and the preview show the
    /// equipped skin or pickaxe; the emote categories hide the details until an item is selected
    /// (`EmotesCategoryController.OnCategoryShow`).
    fn show(&mut self, cat: Category, data: &DataPack, profile: &Profile) {
        self.open = true;
        self.category = cat;
        self.filter = None;
        self.selected = None;
        self.customizing = false;
        self.champion = crate::champions::equipped(&data.abilities, profile)
            .id
            .clone();
        self.preview = crate::champions::worn(data, profile);
        (self.details, self.item) = match cat {
            Category::Skins => (Some(self.preview.clone()), None),
            Category::Pickaxes => {
                let p = pickaxe(data, profile).to_owned();
                (Some(p.clone()), Some(p))
            }
            Category::Emotes | Category::Stickers => (None, None),
        };
        self.refill = Some(true);
    }

    /// A click on an item (`ScrollerViewItem.OnSelected`, `DEC/Locker/UI/ScrollerViewItem.cs:415-424`):
    /// the first selects it (details and preview follow), a click on the selected one presses Equip
    /// (`SkinsCategoryController.OnScrollerItemEquipPressed` → `EquipSkin`, `:241-260`;
    /// `SpecialCategoryController.EquipProduct`), which equips it unless it already is, shows it and fills the
    /// list again (`ResetView`, no scroll reset). An emote or sticker is only selected and played
    /// (`OnScrollerItemSelected` → `ShowPreview`, `PrepareEquip`): a wheel slot equips it ([`Locker::slot`]).
    pub fn press(&mut self, id: &str, data: &DataPack, profile: &mut Profile) {
        let cat = self.category;
        if cat.emotes().is_some() {
            self.paint = true;
            if !self.customizing && self.selected.as_deref() == Some(id) {
                self.customize(true);
                return;
            }
            self.selected = Some(id.to_owned());
            if !self.customizing {
                self.details = Some(id.to_owned());
                self.item = Some(id.to_owned());
                self.plays += 1;
            }
            return;
        }
        if self.selected.as_deref() != Some(id) {
            self.selected = Some(id.to_owned());
            self.details = Some(id.to_owned());
            match cat {
                Category::Skins => self.preview = id.to_owned(),
                _ => self.item = Some(id.to_owned()),
            }
            self.paint = true;
            return;
        }
        if is_equipped(data, profile, cat, id) {
            return;
        }
        // `PlayerSkinService.EquipSkin` / `PlayerWeaponSkinService.EquipWeaponSkin` set the server's equipped
        // item; here the profile (saved). A skin becomes its champion's (the one played: the list has only its own).
        match cat {
            Category::Skins => {
                crate::champions::equip_skin(data, profile, id);
                self.preview = id.to_owned();
            }
            _ => profile.pickaxe = Some(id.to_owned()),
        }
        self.selected = None;
        self.refill = Some(false);
    }

    /// Customize on (`OnEnableCustomizations`: the preview and the details hide, the wheel shows) or Back
    /// (`OnExitCustomizationClicked`: the preview again, with the selected item and its details).
    pub fn customize(&mut self, on: bool) {
        self.customizing = on;
        self.details = if on { None } else { self.selected.clone() };
        if !on && self.selected.is_some() {
            self.item.clone_from(&self.selected);
            self.plays += 1;
        }
        self.paint = true;
    }

    /// A click on wheel slot `i` (`OnEmoteSlotClicked`): the selected emote goes there (`EquipEmote`,
    /// `EmotesDataHelper.UpdateEmote`), unless the slot holds it already, which clears the selection.
    pub fn slot(&mut self, i: usize, data: &DataPack, profile: &mut Profile) {
        let Some(id) = self
            .selected
            .clone()
            .filter(|_| self.category.emotes().is_some())
        else {
            return;
        };
        let mut slots = crate::emote_view::slots(&data.locker, profile);
        if slots.get(i) != Some(&id) {
            if let Some(s) = slots.get_mut(i) {
                *s = id;
            }
            profile.emotes = Some(slots);
            self.refill = Some(false);
        }
        self.selected = None;
        self.paint = true;
    }

    /// A filter button (`OnProductFilterClicked`; the focused one does nothing,
    /// `LockerButtonsController.OnCategoryButtonClicked`).
    pub fn filter(&mut self, f: Filter) {
        if self.filter != f {
            self.filter = f;
            self.selected = None;
            self.refill = Some(true);
        }
    }
}

/// The skin a list item shows, from its tree's name.
fn item_id(tree: &str) -> Option<&str> {
    tree.strip_prefix(ITEM)?.strip_prefix(':')
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut locker: ResMut<Locker>,
    mut profile: ResMut<Profile>,
    game: Res<Game>,
) {
    for c in clicked.read() {
        if !locker.open {
            continue;
        }
        if let Some(id) = item_id(&c.screen).filter(|_| c.name() == "Image_BG") {
            locker.press(id, &game.data, &mut profile);
        } else if c.screen == "locker" {
            if let Some(&(_, f)) = FILTERS.iter().find(|(n, _)| *n == c.name()) {
                locker.filter(f);
            } else if let Some(&(_, cat)) = CATEGORIES.iter().find(|(n, _)| *n == c.name()) {
                // `LockerButtonsController.OnCategoryButtonClicked`: the focused one does nothing.
                if cat != locker.category {
                    locker.show(cat, &game.data, &profile);
                }
            } else if c.name() == "Button_Customize" {
                locker.customize(true);
            } else if c.name() == "Button_Back" {
                locker.customize(false);
            } else if let Some(i) = c
                .name()
                .strip_prefix("WheelOption_")
                .and_then(|i| i.parse().ok())
            {
                locker.slot(i, &game.data, &mut profile);
            }
        }
    }
}

/// Opens and closes with the screen, fills the list, and shows the categories, the filters, the details and
/// the emote menu.
#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    mut locker: ResMut<Locker>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    profile: Res<Profile>,
    game: Res<Game>,
    ui: Res<Ui>,
    server: Res<AssetServer>,
    mut nodes: Query<&mut Node>,
    mut scrolls: Query<&mut Scroll>,
    mut texts: Query<&mut Text>,
    mut colors: Query<&mut TextColor>,
    mut looks: Query<Look>,
    labels: Query<&Label>,
) {
    let Some(tree) = screens.get("locker").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let data = &game.data;
    let open =
        matches!(flow.phase, Phase::Menu | Phase::Queue) && flow.nav.current() == Screen::Locker;
    if open != locker.open {
        if open {
            locker.show(Category::Skins, data, &profile);
            // The parts this port changes once: Skins on, no new-item counters (`LockerQuntityNotifierUI` hides
            // at 0); the champion tabs' state; the content sized by its fitter from the top (`ContentSizeFitter`
            // vertical preferred, pivot y 1); the wheel's slots take clicks (`DragClickHandler`).
            for (b, _) in CATEGORIES {
                let at = |p: &str| tree.get(&format!("{CATEGORY}/{b}{p}"));
                set_display(&mut nodes, at(""), true);
                set_display(&mut nodes, at("/LockerNofication"), false);
            }
            // The champion tabs (`ChampionsNavigationBar`, Task 16): the locker's tab active.
            crate::champions::nav_bar(&mut nodes, tree, "SafeArea/BottomAnchor", Screen::Locker);
            if let Some(mut n) = tree.get(CONTENT).and_then(|e| nodes.get_mut(e).ok()) {
                n.bottom = Val::Auto;
                n.margin.bottom = Val::ZERO;
            }
            locker.texture = tree.get(TEXTURE);
            if let Some(e) = locker.texture {
                commands.entity(e).insert(RelativeCursorPosition::default());
            }
            for i in 0..usize::from(data.locker.wheel_slots) {
                if let Some(e) = tree.get(&format!("{SLOTS}/WheelOption_{i}")) {
                    commands
                        .entity(e)
                        .insert((Clickable::default(), RelativeCursorPosition::default()));
                }
            }
        } else {
            // `OnDisable`: the list goes back to the pool, nothing selected, the preview off.
            for r in locker.rows.drain(..) {
                commands.entity(r).despawn();
            }
            *locker = Locker::default();
        }
    }
    if !locker.open || !locker.is_changed() {
        return;
    }
    let cat = locker.category;
    if let Some(reset) = locker.refill.take() {
        let locker = &mut *locker;
        for r in locker.rows.drain(..) {
            commands.entity(r).despawn();
        }
        locker.items.clear();
        let Some(content) = tree.get(CONTENT) else {
            return;
        };
        let layout = |screen: &str, path: &str| {
            ui.file
                .screen(screen)
                .and_then(|s| subtree(&s.root, path))
                .and_then(|n| n.layout.as_ref())
        };
        let (in_content, in_row) = (layout("locker", CONTENT), layout(ROW, ""));
        // `FillScroller`: rows of four (`ScrollerRow.Show`), placeholders after a short row's items.
        for chunk in entries(data, cat, locker.filter, &locker.champion).chunks(PER_ROW) {
            let Some(row) =
                ui.spawn_copy(&mut commands, &server, ROW, "", content, in_content, ROW)
            else {
                return;
            };
            for s in chunk {
                let name = format!("{ITEM}:{}", s.id);
                if let Some(e) = ui.spawn_copy(&mut commands, &server, ITEM, "", row, in_row, &name)
                {
                    locker.items.push((s.id.clone(), e));
                }
            }
            for _ in chunk.len()..PER_ROW {
                ui.spawn_copy(
                    &mut commands,
                    &server,
                    PLACEHOLDER,
                    "",
                    row,
                    in_row,
                    PLACEHOLDER,
                );
            }
            locker.rows.push(row);
        }
        if reset {
            if let Some(mut s) = tree.get(SCROLL).and_then(|e| scrolls.get_mut(e).ok()) {
                s.home();
            }
        }
        locker.paint = true;
    }
    // The category buttons: the shown one focused (`ToggableHighlightedGraphics`).
    for (b, c) in CATEGORIES {
        let at = |p: &str| tree.get(&format!("{CATEGORY}/{b}{p}"));
        set_display(&mut nodes, at("/Image_BG"), c != cat);
        set_display(&mut nodes, at("/Image_Highlighted"), c == cat);
    }
    // The filters (`HandleFilterButtonActivation`, `FocusOnFilter`).
    for (name, f) in FILTERS {
        let e = tree.get(&format!("{FILTER}/{name}"));
        set_display(&mut nodes, e, filter_shown(data, cat, f, &locker.champion));
        let [r, g, b] = FILTER_COLORS[usize::from(f == locker.filter)];
        recolor(e, Color::srgb(r, g, b), &mut looks);
    }
    // The emote menu (`EmoteMenuController.Enabled`, `Init(GetEquippedEmotes())`): the slots' pictures; while an
    // item waits for a slot the slots are highlighted (`PlayHighlightAnimation`, still here) **(inferred)**.
    let menu = cat.emotes().is_some();
    let wheel = menu && locker.customizing;
    let part = |p: &str| tree.get(&format!("{EMOTE_MENU}/{p}"));
    set_display(&mut nodes, tree.get(EMOTE_MENU), menu);
    set_display(&mut nodes, part("WheelContainer"), wheel);
    set_display(&mut nodes, part("Button_Back"), wheel);
    set_display(&mut nodes, part("Button_Customize"), menu && !wheel);
    // `_product3DPreviewController.Hide()` while customizing.
    set_display(&mut nodes, locker.texture, !wheel);
    if wheel {
        let slots = crate::emote_view::slots(&data.locker, &profile);
        for (i, id) in slots.iter().enumerate() {
            let at = |p: &str| tree.get(&format!("{SLOTS}/WheelOption_{i}/{p}"));
            set_display(&mut nodes, at("Image_Highlight"), locker.selected.is_some());
            let pic = data.locker.emotes.iter().find(|e| e.id == *id);
            let product = at("Image_Bg/Image_Product");
            set_display(&mut nodes, product, pic.is_some());
            if let (Some(e), Some(p)) = (product, pic) {
                commands
                    .entity(e)
                    .remove::<BackgroundColor>()
                    .insert(ImageNode::new(
                        server.load(crate::emote_view::thumbnail(&p.thumbnail)),
                    ));
            }
        }
    }
    // The details (`LockerUI.SetProductPreview`, `EnableProductDetails`): name and tier in the rarity's
    // colour, the tick (owned), no lock, no limited-edition badge.
    let at = |p: &str| tree.get(&format!("{DETAILS}/{p}"));
    let shown = locker.details.as_deref().and_then(|id| {
        entries(data, cat, None, &locker.champion)
            .into_iter()
            .find(|e| e.id == id)
    });
    set_display(&mut nodes, tree.get(DETAILS), shown.is_some());
    if let Some(s) = shown {
        let r = s.rarity;
        let color = rarity_color(r);
        let title = at("ProductTitle/Text (TMP)");
        set_text(&mut texts, &labels, title, &s.name);
        if let Some(mut c) = title
            .and_then(|e| labels.get(e).ok())
            .and_then(|l| colors.get_mut(l.0).ok())
        {
            c.0 = color;
        }
        let rarity_name = ui
            .texts
            .entry("Products rarity", RARITY_NAMES[r as usize])
            .map_or_else(|| format!("{r:?}"), str::to_owned);
        // `GetProductTypeName`: skins from the string table; the other categories' defaults
        // (`EmotesCategoryController`: "{0} Emote", "{0} Sticker"; a pickaxe's type name is the backend's,
        // `WeaponTypeName`: "{0} Pickaxe" **(inferred)**).
        let tier = match cat {
            Category::Skins => ui
                .texts
                .entry("Products skins", SKIN_TITLE)
                .unwrap_or("{0} Skin"),
            Category::Pickaxes => "{0} Pickaxe",
            Category::Emotes => "{0} Emote",
            Category::Stickers => "{0} Sticker",
        };
        set_text(
            &mut texts,
            &labels,
            at("ProductTier/Text (TMP)"),
            &crate::ui::text::format(tier, &[&rarity_name]),
        );
        recolor(at("ProductTier/Image_BG"), color, &mut looks);
        set_display(&mut nodes, at("ProductTitle/Image_v"), true);
        set_display(&mut nodes, at("ProductTitle/Image_lock"), false);
        set_display(&mut nodes, at("LimitedEditionHolder/LimitedEdition"), false);
    }
}

/// Sets a node's image colour (and its button's colour at rest).
fn recolor(e: Option<Entity>, color: Color, looks: &mut Query<Look>) {
    let Some((image, background, button)) = e.and_then(|e| looks.get_mut(e).ok()) else {
        return;
    };
    if let Some(mut i) = image {
        if i.color != color {
            i.color = color;
        }
        // The button's tint is on its own image here (without one it is on a child's: leave that).
        if let Some(mut c) = button {
            c.set_rest(color);
        }
    }
    // An `Image` without a sprite is drawn as a plain colour.
    if let Some(mut b) = background.filter(|b| b.0 != color) {
        b.0 = color;
    }
}

/// What gives a node its colour.
type Look = (
    Option<&'static mut ImageNode>,
    Option<&'static mut BackgroundColor>,
    Option<&'static mut Clickable>,
);

/// What layout.rs does not do for a row, done here: it is at least its `LayoutElement`'s 160 high and
/// grows to its items (it does not control their height, so its minimum is theirs:
/// `LayoutUtility.GetPreferredHeight` = max(min, preferred)). And each item gets its skin's picture
/// (`ScrollerViewItem.SetProductImage`, `_productImages[Skin]` = `Skin_Sprite`, preserve aspect).
fn setup_copies(
    mut commands: Commands,
    added: Query<(Entity, &Tree), Added<Tree>>,
    mut nodes: Query<&mut Node>,
    game: Res<Game>,
    locker: Res<Locker>,
    server: Res<AssetServer>,
) {
    let mut list = None;
    for (root, t) in &added {
        let Ok(mut n) = nodes.get_mut(root) else {
            continue;
        };
        if t.screen == ROW {
            n.min_height = n.height;
            n.height = Val::Auto;
            continue;
        }
        let Some(id) = item_id(&t.screen) else {
            continue;
        };
        let list = list
            .get_or_insert_with(|| entries(&game.data, locker.category, None, &locker.champion));
        let (Some(item), Some(sprite)) = (
            list.iter().find(|e| e.id == id),
            t.get(locker.category.picture_node()),
        ) else {
            continue;
        };
        if let Ok(mut n) = nodes.get_mut(sprite) {
            n.display = Display::Flex;
            n.justify_content = JustifyContent::Center;
            n.align_items = AlignItems::Center;
        }
        commands
            .entity(sprite)
            .remove::<BackgroundColor>()
            .with_child((
                ImageNode::new(server.load(item.picture.clone())),
                Node {
                    height: Val::Percent(100.0),
                    max_width: Val::Percent(100.0),
                    ..default()
                },
            ));
    }
}

/// The size of a cell (item or placeholder) in a row `width` wide: the row's `HorizontalLayoutGroup`
/// controls the cells' widths and lerps each from its min (0) to its preferred width by how much of the
/// preferred total fits (`LayoutGroup.SetChildrenAlongAxis`), and the cell's `AspectRatioFitter` (width
/// controls height) makes its height width / `ratio`.
pub fn cell_size(width: f32, spacing: f32, preferred: f32, ratio: f32) -> Vec2 {
    let n = PER_ROW as f32;
    let fits = ((width - spacing * (n - 1.0)) / (n * preferred)).clamp(0.0, 1.0);
    let w = preferred * fits;
    Vec2::new(w, w / ratio)
}

/// Sizes the cells of each row by [`cell_size`] (in reference pixels) as the row's width changes.
fn fit_cells(
    locker: Res<Locker>,
    rows: Query<(&ComputedNode, &Children)>,
    mut nodes: Query<&mut Node>,
    ui: Res<Ui>,
) {
    let (Some(row), Some(item)) = (ui.file.screen(ROW), ui.file.screen(ITEM)) else {
        return;
    };
    let spacing = row.root.layout.as_ref().map_or(0.0, |l| l.spacing[0]);
    let preferred = item
        .root
        .element
        .map_or(item.root.rect.size[0], |e| e.preferred[0]);
    let Some((1, ratio)) = item.root.aspect else {
        return;
    };
    for &r in &locker.rows {
        let Ok((c, cells)) = rows.get(r) else {
            continue;
        };
        let size = cell_size(
            c.size().x * c.inverse_scale_factor(),
            spacing,
            preferred,
            ratio,
        );
        if size.x <= 0.0 {
            continue;
        }
        for &cell in cells {
            if let Ok(mut n) = nodes.get_mut(cell) {
                let (w, h) = (Val::Px(size.x), Val::Px(size.y));
                if (n.width, n.height) != (w, h) {
                    n.width = w;
                    n.height = h;
                }
            }
        }
    }
}

/// Each item's look (`ScrollerViewItem.SetData`, `SetSelectedState`): its rarity's background, the tick
/// when equipped, and when selected the frame and "Equip" or "Equipped" (`_showEquipStateGraphics` is on
/// for skins, `EXP/MonoBehaviour/SkinsCategoryController.asset`).
#[allow(clippy::too_many_arguments)]
fn paint(
    mut locker: ResMut<Locker>,
    trees: Query<&Tree>,
    profile: Res<Profile>,
    game: Res<Game>,
    mut nodes: Query<&mut Node>,
    mut looks: Query<Look>,
) {
    if !locker.paint && !profile.is_changed() {
        return;
    }
    let cat = locker.category;
    let list = entries(&game.data, cat, None, &locker.champion);
    // `_showEquipStateGraphics`: on for Skins and Special, off for Emotes and Stickers
    // (`EXP/MonoBehaviour/*CategoryController.asset`).
    let equip_graphics = cat.emotes().is_none();
    for (id, root) in &locker.items {
        let (Ok(t), Some(s)) = (trees.get(*root), list.iter().find(|e| e.id == *id)) else {
            return;
        };
        let selected = locker.selected.as_deref() == Some(id.as_str());
        let equipped = is_equipped(&game.data, &profile, cat, id);
        recolor(t.get("Image_BG"), rarity_color(s.rarity), &mut looks);
        set_display(&mut nodes, t.get("Image_BG/Image_V"), equipped);
        set_display(&mut nodes, t.get("Image_Highlight"), selected);
        set_display(
            &mut nodes,
            t.get("Image_BG/Button_Equip"),
            equip_graphics && selected && !equipped,
        );
        set_display(
            &mut nodes,
            t.get("Image_BG/EquippedGraphics"),
            equip_graphics && selected && equipped,
        );
    }
    locker.paint = false;
}

/// The render layer of the preview's camera, light and character.
pub(crate) const LAYER: usize = 7;
/// `ResultScreenPlayerTexture.renderTexture`: 1028 × 1028, no anti-aliasing.
pub(crate) const TEXTURE_SIZE: u32 = 1028;
/// The avatar id of the preview's rig in [`Rigs`] (no sim avatar has it).
pub(crate) const PREVIEW: EntityId = EntityId::MAX;
/// `LockerScreenBackground/.../Camera` #110493: field of view 30°.
const FOV_DEG: f32 = 30.0;
/// `StorePlayer` #88549's rotation, (0, -0.9925, 0, 0.1219): turned 166° from facing away, so it faces
/// the camera, 14° to its right; in this port's coordinates (z mirrored) a yaw of 166°.
const FACING_DEG: f32 = 166.0;

/// The preview (`3DPresenters/Skin`, `SkinPreviewPresenter`): a camera drawing the character into the
/// texture of `PlayerTexture`, its light, the turntable and the model on it.
#[derive(Resource)]
pub(crate) struct Stage {
    pub(crate) entities: [Entity; 3],
    turn: Entity,
    model: Option<(String, Entity)>,
    /// The render layer of its camera, light and model, and the model's id in [`Rigs`].
    layer: usize,
    rig: EntityId,
    /// The pointer's last position while dragging (`DragToRotate`).
    drag: Option<Vec2>,
    /// The locker item on the model: (item, plays, model) it was set up for, and its pickaxe or sticker.
    extra: Option<(Option<String>, u32, Entity)>,
    extra_entity: Option<Entity>,
}

/// A stage's model (its scene gets the stage's render layer).
#[derive(Component)]
struct OnStage(usize);

fn on_stage(
    on: On<WorldInstanceReady>,
    staged: Query<&OnStage>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    if let Ok(OnStage(layer)) = staged.get(on.entity) {
        for e in children.iter_descendants(on.entity) {
            commands.entity(e).insert(RenderLayers::layer(*layer));
        }
    }
}

/// Builds and drops the preview with the screen, swaps the model when the skin changes, poses it and
/// turns it under a drag.
#[allow(clippy::too_many_arguments)]
fn stage(
    mut commands: Commands,
    locker: Res<Locker>,
    stage: Option<ResMut<Stage>>,
    mut skins: ResMut<Skins>,
    art: Option<Res<CharacterArt>>,
    mut rigs: ResMut<Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<&mut ImageNode>,
    cursors: Query<&RelativeCursorPosition>,
    mut transforms: Query<&mut Transform>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let texture = locker.texture;
    let Some(mut stage) = stage else {
        if locker.open {
            let image = images.add(Image::new_target_texture(
                TEXTURE_SIZE,
                TEXTURE_SIZE,
                TextureFormat::Rgba8UnormSrgb,
                None,
            ));
            if let Some(mut n) = texture.and_then(|e| nodes.get_mut(e).ok()) {
                n.image = image.clone();
            }
            let s = spawn_stage(&mut commands, image, LAYER, PREVIEW);
            commands.insert_resource(s);
        }
        return;
    };
    if !locker.open {
        drop_stage(&mut commands, &stage, &mut rigs);
        commands.remove_resource::<Stage>();
        return;
    }
    show_skin(
        &mut commands,
        &mut stage,
        &mut skins,
        art.as_deref(),
        &mut rigs,
        &server,
        &locker.preview,
    );
    if let (Some(art), Some(rig)) = (&art, rigs.0.get_mut(&stage.rig)) {
        character::idle(art, rig, time.delta_secs(), &mut players);
    }
    // `DragToRotate` on `PlayerTexture`: a drag turns the player about the up axis by the pointer's
    // movement, one degree per screen pixel (`-delta.x` degrees in Unity's left-handed frame: `+delta.x`
    // here). Its `RaycastPadding` leaves 350 px on each side out of the drag area.
    let pos = window.cursor_position().map(|p| p * window.scale_factor());
    let inside = texture
        .and_then(|e| cursors.get(e).ok())
        .and_then(|c| c.normalized)
        .is_some_and(|n| n.x.abs() <= 0.5 - 350.0 / 1027.28 && n.y.abs() <= 0.5);
    if mouse.just_pressed(MouseButton::Left) && inside {
        stage.drag = pos;
    } else if !mouse.pressed(MouseButton::Left) {
        stage.drag = None;
    }
    if let (Some(last), Some(now)) = (stage.drag, pos) {
        if let Ok(mut t) = transforms.get_mut(stage.turn) {
            t.rotate_y((now.x - last.x).to_radians());
        }
        stage.drag = Some(now);
    }
}

/// `SkinPreviewPresenter.ShowPreview` → `PlayerSkinManager.ChangeSkin`: puts skin `wanted` on the stage;
/// the old look stays until the new one has loaded.
pub(crate) fn show_skin(
    commands: &mut Commands,
    stage: &mut Stage,
    skins: &mut Skins,
    art: Option<&CharacterArt>,
    rigs: &mut Rigs,
    server: &AssetServer,
    wanted: &str,
) {
    if stage.model.as_ref().is_some_and(|m| m.0 == wanted) {
        return;
    }
    let default = skins.data.default.clone();
    skins.request(server, wanted);
    skins.request(server, &default);
    let (pick, scene) = skins.choose(wanted, art.is_some());
    let scene = match (pick, scene, art) {
        (_, Some(s), _) => Some(s),
        (Pick::Character, _, Some(a)) => Some((a.scene.clone(), 0.0)),
        _ => None,
    };
    if let Some((scene, offset)) = scene {
        if let Some((_, old)) = stage.model.take() {
            commands.entity(old).despawn();
            rigs.0.remove(&stage.rig);
        }
        let m = character::spawn_model(commands, scene, offset, stage.turn, stage.rig);
        commands.entity(m).insert(OnStage(stage.layer));
        stage.model = Some((wanted.to_owned(), m));
    }
}

/// Drops a stage and its rig.
pub(crate) fn drop_stage(commands: &mut Commands, stage: &Stage, rigs: &mut Rigs) {
    // Leaving a match despawns its entities first (`menu::leave`): these may be gone already.
    for e in stage.entities.into_iter().chain(stage.extra_entity) {
        commands.entity(e).try_despawn();
    }
    rigs.0.remove(&stage.rig);
}

/// Lets a stage's model idle.
pub(crate) fn idle_stage(
    stage: &Stage,
    art: Option<&CharacterArt>,
    rigs: &mut Rigs,
    dt: f32,
    players: &mut Query<&mut AnimationPlayer>,
) {
    if let (Some(art), Some(rig)) = (art, rigs.0.get_mut(&stage.rig)) {
        character::idle(art, rig, dt, players);
    }
}

/// The camera, the light and the turntable. Where the original's camera stands is set at run time (the
/// scene's `Camera` #110493 is 6,400 units off to the side); this one frames the whole character in the
/// square texture **(inferred)**, its background clear so the screen's art shows through.
pub(crate) fn spawn_stage(
    commands: &mut Commands,
    image: Handle<Image>,
    layer_index: usize,
    rig: EntityId,
) -> Stage {
    let layer = RenderLayers::layer(layer_index);
    let camera = commands
        .spawn((
            Camera3d::default(),
            Camera {
                order: -1,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                ..default()
            },
            RenderTarget::Image(image.into()),
            Projection::from(PerspectiveProjection {
                fov: FOV_DEG.to_radians(),
                ..default()
            }),
            Tonemapping::AcesFitted,
            Msaa::Off,
            Transform::from_xyz(0.0, 0.95, 4.6).looking_at(Vec3::new(0.0, 0.87, 0.0), Vec3::Y),
            layer.clone(),
        ))
        .id();
    // One sun from the front left and above, as the match's (`scene.rs`) **(inferred)**.
    let light = commands
        .spawn((
            DirectionalLight {
                illuminance: 7_500.0,
                ..default()
            },
            Transform::from_xyz(-2.0, 3.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
            layer.clone(),
        ))
        .id();
    let turn = commands
        .spawn((
            Transform::from_rotation(Quat::from_rotation_y(FACING_DEG.to_radians())),
            Visibility::default(),
            layer,
        ))
        .id();
    Stage {
        entities: [camera, light, turn],
        turn,
        model: None,
        drag: None,
        extra: None,
        extra_entity: None,
        layer: layer_index,
        rig,
    }
}

/// Beside the head, facing the camera: where the preview's sticker shows **(inferred)**.
const STAGE_STICKER: Vec3 = Vec3::new(0.55, 1.6, 0.2);
/// The stickers' pictures are 512 pixels, at 100 per unit (`m_PixelsToUnits`).
const STICKER_UNITS: f32 = 5.12;

/// Puts the locker's item on the preview's model once it is there: the pickaxe in its hand, the emote played
/// (`EmotePreviewPresenter.ShowPreview` → `EmoteManager.PlayEmoteInGame`; again on each click), the sticker's
/// hold with its picture.
#[allow(clippy::too_many_arguments)]
fn stage_item(
    mut commands: Commands,
    locker: Res<Locker>,
    stage: Option<ResMut<Stage>>,
    art: Option<Res<CharacterArt>>,
    lib: Option<Res<crate::boot::Library>>,
    game: Res<Game>,
    mut rigs: ResMut<Rigs>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(mut stage), Some(art), Some(lib)) = (stage, art, lib) else {
        return;
    };
    if !locker.open {
        return;
    }
    let Some(model) = stage.model.as_ref().map(|m| m.1) else {
        return;
    };
    let key = (locker.item.clone(), locker.plays, model);
    if stage.extra.as_ref() == Some(&key) {
        return;
    }
    let Some(rig) = rigs.0.get_mut(&stage.rig) else {
        return; // the model is still loading
    };
    if let Some(e) = stage.extra_entity.take() {
        commands.entity(e).try_despawn();
    }
    let layer = RenderLayers::layer(stage.layer);
    let data = &game.data.locker;
    let item = locker.item.as_deref().unwrap_or_default();
    let emote = data.emotes.iter().find(|e| e.id == item);
    character::stage_emote(&art, rig, emote);
    if let Some(p) = data.pickaxe(item) {
        // `WeaponModel.AddToPlayerLoadout`: the pickaxe prefab's root under the hand at its grip.
        let grip = lib.animator.grips.iter().find(|g| g.prefab == "Pickaxe_0");
        let holder = commands
            .spawn((
                grip.map_or(Transform::IDENTITY, character::hold),
                Visibility::default(),
                layer.clone(),
                ChildOf(rig.hand),
            ))
            .id();
        for part in lib.pickaxe_parts(&p.id) {
            commands.spawn((
                Mesh3d(part.mesh.clone()),
                MeshMaterial3d(part.material.clone()),
                part.transform,
                layer.clone(),
                ChildOf(holder),
            ));
        }
        stage.extra_entity = Some(holder);
    } else if let Some(e) = emote.filter(|e| e.kind == EmoteKind::Sticker) {
        let quad = commands
            .spawn((
                Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color_texture: Some(
                        server.load(crate::emote_view::thumbnail(&e.thumbnail)),
                    ),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    ..default()
                })),
                Transform::from_translation(STAGE_STICKER)
                    .with_scale(Vec3::splat(STICKER_UNITS * e.scale)),
                layer,
            ))
            .id();
        stage.extra_entity = Some(quad);
    }
    stage.extra = Some(key);
}

pub struct LockerPlugin;

impl Plugin for LockerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Locker>()
            .add_observer(on_stage)
            .add_systems(
                Update,
                (
                    clicks,
                    sync,
                    setup_copies,
                    paint,
                    fit_cells,
                    stage,
                    stage_item,
                )
                    .chain()
                    .after(MenuSet)
                    .run_if(resource_exists::<Screens>)
                    .run_if(resource_exists::<Ui>)
                    .run_if(resource_exists::<Skins>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn the_list_is_the_champions_default_skin_then_by_rarity_in_file_order() {
        let d = crate::sim::tests::data();
        let (a, s) = (&d.abilities, &d.skins);
        // Quick: its 10 skins, its default first, the rest (no rarity: Common) in skins.ron's order.
        let quick = items(a, s, "lol.1v1.champions.quick", None);
        assert_eq!(quick.len(), 10);
        assert_eq!(quick[0].id, s.default);
        let rest: Vec<&str> = s
            .skins
            .iter()
            .filter(|x| x.id.starts_with("lol.1v1.playerskins.pack.quick.") && x.id != s.default)
            .map(|x| x.id.as_str())
            .collect();
        let got: Vec<&str> = quick[1..].iter().map(|x| x.id.as_str()).collect();
        assert_eq!(got, rest);
        // Violet: its default first; Shadow: its one Mythic skin.
        let violet = items(a, s, "lol.1v1.champions.violet", None);
        assert_eq!(
            violet.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            [
                "lol.1v1.playerskins.pack.violet.default",
                "lol.1v1.playerskins.pack.violet.rainbow",
                "lol.1v1.playerskins.pack.violet.dark"
            ]
        );
        let shadow = "lol.1v1.champions.shadow";
        assert_eq!(items(a, s, shadow, Some(Rarity::Mythic)).len(), 1);
        assert!(items(a, s, "lol.1v1.champions.quick", Some(Rarity::Mythic)).is_empty());
        // The filters: the rarities the champion's skins have (Shadow: All and Mythic; Quick: All).
        let shown = |c: &str| -> Vec<bool> {
            FILTERS
                .iter()
                .map(|f| filter_shown(&d, Category::Skins, f.1, c))
                .collect()
        };
        assert_eq!(shown(shadow), [true, false, false, false, true]);
        assert_eq!(
            shown("lol.1v1.champions.quick"),
            [true, false, false, false, false]
        );
        // The other categories: everything Common (inferred), so only All.
        for c in [Category::Pickaxes, Category::Emotes, Category::Stickers] {
            assert!(FILTERS[1..]
                .iter()
                .all(|f| !filter_shown(&d, c, f.1, shadow)));
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn select_then_equip_sets_the_profile() {
        let d = crate::sim::tests::data();
        let s = &d.skins;
        let mut p = Profile::default();
        let mut l = Locker::default();
        let worn = |p: &Profile| crate::champions::worn(&d, p);
        assert_eq!(worn(&p), s.default);
        l.show(Category::Skins, &d, &p);
        assert_eq!(
            (l.details.as_deref(), l.refill),
            (Some(s.default.as_str()), Some(true))
        );
        assert_eq!(l.champion, "lol.1v1.champions.quick");
        l.refill = None;
        let cyber = "lol.1v1.playerskins.pack.quick.cyber";
        // A first click selects: details and preview follow, nothing is equipped.
        l.press(cyber, &d, &mut p);
        assert_eq!(
            (l.selected.as_deref(), l.preview.as_str()),
            (Some(cyber), cyber)
        );
        assert_eq!(p.skin, None);
        // A second click equips: Quick's skin (what joining sends), the list again without a scroll reset.
        l.press(cyber, &d, &mut p);
        assert_eq!(p.skin.as_deref(), Some(cyber));
        assert_eq!(p.champion_skins["lol.1v1.champions.quick"], cyber);
        assert_eq!(worn(&p), cyber);
        assert_eq!((l.selected.clone(), l.refill), (None, Some(false)));
        // Pressing the equipped one again changes nothing.
        l.refill = None;
        l.press(cyber, &d, &mut p);
        l.press(cyber, &d, &mut p);
        assert_eq!((p.skin.as_deref(), l.refill), (Some(cyber), None));
        // Another champion played: its own skins, its own equipped one.
        crate::champions::select(&d, &mut p, "lol.1v1.champions.violet");
        l.show(Category::Skins, &d, &p);
        assert_eq!(l.champion, "lol.1v1.champions.violet");
        assert_eq!(l.preview, "lol.1v1.playerskins.pack.violet.default");
        assert!(entries(&d, Category::Skins, None, &l.champion)
            .iter()
            .all(|e| e.id.starts_with("lol.1v1.playerskins.pack.violet.")));
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn pickaxes_equip_like_skins() {
        let d = crate::sim::tests::data();
        let mut p = Profile::default();
        let mut l = Locker::default();
        l.show(Category::Pickaxes, &d, &p);
        let list = entries(&d, Category::Pickaxes, None, "");
        assert_eq!(list.len(), 13);
        assert_eq!(list[0].id, d.locker.default_pickaxe);
        assert_eq!(
            l.details.as_deref(),
            Some(d.locker.default_pickaxe.as_str())
        );
        let fang = "lol.1v1.weaponskins.melee.pickaxe.fang";
        l.press(fang, &d, &mut p);
        assert_eq!(
            (l.item.as_deref(), p.pickaxe.as_deref()),
            (Some(fang), None)
        );
        l.press(fang, &d, &mut p);
        assert_eq!(p.pickaxe.as_deref(), Some(fang));
        assert!(is_equipped(&d, &p, Category::Pickaxes, fang));
        assert_eq!(pickaxe(&d, &p), fang);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn emotes_go_into_the_clicked_wheel_slot() {
        let d = crate::sim::tests::data();
        let mut p = Profile::default();
        let mut l = Locker::default();
        l.show(Category::Stickers, &d, &p);
        assert_eq!(
            l.details, None,
            "details hidden until something is selected"
        );
        let stickers = entries(&d, Category::Stickers, None, "");
        assert_eq!(stickers.len(), 76);
        assert_eq!(entries(&d, Category::Emotes, None, "").len(), 24);
        // A slot click with nothing selected does nothing.
        l.customize(true);
        l.slot(2, &d, &mut p);
        assert_eq!(p.emotes, None);
        // Out of the wheel a click selects and plays it, a second opens the wheel; there a slot takes it.
        l.customize(false);
        let id = stickers[10].id.clone();
        l.press(&id, &d, &mut p);
        assert_eq!((l.item.as_deref(), l.plays), (Some(id.as_str()), 1));
        assert_eq!(l.details.as_deref(), Some(id.as_str()));
        l.press(&id, &d, &mut p);
        assert!(l.customizing && l.details.is_none());
        l.slot(2, &d, &mut p);
        let slots = p.emotes.clone().unwrap();
        assert_eq!(slots.len(), 8);
        assert_eq!(slots[2], id);
        assert_eq!(slots[0], d.locker.default_wheel[0], "the others stay");
        assert!(is_equipped(&d, &p, Category::Stickers, &id));
        assert_eq!(l.selected, None);
        // The slot that holds it already: only the selection clears.
        l.press(&id, &d, &mut p);
        assert_eq!(l.plays, 1, "selecting in the wheel does not play");
        l.slot(2, &d, &mut p);
        assert_eq!(
            (p.emotes.clone().unwrap(), l.selected.clone()),
            (slots, None)
        );
        // Back: the preview again.
        l.press(&id, &d, &mut p);
        l.customize(false);
        assert_eq!(
            (l.customizing, l.details.as_deref()),
            (false, Some(id.as_str()))
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn filters_and_rarity_colours() {
        let mut l = Locker::default();
        l.filter(Some(Rarity::Mythic));
        assert_eq!((l.filter, l.refill), (Some(Rarity::Mythic), Some(true)));
        l.refill = None;
        l.filter(Some(Rarity::Mythic));
        assert_eq!(l.refill, None, "the focused filter does nothing");
        assert_eq!(item_id("locker_item:Default"), Some("Default"));
        assert_eq!(item_id("locker_row"), None);
        let d = crate::sim::tests::data();
        let s = &d.skins;
        let plain = s.by_id("Default").unwrap();
        assert_eq!(rarity_color(rarity(plain)), rarity_color(Rarity::Common));
        assert_eq!(
            rarity_color(Rarity::Mythic),
            Color::srgb(0.776_470_66, 0.035_294_12, 0.019_607_844)
        );
    }

    #[test]
    fn cells_shrink_to_fit_four_and_keep_their_aspect() {
        // The 1920 × 1080 list: 740 wide, four cells of (740 - 3 × 10) / 4, height width / 0.8.
        let c = cell_size(740.0, 10.0, 417.0, 0.8);
        assert!(
            (c.x - 177.5).abs() < 1e-3 && (c.y - 221.875).abs() < 1e-3,
            "{c}"
        );
        // Room for more: the preferred width, no wider; no room: nothing.
        assert_eq!(cell_size(4000.0, 10.0, 417.0, 0.8).x, 417.0);
        assert_eq!(cell_size(20.0, 10.0, 417.0, 0.8), Vec2::ZERO);
    }
}
