//! Loot boxes on the client (Task 18, `docs/port/backend.md` §10.1, `docs/port/ui.md` §18): the lobby's three box
//! slots (`MenuLootBoxes` #58132, `LootBoxMenuItem`), the box popup (`InventoryLootboxPopup`, `MenuLootboxesPopup`
//! #111758: start the unlock, open a ready box), the opening (`OpenLootBoxScreen` #34953 with its animations and
//! stages) and the solo result screens' box panel (`ResultScreenLootBoxDisplay`). The server decides everything
//! (`/me/boxes`): what a box holds, when it is ready; a click only names a slot. Signed in only, as the original's
//! (`MenuLootBoxes.Start`: `IsLoggedIn`); offline the slots stay hidden.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rusty1v1_protocol::api::boxes::{BoxState, BoxView, Boxes, Opened, SlotRequest, SLOTS};
use rusty1v1_protocol::api::progression::{main_rank, table};
use rusty1v1_protocol::api::wallet::{Reward, RewardType};

use crate::account::{Account, Pending};
use crate::boot::Game;
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::profile::Profile;
use crate::social::Social;
use crate::ui::clip::ClipPlayer;
use crate::ui::{srgba, Clicked, Label, Tree, Ui};
use crate::wallet::Purse;

const SLOT_HOLDER: &str = "RightSidePanel/MenuLootBoxes";
/// `MenuLootBoxes._lootBoxMenuItems`.
const ITEMS: [&str; SLOTS] = [
    "LootBoxMenuItem",
    "LootBoxMenuItem (1)",
    "LootBoxMenuItem (2)",
];
/// The box's `DisplayName` came from the products (remote): the opening screen's scene text stands in **(inferred)**.
pub const BOX_NAME: &str = "Mega LOL Box";
/// `LootBoxMenuItem` colours (`_beforeCountdownBackgroundColor`, `_countDownAndQueuedBackgroundColor`,
/// `_readyToOpenBackgroundColor`, `MainMenu` #119330).
const BEFORE_COUNTDOWN: [f32; 4] = [0.0, 0.299_030_36, 0.886_792_4, 1.0];
const COUNTDOWN: [f32; 4] = [0.698_039_23, 0.0, 0.992_156_86, 1.0];
const READY: [f32; 4] = [1.0, 0.772_549_03, 0.0, 1.0];
/// `OpenLootBoxScreen` (#34953): `_minTimeBetweenStages`, `_delayBetweenItemAppearances`, `_allProductsDisplayHeaderText`.
const MIN_TIME_BETWEEN_STAGES: f64 = 0.4;
const DELAY_BETWEEN_ITEMS: f32 = 0.1;
const ALL_HEADER: &str = "You got";
/// `ResultScreenLootBoxDisplay` (`NormalMap` #2503): `_boxSlotsFullString`, `_noRewardString`.
const SLOTS_FULL: &str = "<size=60>All Box Slots Full!</size>\nOpen Boxes to Free Slots";
const NO_REWARD: &str = "<size=60>No box reward!</size>\nTry again for a LOL Box";

/// What the last request was for.
#[derive(Default, Clone, Copy, PartialEq)]
enum Req {
    #[default]
    Get,
    Unlock,
    Open,
}

#[derive(Resource, Default)]
pub struct BoxesView {
    /// As the server last said (`None`: offline, signed out or not fetched yet).
    pub me: Option<Boxes>,
    /// When `me` came (`Time::elapsed_secs_f64`), for the timers.
    at: f64,
    pending: Option<Pending>,
    req: Req,
    /// Where the menus were at the last fetch: a fetch whenever that changes (back to the lobby, out of a match).
    seen: Option<(Phase, crate::ui::nav::Screen)>,
    /// The popup: its slot and its tree's root holder.
    popup: Option<(usize, Entity)>,
    /// `UserInventory.PreviousLootBoxes`: the slots when the match started.
    pub before_match: Option<Boxes>,
    /// Asked again once the match ended (the game server wrote the box): for the result screen.
    after_match_asked: bool,
    opening: Option<Opening>,
}

impl BoxesView {
    /// The server's clock now (Unix seconds).
    fn now(&self, elapsed: f64) -> u64 {
        self.me
            .as_ref()
            .map_or(0, |b| b.now + (elapsed - self.at).max(0.0) as u64)
    }

    fn send(&mut self, account: &Account, profile: &Profile, req: Req, path: &str, slot: usize) {
        if self.pending.is_some() {
            return;
        }
        let body = serde_json::to_string(&SlotRequest { slot }).expect("serializes");
        self.pending = account.request(profile, "POST", path, Some(body));
        self.req = req;
    }
}

/// One step of `OpenLootBoxScreen` (`OpeningStages` and the stage list `InitOpeningLootBoxStages` builds).
#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Currency(Reward, usize),
    Blueprints(Reward, usize),
    All,
    Exit,
}

struct Opening {
    rewards: Vec<Reward>,
    level: u32,
    /// The holder of the screen's tree (despawned at the end) and the tree.
    holder: Entity,
    tree: Entity,
    started: bool,
    stages: Vec<Stage>,
    /// Stages done (0 while the box opens: `OpeningStages.OpenAnimation`).
    stage: usize,
    stage_start: f64,
    animation_finished: bool,
    /// The sequence player whose event ends the opening animation.
    sequence: Option<Entity>,
}

