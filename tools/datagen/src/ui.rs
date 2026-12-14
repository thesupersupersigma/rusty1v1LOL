//! ui.ron (UiFile): the original's screens as layout data (`docs/port/ui.md` §8), from the scene trees
//! `tools/scripts/ui_tree.py` writes to `<re>/ui/<scene>.nodes.jsonl` and the sprite assets of the export.
//! Layout numbers, ids and string-table keys only: no text, no art.
use crate::scene::flow;
use crate::util::export;
use crate::{Output, Res};
use rusty1v1_data::files;
use rusty1v1_data::ui::{
    ImageKind, LayoutKind, TextKey, UiButton, UiCrosshair, UiElement, UiFile, UiFit, UiImage,
    UiLayout, UiMode, UiNode, UiRect, UiScreen, UiSprite, UiText,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::io::BufRead;
use std::path::{Path, PathBuf};

/// (screen name, scene, root GameObject, subtrees left out). Roots and the reasons for leaving parts
/// out are in `docs/port/ui.md` §3 and §8.
const SCREENS: &[(&str, &str, i64, &[i64])] = &[
    // OverlayCanvas/SafeContent/PlayScreen and its BackgroundCanvas background.
    // Without the emote wheel and the party member names (party only).
    ("lobby", "MainMenu", 52, &[55575, 53]),
    ("lobby_background", "MainMenu", 31068, &[]),
    // OverlayCanvas/TopPanel: the navigation bar (Back, Home), settings and friends buttons, currencies.
    ("top_panel", "MainMenu", 111200, &[]),
    ("choose_mode", "MainMenu", 130, &[]),
    ("choose_mode_background", "MainMenu", 29185, &[]),
    // The PC page of OverlayCanvas/Settings/SettingsScreen (SettingsMobile is the phone layout).
    ("settings", "MainMenu", 114, &[]),
    ("settings_background", "MainMenu", 10834, &[]),
    ("locker", "MainMenu", 79492, &[]),
    ("locker_background", "MainMenu", 46812, &[]),
    ("enter_name", "MainMenu", 60753, &[]),
    // OverlayCanvas/ProfileScreen and its BackgroundCanvas background (Task 14, the profile and stats).
    ("profile", "MainMenu", 147, &[]),
    ("profile_background", "MainMenu", 54895, &[]),
    ("loader", "MainMenu", 11445, &[]),
    // MainCanvas/HudCanvas/Hud without the touch controls (MobileControls).
    ("hud", "NormalMap", 5114, &[12206]),
    // PauseCanvas/Pause Menu without its own copy of the settings page (the menu's is used).
    ("pause", "NormalMap", 4843, &[1223]),
    // The 1v1, default (FFA), team, solo (`SoloEndGameResults`) and bots practice results and what leads
    // to them; the Zombies, parkour and unranked-progress screens and the report popup are left out, and
    // so are the solo screens' backend panels (loot box, battle pass, XP events, play again as a
    // team, the challenges `QuestsHolder`) and their 3D player rig (`Rendering`).
    (
        "results",
        "NormalMap",
        11318,
        &[
            11451, 5134, 7672, 8970, // other screens
            2503, 2574, 5071, 1630, 1389, 9178, // SoloEndGameResults
            1886, 1794, 5952, 2428, 425, 8544, // BotsPracticeEndGameResults
        ],
    ),
    // MainCanvas/Counters/SafeArea/TeamsCanvas (`TeamScoreCounter`'s team boxes) and
    // MainCanvas/PlayerScoreboard (`ScoreboardUIManager`).
    ("team_scores", "NormalMap", 1621, &[]),
    ("scoreboard", "NormalMap", 6355, &[]),
    // PauseCanvas/ClashScreen: the round scoreboard, the countdown and the VS screen (`Container`),
    // without the VS screen's 3D player rigs (`CharacterHolder-l`, `-r`; drawn into `PlayerTexture`).
    ("clash", "NormalMap", 8274, &[6529, 6528]),
    // The locker's list (`LockerScrollerController._scrollerRow`): a row prefab (`ScrollerRow`), its item
    // (`ScrollerViewItem`) and the placeholder that fills a short row. Prefabs, read like scenes.
    ("locker_row", "Row", 1709254077376921, &[]),
    ("locker_item", "ScrollerItem", 1709254077376921, &[]),
    (
        "locker_placeholder",
        "LockerRowPlaceHolder",
        1709254077376921,
        &[],
    ),
    // DirectionalIndicatorManager/DamageVignette (`VignetteManager._damageVignetteImages`, Task 20).
    ("damage_vignette", "NormalMap", 2685, &[]),
    // InitialScene's boot screen (`LoadingScreenManager`) without its key entry and region popup.
    ("boot_loading", "InitialScene", 39, &[35, 101]),
    // Zombies (Task 12): the Zombies scene's MainCanvas/CurrentWave (`ZombiesModeManager._waveCounter`) and
    // MainCanvas/WaveCountDown (`_waveBreakCountDown`, "ZOMBIES ARRIVE IN"), and the Zombies result board
    // (`ResultScreenManager._zombiesLeaderboard`, NormalMap's copy: the same in every map scene).
    ("zombies_wave", "Zombies", 42, &[]),
    ("zombies_countdown", "Zombies", 12346, &[]),
    ("zombies_results", "NormalMap", 11451, &[]),
    // Task 13: MainCanvas's ChoiceWheel (`ChoiceWheelManager`), the in-match emote wheel.
    ("choice_wheel", "NormalMap", 8242, &[]),
    // Battle Royale (Task 13): PauseCanvas/SpectateScreen (`SpectateManager`: the spectated player's name and
    // bars, the players / teams left, "You placed", Continue), without its kill feed (#10680).
    ("spectate", "NormalMap", 5023, &[10680]),
    // Task 14: the trophy road (`AccountRoadScreen`, `ScreenName.TrophyRoad`) and its background, its first tier
    // item only (`KEEP_FIRST_ID`), without the sub-tier display (`TierItem`) and the reward lists (no rewards here).
    ("trophy_road", "MainMenu", 128412, &[110315, 72884, 82876]),
    ("trophy_road_background", "MainMenu", 59566, &[]),
    // Task 14: OverlayCanvas/ChallengesScreen (`ChallengesScreenManager`, the Quests screen) and its background,
    // without the battle pass's parts (the season banner, the LOL pass tab, the XP bar: Task 16) and with 4 of
    // the 16 pre-built pairs of seasonal items, and the timer's inactive twin (so its path is the active one's).
    ("quests_background", "MainMenu", 73312, &[]),
    (
        "quests",
        "MainMenu",
        101764,
        &[
            21895, 43420, 73737,  // battle pass
            129572, // the inactive `Timer`
            54190, 21014, 119258, 14366, 105479, 19848, 70739, 46117, 52691, 58941, 49213,
            116531, // ButtonPair (5) to (16)
        ],
    ),
    // Friends and party (Task 14 Part C.3): OverlayCanvas's FriendsScreen (`FriendsScreen`) with one of its 20
    // pooled rows (`FriendDisplayItem`, copied per friend) and its background, the Party Up screen and its
    // background, the lobby's party member names (`PlayScreen/PartyNameContainers`), the party member menu
    // (`PartyMemberClickedUI`, `PlayerPressedUiManager`), the confirmation popup (`ConfirmationPopup`), the toast
    // (`UiManager._toastMessage`) and the party error popup (`PartyPopupScreen`, `PartyPopup`).
    (
        "friends",
        "MainMenu",
        96165,
        &[
            102417, 33128, 90312, 62711, 7932, 81051, 73054, 80988, 53148, 60219, 101711, 128231,
            98510, 129564, 105567, 68207, 73884, 79197, 34134,
        ],
    ),
    ("friends_background", "MainMenu", 73311, &[]),
    ("party_up", "MainMenu", 223, &[]),
    ("party_up_background", "MainMenu", 65801, &[]),
    ("party_names", "MainMenu", 53, &[]),
    ("party_member", "MainMenu", 45660, &[]),
    ("confirmation", "MainMenu", 70112, &[]),
    ("toast", "MainMenu", 87585, &[]),
    ("party_popup", "MainMenu", 128263, &[]),
    // Task 16 (champions): OverlayCanvas's ChampionSelectionScreen (`ChampionSelectionScreen`, its 10 pre-built
    // `ChampionCard`s), ChampionOverviewScreen (`ChampionOverviewScreen`) without its loadout part
    // (`LoadoutPlayer`: stats, weapon and armor slots; loadouts are off, brainstorm 1.16), and
    // ChampionAbilitiesDetailsScreen (`ChampionAbilitiesInfoScreen`, its loadout part left out too) with its
    // BackgroundCanvas background. The pre-built cards and skin items stay: the screens fill them by index.
    ("champion_selection", "MainMenu", 110830, &[]),
    ("champion_overview", "MainMenu", 17096, &[129905]),
    // Its BackgroundCanvas background (`OverviewScreenBackground`) without the seasonal ones (Halloween 2021,
    // Christmas 2021, battle pass season 2, chapter 2: off in the scene).
    (
        "champion_overview_background",
        "MainMenu",
        38041,
        &[7503, 66993, 72029, 19658],
    ),
    ("champion_abilities", "MainMenu", 61991, &[50234]),
    ("champion_abilities_background", "MainMenu", 21864, &[]),
    // Task 17 (B3): OverlayCanvas's LeaderboardsScreen (`LeaderboardsScreenManager`, its 50 pre-built rows, filled by
    // index) without the event side tabs (`side-tabs`, `EventSideTabs`: off in the scene, no code turns them on), and
    // SpecialEventScreen (`ProgressionEventScreen`, its 10 tier items and the last-tier item) without its side tabs
    // (`EventSideTabs`, off), each with its BackgroundCanvas background.
    ("leaderboards", "MainMenu", 8733, &[101246, 70023]),
    ("leaderboards_background", "MainMenu", 41478, &[]),
    ("event", "MainMenu", 1184, &[55151]),
    ("event_background", "MainMenu", 77515, &[]),
    // Task 17 (B2): OverlayCanvas/BattlePassScreen (`BattlePassScreenManager`, the LOL Pass) with its first
    // `TierItem` only (`KEEP_FIRST_ID`, copied per tier), without the premium track (bought: its side panel and
    // background stripes, the sticky "Activate" panel, the buy scripts, each tier's premium and unique items and
    // tier-up button), the about popup, the item preview popup and the info button.
    (
        "battle_pass",
        "MainMenu",
        6917,
        &[
            81285, 93285, 107309, 89343, // premium side panel and stripes
            128703, 47922, // sticky panel, buy scripts
            15500, 14462, 22703, // the tier's premium and unique items, tier-up button
            52132, 42598, 103210, // about popup, item preview, info button
        ],
    ),
    // Task 18 (loot boxes, `docs/port/ui.md` §18): Popups/MenuLootboxesPopup (`InventoryLootboxPopup`) without what is
    // sold or remote (the drop-rate list and its info popup, the 3D reward preview, the gems and ad buttons, the
    // LOL+ queue, the equipment and lab-item prizes); OverlayCanvas/OpenLootBoxScreen (`OpenLootBoxScreen`) without
    // the lab capsule and the LOL+ booster, its reward cards cut to 2 (`KEEP_FIRST_ID`) and their lab items.
    (
        "box_popup",
        "MainMenu",
        111758,
        &[
            108250, 87660, 123006, // drop rates, their info popup and button
            26027,  // the 3D reward preview
            118203, 27196, 97877, // gems, LOL+ queue, ad time cut
            36695, 117187, // equipment shards, lab item
        ],
    ),
    (
        "open_box",
        "MainMenu",
        34953,
        &[102770, 133734, 5962, 125581, 64136],
    ),
    // The result screens' battle pass XP (`BPResultScreenManager`): UnrankedProgressResultScreen (after Continue on
    // the 1v1, teams and default boards, `ResultScreenManager.MoveToBattlePassScreen`) without the challenges list
    // and the ad "x2 XP" button; the solo screen's loot box and battle pass panels (`SoloMatchResultScreen`: the
    // bots practice screen has the same at the same place), without the ad booster.
    ("results_bp", "NormalMap", 7672, &[7643, 8342]),
    ("results_solo_box", "NormalMap", 2503, &[]),
    ("results_solo_bp", "NormalMap", 2574, &[3353]),
    // The daily spin's roulette (`RouletteSpinHandler` → `RouletteService`: the addressable `Popups/Canvas_Roullete`,
    // `RouletteScreen`, `GachaSkinsRoulette`). A prefab, read like a scene.
    ("roulette", "Canvas_Roullete", 1709254077376921, &[]),
    // Task 20 (B6, `docs/port/ui.md` §20): OverlayCanvas/GachaSkinsResultsScreen (`GachaSkinsResults`, what a spin
    // paid) without the champion's ability panels, the win rays and the 3D item, equipment and presenter rigs, and
    // its background BackgroundCanvas/"GachaSkinsSuccessBackground " (`_bg`, `_bgCharacterHolder`) without the
    // particles and the character's model (drawn by the client).
    (
        "spin_results",
        "MainMenu",
        40719,
        &[57110, 122417, 116901, 126752, 116726],
    ),
    ("spin_results_background", "MainMenu", 4206, &[3401, 63798]),
];

/// Like `KEEP_FIRST`, by GameObject: the trophy road's `Content` #42652 (a spacer and 74 tier items), the battle
/// pass's `Grid` #6918 (31 tier items).
const KEEP_FIRST_ID: &[(i64, usize)] = &[(42652, 2), (6918, 1), (118352, 2)];

/// Containers of pre-built copies (the mode cards of every category): only this many of their children
/// are kept, the rest are the same card again.
const KEEP_FIRST: &[(&str, usize)] = &[
    ("LargeButtons", 2),
    ("MediumButtons", 2),
    ("SmallButtons", 2),
];

/// OverlayCanvas: its CanvasScaler is the one every converted canvas uses.
const SCALER: (&str, i64) = ("MainMenu", 173);

/// Sprites the HUD's code puts in at run time (no enabled Image draws them in the scene): the scopes
/// (`HudManager._scopes`: SniperScope #2133, RedDotScope #7239, their Images start disabled), the
/// classic kit's `HotbarIcon` and `KillFeedIcon` (`EXP/Scripts/Equipment/Weapons/Data/Graphics/Default
/// {Pickaxe,Shotgun,Assault Rifle,Sniper} graphics.asset`) and the kill feed's fall-damage and default
/// icons (`KillFeedItem` #10795 `_fallDamageSprite`, `_defaultSprite`).
const HUD_SPRITES: &[&str] = &[
    "Sniper scope",
    "Red dot scope",
    "Pickaxe_3",
    "Default_Shotgun_Hotbar_Icon_1",
    "Default_Assault_Rifle_Hotbar_Icon_1",
    "Default_Sniper_Hotbar_Icon_1",
    "pickaxe_2",
    "shotgun_1",
    "rifle_1",
    "sniper_1",
    "fallen-to-your-death",
    "death-notif",
];

/// Sprites the menu's code puts in at run time (Task 17, B3): the news banners of `Resources/newsbanner/
/// NewsBannerData.asset` (`NewsBannerDataMapping.Sprite`, by id: `news.1v1.arena`, `.comp`, `.other_comp`, `.justfall`,
/// `.justbuild`, `.halloween.2021`, `.pcVersion`, `.christmas.2021`) and the event rewards' coins and tokens
/// (`ProgressionEventItemDisplay._lolCoinsSprite`, `_gemsSprite` on `ItemReward` #90827).
const MENU_SPRITES: &[&str] = &[
    "1v1 Arena",
    "1v1 comp",
    "City-map-3",
    "banner-borderless",
    "banner-borderless_justbuild",
    "banner-halloween2021",
    "banner-pc-version",
    "banner-christmas2021",
    "coins-2",
    "lol-token-pack-1",
    // Task 20 (B6): the coin and token art by amount (`LocalProductsData._coinImageByAmount`,
    // `_lolTokensImageByAmount`: the roulette's slices and the results screen) and the results screen's backgrounds
    // (`GachaSkinsUIConfig._productUIConfig[type][rarity]._resultsScreenConfig._bgImage`).
    "coins-3",
    "coins-4",
    "coins-5",
    "coins-6",
    "lol-token-pack-2",
    "lol coins",
    "tokens",
    "gray",
];

#[derive(Deserialize)]
struct Rect {
    anchor_min: Option<[f32; 2]>,
    anchor_max: Option<[f32; 2]>,
    pos: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
    pivot: Option<[f32; 2]>,
    scale: Option<[f32; 3]>,
    rot: Option<[f32; 4]>,
}

#[derive(Deserialize)]
struct Comp {
    #[serde(rename = "type")]
    kind: String,
    fields: Value,
}

#[derive(Deserialize)]
struct Node {
    id: i64,
    name: String,
    active: bool,
    parent: i64,
    children: Vec<i64>,
    rect: Option<Rect>,
    components: Vec<Comp>,
}

fn read_scene(re: &Path, scene: &str) -> Res<HashMap<i64, Node>> {
    let path = re.join(format!("ui/{scene}.nodes.jsonl"));
    let file = std::fs::File::open(&path).map_err(|e| {
        format!(
            "{}: {e} (run tools/scripts/ui_tree.py first)",
            path.display()
        )
    })?;
    let mut out = HashMap::new();
    for (i, line) in std::io::BufReader::new(file).lines().enumerate() {
        let line = line?;
        let n: Node = serde_json::from_str(&line)
            .map_err(|e| format!("{}:{}: {e}", path.display(), i + 1))?;
        out.insert(n.id, n);
    }
    Ok(out)
}

/// A YAML scalar as the tree dump keeps it (a string), as a number.
fn num(v: &Value) -> f32 {
    match v {
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        _ => 0.0,
    }
}

fn flag(v: &Value) -> bool {
    num(v) != 0.0
}

fn rgba(v: &Value) -> [f32; 4] {
    if v.is_null() {
        return [1.0; 4];
    }
    ["r", "g", "b", "a"].map(|k| num(&v[k]))
}

fn xy(v: &Value) -> [f32; 2] {
    [num(&v["x"]), num(&v["y"])]
}

/// The file name of a referenced asset without its extension (`Sprite/square.asset` -> `square`).
/// TMP materials' underlays by material guid (texels: offset x `_GradientScale` x `_ScaleRatioC`, colour)
/// and font assets' `m_PointSize` by guid, read once from the export (`Material/`, `MonoBehaviour/`,
/// `Resources/`).
#[allow(clippy::type_complexity)]
static TMP: std::sync::OnceLock<(HashMap<String, ([f32; 2], [f32; 4])>, HashMap<String, f32>)> =
    std::sync::OnceLock::new();

fn read_tmp(assets: &Path) -> Res<()> {
    let mut mats = HashMap::new();
    let mut fonts = HashMap::new();
    let mut files = Vec::new();
    let mut dirs: Vec<PathBuf> = ["Material", "MonoBehaviour", "Resources"]
        .iter()
        .map(|d| assets.join(d))
        .collect();
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d)? {
            let path = e?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if matches!(
                path.extension().and_then(|x| x.to_str()),
                Some("mat" | "asset")
            ) {
                files.push(path);
            }
        }
    }
    {
        for path in files {
            let ext = if path.extension().and_then(|x| x.to_str()) == Some("mat") {
                "mat"
            } else {
                "asset"
            };
            let text = std::fs::read_to_string(&path)?;
            let Ok(meta) = std::fs::read_to_string(path.with_extension(format!("{ext}.meta")))
            else {
                continue;
            };
            let Some(guid) = meta.lines().find_map(|l| l.strip_prefix("guid: ")) else {
                continue;
            };
            let value = |k: &str| {
                text.lines()
                    .find_map(|l| l.trim().strip_prefix(k))
                    .map(str::trim)
            };
            if ext == "asset" {
                if let Some(pt) = value("m_PointSize:").and_then(|v| v.parse::<f32>().ok()) {
                    fonts.insert(guid.trim().to_owned(), pt);
                }
                continue;
            }
            let f = |k: &str| value(k).and_then(|v| v.parse::<f32>().ok());
            let color = value("_UnderlayColor:").and_then(|v| {
                let c = crate::scene::flow(v).ok()?;
                Some(["r", "g", "b", "a"].map(|k| c.get(k).copied().unwrap_or(0.0) as f32))
            });
            if let (Some(color), Some(x), Some(y)) =
                (color, f("_UnderlayOffsetX:"), f("_UnderlayOffsetY:"))
            {
                // A shader keyword decides whether the underlay draws; an invisible colour or no offset
                // draws nothing either way.
                let on = text.contains("UNDERLAY_ON") && color[3] > 0.0 && (x != 0.0 || y != 0.0);
                if on {
                    let scale =
                        f("_GradientScale:").unwrap_or(5.0) * f("_ScaleRatioC:").unwrap_or(1.0);
                    mats.insert(guid.trim().to_owned(), ([x * scale, y * scale], color));
                }
            }
        }
    }
    let _ = TMP.set((mats, fonts));
    Ok(())
}

