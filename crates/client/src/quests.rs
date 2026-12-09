//! The Quests screen (`ChallengesScreen` #101764, `ChallengesScreenManager`; `docs/port/backend.md` §9): daily and
//! seasonal quests from our backend (`/me/quests`), the daily bonus and the streak, claims sent to the server, which
//! alone decides what is complete. Signed in only: offline its lobby button stays hidden, as in Task 10.
use bevy::prelude::*;
use rusty1v1_protocol::api::quests::{Quest, QuestClaim, QuestType, Quests};
use std::f32::consts::TAU;

use crate::account::{Account, Pending};
use crate::menu::{mode_display, set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::ui::nav::Screen;
use crate::ui::{Clicked, Label, Tree, Ui};

/// `ChallengesUISettings.asset` (`Resources/`): `_dailyChallengesColor`, `_seasonalChallengesColor`,
/// `_claimableTextColor`, `_claimableProgressTextColor`.
const DAILY_COLOR: Color = Color::srgb(0.34117648, 0.97647065, 1.0);
const SEASONAL_COLOR: Color = Color::srgb(0.86274517, 0.3882353, 0.98039216);
const CLAIMABLE_COLOR: Color = Color::WHITE;
const CLAIMABLE_PROGRESS_COLOR: Color = Color::srgb(0.7490196, 0.93725497, 0.58431375);
/// The progress ring's track (`Bar` #2752's colour).
const TRACK_COLOR: Color = Color::srgb(0.09019608, 0.11764707, 0.20392159);

const DAILY_ITEMS: [&str; 3] = ["QuestItem", "QuestItem (1)", "QuestItem (2)"];
const ITEMS: &str = "QuestsContent/DailyItems";
const SEASONAL: &str = "QuestsContent/SeasonalItems/Viewport/Content";
/// Pre-built seasonal pairs kept in `ui.ron` (`tools/datagen/src/ui.rs`).
const PAIRS: usize = 4;
const TIMER: &str = "SafeArea/MenuOverlay/BgPanels/Timer";
const LOBBY_BAR: &str = "BottomPanel/BattlePassButton";
const LOBBY_BUTTONS: &str = "BottomPanel/BattlePassButton/Buttons/BattlePassButtonEnabled";

#[derive(Resource, Default)]
pub struct QuestsView {
    quests: Option<Quests>,
    /// When `quests` came (`Time::elapsed_secs_f64`), for the countdown.
    at: f64,
    pending: Option<Pending>,
    seasonal: bool,
    /// Where the menus were at the last fetch: a fetch whenever that changes (back in the lobby after a
    /// match, opening the screen).
    seen: Option<(Phase, Screen)>,
    stale: bool,
    pick_tab: bool,
    dirty: bool,
}

/// `Challenge.GetDisplayText` of the kinds we have, with `GetChallengeConditionText`'s " in <mode>".
pub fn describe(q: &Quest, mode_name: &dyn Fn(&str) -> String) -> String {
    let n = q.points_to_complete;
    let cond = q
        .mode
        .as_deref()
        .map_or(String::new(), |m| format!(" in {}", mode_name(m)));
    match q.kind {
        QuestType::WinGame => format!("Win {n} matches{cond}"),
        QuestType::DefeatEnemies => format!("Eliminate {n} players{cond}"),
        QuestType::PlayMatch => format!("Play {n} matches{cond}"),
        QuestType::FinishDailyChallenges => format!("Complete {n} daily quests{cond}"),
    }
}

/// `TimeSpanExtensions.GetFormattedTimeSpan` (`DEC/Justplay/Utils/Utils.cs:55`).
pub fn time_left(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, s / 3600 % 24, s / 60 % 60);
    let mut out = String::new();
    if d > 0 {
        out += &format!("{d}d ");
    }
    if h > 0 {
        out += &format!("{h}h ");
    }
    if d < 1 {
        out += &if m > 0 {
            format!("{m}m")
        } else {
            format!("{}s", s % 60)
        };
    }
    out
}