/// `InitOpeningLootBoxStages`: every currency reward, then every blueprint reward, each with the items still to
/// come after it (`currentItemsRemaining`, from `count - 1`), then all of them, then the exit. The products and
/// collectibles of the original's boxes are not in ours.
fn stages(rewards: &[Reward]) -> Vec<Stage> {
    let mut left = rewards.len().saturating_sub(1);
    let mut out = Vec::new();
    for r in rewards.iter().filter(|r| r.kind == RewardType::LOLCoins) {
        out.push(Stage::Currency(r.clone(), left));
        left = left.saturating_sub(1);
    }
    for r in rewards.iter().filter(|r| r.kind == RewardType::Blueprints) {
        out.push(Stage::Blueprints(r.clone(), left));
        left = left.saturating_sub(1);
    }
    out.extend([Stage::All, Stage::Exit]);
    out
}

/// `TimeUtils.GetChangingLengthTimeFormat` (`"d'd 'h'h'"`, `"h'h 'm'm'"`, `"m'm 's's'"`, `"s's'"`).
pub fn changing_length(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// `TimeUtils.GetMenuLootboxMaxTimeFormat` (`"h'h'"` on the hour, `"m'm'"` under an hour, else `"h'h 'm'm'"`).
pub fn max_time(secs: u64) -> String {
    let (h, m) = (secs / 3600, secs / 60 % 60);
    if m == 0 {
        format!("{h}h")
    } else if h == 0 {
        format!("{m}m")
    } else {
        format!("{h}h {m}m")
    }
}

/// The smallest and largest of a reward table (`LootboxOutcomeChances` ranges): what a box may hold.
fn range(v: [u32; 3]) -> (u32, u32) {
    (
        v.into_iter().min().unwrap_or(0),
        v.into_iter().max().unwrap_or(0),
    )
}

/// A rank's name and icon by its index on the road (`RankDataFactory.GetLevelsRankData()[level]`: `LocalizedName`,
/// `Icon`), as the trophy road names them.
pub fn rank(level: u32) -> (String, String) {
    let t = table();
    let i = (level as usize).min(t.tiers.len().saturating_sub(1));
    let tier = &t.tiers[i];
    let icon = t
        .division(&tier.division)
        .map_or("rank01L01".to_owned(), |d| d.sprite.clone());
    (format!("{} {}", tier.division, main_rank(t, i)), icon)
}

/// The nodes these screens change.
#[derive(SystemParam)]
pub struct Look<'w, 's> {
    pub nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    images: Query<'w, 's, &'static mut ImageNode>,
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
    server: Res<'w, AssetServer>,
}

impl Look<'_, '_> {
    pub fn show(&mut self, e: Option<Entity>, on: bool) {
        set_display(&mut self.nodes, e, on);
    }
    pub fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, &crate::ui::text::plain(s));
    }
    pub fn tint(&mut self, e: Option<Entity>, c: [f32; 4]) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            let c = srgba(c);
            if i.color != c {
                i.color = c;
            }
        }
    }
    /// No graphic drawn: a `Mask` whose `m_ShowMaskGraphic` is 0, which the converter draws.
    pub fn clear(&mut self, e: Option<Entity>) {
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.color != Color::NONE {
                i.color = Color::NONE;
            }
        }
        if let Some(mut b) = e.and_then(|e| self.backgrounds.get_mut(e).ok()) {
            if b.0 != Color::NONE {
                b.0 = Color::NONE;
            }
        }
    }
    pub fn sprite(&mut self, e: Option<Entity>, name: &str) {
        let h = self.server.load(format!("ui/sprites/{name}.png"));
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.image != h {
                i.image = h;
            }
        }
    }
    /// A sprite on an image the scene left without one (drawn as a plain colour): an `ImageNode` put in.
    pub fn put(&mut self, commands: &mut Commands, e: Option<Entity>, name: &str) {
        let Some(e) = e else { return };
        if self.images.get(e).is_err() {
            commands.entity(e).insert((
                ImageNode::new(self.server.load(format!("ui/sprites/{name}.png"))),
                BackgroundColor(Color::NONE),
            ));
        }
    }
    pub fn image(&mut self, e: Option<Entity>, path: String) {
        let h = self.server.load(path);
        if let Some(mut i) = e.and_then(|e| self.images.get_mut(e).ok()) {
            if i.image != h {
                i.image = h;
            }
        }
    }
    /// A horizontal slider's fill (`Slider.value`): stretched over `v` of its parent from the left.
    pub fn fill(&mut self, e: Option<Entity>, v: f32) {
        if let Some(mut n) = e.and_then(|e| self.nodes.get_mut(e).ok()) {
            (n.left, n.right) = (Val::ZERO, Val::Percent((1.0 - v.clamp(0.0, 1.0)) * 100.0));
            (n.top, n.bottom) = (Val::ZERO, Val::ZERO);
            (n.width, n.height) = (Val::Auto, Val::Auto);
        }
    }
}

/// A full-screen holder for a tree of its own over the menus.
fn holder(commands: &mut Commands, z: i32) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(z),
        ))
        .id()
}