/// A text's underlay in canvas units at `size` (TMP: texels scaled by size / point size; +y down here).
fn underlay(material: &Value, font: &Value, size: f32) -> Option<([f32; 2], [f32; 4])> {
    let (mats, fonts) = TMP.get()?;
    let (texels, color) = mats.get(material["guid"].as_str()?)?;
    let pt = fonts.get(font["guid"].as_str()?).copied().unwrap_or(90.0);
    let k = size / pt;
    Some(([texels[0] * k, -texels[1] * k], *color))
}

fn asset_name(v: &Value) -> Option<String> {
    let path = v["path"].as_str()?;
    let file = path.rsplit('/').next()?;
    Some(
        file.rsplit_once('.')
            .map_or(file, |(stem, _)| stem)
            .to_owned(),
    )
}

fn rect(r: Option<&Rect>) -> UiRect {
    let r = r.expect("checked by the caller");
    let [x, y, z, w] = r.rot.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    // Rotation about z only for UI; anything else is reported as its z part.
    let _ = (x, y);
    let scale = r.scale.unwrap_or([1.0; 3]);
    UiRect {
        anchor_min: r.anchor_min.unwrap_or([0.5; 2]),
        anchor_max: r.anchor_max.unwrap_or([0.5; 2]),
        pos: r.pos.unwrap_or([0.0; 2]),
        size: r.size.unwrap_or([0.0; 2]),
        pivot: r.pivot.unwrap_or([0.5; 2]),
        scale: [scale[0], scale[1]],
        rotation: round(2.0 * z.atan2(w).to_degrees()),
    }
}