/// The seasonal list as `ChallengeDisplayList` shows it: claimed ones hidden (`_displayClaimedChallenges` off),
/// sorted by `SortSeasonalChallenges` (most done first, then the higher id).
pub fn seasonal_order(q: &[Quest]) -> Vec<&Quest> {
    let mut v: Vec<_> = q.iter().filter(|q| !q.claimed).collect();
    let ratio = |q: &Quest| q.points as f32 / q.points_to_complete.max(1) as f32;
    let id = |q: &Quest| q.id.parse::<u32>().unwrap_or(0);
    v.sort_by(|a, b| ratio(b).total_cmp(&ratio(a)).then(id(b).cmp(&id(a))));
    v
}

/// The lobby's quests button (`ChallengesLobbyButton`, `QuestsButton` #60940) sits in the battle pass's bar, whose
/// other buttons wait for the battle pass (Task 16): shown alone, when signed in.
pub fn lobby_button(nodes: &mut Query<&mut Node>, lobby: &Tree, signed_in: bool) {
    set_display(nodes, lobby.get(LOBBY_BAR), signed_in);
    set_display(nodes, lobby.get(LOBBY_BUTTONS), signed_in);
    let disabled = format!("{LOBBY_BAR}/Buttons/BattlePassButtonDisabled");
    set_display(nodes, lobby.get(&disabled), false);
    for b in [
        "BattlePassButtonNoNotifications",
        "BattlePassButtonLockedFTUE",
        "BattlePassButtonWithNotifications",
    ] {
        set_display(nodes, lobby.get(&format!("{LOBBY_BUTTONS}/{b}")), false);
    }
}

fn fetch(
    mut view: ResMut<QuestsView>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
    time: Res<Time>,
) {
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        match answer {
            Ok((200, body)) => match serde_json::from_str::<Quests>(&body) {
                Ok(q) => {
                    if std::mem::take(&mut view.pick_tab) {
                        // `GetDefaultCycleToDisplay`.
                        view.seasonal = q.claimable(false) > 0 && q.claimable(true) == 0;
                    }
                    view.quests = Some(q);
                    view.at = time.elapsed_secs_f64();
                    view.dirty = true;
                }
                Err(e) => warn!("quests: {e}"),
            },
            Ok((status, body)) => warn!("quests: {status} {body}"),
            Err(e) => warn!("quests: {e}"),
        }
    }
    if !account.signed_in() {
        if view.quests.take().is_some() {
            view.dirty = true;
        }
        return;
    }
    let key = (flow.phase, flow.nav.current());
    // The reset came (`ChallengesManager.OnStopwatchTimeout`): new quests.
    let expired = view
        .quests
        .as_ref()
        .is_some_and(|q| remaining(q, view.at, time.elapsed_secs_f64(), view.seasonal) <= 0);
    if view.seen != Some(key) {
        view.pick_tab |= key.1 == Screen::Quests;
        view.seen = Some(key);
        view.stale = true;
    }
    if view.pending.is_none() && flow.phase == Phase::Menu && (view.stale || expired) {
        view.stale = false;
        view.pending = account.request(&profile, "GET", "/me/quests", None);
    }
}

/// Seconds to the next reset of the shown list.
fn remaining(q: &Quests, at: f64, now: f64, seasonal: bool) -> i64 {
    let reset = if seasonal {
        q.seasonal_reset
    } else {
        q.daily_reset
    };
    reset as i64 - q.now as i64 - (now - at) as i64
}