#[allow(clippy::too_many_arguments)]
fn fetch(
    mut commands: Commands,
    mut view: ResMut<BoxesView>,
    mut purse: ResMut<Purse>,
    mut social: ResMut<Social>,
    account: Res<Account>,
    profile: Res<Profile>,
    flow: Res<Flow>,
    time: Res<Time>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(answer) = view.pending.as_ref().and_then(Pending::take) {
        view.pending = None;
        match (view.req, answer) {
            (Req::Open, Ok((200, body))) => match serde_json::from_str::<Opened>(&body) {
                Ok(o) => {
                    purse.refresh();
                    view.me = Some(o.boxes);
                    view.at = now;
                    if let Some(ui) = ui.as_deref() {
                        let h = holder(&mut commands, 40);
                        if let Some(tree) = ui.spawn(&mut commands, &server, "open_box", h, true) {
                            view.opening = Some(Opening {
                                stages: stages(&o.rewards),
                                rewards: o.rewards,
                                level: o.level,
                                holder: h,
                                tree,
                                started: false,
                                stage: 0,
                                stage_start: now,
                                animation_finished: false,
                                sequence: None,
                            });
                        }
                    }
                }
                Err(e) => warn!("boxes: {e}"),
            },
            (_, Ok((200, body))) => match serde_json::from_str::<Boxes>(&body) {
                Ok(b) => {
                    view.me = Some(b);
                    view.at = now;
                }
                Err(e) => warn!("boxes: {e}"),
            },
            (Req::Get, other) => warn!("boxes: {other:?}"),
            (_, Ok((_, body))) => social.toast(
                serde_json::from_str::<rusty1v1_protocol::api::ApiError>(&body)
                    .map_or(body, |e| e.error),
            ),
            (_, Err(e)) => social.toast(e),
        }
    }
    if !account.signed_in() {
        (view.me, view.seen, view.before_match) = (None, None, None);
        return;
    }
    // `UserInventory.PreviousLootBoxes`: kept as the match starts, compared with the slots after it.
    let key = (flow.phase, flow.nav.current());
    if flow.phase == Phase::Match && view.seen.map(|s| s.0) != Some(Phase::Match) {
        view.before_match = view.me.clone();
        view.after_match_asked = false;
    }
    // A box became ready (`LootBoxMenuItem.OnTimerFinished`): ask again.
    let due = view.me.as_ref().is_some_and(|b| {
        let t = view.now(now);
        b.slots
            .iter()
            .flatten()
            .any(|s| s.ready_at.is_some_and(|r| r <= t) && s.state == BoxState::Unlocking)
    });
    if (view.seen != Some(key) || due) && view.pending.is_none() && flow.phase == Phase::Menu {
        view.req = Req::Get;
        view.pending = account.request(&profile, "GET", "/me/boxes", None);
        view.seen = Some(key);
    } else if flow.phase != Phase::Menu {
        view.seen = Some(key);
    }
}

/// Asks for the slots once the match has ended (`ResultScreenLootBoxDisplay.Display` waits for
/// `EarnEndOfMatchRewardsIsFinished`): a second after the end, when the game server has written the box.
fn after_match(
    mut view: ResMut<BoxesView>,
    sim: Option<Res<crate::sim::Sim>>,
    account: Res<Account>,
    profile: Res<Profile>,
    mut ended_at: Local<Option<f64>>,
    time: Res<Time>,
) {
    let ended = sim.as_ref().is_some_and(|s| {
        s.world()
            .game
            .as_ref()
            .is_some_and(|g| g.phase == rusty1v1_sim::game::Phase::Ended)
    });
    if !ended {
        *ended_at = None;
        return;
    }
    let t = *ended_at.get_or_insert(time.elapsed_secs_f64());
    if !view.after_match_asked && time.elapsed_secs_f64() - t >= 1.0 && view.pending.is_none() {
        view.after_match_asked = true;
        view.req = Req::Get;
        view.pending = account.request(&profile, "GET", "/me/boxes", None);
    }
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    mut commands: Commands,
    mut clicked: MessageReader<Clicked>,
    mut view: ResMut<BoxesView>,
    account: Res<Account>,
    profile: Res<Profile>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs_f64();
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            // `LootBoxMenuItem.OnLootBoxClicked` → `MenuLootBoxes.OnLootBoxClickedAsync`: a box not started or counting
            // down shows the popup; a ready one opens.
            ("lobby", "AvailableLootboxSlot") => {
                let Some(slot) = ITEMS
                    .iter()
                    .position(|i| c.path.ends_with(&format!("{i}/AvailableLootboxSlot")))
                else {
                    continue;
                };
                let state = view
                    .me
                    .as_ref()
                    .and_then(|b| b.slots.get(slot)?.as_ref().map(|s| s.state));
                match state {
                    Some(BoxState::Ready) => {
                        view.send(&account, &profile, Req::Open, "/me/boxes/open", slot)
                    }
                    Some(_) if view.popup.is_none() => {
                        if let Some(ui) = ui.as_deref() {
                            let h = holder(&mut commands, 30);
                            if let Some(t) = ui.spawn(&mut commands, &server, "box_popup", h, true)
                            {
                                // Its Animator (`LargePopupScreen.overrideController`: `PopUp2` → `PopUpLarge`)
                                // plays once when the popup is switched on: `Popup` 0.9 → 1.025 → 1.
                                let pop = ClipPlayer::new(t, "box_popup", "", &["PopUpLarge"]);
                                commands.spawn(pop);
                            }
                            view.popup = Some((slot, h));
                        }
                    }
                    _ => {}
                }
            }
            ("box_popup", "CloseButton" | "Background") => close_popup(&mut commands, &mut view),
            ("box_popup", "StartUnlockButton") => {
                if let Some((slot, _)) = view.popup {
                    view.send(&account, &profile, Req::Unlock, "/me/boxes/unlock", slot);
                    // `StartUnlockAsync` closes the window once the unlock started.
                    close_popup(&mut commands, &mut view);
                }
            }
            ("box_popup", "OpenLootbox") => {
                if let Some((slot, _)) = view.popup {
                    view.send(&account, &profile, Req::Open, "/me/boxes/open", slot);
                    close_popup(&mut commands, &mut view);
                }
            }
            // `OpenLootBoxScreen.OnScreenPressed`: the next stage once the box has opened and the stage has shown
            // for `_minTimeBetweenStages`.
            ("open_box", _) => {
                if let Some(o) = view.opening.as_mut() {
                    if o.animation_finished && now - o.stage_start > MIN_TIME_BETWEEN_STAGES {
                        o.stage += 1;
                        o.stage_start = now;
                    }
                }
            }
            _ => {}
        }
    }
}