fn round(v: f32) -> f32 {
    let r = (v * 1e4).round() / 1e4;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn layout(kind: LayoutKind, f: &Value) -> UiLayout {
    let p = &f["m_Padding"];
    let spacing = match kind {
        LayoutKind::Grid => xy(&f["m_Spacing"]),
        _ => [num(&f["m_Spacing"]); 2],
    };
    UiLayout {
        kind,
        spacing,
        padding: ["m_Left", "m_Right", "m_Top", "m_Bottom"].map(|k| num(&p[k])),
        align: num(&f["m_ChildAlignment"]) as u8,
        expand: [
            flag(&f["m_ChildForceExpandWidth"]),
            flag(&f["m_ChildForceExpandHeight"]),
        ],
        control: [
            flag(&f["m_ChildControlWidth"]),
            flag(&f["m_ChildControlHeight"]),
        ],
        cell: (kind == LayoutKind::Grid).then(|| xy(&f["m_CellSize"])),
        constraint: (kind == LayoutKind::Grid && num(&f["m_Constraint"]) != 0.0).then(|| {
            (
                num(&f["m_Constraint"]) as u8,
                num(&f["m_ConstraintCount"]) as u32,
            )
        }),
        reverse: flag(&f["m_ReverseArrangement"]),
    }
}

/// `ButtonBehaviourOnAction`: the entry that tints the button's own image.
fn behaviour(f: &Value) -> UiButton {
    let entries = f["_uiElements"].as_array().cloned().unwrap_or_default();
    let image = entries.iter().find(|e| {
        e["ButtonImage"]["fileID"]
            .as_str()
            .is_some_and(|id| id != "0")
    });
    let first = entries.first();
    UiButton {
        hover: image
            .filter(|e| flag(&e["DoColorTransitionOnHover"]))
            .map(|e| rgba(&e["OnEnterColor"])),
        press_scale: first
            .filter(|e| flag(&e["DoScaleChangeOnPress"]))
            .map(|e| num(&e["OnPressedScale"]["x"])),
        disabled: image
            .filter(|e| flag(&e["ChangeColorWhenNotInteractable"]))
            .map(|e| rgba(&e["NonInteractableColor"])),
    }
}

fn convert(
    nodes: &HashMap<i64, Node>,
    id: i64,
    skip: &[i64],
    sprites: &mut BTreeSet<String>,
) -> Res<UiNode> {
    let n = nodes
        .get(&id)
        .ok_or_else(|| format!("no GameObject #{id}"))?;
    if n.rect.is_none() {
        return Err(format!("#{id} {:?} has no RectTransform", n.name).into());
    }
    let mut out = UiNode {
        name: n.name.clone(),
        id: n.id,
        active: n.active,
        rect: rect(n.rect.as_ref()),
        image: None,
        text: None,
        layout: None,
        fit: None,
        element: None,
        button: None,
        clip: false,
        scroll: None,
        input: false,
        aspect: None,
        sort: None,
        scripts: Vec::new(),
        children: Vec::new(),
    };
    let mut hide_graphic = false;
    for c in &n.components {
        let f = &c.fields;
        // A disabled component does nothing in the original; the images its clips or code enable are kept.
        let kept = c.kind == "UnityEngine.UI.Image" && KEPT_IMAGES.contains(&n.id);
        if f.get("m_Enabled").is_some_and(|e| !flag(e)) && !kept {
            continue;
        }
        match c.kind.as_str() {
            "UnityEngine.UI.Image" => {
                let sprite = f["m_Sprite"]["path"]
                    .as_str()
                    .filter(|p| p.starts_with("Sprite/"))
                    .and_then(|_| asset_name(&f["m_Sprite"]));
                if let Some(s) = &sprite {
                    sprites.insert(s.clone());
                }
                out.image = Some(UiImage {
                    sprite,
                    color: rgba(&f["m_Color"]),
                    kind: match num(&f["m_Type"]) as u8 {
                        1 => ImageKind::Sliced,
                        2 => ImageKind::Tiled,
                        3 => ImageKind::Filled,
                        _ => ImageKind::Simple,
                    },
                    preserve_aspect: flag(&f["m_PreserveAspect"]),
                    pixels_per_unit: match num(&f["m_PixelsPerUnitMultiplier"]) {
                        v if v > 0.0 => v,
                        _ => 1.0,
                    },
                    raw: false,
                });
            }
            "UnityEngine.UI.RawImage" => {
                out.image = Some(UiImage {
                    sprite: None,
                    color: rgba(&f["m_Color"]),
                    kind: ImageKind::Simple,
                    preserve_aspect: false,
                    pixels_per_unit: 1.0,
                    raw: true,
                });
            }
            "TMPro.TextMeshProUGUI" => {
                let key = out.text.as_ref().and_then(|t| t.key.clone());
                out.text = Some(UiText {
                    key,
                    font: asset_name(&f["m_fontAsset"]).unwrap_or_default(),
                    size: num(&f["m_fontSize"]),
                    auto_size: flag(&f["m_enableAutoSizing"])
                        .then(|| [num(&f["m_fontSizeMin"]), num(&f["m_fontSizeMax"])]),
                    color: rgba(&f["m_fontColor"]),
                    align: [
                        num(&f["m_HorizontalAlignment"]) as u16,
                        num(&f["m_VerticalAlignment"]) as u16,
                    ],
                    style: num(&f["m_fontStyle"]) as u16,
                    wrap: flag(&f["m_enableWordWrapping"]) || flag(&f["m_TextWrappingMode"]),
                    shadow: underlay(
                        &f["m_sharedMaterial"],
                        &f["m_fontAsset"],
                        num(&f["m_fontSize"]),
                    ),
                });
            }
            "JustPlay.Localization.LocalizedTextMeshPro" => {
                let ls = &f["_localizedString"];
                let table = ls["m_TableReference"]["m_TableCollectionName"]
                    .as_str()
                    .unwrap_or("")
                    .trim_start_matches("GUID:")
                    .to_owned();
                let key = ls["m_TableEntryReference"]["m_KeyId"]
                    .as_str()
                    .and_then(|k| k.parse::<u64>().ok())
                    .filter(|k| *k != 0 && !table.is_empty())
                    .map(|key| TextKey { table, key });
                if let Some(t) = out.text.as_mut() {
                    t.key = key.or(t.key.take());
                } else if key.is_some() {
                    // The text component comes later in the list; keep the key until it does.
                    out.text = Some(UiText {
                        key,
                        shadow: None,
                        font: String::new(),
                        size: 0.0,
                        auto_size: None,
                        color: [1.0; 4],
                        align: [1, 256],
                        style: 0,
                        wrap: false,
                    });
                }
            }
            "UnityEngine.UI.HorizontalLayoutGroup"
            | "NoSuchStudio.UI.BidirHorizontalLayoutGroup" => {
                out.layout = Some(layout(LayoutKind::Horizontal, f));
            }
            "UnityEngine.UI.VerticalLayoutGroup" => {
                out.layout = Some(layout(LayoutKind::Vertical, f));
            }
            "UnityEngine.UI.GridLayoutGroup" | "FlexibleGridLayout" => {
                out.layout = Some(layout(LayoutKind::Grid, f));
            }
            "UnityEngine.UI.ContentSizeFitter" => {
                out.fit = Some(UiFit(
                    num(&f["m_HorizontalFit"]) as u8,
                    num(&f["m_VerticalFit"]) as u8,
                ));
            }
            "UnityEngine.UI.LayoutElement" => {
                out.element = Some(UiElement {
                    ignore: flag(&f["m_IgnoreLayout"]),
                    min: [num(&f["m_MinWidth"]), num(&f["m_MinHeight"])],
                    preferred: [num(&f["m_PreferredWidth"]), num(&f["m_PreferredHeight"])],
                    flexible: [num(&f["m_FlexibleWidth"]), num(&f["m_FlexibleHeight"])],
                });
            }
            "UnityEngine.UI.Button" | "TintedMultiImageButton" | "UnityEngine.UI.Toggle" => {
                out.button.get_or_insert(UiButton {
                    hover: None,
                    press_scale: None,
                    disabled: None,
                });
            }
            "ButtonBehaviourOnAction" => out.button = Some(behaviour(f)),
            "UnityEngine.UI.Mask" | "UnityEngine.UI.RectMask2D" => {
                out.clip = true;
                // `Mask.m_ShowMaskGraphic` 0: the graphic only masks, Unity does not draw it (Task 18).
                hide_graphic |= c.kind == "UnityEngine.UI.Mask" && !flag(&f["m_ShowMaskGraphic"]);
            }
            "UnityEngine.UI.ScrollRect" => {
                out.scroll = Some([flag(&f["m_Horizontal"]), flag(&f["m_Vertical"])]);
            }
            "TMPro.TMP_InputField" => out.input = true,
            "Canvas" => {
                let root = n.parent == 0;
                if root || flag(&f["m_OverrideSorting"]) {
                    // Render mode 1 (screen space - camera) draws behind the overlay canvases.
                    out.sort = Some(if root && num(&f["m_RenderMode"]) as u8 == 1 {
                        -1
                    } else {
                        num(&f["m_SortingOrder"]) as i32
                    });
                }
            }
            "UnityEngine.UI.AspectRatioFitter" => {
                out.aspect = Some((num(&f["m_AspectMode"]) as u8, num(&f["m_AspectRatio"])));
            }
            other => {
                if !other.starts_with("UnityEngine.")
                    && !other.starts_with("TMPro.")
                    && !other.starts_with('?')
                {
                    let short = other.rsplit('.').next().unwrap_or(other).to_owned();
                    if !out.scripts.contains(&short) {
                        out.scripts.push(short);
                    }
                }
            }
        }
    }
    if hide_graphic {
        out.image = None;
    }
    let keep = KEEP_FIRST
        .iter()
        .find(|k| k.0 == n.name)
        .map(|k| k.1)
        .or_else(|| KEEP_FIRST_ID.iter().find(|k| k.0 == n.id).map(|k| k.1))
        .unwrap_or(usize::MAX);
    for &c in n.children.iter().take(keep) {
        if skip.contains(&c) || nodes.get(&c).is_none_or(|k| k.rect.is_none()) {
            continue;
        }
        out.children.push(convert(nodes, c, skip, sprites)?);
    }
    Ok(out)
}

/// `EXP/Sprite/<name>.asset`: texel size, border and pixels per unit.
fn sprite(exp: &Path, name: &str) -> Res<UiSprite> {
    let path = exp.join(format!("Assets/Sprite/{name}.asset"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut in_rect = false;
    let (mut w, mut h, mut border, mut ppu) = (0.0, 0.0, [0.0; 4], 100.0);
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("m_Rect:") {
            in_rect = true;
        } else if in_rect && t.starts_with("width:") {
            w = t[6..].trim().parse()?;
        } else if in_rect && t.starts_with("height:") {
            h = t[7..].trim().parse()?;
            in_rect = false;
        } else if let Some(b) = t.strip_prefix("m_Border:") {
            let v = flow(b.trim())?;
            border = ["x", "y", "z", "w"].map(|k| v.get(k).copied().unwrap_or(0.0) as f32);
        } else if let Some(p) = t.strip_prefix("m_PixelsToUnits:") {
            ppu = p.trim().parse()?;
        }
    }
    Ok(UiSprite {
        name: name.to_owned(),
        size: [w, h],
        border,
        pixels_per_unit: ppu,
    })
}

/// Sprite GUID -> file name, from the export's sprite metas.
fn sprite_guids(exp: &Path) -> Res<HashMap<String, String>> {
    let mut by_guid = HashMap::new();
    let dir = exp.join("Assets/Sprite");
    for f in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = f?.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(stem) = name.strip_suffix(".asset.meta") {
            let meta = std::fs::read_to_string(&p)?;
            if let Some(g) = meta.lines().find_map(|l| l.strip_prefix("guid: ")) {
                by_guid.insert(g.trim().to_owned(), stem.to_owned());
            }
        }
    }
    Ok(by_guid)
}

/// `AbilityUXData`: `<ID>` and `<Icon>` (a sprite) of every `* UX.asset` under the abilities' data folder.
fn ability_icons(
    exp: &Path,
    sprites: &mut BTreeSet<String>,
) -> Res<std::collections::BTreeMap<String, String>> {
    let by_guid = sprite_guids(exp)?;
    let mut out = std::collections::BTreeMap::new();
    let root = exp.join("Assets/Scripts/Gameplay/AbilitiesSystem/Data");
    let mut dirs = vec![root];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let p = f?.path();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if !p.to_string_lossy().ends_with(" UX.asset") {
                continue;
            }
            let text = std::fs::read_to_string(&p)?;
            let field = |k: &str| {
                text.lines()
                    .find_map(|l| l.trim().strip_prefix(k))
                    .map(str::trim)
            };
            let id = field("<ID>k__BackingField:").filter(|s| !s.is_empty());
            let icon = field("<Icon>k__BackingField:")
                .and_then(|v| v.split("guid: ").nth(1))
                .and_then(|g| by_guid.get(g.split(',').next().unwrap_or(g)));
            if let (Some(id), Some(icon)) = (id, icon) {
                sprites.insert(icon.clone());
                out.insert(id.to_owned(), icon.clone());
            }
        }
    }
    Ok(out)
}

