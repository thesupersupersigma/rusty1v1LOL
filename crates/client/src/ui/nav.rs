//! The menu's screen switching, as `ScreenSwitchHandler` does it (`DEC/ScreenSwitchHandler.cs:60-150`,
//! `docs/port/ui.md` §2). Pure state: the Bevy side shows and hides what [`Nav::current`] says.

/// The screens of `ScreenName` this port has (`DEC/ScreenName.cs`); the others are hidden (ui.md §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    Lobby,
    Settings,
    Locker,
    ChooseMode,
    EnterName,
    /// `AccountRoadScreen` #128412 (`progression.rs`).
    TrophyRoad,
    /// Signed in only (Task 14, `quests.rs`).
    Quests,
    Profile,
    /// Task 14: `FriendsScreen` and the Party Up screen (`ScreenName.Party`), signed in only.
    Friends,
    PartyUp,
    /// Task 16 (`champions.rs`): `ScreenName.ChampionSelection` (34), `ChampionsOverview` (33),
    /// `ChampionAbilitiesDetails` (35).
    ChampionSelection,
    ChampionOverview,
    ChampionAbilities,
    /// Task 17 (B3): `ScreenName.Leaderboards` (29, `leaderboards.rs`) and `ProgressionEvent` (32, `events.rs`),
    /// signed in only.
    Leaderboards,
    ProgressionEvent,
    /// Task 17 (`battle_pass.rs`): `ScreenName.BattlePass` (10), signed in only.
    BattlePass,
}

impl Screen {
    /// `MenuScreen` flags from `OverlayCanvas._menuScreens` (`RE/ui/MainMenu` #173): navigation bar,
    /// Back, Home, the settings button, the currency bar.
    pub fn flags(self) -> ScreenFlags {
        let (nav, back, home, settings) = match self {
            Screen::Lobby => (false, true, true, true),
            Screen::Settings
            | Screen::Locker
            | Screen::ChooseMode
            | Screen::TrophyRoad
            | Screen::Profile
            | Screen::Friends
            | Screen::PartyUp
            | Screen::ChampionSelection
            | Screen::ChampionOverview
            | Screen::ChampionAbilities => (true, true, true, false),
            Screen::EnterName => (false, true, true, false),
            Screen::Quests
            | Screen::Leaderboards
            | Screen::ProgressionEvent
            | Screen::BattlePass => (true, false, true, false),
        };
        ScreenFlags {
            navigation: nav,
            back: nav && back,
            home: nav && home,
            settings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenFlags {
    pub navigation: bool,
    pub back: bool,
    pub home: bool,
    pub settings: bool,
}

/// `_screenOrder` and `_currScreen`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nav {
    default: Screen,
    order: Vec<Screen>,
    current: Screen,
}

impl Nav {
    /// `InitScreens`: the default screen (`GameProperties.MainScreenName`, the lobby) is current.
    pub fn new(default: Screen) -> Self {
        Self {
            default,
            order: Vec::new(),
            current: default,
        }
    }

    pub fn current(&self) -> Screen {
        self.current
    }

    /// `SwitchScreen`: false (nothing changes) when `to` is already current
    /// (`ValidateCanMoveToScreen`).
    pub fn switch(&mut self, to: Screen) -> bool {
        if to == self.current {
            return false;
        }
        if to == self.default {
            self.order.clear();
        } else if !self.order.contains(&to) {
            self.order.push(to);
        } else if self.order.len() >= 2 && self.order[self.order.len() - 2] == to {
            self.order.pop();
        }
        self.current = to;
        true
    }

    /// `LoadLastScreen` (the Back button): the screen before the current one, else the default.
    pub fn back(&mut self) -> bool {
        let to = if self.order.len() <= 1 {
            self.default
        } else {
            self.order[self.order.len() - 2]
        };
        self.switch(to)
    }

    /// The Home button (`SwitchToMainScreen`).
    pub fn home(&mut self) -> bool {
        self.switch(self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::Screen::*;
    use super::*;

    #[test]
    fn back_walks_the_visited_screens_and_home_clears_them() {
        let mut n = Nav::new(Lobby);
        assert!(!n.switch(Lobby), "already there");
        assert!(n.switch(Locker));
        assert!(n.switch(Settings));
        assert!(n.back());
        assert_eq!(n.current(), Locker);
        assert!(n.back());
        assert_eq!(n.current(), Lobby);
        n.switch(ChooseMode);
        n.switch(Settings);
        assert!(n.home());
        assert_eq!(n.current(), Lobby);
        // The list is empty again: Back from a fresh screen goes home.
        n.switch(Settings);
        n.back();
        assert_eq!(n.current(), Lobby);
    }

    #[test]
    fn going_to_the_previous_screen_by_name_is_a_back() {
        let mut n = Nav::new(Lobby);
        n.switch(ChooseMode);
        n.switch(Settings);
        // Switching to the screen before the current one drops the current one from the list.
        n.switch(ChooseMode);
        n.back();
        assert_eq!(n.current(), Lobby);
        // A screen already in the list but not just before the current one stays where it is.
        n.switch(Locker);
        n.switch(Settings);
        n.switch(ChooseMode);
        n.switch(Locker);
        n.back();
        // The list is still [Locker, Settings, ChooseMode]: Back goes to its second-to-last entry.
        assert_eq!(n.current(), Settings);
    }

    #[test]
    fn the_flags_follow_the_menu_screens_table() {
        assert!(!Lobby.flags().navigation && Lobby.flags().settings);
        assert!(Settings.flags().back && Settings.flags().home && !Settings.flags().settings);
        assert!(!EnterName.flags().navigation && !EnterName.flags().back);
        assert!(Quests.flags().home && !Quests.flags().back);
    }
}