fn close_popup(commands: &mut Commands, view: &mut BoxesView) {
    if let Some((_, h)) = view.popup.take() {
        commands.entity(h).despawn();
    }
}

/// `MenuLootBoxes.InitLootBoxes` → `LootBoxMenuItem.InitLootBox` / `InitLootboxState`, every frame for the timers.
/// Runs after the menu, which hides the slots whenever it redraws.
fn lobby(
    view: Res<BoxesView>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    time: Res<Time>,
    mut look: Look,
) {
    let Some(lobby) = screens.get("lobby").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let Some(me) = view.me.as_ref() else {
        look.show(lobby.get(SLOT_HOLDER), false);
        return;
    };
    look.show(lobby.get(SLOT_HOLDER), true);
    let now = view.now(time.elapsed_secs_f64());
    let unlocking = me.unlocking();
    for (i, item) in ITEMS.iter().enumerate() {
        place_item(
            &mut look.nodes,
            lobby.get(&format!("{SLOT_HOLDER}/{item}")),
            i,
        );
        let at = |p: &str| lobby.get(&format!("{SLOT_HOLDER}/{item}/{p}"));
        let slot = &at("AvailableLootboxSlot");
        // The LOL+ queue hints (subscription) and the ad badges stay off.
        for p in [
            "QueueLootboxHint/NonSubscriberHint",
            "QueueLootboxHint/SubscriberHint",
            "AvailableLootboxSlot/SpeedUp",
            "AvailableLootboxSlot/OpenNow",
        ] {
            look.show(at(p), false);
        }
        let b = me.slots.get(i).and_then(Option::as_ref);
        look.show(at("EmptyLootbox"), b.is_none());
        look.show(*slot, b.is_some());
        let Some(b) = b else { continue };
        let ui = |p: &str| at(&format!("AvailableLootboxSlot/{p}"));
        look.show(ui("LootBoxBeforeCountdown"), b.state == BoxState::Locked);
        look.show(ui("LootboxCountdown"), b.state == BoxState::Unlocking);
        look.show(ui("LootboxReady"), b.state == BoxState::Ready);
        look.show(
            ui("LootBoxBeforeCountdown/LootboxFullTime/BottomText/LolPlusIcon"),
            false,
        );
        let color = match b.state {
            BoxState::Locked => BEFORE_COUNTDOWN,
            BoxState::Unlocking => COUNTDOWN,
            BoxState::Ready => READY,
        };
        look.tint(ui("Background"), color);
        let full = me.unlock_secs;
        look.text(
            ui("LootBoxBeforeCountdown/LootboxFullTime/TimerBackground/LootboxMaxTime"),
            &max_time(full),
        );
        // `_lootboxBeforeCountdownText` "Start"; while another box counts down the original offers its LOL+ queue
        // ("Queue"): without subscriptions the slot says `_lockedLootboxText` **(inferred)**.
        let label = if unlocking { "Locked" } else { "Start" };
        look.text(
            ui("LootBoxBeforeCountdown/LootboxFullTime/BottomText/BoxBottomText"),
            label,
        );
        if let Some(r) = b.ready_at {
            look.text(
                ui("LootboxCountdown/LootboxUnlockTimer/LootboxTimer"),
                &changing_length(r.saturating_sub(now)),
            );
        }
        // The gems price under the timer (`_gemsToOpenNowText`) is left out: nothing is bought.
        look.show(ui("LootboxCountdown/BottomText"), false);
    }
}