/// `Resources/ModesMenuSettings.asset`: every `ModeUI` (name, card sprite, layout), online list first.
fn modes(exp: &Path, sprites: &mut BTreeSet<String>) -> Res<Vec<UiMode>> {
    let path = exp.join("Assets/Resources/ModesMenuSettings.asset");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Sprite GUID -> file name, from the export's sprite metas.
    let by_guid = sprite_guids(exp)?;
    let mut out: Vec<UiMode> = Vec::new();
    let mut offline = false;
    for line in text.lines() {
        if line.starts_with("  _offlineModeUis:") {
            offline = true;
        } else if let Some(name) = line.strip_prefix("  - ModeName: ") {
            out.push(UiMode {
                mode: name.trim().to_owned(),
                sprite: None,
                layout: 0,
                offline,
            });
        } else if let (Some(img), Some(m)) = (line.strip_prefix("    Image: "), out.last_mut()) {
            let guid = img
                .split("guid: ")
                .nth(1)
                .map(|g| g.trim_end_matches(|c: char| !c.is_ascii_hexdigit()));
            if let Some(name) = guid.and_then(|g| by_guid.get(g.split(',').next().unwrap_or(g))) {
                sprites.insert(name.clone());
                m.sprite = Some(name.clone());
            }
        } else if let (Some(l), Some(m)) = (line.strip_prefix("    LayoutType: "), out.last_mut()) {
            m.layout = l.trim().parse()?;
        }
    }
    Ok(out)
}

