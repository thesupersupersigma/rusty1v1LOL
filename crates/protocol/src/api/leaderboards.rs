//! The leaderboards (Task 17, `docs/port/backend.md` §12): the original's `LeaderboardsManager` boards
//! (`DEC/Justplay/Leaderboards/`, remote config `Leaderboards`, `leaderboards/getLeaderboardsData`) filled from our own
//! database: the top players of each board by name and points, and the asking player's own place. No account ids or
//! login keys: names only, and a flag on the asker's own row.
use serde::{Deserialize, Serialize};

/// How many places a board lists: the scene's pre-built rows (`LeaderboardListDisplay._leaderboardPlacements`, 25
/// pairs `Row1`/`Row2` under `DarkFrame` #101243). The original's `leaderboard_size` was remote config.
pub const TOP: usize = 50;

/// `LeaderboardCategoryType` (`DEC/LeaderboardCategoryType.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    /// A tab of its own (`LeaderboardMainCategoryButton`).
    Main,
    /// One of a parent tab's boards (`LeaderboardSubCategoryButton`, `parent_category`).
    Sub,
}

/// `LeaderboardPlacement` without its `ID`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub name: String,
    pub points: u32,
    /// The asker's own row (`LeaderboardPlacementDisplay`: `_localPlayerPlacementColor`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub me: bool,
}

/// One board: `FirebaseLeaderboardData`'s texts and its placements, plus the asker's place (`UserLeaderboardData`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub id: String,
    /// `leaderboard_name`: the tab's text.
    pub name: String,
    /// `leaderboard_title`, `leaderboard_description`.
    pub title: String,
    pub description: String,
    pub category: Category,
    /// `parent_category` of a `Sub` board: its tab's text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The best first, at most [`TOP`].
    pub top: Vec<Placement>,
    /// The asker's place on the whole board (`None`: not on it, no points yet) and points.
    pub rank: Option<u32>,
    pub points: u32,
}

/// `GET /leaderboards`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaderboards {
    pub boards: Vec<Board>,
}