/// Where `MenuLootBoxes`' group puts slot `i` (`HorizontalLayoutGroup`: width 557, spacing -43, control and expand
/// width, `m_ChildScaleWidth`; the items scaled 0.5, height 338, upper centre). `ui.ron` does not keep
/// `m_ChildScaleWidth`, so the slots are placed here: each gets (557 + 2 x 43) / 3 = 214.33 scaled, a rect 428.67
/// wide, starting i x (214.33 - 43) = i x 171.33; Bevy scales about the centre, so the unscaled rect starts
/// 214.33 / 2 earlier and sits (338 - 169.1) / 2 = 84.5 above the top.
fn place_item(nodes: &mut Query<&mut Node>, e: Option<Entity>, i: usize) {
    let Some(mut n) = e.and_then(|e| nodes.get_mut(e).ok()) else {
        return;
    };
    let share = (557.0 + 2.0 * 43.0) / 3.0;
    let (left, top) = (
        Val::Px(i as f32 * (share - 43.0) - share / 2.0),
        Val::Px(-84.5),
    );
    if n.left != left || n.position_type != PositionType::Absolute {
        n.position_type = PositionType::Absolute;
        (n.left, n.top, n.right, n.bottom) = (left, top, Val::Auto, Val::Auto);
        (n.width, n.height) = (Val::Px(share / 0.5), Val::Px(338.0));
        n.flex_grow = 0.0;
    }
}

/// `InventoryLootboxPopup.ShowPopup` → `DisplayLootBox` (`LootboxPopupUIDisplay.Display`, `HandleBottomButtons`).
fn popup(
    mut commands: Commands,
    mut view: ResMut<BoxesView>,
    trees: Query<&Tree>,
    time: Res<Time>,
    game: Option<Res<Game>>,
    mut look: Look,
) {
    let Some((slot, h)) = view.popup else { return };
    let Some(tree) = trees.iter().find(|t| t.screen == "box_popup") else {
        return;
    };
    let now = view.now(time.elapsed_secs_f64());
    let Some(me) = view.me.as_ref() else { return };
    let Some(b) = me.slots.get(slot).and_then(Option::as_ref).cloned() else {
        // Opened or gone: nothing to show.
        commands.entity(h).despawn();
        view.popup = None;
        return;
    };
    let unlocking = me.unlocking();
    let full = me.unlock_secs;
    let at = |p: &str| tree.get(p);
    look.show(at(""), true);
    look.text(at("Popup/TitleBg/BoxNameText"), BOX_NAME);
    let (name, icon) = rank(b.level);
    look.text(at("Popup/TitleBg/RankHolder/RankText"), &name);
    look.sprite(
        at("Popup/TitleBg/RankHolder/RankImageHolder/RankImageArt"),
        &icon,
    );
    // The timer while it counts down (`_lootboxTimerHolder`: `timer.IsRunning`).
    look.show(
        at("Popup/LootboxUnlockTimer"),
        b.state == BoxState::Unlocking,
    );
    if let Some(r) = b.ready_at {
        look.text(
            at("Popup/LootboxUnlockTimer/LootboxTimer"),
            &changing_length(r.saturating_sub(now)),
        );
    }
    // `DisplayOutcomesChances`: `"{min} - {max}\n LOL Coins"`, `"{min} - {max} SHARDS"` (`LootboxItemsUIData`).
    // The list's `Mask` does not show its graphic (`m_ShowMaskGraphic` 0).
    look.clear(at("Popup/RewardsContent/Guaranteed/ScrollCntent/Viewport"));
    let content = "Popup/RewardsContent/Guaranteed/ScrollCntent/Viewport/Content";
    let m = &rusty1v1_protocol::api::rewards().match_rewards;
    let (c0, c1) = range([m.win.coins, m.tie.coins, m.loss.coins]);
    let (s0, s1) = range([m.win.shards, m.tie.shards, m.loss.shards]);
    look.show(at(&format!("{content}/CurrencyChance")), c1 > 0);
    look.text(
        at(&format!("{content}/CurrencyChance/Text (TMP)")),
        &format!("{c0} - {c1}\n LOL Coins"),
    );
    let shards = b.champion.is_some() && s1 > 0;
    look.show(at(&format!("{content}/ChampionsBlueprintsChance")), shards);
    let champion = b.champion.as_deref().and_then(|id| {
        game.as_ref().and_then(|g| {
            g.data
                .abilities
                .champion(id)
                .map(|(_, c)| crate::champions::name(c).to_uppercase())
        })
    });
    look.text(
        at(&format!("{content}/ChampionsBlueprintsChance/Text (TMP)")),
        &match champion {
            Some(n) => format!("{s0} - {s1} {n} SHARDS"),
            None => format!("{s0} - {s1} SHARDS"),
        },
    );
    // `HandleBottomButtons`: Start while no box counts down; the locked button (its time) while another does
    // (inferred, the original's LOL+ queue button in its place); Open once ready. Gems and ads left out.
    let buttons = "Popup/BottomButtons";
    look.show(
        at(&format!("{buttons}/StartUnlock")),
        b.state == BoxState::Locked && !unlocking,
    );
    look.text(
        at(&format!(
            "{buttons}/StartUnlock/StartUnlockButton/Layout/UnlockTimeText"
        )),
        &max_time(full),
    );
    // `_crossedOutTimeText`: only after an ad cut the time.
    look.show(
        at(&format!(
            "{buttons}/StartUnlock/StartUnlockButton/Layout/Text (TMP)"
        )),
        false,
    );
    look.show(
        at(&format!("{buttons}/LockedBox")),
        b.state == BoxState::Locked && unlocking,
    );
    look.text(
        at(&format!("{buttons}/LockedBox/LockedLayout/LockedText")),
        &max_time(full),
    );
    look.show(
        at(&format!("{buttons}/OpenLootbox")),
        b.state == BoxState::Ready,
    );
}