/// Images disabled in the scene that the HUD turns on (Task 20): the HUD effects' backgrounds (`StealthHUDEffect`,
/// `Vignette`, `Visor` and its visor; their clips key `m_Enabled`) and the eight damage vignette images
/// (`VignetteManager.ActivateDamageVignette`). The client hides them until then.
const KEPT_IMAGES: &[i64] = &[
    8995, 472, 2389, 762, 6935, 873, 4424, 12093, 4154, 793, 4231, 9322,
];

/// `Resources/GlyphsSettings.asset`: the `ButtonsType` 0 (Default) glyphs by key, and the `_fallbackDictionary`'s
/// names (`Button 1` → `Cross`) with the glyph they fall back to.
fn glyphs(
    exp: &Path,
    sprites: &mut BTreeSet<String>,
) -> Res<std::collections::BTreeMap<String, String>> {
    let path = exp.join("Assets/Resources/GlyphsSettings.asset");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let by_guid = sprite_guids(exp)?;
    let mut out = std::collections::BTreeMap::new();
    let (mut key, mut sprite) = (None, None);
    // `m_keys` then `m_values` of the fallback dictionary.
    let (mut names, mut values, mut list) = (Vec::new(), Vec::new(), 0);
    for line in text.lines() {
        let t = line.trim();
        if let Some(k) = t.strip_prefix("- Key: ") {
            key = Some(k.trim().to_owned());
        } else if let Some(v) = t.strip_prefix("Sprite: ") {
            let guid = v.split("guid: ").nth(1).and_then(|g| g.split(',').next());
            sprite = guid.and_then(|g| by_guid.get(g.trim())).cloned();
        } else if let Some(v) = t.strip_prefix("ButtonsType: ") {
            if let (Some(k), Some(s), "0") = (key.take(), sprite.take(), v.trim()) {
                sprites.insert(s.clone());
                out.insert(k, s);
            }
        } else if t == "m_keys:" {
            list = 1;
        } else if t == "m_values:" {
            list = 2;
        } else if let (Some(v), true) = (t.strip_prefix("- "), list > 0) {
            if list == 1 { &mut names } else { &mut values }.push(v.trim().to_owned());
        }
    }
    if out.is_empty() {
        return Err(format!("{}: no glyphs", path.display()).into());
    }
    for (n, v) in names.into_iter().zip(values) {
        if let Some(s) = out.get(&v).cloned() {
            out.insert(n, s);
        }
    }
    Ok(out)
}