/// The claim a click asks for, if the server's state says it is claimable (`ChallengeScreenItem.OnClaimClicked`).
fn claim_of(q: &Quests, path: &str) -> Option<QuestClaim> {
    let one = |q: &Quest, daily| {
        q.claimable().then(|| QuestClaim {
            daily: if daily { vec![q.id.clone()] } else { vec![] },
            seasonal: if daily { vec![] } else { vec![q.id.clone()] },
            ..Default::default()
        })
    };
    if path.starts_with(&format!("{ITEMS}/DailyBonusItem/")) {
        return q.can_claim_daily_bonus().then(|| QuestClaim {
            daily_bonus: true,
            ..Default::default()
        });
    }
    if path.starts_with(&format!("{ITEMS}/WeeklyBonus/")) {
        return q.can_claim_streak_bonus().then(|| QuestClaim {
            streak_bonus: true,
            ..Default::default()
        });
    }
    for (i, item) in DAILY_ITEMS.iter().enumerate() {
        if path.starts_with(&format!("{ITEMS}/{item}/")) {
            return q.daily.get(i).and_then(|q| one(q, true));
        }
    }
    let shown = seasonal_order(&q.seasonal);
    for pair in 0..PAIRS {
        for (j, item) in ["QuestItemHorizontal/", "QuestItemHorizontal (1)/"]
            .iter()
            .enumerate()
        {
            if path.starts_with(&format!("{SEASONAL}/ButtonPair ({})/{item}", pair + 1)) {
                return shown.get(pair * 2 + j).and_then(|q| one(q, false));
            }
        }
    }
    None
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut view: ResMut<QuestsView>,
    account: Res<Account>,
    profile: Res<Profile>,
) {
    for c in clicked.read() {
        if c.screen != "quests" {
            continue;
        }
        if c.path.contains("TabsBottom/DailyButton") {
            (view.seasonal, view.dirty) = (false, true);
        } else if c.path.contains("TabsBottom/SeasonalButton") {
            (view.seasonal, view.dirty) = (true, true);
        } else if let (None, Some(claim)) = (
            &view.pending,
            view.quests.as_ref().and_then(|q| claim_of(q, &c.path)),
        ) {
            // The original queued claims for 8 s (`FlushClaimedRewardsDelayed`); here each goes at once.
            let body = serde_json::to_string(&claim).ok();
            view.pending = account.request(&profile, "POST", "/me/quests/claim", body);
        }
    }
}

/// One `ChallengeDisplayItem` (`Init`, `DisplayProgress`, `UpdateClaimableState`, `DisplayClaimedState`).
fn item(d: &mut Draw, tree: &Tree, base: &str, q: Option<&Quest>, color: Color, ui: &Ui) {
    let at = |p: &str| tree.get(&format!("{base}/{p}"));
    d.show(tree.get(base), q.is_some());
    let Some(q) = q else { return };
    let text = describe(q, &|m| mode_display(ui, m));
    d.text(at("Details/DescriptionText (TMP)"), &text);
    d.text(at("Completed/DescriptionText (TMP)"), &text);
    d.text(
        at("Details/RewardHolder/XpHolder/Text (TMP)"),
        &q.xp.to_string(),
    );
    // "New" needs the original's seen-content list (`SeenContentManager`): left out.
    d.show(at("Details/NewBadge"), false);
    d.state(tree, base, q.claimed, q.claimable());
    let progress = at("Details/ChallengeProgress/ProgressText (TMP)");
    d.text(progress, &format!("{}/{}", q.points, q.points_to_complete));
    let (bar, text) = if q.claimable() {
        (CLAIMABLE_COLOR, CLAIMABLE_PROGRESS_COLOR)
    } else {
        (color, color)
    };
    d.text_color(progress, text);
    d.tint(at("Details/Indicator"), color);
    let fill = q.points as f32 / q.points_to_complete.max(1) as f32;
    d.ring(
        at("Details/ChallengeProgress/ChallengeProgressBar/Bar/bar-fill"),
        fill,
        bar,
    );
}

/// What drawing needs, bundled.
struct Draw<'w, 's> {
    commands: Commands<'w, 's>,
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    colors: Query<'w, 's, &'static mut TextColor>,
    images: Query<'w, 's, &'static mut ImageNode>,
}