/// The champion's picture on a shards card (`IUpgradeableProduct.GetDisplaySprite`): its default skin's thumbnail.
fn champion_picture(game: &Game, id: &str) -> Option<String> {
    let a = &game.data.abilities;
    let c = a.champion(id).map(|(_, c)| c)?;
    let s = crate::champions::default_skin(a, &game.data.skins, c)?;
    Some(format!("ui/skins/{}.png", s.thumbnail))
}

/// `LootBoxRewardItem.DisplayLolCoins` / `DisplayBlueprints` on the card at `card` (the item's path), with the
/// appearance animation after `delay` (`SetAnimationDelay`).
#[allow(clippy::too_many_arguments)]
fn show_card(
    commands: &mut Commands,
    look: &mut Look,
    tree: (Entity, &Tree),
    item: &str,
    r: &Reward,
    delay: f32,
    game: Option<&Game>,
    purse: &Purse,
) {
    let at = |p: &str| {
        tree.1.get(&if p.is_empty() {
            item.to_owned()
        } else {
            format!("{item}/{p}")
        })
    };
    let c = "LootBoxCardReward/Container";
    // `ResetDisplay`.
    look.show(at(""), true);
    look.show(at(&format!("{c}/BlueprintsRewardContainer")), false);
    look.show(at(&format!("{c}/RewardContainer")), false);
    look.show(
        at(&format!("{c}/RewardContainer/ProductTitleHolderNew")),
        false,
    );
    look.show(at(&format!("{c}/DuplicatesUI")), false);
    look.show(at(&format!("{c}/NewBadge")), false);
    match r.kind {
        RewardType::LOLCoins => {
            look.show(at(&format!("{c}/RewardContainer")), true);
            look.show(at(&format!("{c}/RewardContainer/ItemAmount")), true);
            look.text(
                at(&format!("{c}/RewardContainer/ItemAmount/ItemAmountText")),
                &format!("x{}", r.amount),
            );
            look.show(
                at(&format!("{c}/RewardContainer/ItemAmount/ItemCurrency")),
                true,
            );
            look.sprite(
                at(&format!("{c}/RewardContainer/ItemAmount/ItemCurrency")),
                "lol-coin",
            );
        }
        _ => {
            look.show(at(&format!("{c}/BlueprintsRewardContainer")), true);
            look.text(
                at(&format!(
                    "{c}/BlueprintsRewardContainer/ItemAmount/ItemAmountText"
                )),
                &format!("+{}", r.amount),
            );
            let id = r.product.as_deref().unwrap_or("");
            if let Some(p) = game.and_then(|g| champion_picture(g, id)) {
                look.image(
                    at(&format!(
                        "{c}/BlueprintsRewardContainer/BlueprintsImage/RewardHolder/EquipmentItem"
                    )),
                    p,
                );
            }
            // `HandleBlueprintsSlider` (shown at its end value, the fill's 1.8 s tween not played **(inferred)**):
            // the champion's shards after the box over its next level's cost.
            let def = game.and_then(|g| g.data.abilities.champion(id).map(|(_, c)| c.clone()));
            if let Some(def) = def {
                let (fill, text) = crate::champions::shard_bar(purse.me.as_ref(), &def);
                let s = format!("{c}/BlueprintsRewardContainer/SliderLayout/RankSlider");
                look.fill(at(&format!("{s}/Fill")), fill);
                look.text(at(&format!("{s}/Text (TMP)")), &text);
                look.sprite(
                    at(&format!("{s}/BlueprintImage")),
                    "BluePrints_Icon_Champion",
                );
            }
        }
    }
    let mut p = ClipPlayer::new(
        tree.0,
        "open_box",
        &format!("{item}/LootBoxCardReward"),
        &["LootboxItemAppear"],
    );
    p.delay = delay;
    commands.spawn(p);
}