/// The PC HUD's crosshairs: the `CrosshairController`s under `CrosshairContainer` #3758, by name.
fn crosshairs(scene: &HashMap<i64, Node>) -> Vec<UiCrosshair> {
    let mut out: Vec<UiCrosshair> = scene
        .values()
        .filter(|n| n.parent == 3758)
        .filter_map(|n| {
            let f = &n
                .components
                .iter()
                .find(|c| c.kind == "CrosshairController")?
                .fields;
            Some(UiCrosshair {
                node: n.name.clone(),
                slow: num(&f["_slowSpreadPower"]),
                fast: num(&f["_fastSpreadPower"]),
                slow_in: num(&f["_slowSpreadDecreasePower"]),
                fast_in: num(&f["_fastSpreadDecreasePower"]),
                max: num(&f["_maxSpread"]),
                min: num(&f["_minSpread"]),
                fixed: flag(&f["_isStatic"]),
            })
        })
        .collect();
    out.sort_by(|a, b| a.node.cmp(&b.node));
    out
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    read_tmp(&crate::util::export(re).join("Assets"))?;
    let mut scenes: HashMap<&str, HashMap<i64, Node>> = HashMap::new();
    for &(_, scene, _, _) in SCREENS.iter().chain([&("", SCALER.0, 0, &[][..])]) {
        if !scenes.contains_key(scene) {
            scenes.insert(scene, read_scene(re, scene)?);
        }
    }
    let scaler = scenes[SCALER.0]
        .get(&SCALER.1)
        .and_then(|n| {
            n.components
                .iter()
                .find(|c| c.kind == "UnityEngine.UI.CanvasScaler")
        })
        .ok_or("OverlayCanvas has no CanvasScaler")?;
    let mut sprites = BTreeSet::new();
    let mut screens = Vec::new();
    for &(name, scene, id, skip) in SCREENS {
        let root = convert(&scenes[scene], id, skip, &mut sprites)
            .map_err(|e| format!("ui screen {name} ({scene}#{id}): {e}"))?;
        screens.push(UiScreen {
            name: name.to_owned(),
            source: format!("{scene}#{id}"),
            root,
        });
    }
    let exp = export(re);
    let modes = modes(&exp, &mut sprites)?;
    let ability_icons = ability_icons(&exp, &mut sprites)?;
    let glyphs = glyphs(&exp, &mut sprites)?;
    let clips = crate::ui_clips::read_all(&exp, &sprite_guids(&exp)?)?;
    // The sprites the clips swap in (Task 20).
    sprites.extend(
        clips
            .iter()
            .flat_map(|c| &c.sprites)
            .flat_map(|s| s.1.iter().map(|k| k.1.clone())),
    );
    sprites.extend(HUD_SPRITES.iter().map(|s| s.to_string()));
    sprites.extend(MENU_SPRITES.iter().map(|s| s.to_string()));
    // The rank icons `RankBarDisplay` and the trophy road put in at run time (`LocalRanksData`).
    sprites.extend(crate::progression::sprites(re)?);
    let sprites = sprites
        .iter()
        .map(|s| sprite(&exp, s))
        .collect::<Res<Vec<_>>>()?;
    let f = &scaler.fields;
    let file = UiFile {
        reference: xy(&f["m_ReferenceResolution"]),
        match_mode: num(&f["m_ScreenMatchMode"]) as u8,
        match_width_or_height: num(&f["m_MatchWidthOrHeight"]),
        screens,
        sprites,
        modes,
        ability_icons,
        clips,
        crosshairs: crosshairs(&scenes["NormalMap"]),
        glyphs,
    };
    file.validate()?;
    Ok(vec![Output {
        rel: files::UI,
        text: rusty1v1_data::io::to_ron_compact(&file)?,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_names_read_like_the_dump() {
        assert_eq!(num(&Value::String("80.8".into())), 80.8);
        assert_eq!(
            asset_name(&serde_json::json!({"path": "Sprite/button-panel-1.asset"})).as_deref(),
            Some("button-panel-1")
        );
        let r = Rect {
            anchor_min: Some([0.0, 0.0]),
            anchor_max: Some([1.0, 1.0]),
            pos: None,
            size: None,
            pivot: None,
            scale: None,
            // 90 degrees about z.
            rot: Some([
                0.0,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2,
            ]),
        };
        assert_eq!(rect(Some(&r)).rotation, 90.0);
    }

    #[test]
    fn a_mask_that_hides_its_graphic_has_no_image() {
        // A white `Image` under a `Mask`: drawn with `m_ShowMaskGraphic` 1, not with 0 (both clip), and drawn
        // again when that `Mask` is disabled (a disabled component does nothing).
        let node = |show: &str, enabled: &str| {
            let n: Node = serde_json::from_value(serde_json::json!({
                "id": 1, "name": "Mask", "active": true, "parent": 0, "children": [],
                "rect": {},
                "components": [
                    {"type": "UnityEngine.UI.Image", "fields": {"m_Color": {"r": "1", "g": "1", "b": "1", "a": "1"}}},
                    {"type": "UnityEngine.UI.Mask", "fields": {"m_Enabled": enabled, "m_ShowMaskGraphic": show}},
                ],
            }))
            .unwrap();
            let nodes = HashMap::from([(1, n)]);
            convert(&nodes, 1, &[], &mut BTreeSet::new()).unwrap()
        };
        let shown = node("1", "1");
        assert!(shown.image.is_some() && shown.clip);
        let hidden = node("0", "1");
        assert!(hidden.image.is_none() && hidden.clip);
        let off = node("0", "0");
        assert!(off.image.is_some() && !off.clip);
    }
}