impl Draw<'_, '_> {
    fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }

    fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }

    fn text_color(&mut self, e: Option<Entity>, c: Color) {
        let label = e.and_then(|e| self.labels.get(e).ok()).map(|l| l.0);
        if let Some(mut t) = label.and_then(|l| self.colors.get_mut(l).ok()) {
            t.0 = c;
        }
    }

    fn tint(&mut self, e: Option<Entity>, c: Color) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            i.color = c;
        }
    }

    /// Claimed: the completed card instead of the details (`DisplayClaimedState`; the items' animator, inferred).
    /// Claimable (`UpdateClaimableState`): the claimable background and its effect, no side indicator; "claim now"
    /// stays off (`ChallengeDisplayItem.UpdateClaimableState` turns it off again).
    fn state(&mut self, tree: &Tree, base: &str, claimed: bool, claimable: bool) {
        let at = |p: &str| tree.get(&format!("{base}/{p}"));
        self.show(at("Details"), !claimed);
        self.show(at("Completed"), claimed);
        self.show(at("Details/ClaimableBackground"), claimable);
        self.show(at("Details/ClaimText (TMP)"), false);
        self.show(at("Details/Indicator"), !claimable);
    }

    /// The radial `bar-fill` (`Image.Type.Filled`, radial 360 from the top, clockwise) under its ring-shaped mask
    /// (`SoftMask` with `circle-mask-inverted`): a conic gradient on a round node in place of the sprite, its middle
    /// covered in the track's colour (`Bar`) to make it a ring (inner radius inferred).
    fn ring(&mut self, e: Option<Entity>, fill: f32, c: Color) {
        let Some(e) = e else { return };
        let a = fill.clamp(0.0, 1.0) * TAU;
        self.tint(Some(e), Color::NONE);
        if let Ok(mut n) = self.nodes.get_mut(e) {
            n.border_radius = BorderRadius::MAX;
        }
        let arc = ConicGradient::new(
            UiPosition::CENTER,
            vec![
                AngularColorStop::new(c, 0.0),
                AngularColorStop::new(c, a),
                AngularColorStop::new(Color::NONE, a),
            ],
        );
        let middle = RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::ClosestSide,
            vec![
                ColorStop::new(TRACK_COLOR, Val::Percent(72.0)),
                ColorStop::new(Color::NONE, Val::Percent(72.0)),
            ],
        );
        self.commands
            .entity(e)
            .insert(BackgroundGradient(vec![arc.into(), middle.into()]));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    commands: Commands,
    mut view: ResMut<QuestsView>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    nodes: Query<&'static mut Node>,
    texts: Query<&'static mut Text>,
    labels: Query<&'static Label>,
    colors: Query<&'static mut TextColor>,
    images: Query<&'static mut ImageNode>,
    ui: Res<Ui>,
    time: Res<Time>,
) {
    let mut d = Draw {
        commands,
        nodes,
        texts,
        labels,
        colors,
        images,
    };
    let tree = |name: &str| screens.get(name).and_then(|e| trees.get(e).ok());
    let (Some(lobby), Some(tree)) = (tree("lobby"), tree("quests")) else {
        return;
    };
    let view = &mut *view;
    if let (Some(q), Screen::Quests) = (&view.quests, flow.nav.current()) {
        let left = remaining(q, view.at, time.elapsed_secs_f64(), view.seasonal);
        d.text(tree.get(&format!("{TIMER}/Timer")), &time_left(left));
    }
    if !std::mem::take(&mut view.dirty) {
        return;
    }
    // The backgrounds' `AspectRatioFitter` (envelope parent) is not converted: they cover the screen instead.
    for e in [
        screens
            .get("quests_background")
            .and_then(|b| trees.get(b).ok())
            .and_then(|t| t.get("MenuBackground")),
        tree.get("Background"),
    ] {
        if let Some(mut n) = e.and_then(|e| d.nodes.get_mut(e).ok()) {
            (n.left, n.top, n.width, n.height) = (
                Val::ZERO,
                Val::ZERO,
                Val::Percent(100.0),
                Val::Percent(100.0),
            );
        }
    }
    // The lobby button's badge (`ChallengesLobbyButton.CheckForClaimableChallenges`).
    let n = view
        .quests
        .as_ref()
        .map_or(0, |q| q.claimable(true) + q.claimable(false));
    let badge = format!("{LOBBY_BUTTONS}/QuestsButton/Content/Notifications");
    d.show(lobby.get(&format!("{badge}/Notification")), n > 0);
    d.text(
        lobby.get(&format!("{badge}/Notification/Amount")),
        &n.to_string(),
    );
    d.show(
        lobby.get(&format!("{badge}/Notification/NewNotification! (TMP)")),
        false,
    );
    d.show(lobby.get(&format!("{badge}/NewBadge")), false);
    let Some(q) = &view.quests else { return };
    // `DisplayChallenges` and `UpdateBottomPanel`.
    let seasonal = view.seasonal;
    let at = |p: &str| tree.get(p);
    d.show(at(ITEMS), !seasonal);
    d.show(at("QuestsContent/SeasonalItems"), seasonal);
    d.show(at(&format!("{TIMER}/DailyTimerText (TMP)")), !seasonal);
    d.show(at(&format!("{TIMER}/SeasonalTimerText (TMP)")), seasonal);
    for (tab, on, count) in [
        ("DailyButton", !seasonal, q.claimable(true)),
        ("SeasonalButton", seasonal, q.claimable(false)),
    ] {
        let tab = format!("QuestsContent/TabsBottom/{tab}");
        d.show(at(&format!("{tab}/Active")), on);
        d.show(at(&format!("{tab}/Notification")), count > 0);
        d.text(
            at(&format!("{tab}/Notification/Amount")),
            &count.to_string(),
        );
    }
    for (i, base) in DAILY_ITEMS.iter().enumerate() {
        let base = format!("{ITEMS}/{base}");
        item(&mut d, tree, &base, q.daily.get(i), DAILY_COLOR, &ui);
    }
    let shown = seasonal_order(&q.seasonal);
    let n = shown.len();
    d.show(at("QuestsContent/CompletedText (TMP)"), seasonal && n == 0);
    for pair in 0..PAIRS {
        let base = format!("{SEASONAL}/ButtonPair ({})", pair + 1);
        // `ChallengeDisplayList.Init` turns on the pair after each item's (one too far: 1:1).
        d.show(at(&base), n > 0 && pair <= n / 2);
        for (j, it) in ["QuestItemHorizontal", "QuestItemHorizontal (1)"]
            .iter()
            .enumerate()
        {
            let slot = shown.get(pair * 2 + j).copied();
            item(
                &mut d,
                tree,
                &format!("{base}/{it}"),
                slot,
                SEASONAL_COLOR,
                &ui,
            );
        }
    }
    // `DailyBonusDisplayItem`: progress is the dailies claimed (`PaintIsOnToggle`: white when on).
    let bonus = format!("{ITEMS}/DailyBonusItem");
    let b = |p: &str| tree.get(&format!("{bonus}/{p}"));
    let claimable = q.can_claim_daily_bonus();
    d.state(tree, &bonus, q.daily_bonus_claimed, claimable);
    d.show(b("Details/DescriptionText (TMP)"), !claimable);
    d.show(b("Details/RewardHolder/Reward"), false);
    d.text(
        b("Details/RewardHolder/XpHolder/Text (TMP)"),
        &q.daily_bonus_xp.to_string(),
    );
    let title = b("Details/ChallengeProgress/TitleText (TMP)");
    d.text_color(
        title,
        if claimable {
            CLAIMABLE_PROGRESS_COLOR
        } else {
            DAILY_COLOR
        },
    );
    let done = q.daily.iter().filter(|q| q.claimed).count();
    for i in 0..3 {
        let alpha = if i < done { 1.0 } else { 0.3529412 };
        let toggle = b(&format!("Details/ToggleHolder/{}", i + 1));
        d.tint(toggle, Color::WHITE.with_alpha(alpha));
    }
    // `ChallengesStreakBonusDisplay`: one checkmark per day of the streak.
    let streak = format!("{ITEMS}/WeeklyBonus");
    let s = |p: &str| tree.get(&format!("{streak}/{p}"));
    let claimed = q.streak_bonus_claimed;
    d.show(s("Details"), !claimed);
    d.show(s("Completed"), claimed);
    d.show(s("Details/ClaimableBackground"), q.can_claim_streak_bonus());
    for i in 0..7 {
        let mark = if i == 0 {
            "WeeklyCheckmark".to_owned()
        } else {
            format!("WeeklyCheckmark ({i})")
        };
        let on = (i as u32) < q.streak_days;
        for card in ["Details", "Completed"] {
            d.show(s(&format!("{card}/StreakLayout/{mark}")), on);
        }
        let got = (i as u32) < q.streak;
        d.show(s(&format!("Details/StreakLayout/{mark}/Default")), !got);
        d.show(s(&format!("Details/StreakLayout/{mark}/Claimed")), got);
    }
}