/// `OpenLootBoxScreen`: `Initialize` (the box shown and opened), then a stage per click (`GoToNextStage`).
#[allow(clippy::too_many_arguments)]
fn opening(
    mut commands: Commands,
    mut view: ResMut<BoxesView>,
    trees: Query<&Tree>,
    players: Query<&ClipPlayer>,
    time: Res<Time>,
    game: Option<Res<Game>>,
    purse: Res<Purse>,
    mut look: Look,
) {
    let now = time.elapsed_secs_f64();
    let Some(o) = view.opening.as_mut() else {
        return;
    };
    let Ok(tree) = trees.get(o.tree) else { return };
    let at = |p: &str| tree.get(p);
    let headers = [
        "SafeArea/HeaderText",
        "SafeArea/LootboxSingleRewardHolder/LootBoxSingleRewardItem/LootBoxCardReward/Container/RewardContainer/ItemAmount/TitleText (TMP) (1)",
        "SafeArea/LootboxSingleRewardHolder/LootBoxSingleRewardItem/LootBoxCardReward/Container/BlueprintsRewardContainer/ItemAmount/TitleText (2)",
    ];
    if !o.started {
        o.started = true;
        o.stage_start = now;
        // `InitDisplay`: the screen on, the rewards hidden, the box shown (`LootBoxOpeningModel3D.Show`), the header
        // the box's name and its rank; then `SetLootBoxLoadingFinished(true)`.
        look.show(at(""), true);
        look.show(at("SafeArea/ItemsRemainingContainer"), false);
        look.show(at("SafeArea/PressText (TMP)"), false);
        look.show(at("SafeArea/HeaderText/LootBoxRankText"), true);
        look.text(at("SafeArea/HeaderText/LootBoxRankText"), &rank(o.level).0);
        for h in headers {
            look.text(at(h), BOX_NAME);
        }
        look.show(at("SafeArea/Lootbox3D"), true);
        // The screen's intro (`OpenLootBoxScreen.controller`), the box's own animation (`LootboxOpen.controller`:
        // enter, open, disappear), and `Lootbox3D`'s sequence (`OpenLootbox.controller`: part 1, part 2 until
        // `FinishedLoading`, part 3, whose event `OnOpeningAnimationFinished` ends the opening).
        commands.spawn(ClipPlayer::new(
            o.tree,
            "open_box",
            "",
            &["OpenLootboxScreenIntro"],
        ));
        commands.spawn(ClipPlayer::new(
            o.tree,
            "open_box",
            "SafeArea/Lootbox3D/SmallLootbox/Lootbox",
            &["LootboxEnter", "LootboxOpen", "LootboxDisappear"],
        ));
        o.sequence = Some(
            commands
                .spawn(ClipPlayer::new(
                    o.tree,
                    "open_box",
                    "SafeArea/Lootbox3D",
                    &[
                        "LootboxSequencePosition2-part1",
                        "LootboxSequencePosition2-part2",
                        "LootboxSequencePosition2-part3",
                    ],
                ))
                .id(),
        );
        return;
    }
    // `OnLootBoxAnimationFinished` → the first stage at once.
    if !o.animation_finished
        && o.sequence
            .and_then(|s| players.get(s).ok())
            .is_some_and(|p| p.fired.iter().any(|f| f == "OnOpeningAnimationFinished"))
    {
        o.animation_finished = true;
        o.stage = 1;
        o.stage_start = now;
    }
    let Some(stage) = o
        .stage
        .checked_sub(1)
        .and_then(|i| o.stages.get(i))
        .cloned()
    else {
        return;
    };
    // A stage is shown once, when it starts (its first frame).
    if o.stage_start != now {
        return;
    }
    let single = "SafeArea/LootboxSingleRewardHolder/LootBoxSingleRewardItem";
    let row = |i: usize| {
        format!(
            "SafeArea/LootboxRewardItemsHolder/LootBoxRewardItem ({})",
            i + 1
        )
    };
    match &stage {
        Stage::Currency(r, left) | Stage::Blueprints(r, left) => {
            // `InitCoinsStages` / `InitBlueprintsStages`.
            look.show(at("SafeArea/PressText (TMP)"), true);
            look.show(at("SafeArea/ItemsRemainingContainer"), true);
            look.show(at("SafeArea/HeaderText/LootBoxRankText"), false);
            look.text(
                at("SafeArea/ItemsRemainingContainer/ItemsRemainingHeader(TMP)/ItemsRemainingNumberContainer/ItemsRemainingNumber(TMP)"),
                &left.to_string(),
            );
            // The box is gone once its contents show (`LootboxDisappear`); the rows of the last stage stay hidden.
            for i in 0..2 {
                look.show(at(&row(i)), false);
            }
            let header = if r.kind == RewardType::LOLCoins {
                "COINS".to_owned()
            } else {
                let id = r.product.as_deref().unwrap_or("");
                let n = game
                    .as_deref()
                    .and_then(|g| {
                        g.data
                            .abilities
                            .champion(id)
                            .map(|(_, c)| crate::champions::name(c).to_owned())
                    })
                    .unwrap_or_default();
                format!("{} SHARDS", n.to_uppercase())
            };
            for h in headers {
                look.text(at(h), &header);
            }
            show_card(
                &mut commands,
                &mut look,
                (o.tree, tree),
                single,
                r,
                0.0,
                game.as_deref(),
                &purse,
            );
        }
        Stage::All => {
            // `DisplayAll`: "You got", every reward in the row, one after the other (`_delayBetweenItemAppearances`).
            look.show(at("SafeArea/ItemsRemainingContainer"), false);
            look.show(at(single), false);
            for h in headers {
                look.text(at(h), ALL_HEADER);
            }
            let mut sorted: Vec<&Reward> = o
                .rewards
                .iter()
                .filter(|r| r.kind == RewardType::LOLCoins)
                .collect();
            sorted.extend(
                o.rewards
                    .iter()
                    .filter(|r| r.kind == RewardType::Blueprints),
            );
            for (i, r) in sorted.into_iter().take(2).enumerate() {
                show_card(
                    &mut commands,
                    &mut look,
                    (o.tree, tree),
                    &row(i),
                    r,
                    i as f32 * DELAY_BETWEEN_ITEMS,
                    game.as_deref(),
                    &purse,
                );
            }
        }
        Stage::Exit => {
            // `ExitScreen`: the rewards were paid when the server opened the box; back to the screen before.
            commands.entity(o.holder).despawn();
            view.opening = None;
        }
    }
}

