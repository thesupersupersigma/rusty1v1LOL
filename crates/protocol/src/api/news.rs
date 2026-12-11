//! The lobby's news banners (Task 17, `docs/port/backend.md` §12): the original's `MainMenuSettings.Banners`
//! (`DEC/MainMenuSettings.cs`, `DEC/NewsBannerSettings.cs`), which came from remote config (`FirebaseGeneralConfigData`);
//! here from a file Super edits on the server (`news.json` next to the database), answered by `GET /news`.
use serde::{Deserialize, Serialize};

/// The most banners the lobby shows: the scene's six `BannerView`s (`NewsBannerController._banners`, #14923);
/// `ConfigureScrollItems` takes `Mathf.Min(_banners.Length, Banners.Count)`.
pub const MAX_BANNERS: usize = 6;
/// Text limits of the file (ours: the original's came from its own servers). An id is a key, a title fills a
/// banner, a message the strip under it (`NewsMessage` #39389, 300 px wide).
pub const MAX_ID: usize = 64;
pub const MAX_TITLE: usize = 60;
pub const MAX_MESSAGE: usize = 120;

/// `ScreenName` (`DEC/ScreenName.cs`): the names `NewsBannerSettings.MoveToScreen` may hold.
pub const SCREEN_NAMES: &[&str] = &[
    "Lobby",
    "Profile",
    "Settings",
    "Locker",
    "Shop",
    "ChooseMode",
    "Party",
    "BuyItemPreview",
    "PurchaseSuccess",
    "CoinPurchaseSuccess",
    "BattlePass",
    "RewardClaim",
    "PremiumPurchaseSuccess",
    "GeneralItemPreview",
    "Quests",
    "Loadout",
    "EquipmentEquipSelection",
    "Armory",
    "OpenLootbox",
    "LootboxPurchaseSuccess",
    "GachaSkinsResults",
    "LootboxItemPreview",
    "TrophyRoad",
    "NewsCarousel",
    "Friends",
    "GuardianEmail",
    "ChooseDefaultSkin",
    "PracticeBattle",
    "EnterName",
    "Leaderboards",
    "RewardsReceived",
    "ProductReceived",
    "ProgressionEvent",
    "ChampionOverview",
    "ChampionSelection",
    "ChampionAbilitiesDetails",
    "Album",
    "SetScreen",
];

/// The file and the answer: `MainMenuSettings.ShowBanner` and `Banners`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct News {
    #[serde(default)]
    pub show_banner: bool,
    #[serde(default)]
    pub banners: Vec<Banner>,
}

/// One `NewsBannerSettings`. `Link` and `ImageUrl` are left out (`docs/port/backend.md` §12): no external links or
/// downloaded art; `title` is ours, the text of a banner whose `id` has no sprite in `NewsBannerData.asset`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Banner {
    /// `Id`: one of the asset's (`news.1v1.arena`, ...) draws its sprite and click action; any other is a text banner.
    pub id: String,
    /// `NewsMessage`: the strip under the banner while it shows (none: the strip hides).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// A text banner's title (ours).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// `MoveToScreen`: a `ScreenName` a click opens.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screen: String,
}

impl News {
    /// Super's file checked: `Err` says why it is not used. More than [`MAX_BANNERS`] banners: the first ones, as the
    /// original's lobby did.
    pub fn check(mut self) -> Result<Self, String> {
        self.banners.truncate(MAX_BANNERS);
        for (i, b) in self.banners.iter().enumerate() {
            let n = i + 1;
            let len = |s: &str| s.chars().count();
            if b.id.trim().is_empty() || len(&b.id) > MAX_ID {
                return Err(format!("banner {n}: id must be 1 to {MAX_ID} characters"));
            }
            if len(&b.title) > MAX_TITLE {
                return Err(format!("banner {n}: title over {MAX_TITLE} characters"));
            }
            if len(&b.message) > MAX_MESSAGE {
                return Err(format!("banner {n}: message over {MAX_MESSAGE} characters"));
            }
            if !b.screen.is_empty() && !SCREEN_NAMES.contains(&b.screen.as_str()) {
                return Err(format!("banner {n}: no screen named {:?}", b.screen));
            }
            let control = |s: &str| s.chars().any(|c| c.is_control() && c != '\n');
            if control(&b.id) || control(&b.title) || control(&b.message) {
                return Err(format!("banner {n}: control characters"));
            }
        }
        Ok(self)
    }
}