pub struct QuestsPlugin;

impl Plugin for QuestsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(QuestsView {
            dirty: true,
            ..default()
        })
        .add_systems(
            Update,
            (fetch, clicks, draw)
                .chain()
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(id: &str, points: u32, target: u32, claimed: bool) -> Quest {
        Quest {
            id: id.into(),
            kind: QuestType::WinGame,
            mode: None,
            points_to_complete: target,
            points,
            claimed,
            xp: 100,
        }
    }

    #[test]
    fn texts_like_the_original() {
        let mut q = quest("1", 0, 3, false);
        assert_eq!(describe(&q, &|m| m.into()), "Win 3 matches");
        q.kind = QuestType::DefeatEnemies;
        q.mode = Some("BoxFight_1v1".into());
        assert_eq!(
            describe(&q, &|_| "Box Fight".into()),
            "Eliminate 3 players in Box Fight"
        );
        assert_eq!(time_left(2 * 86_400 + 5 * 3600 + 7), "2d 5h ");
        assert_eq!(time_left(3600 + 120), "1h 2m");
        assert_eq!(time_left(42), "42s");
        assert_eq!(time_left(-5), "0s");
    }

    #[test]
    fn seasonal_list_hides_claimed_and_puts_the_most_done_first() {
        let list = [
            quest("101", 1, 10, false),
            quest("102", 5, 10, false),
            quest("103", 10, 10, true),
            quest("104", 1, 10, false),
        ];
        let ids: Vec<_> = seasonal_order(&list)
            .iter()
            .map(|q| q.id.as_str())
            .collect();
        assert_eq!(ids, ["102", "104", "101"]);
    }

    #[test]
    fn clicks_claim_only_what_the_server_says_is_done() {
        let q = Quests {
            daily: vec![
                quest("1", 3, 3, false),
                quest("2", 0, 1, false),
                quest("3", 5, 5, true),
            ],
            seasonal: vec![quest("101", 10, 10, false), quest("102", 0, 5, false)],
            streak_days: 5,
            ..Default::default()
        };
        let click = |p: &str| claim_of(&q, &format!("{p}/Details"));
        assert_eq!(click(&format!("{ITEMS}/QuestItem")).unwrap().daily, ["1"]);
        assert_eq!(click(&format!("{ITEMS}/QuestItem (1)")), None);
        assert_eq!(click(&format!("{ITEMS}/QuestItem (2)")), None, "claimed");
        let s = click(&format!("{SEASONAL}/ButtonPair (1)/QuestItemHorizontal")).unwrap();
        assert_eq!(s.seasonal, ["101"]);
        assert_eq!(
            click(&format!(
                "{SEASONAL}/ButtonPair (1)/QuestItemHorizontal (1)"
            )),
            None
        );
        assert_eq!(click(&format!("{ITEMS}/DailyBonusItem")), None);
        assert_eq!(click(&format!("{ITEMS}/WeeklyBonus")), None);
    }
}