/// `SoloMatchResultScreen` → `ResultScreenLootBoxDisplay.Display` on the solo and bots practice result screens: a
/// copy of the solo screen's panel in each (`results_solo_box`), signed in and for modes that count only.
#[allow(clippy::too_many_arguments)]
fn result_panel(
    mut commands: Commands,
    view: Res<BoxesView>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    trees: Query<(Entity, &Tree)>,
    sim: Option<Res<crate::sim::Sim>>,
    account: Res<Account>,
    mut spawned: Local<Vec<(Entity, Entity)>>,
    mut look: Look,
) {
    let Some(results) = trees.iter().find(|t| t.1.screen == "results") else {
        spawned.clear();
        return;
    };
    let counts = sim
        .as_ref()
        .is_some_and(|s| rusty1v1_protocol::api::counts(&s.world().cfg.mode));
    let on = account.signed_in() && counts && view.before_match.is_some();
    let screens = ["SoloEndGameResults", "BotsPracticeEndGameResults"];
    if spawned.first().is_none_or(|s| s.0 != results.0) {
        spawned.clear();
        let Some(ui) = ui.as_deref() else { return };
        for s in screens {
            let parent = results.1.get(&format!(
                "Container/ResultScreensContainer/{s}/LeftSidePanel"
            ));
            if let Some(tree) = parent.and_then(|p| {
                ui.spawn_copy(
                    &mut commands,
                    &server,
                    "results_solo_box",
                    "",
                    p,
                    None,
                    "results_solo_box",
                )
            }) {
                spawned.push((results.0, tree));
            }
        }
        return;
    }
    for &(_, tree) in spawned.iter() {
        let Ok((_, t)) = trees.get(tree) else {
            continue;
        };
        let at = |p: &str| t.get(p);
        look.show(at(""), on);
        if !on {
            continue;
        }
        let before = view.before_match.as_ref();
        // `UserInventory.PreviousLootBoxes.Count >= NumberOfLootBoxSlots && !Contains(null)`: every slot was full.
        let full = before.is_some_and(|b| b.slots.iter().all(Option::is_some));
        let fetched = view.after_match_asked && view.pending.is_none();
        look.show(at("Loader"), !full && !fetched);
        if !full && !fetched {
            look.show(at("BoxDetails"), false);
            look.show(at("NoRewardText (TMP)"), false);
            continue;
        }
        // `GetLastMatchReceivedLootBoxes`: a slot whose box is not the one it had before.
        let new: Option<BoxView> = view.me.as_ref().and_then(|now| {
            now.slots.iter().enumerate().find_map(|(i, s)| {
                let s = s.as_ref()?;
                let old = before.and_then(|b| b.slots.get(i)).and_then(Option::as_ref);
                (old.map(|o| o.id) != Some(s.id)).then(|| s.clone())
            })
        });
        let text = match (&new, full) {
            (_, true) => Some(SLOTS_FULL),
            (None, false) => Some(NO_REWARD),
            (Some(_), false) => None,
        };
        look.show(at("NoRewardText (TMP)"), text.is_some());
        look.show(at("BoxDetails"), text.is_none());
        if let Some(text) = text {
            look.text(at("NoRewardText (TMP)"), text);
        }
        if let Some(b) = new.filter(|_| !full) {
            look.text(at("BoxDetails/BoxNameText (TMP)"), BOX_NAME);
            let (name, icon) = rank(b.level);
            look.text(at("BoxDetails/RankHolder/BoxRankText (TMP)"), &name);
            look.sprite(at("BoxDetails/RankHolder/BoxRankImage/RankArt"), &icon);
            // `ApplySpriteToImage` from the box's product (remote): the lobby's closed box art **(inferred)**.
            look.put(
                &mut commands,
                at("BoxDetails/BoxIconImage"),
                "lootbox-full-closed-3",
            );
        }
    }
}

pub struct BoxesPlugin;

impl Plugin for BoxesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BoxesView>()
            .add_systems(
                Update,
                (fetch, clicks, lobby, popup, opening)
                    .chain()
                    .after(crate::menu::MenuSet)
                    .run_if(resource_exists::<Screens>),
            )
            .add_systems(
                Update,
                (after_match, result_panel).after(crate::menu::MenuSet),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_the_original() {
        // 5 h on the hour: "5h"; 90 min: "1h 30m"; 45 min: "45m" (`GetMenuLootboxMaxTimeFormat`).
        assert_eq!(max_time(18_000), "5h");
        assert_eq!(max_time(5_400), "1h 30m");
        assert_eq!(max_time(2_700), "45m");
        // 4 h 59 min 30 s left: "4h 59m"; 61 s: "1m 1s"; 9 s: "9s"; a day and an hour: "1d 1h".
        assert_eq!(changing_length(17_970), "4h 59m");
        assert_eq!(changing_length(61), "1m 1s");
        assert_eq!(changing_length(9), "9s");
        assert_eq!(changing_length(90_000), "1d 1h");
    }

    #[test]
    fn a_box_opens_coins_then_shards_then_all() {
        // Two rewards: coins with 1 item after it, the shards with 0, then everything, then the exit.
        let coins = Reward::new(RewardType::LOLCoins, 50);
        let shards = Reward::shards("lol.1v1.champions.quick", 15);
        assert_eq!(
            stages(&[shards.clone(), coins.clone()]),
            vec![
                Stage::Currency(coins, 1),
                Stage::Blueprints(shards, 0),
                Stage::All,
                Stage::Exit
            ]
        );
        assert_eq!(stages(&[]), vec![Stage::All, Stage::Exit]);
    }
}
