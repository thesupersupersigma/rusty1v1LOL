//! The match's own screens from `NormalMap`'s `PauseCanvas` (`docs/port/ui.md` §2–§4): waiting for
//! players, "You were eliminated by", the win / defeat transition, the result screens with Continue
//! and Play Again (`ResultScreenManager`; the 1v1 and default boards `FFALeaderboardManager`, the team
//! board `TeamsLeaderboardManager`, their rows `PlayerLeaderboardItem` / `TeamLeaderboardItem`; which
//! board, the order and the colours: `arena_board`), and the pause menu (`PausePanel`). They read the
//! match from the sim and only send intents: leave (Continue, Exit), queue again (Play Again), resume.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rusty1v1_protocol::RosterEntry;
use rusty1v1_sim::data::modes::{ModeInfo, WinConditionType};
use rusty1v1_sim::game::{Match, Phase};
use rusty1v1_sim::{EntityId, SimEvent};

use crate::arena_board::{self, Board};
use crate::cli::Without;
use crate::input::Grab;
use crate::menu::{set_display, set_text, Flow, Leave};
use crate::profile::{MatchResult, Profile};
use crate::sim::Sim;
use crate::ui::clip::ClipPlayer;
use crate::ui::{Clicked, Label, Tree, Ui};

/// What the match screens show; the HUD hides while either is up (`MainCanvasManager.SetVisibility`).
#[derive(Resource, Default, Debug)]
pub struct MatchUi {
    pub paused: bool,
    pub result: bool,
    /// The killer's name and colour (hex) once I was eliminated (`ShowEliminatedNotification`).
    eliminated_by: Option<(String, String)>,
    /// The match's result was counted into the profile.
    counted: bool,
    /// Settings opened from the pause menu.
    pub settings: bool,
    /// Ask the input to take the mouse (the pause menu's "click to resume").
    pub grab: bool,
    /// When each player last died (tick), for the placements (`InGamePlayerInfo.DeathTime`).
    deaths: Vec<(EntityId, u64)>,
    /// The solo result screen's `PlayerTexture`, while it shows.
    solo: Option<Entity>,
    /// My death in a mode that ends with it (`DoesGameEndOnLocalPlayerDeath`): its tick and my killer.
    died: Option<(u64, Option<EntityId>)>,
    /// Who I am spectating (`SpectateManager`), after the kill cam; the camera follows them.
    pub spectating: Option<EntityId>,
    /// The killer of the player I spectated, when they died (`SpectateManager.OnPlayerDied`).
    target_killer: Option<EntityId>,
    /// The result screen shows before the match's end: at my death (`ResultScreenManager.ExitSpectate` →
    /// `GameManager.ShowEndGameScreen(skipTransitionAnimation: true)`).
    at_death: bool,
    /// The result screens' animator (Task 20): the transition or the "eliminated" popup playing, and what it
    /// already played this match.
    anim: Anim,
}

/// `ResultsScreen.controller` on `ResultsScreens` #11318 (`m_UpdateMode` 2: real time): what plays.
#[derive(Default, Debug)]
struct Anim {
    /// The clip player and the real seconds since it started.
    playing: Option<(Entity, f32)>,
    /// The match's end was seen (its transition and slow motion started), the popup for this death shown.
    ended: bool,
    eliminated: bool,
}

/// `ResultScreenManager._transitionDurationInSeconds` and `_slowMotionDuration` (`ResultsScreens` #11318).
const TRANSITION: f32 = 1.5;
const SLOW_MOTION: f32 = 1.5;
/// `_slowMotionCurve` there: keys (time, value, in slope, out slope), not weighted.
const SLOW_CURVE: [[f32; 4]; 3] = [
    [0.0, 0.099_060_06, 0.0, 0.0],
    [0.802_934_1, 0.372_910_35, 0.981_952_6, 0.981_952_6],
    [1.0, 1.0, 1.849_056_2, 1.849_056_2],
];

/// `Time.timeScale` `t` real seconds into `ResultScreenManager.SlowMotionCoroutine` (`DEC/ResultScreenManager.cs:
/// 465-474`): the curve at `t / 1.5`, then 1.
pub fn time_scale(t: f32) -> f32 {
    if t >= SLOW_MOTION {
        return 1.0;
    }
    let curve = rusty1v1_data::ui::UiCurve {
        path: String::new(),
        prop: String::new(),
        keys: SLOW_CURVE.to_vec(),
    };
    rusty1v1_data::ui::UiClip::sample(&curve, t / SLOW_MOTION)
}

/// The transition clip's speed `t` real seconds in (`DisplayResultsCoroutine`, `:493-498`): `length / (2 x 1.5)`
/// for the first 1.5 s (half the clip), then 1.
pub fn transition_speed(length: f32, t: f32) -> f32 {
    if t < TRANSITION {
        length / (TRANSITION * 2.0)
    } else {
        1.0
    }
}

/// The slow motion running: real seconds since it started (`PlaySlowMotionEffect`).
#[derive(Resource, Default)]
pub struct SlowMotion(Option<f32>);

/// `Time.timeScale` is the game clock's speed here (`Time<Virtual>`): everything drawn from it slows (the
/// characters' animation, effects, the HUD's own animations), as everything on `Time.deltaTime` does there. The
/// sim's ticks do not: `main::tick` divides the speed out again, so the match and the server keep real time and
/// players move between ticks at their real speed. Sounds keep their pitch (the original's too: nothing ties
/// `AudioSource.pitch` to the time scale outside the roulette).
fn slow_motion(
    mut slow: ResMut<SlowMotion>,
    real: Res<Time<Real>>,
    mut clock: ResMut<Time<Virtual>>,
    sim: Option<Res<Sim>>,
) {
    // `ResultScreenManager.OnDestroy`: leaving the match ends it.
    if sim.is_none() {
        slow.0 = None;
    }
    let speed = match &mut slow.0 {
        Some(t) => {
            *t += real.delta_secs();
            time_scale(*t)
        }
        None => 1.0,
    };
    if slow.0.is_some_and(|t| t >= SLOW_MOTION) {
        slow.0 = None;
    }
    if clock.relative_speed() != speed {
        clock.set_relative_speed(speed);
    }
}

/// The result screens' animator (switch `transitions`): the win / defeat transition with the slow motion at the
/// match's end, the slow motion alone at a Clash round's end, and the "eliminated by" popup.
#[allow(clippy::too_many_arguments)]
fn transition(
    mut commands: Commands,
    sim: Res<Sim>,
    screens: Option<Res<Screens>>,
    ui: Res<Ui>,
    without: Res<Without>,
    real: Res<Time<Real>>,
    mut state: ResMut<MatchUi>,
    mut slow: ResMut<SlowMotion>,
    mut players: Query<&mut ClipPlayer>,
) {
    let Some(screens) = screens else { return };
    if !without.on("transitions") {
        return;
    }
    let w = sim.world();
    let mode = &w.cfg.mode;
    let game = w.game.as_ref();
    let phase = game.map(|g| g.phase);
    let over = matches!(phase, Some(Phase::Ending { .. } | Phase::Ended));
    let clash = mode.game_mode_type == rusty1v1_sim::data::modes::GameModeType::Clash;
    let length = |clip: &str| {
        let c = ui.file.clips.iter().find(|c| c.name == clip);
        c.map(|c| c.length)
    };
    let mut play = |state: &mut MatchUi, clip: &str, speed: f32| {
        if let Some((old, _)) = state.anim.playing.take() {
            commands.entity(old).try_despawn();
        }
        let mut p = ClipPlayer::new(screens.results, "results", "", &[clip]);
        (p.unscaled, p.group, p.speed) = (true, true, speed);
        state.anim.playing = Some((commands.spawn(p).id(), 0.0));
    };
    if !over {
        state.anim.ended = false;
    } else if !state.anim.ended {
        state.anim.ended = true;
        // `GameManager.EndGame` → `ShowEndGameScreen` → `DisplayResultsCoroutine` (a win, or a loss in a mode with
        // `ShowDefeatAnimationUponLoss`), else the slow motion alone (`GameManager.cs:464-470`). Not once my own
        // result screen is up (inferred: `_wasEndgameScreenDisplayed`).
        if !state.at_death {
            slow.0 = Some(0.0);
            let won = result_of(mode, game.and_then(|g| g.outcome.as_ref()), sim.me, false)
                == MatchResult::Win;
            let clip = if won { "WinFx" } else { "DefeatFx" };
            // No transition in Clash (`:491`): its VS screen ends the match.
            if let (true, false, Some(len)) = (
                won || mode.show_defeat_animation_upon_loss,
                clash,
                length(clip),
            ) {
                play(&mut state, clip, transition_speed(len, 0.0));
            }
        }
    }
    // A Clash round's end while the match goes on (`ClashModeManager.cs:137-140`).
    let round_over = |e: &SimEvent| matches!(e, SimEvent::RoundEnded { .. });
    if clash && !over && sim.events.iter().any(round_over) {
        slow.0 = Some(0.0);
    }
    // `ShowEliminatedNotification`: the `EliminatedTransition` trigger, once per death.
    let eliminated = state.eliminated_by.is_some() && !state.result;
    if eliminated && !state.anim.eliminated && state.anim.playing.is_none() {
        play(&mut state, "EliminatedPopup", 1.0);
    }
    state.anim.eliminated = eliminated;
    // The transition's second half at its own speed; a finished clip leaves the screen as it was (the state
    // machine goes back to its empty default state, which writes the scene's values).
    if let Some((e, t)) = &mut state.anim.playing {
        *t += real.delta_secs();
        match players.get_mut(*e) {
            Ok(p) if p.done => {
                commands.entity(*e).try_despawn();
                state.anim.playing = None;
            }
            Ok(mut p)
                if *t >= TRANSITION && p.queue.front().is_some_and(|c| c != "EliminatedPopup") =>
            {
                p.speed = 1.0;
            }
            Ok(_) => {}
            // Not spawned yet (this frame's command), or gone with its tree.
            Err(_) if *t > 0.5 => state.anim.playing = None,
            Err(_) => {}
        }
    }
}

/// `CameraManager._killCamDuration`: 2 s in every map scene (BR_City.unity, `BoxFight.unity`, ...).
const KILL_CAM: f32 = 2.0;

/// Whether my death ends my match: `ModeInfo.DoesGameEndOnLocalPlayerDeath` (`DEC/ModeInfo.cs:531-541`: no
/// respawn and `LastPlayersStanding`), with the death cam (`ShowDeathCam`, `CameraManager.OnPlayerDied`).
pub fn ends_on_death(mode: &ModeInfo) -> bool {
    !mode.respawn_on_death
        && mode.win_condition_type == WinConditionType::LastPlayersStanding
        && mode.show_death_cam
}

/// Whom to spectate (`SpectateManager.BeginSpectating`, `OnPlayerDied`, `GetNextSpectateTarget`): the current
/// target while it lives; in teams with a teammate alive, the next living teammate (by id, after the
/// current); otherwise the killer (of me, or of the target that died) if alive, else the next living player.
/// `alive`: the living players by id; `mates`: those of them on my team.
pub fn spectate_target(
    alive: &[EntityId],
    mates: &[EntityId],
    teams: bool,
    current: Option<EntityId>,
    killer: Option<EntityId>,
) -> Option<EntityId> {
    if let Some(c) = current.filter(|c| alive.contains(c)) {
        return Some(c);
    }
    let next = |list: &[EntityId]| {
        let after = current.unwrap_or(0);
        list.iter()
            .copied()
            .find(|&p| p > after)
            .or_else(|| list.first().copied())
    };
    if teams && !mates.is_empty() {
        return next(mates);
    }
    killer.filter(|k| alive.contains(k)).or_else(|| next(alive))
}

/// `SpectateManager.GetNextSpectateTarget(reverse)` (`DEC/SpectateManager.cs:398-425`): the living players (my
/// living teammates in a team mode, if any) by id, the one after (or before) the current target, round the ends.
pub fn spectate_step(list: &[EntityId], current: EntityId, reverse: bool) -> Option<EntityId> {
    let mut list = list.to_vec();
    list.sort_unstable();
    let n = list.len() as i32;
    let at = list
        .iter()
        .position(|p| *p == current)
        .map_or(-1, |i| i as i32);
    let next = if reverse { at - 1 } else { at + 1 };
    let next = if next < 0 {
        n - 1
    } else if next >= n {
        0
    } else {
        next
    };
    list.get(next as usize).copied()
}

impl MatchUi {
    /// `SpectateManager.SpectateNextTarget` (the gamepad's bumpers while spectating, `ui/padnav.rs`).
    pub fn spectate_next(&mut self, sim: &Sim, reverse: bool) {
        let w = sim.world();
        let (Some(current), Some(g)) = (self.spectating, w.game.as_ref()) else {
            return;
        };
        let living = |p: &EntityId| w.avatar(*p).is_some_and(|a| a.alive);
        let mut list: Vec<EntityId> = g.players.iter().copied().filter(living).collect();
        let mine = g.team_of(sim.me);
        if w.cfg.mode.is_teams && mine.is_some() {
            let mates: Vec<EntityId> = list
                .iter()
                .copied()
                .filter(|&p| g.team_of(p) == mine)
                .collect();
            if !mates.is_empty() {
                list = mates;
            }
        }
        if let Some(next) = spectate_step(&list, current, reverse) {
            self.spectating = Some(next);
        }
    }
}

/// The solo result screen's player (`SoloMatchResultScreen.DisplayUserPlayerModel`): my skin on the
/// locker's stage, drawn into `PlayerTexture`. The victory and defeat emotes (`_victoryAnimations`,
/// `_defeatAnimations`) are not baked: it idles **(missing)**.
#[derive(Resource)]
struct SoloStage(crate::locker::Stage);

#[allow(clippy::too_many_arguments)]
fn solo_stage(
    mut commands: Commands,
    state: Res<MatchUi>,
    stage: Option<ResMut<SoloStage>>,
    sim: Option<Res<Sim>>,
    mut skins: ResMut<crate::skins::Skins>,
    art: Option<Res<crate::character::CharacterArt>>,
    mut rigs: ResMut<crate::character::Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<&mut ImageNode>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let texture = state.solo.filter(|_| sim.is_some());
    let Some(mut stage) = stage else {
        if let Some(e) = texture {
            let size = crate::locker::TEXTURE_SIZE;
            let image = images.add(Image::new_target_texture(
                size,
                size,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                None,
            ));
            if let Ok(mut n) = nodes.get_mut(e) {
                n.image = image.clone();
            }
            let s = crate::locker::spawn_stage(
                &mut commands,
                image,
                crate::locker::LAYER,
                crate::locker::PREVIEW,
            );
            commands.insert_resource(SoloStage(s));
        }
        return;
    };
    let (Some(_), Some(sim)) = (texture, sim) else {
        crate::locker::drop_stage(&mut commands, &stage.0, &mut rigs);
        commands.remove_resource::<SoloStage>();
        return;
    };
    let skin = sim
        .roster()
        .iter()
        .find(|r| r.player == sim.me)
        .map_or_else(|| skins.data.default.clone(), |r| r.skin.clone());
    crate::locker::show_skin(
        &mut commands,
        &mut stage.0,
        &mut skins,
        art.as_deref(),
        &mut rigs,
        &server,
        &skin,
    );
    crate::locker::idle_stage(
        &stage.0,
        art.as_deref(),
        &mut rigs,
        time.delta_secs(),
        &mut players,
    );
}

#[derive(Resource)]
struct Screens {
    results: Entity,
    pause: Entity,
    /// `SpectateScreen` (absent from an older `ui.ron`).
    spectate: Option<Entity>,
}

/// "Results screens" table entries (`MatchResultInfo.GetResultString`; the English defaults are the
/// `DEFAULT_*_RESULT_TEXT` constants, `DEC/MatchResultInfo.cs`).
const RESULTS: &str = "Results screens";
const VICTORY: (u64, &str) = (5551487616970752, "Victory!");
const DEFEAT: (u64, &str) = (5551538967834624, "Defeat");
const TIME_UP: (u64, &str) = (5551625475354624, "Time's Up!");
const ELIMINATED: (u64, &str) = (
    9128096139735040,
    "You were\n<size=120><color=#FF3000>Eliminated</color></size>\nby <color=#{0}><noparse>{1}</noparse></color>",
);

fn entry(ui: &Ui, (key, english): (u64, &str)) -> String {
    crate::ui::text::plain(ui.texts.entry(RESULTS, key).unwrap_or(english))
}

/// A string-table entry: key and English default.
type Entry = (u64, &'static str);

/// `SoloMatchResultScreen.GetPlacementText`: the result (`Ok`, a "Results screens" entry) with at most two
/// players (or in LOL Ball), else a placement entry (`Err`) and the place for its `{0}`.
fn placement_text(
    mode: &ModeInfo,
    g: &Match,
    me: EntityId,
    mine: MatchResult,
    deaths: &[(EntityId, u64)],
) -> Result<Entry, (Entry, usize)> {
    use rusty1v1_sim::data::modes::GameModeType;
    if g.players.len() <= 2 || mode.game_mode_type == GameModeType::LOLBall {
        return Ok(title(mine));
    }
    let place = placement(mode, g, me, deaths);
    if !mode.is_teams {
        Err((SOLO_PLACEMENT, place))
    } else if !g.left.contains(&me) {
        Err((TEAM_PLACEMENT, place))
    } else {
        Err((NO_PLACEMENT, place))
    }
}

/// `MatchResultInfo.GetPlayerPlacement`, shared with the game server.
pub use rusty1v1_protocol::api::placement;

/// `MatchResultInfo.GetResultString`: the title of the 1v1, team and default boards (and of the solo board up
/// to two players), from the viewer's own result.
fn title(mine: MatchResult) -> Entry {
    match mine {
        MatchResult::Win => VICTORY,
        MatchResult::Loss => DEFEAT,
        _ => TIME_UP,
    }
}

/// `MatchResultInfo.GetMatchResult` and `ModeInfo.ShouldUpdateProgressAndStats`, shared with the game server.
pub use rusty1v1_protocol::api::{counts, result_of};

/// A `PlayerLeaderboardItem`: name, `(score/deaths)`, the player's result and its colour index
/// (`ColorType.UI`).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub player: EntityId,
    pub name: String,
    pub details: String,
    pub result: MatchResult,
    pub color: usize,
}

/// The rows of a player board (`FFALeaderboardManager.DisplayResults`): score modes by winners, team
/// score and score (`GetPlayersSortedByTeamsAndScore(winners)`), the others by death time, survivors
/// first (`GetPlayersSortedByDeathTime`; death times are not kept: winners first, then join order,
/// **(inferred)**, exact with two players). `PlayerLeaderboardItem.InitLeaderboardItem`:
/// `(score/deaths)` and `MatchResultInfo.GetMatchResult(player)`.
pub fn rows(mode: &ModeInfo, g: &Match, roster: &[RosterEntry], me: EntityId) -> Vec<Row> {
    let o = g.outcome.as_ref();
    let ids: Vec<EntityId> = roster.iter().map(|r| r.player).collect();
    let order = if mode.is_score_based {
        arena_board::sorted(mode, g, o.map(|o| o.winners.as_slice()), me, &ids)
    } else {
        let mut v = ids;
        v.sort_by_key(|p| !o.is_some_and(|o| o.winners.contains(p) && !o.tie));
        v
    };
    order
        .into_iter()
        .filter_map(|p| roster.iter().find(|r| r.player == p))
        .map(|r| Row {
            player: r.player,
            name: r.name.clone(),
            details: format!("({}/{})", g.score_of(r.player), r.deaths),
            result: result_of(mode, o, r.player, false),
            color: arena_board::color_index(mode, g, r.player, me),
        })
        .collect()
}

/// The teams of the team board in order (`TeamsLeaderboardManager.DisplayResults`: by first appearance
/// in `GetPlayersSortedByTeamsAndScore()`), each with its players' rows in that order.
pub fn team_rows(
    mode: &ModeInfo,
    g: &Match,
    roster: &[RosterEntry],
    me: EntityId,
) -> Vec<(u8, Vec<Row>)> {
    let ids: Vec<EntityId> = roster.iter().map(|r| r.player).collect();
    let all = rows(mode, g, roster, me);
    let mut out: Vec<(u8, Vec<Row>)> = Vec::new();
    for p in arena_board::sorted(mode, g, None, me, &ids) {
        let (Some(t), Some(row)) = (g.team_of(p), all.iter().find(|r| r.player == p)) else {
            continue;
        };
        match out.iter_mut().find(|(x, _)| *x == t) {
            Some((_, v)) => v.push(row.clone()),
            None => out.push((t, vec![row.clone()])),
        }
    }
    out
}

/// The nodes the screens change: shown, text, text colour, image tint.
#[derive(SystemParam)]
pub struct Paint<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    texts: Query<'w, 's, &'static mut Text>,
    labels: Query<'w, 's, &'static Label>,
    colors: Query<'w, 's, &'static mut TextColor>,
    images: Query<'w, 's, &'static mut ImageNode>,
    /// Images without a sprite are drawn as a background (`ui::Ui::spawn`).
    fills: Query<'w, 's, &'static mut BackgroundColor>,
}

impl Paint<'_, '_> {
    pub fn show(&mut self, e: Option<Entity>, shown: bool) {
        set_display(&mut self.nodes, e, shown);
    }
    pub fn text(&mut self, e: Option<Entity>, s: &str) {
        set_text(&mut self.texts, &self.labels, e, s);
    }
    pub fn color(&mut self, e: Option<Entity>, c: Color) {
        let Some(l) = e.and_then(|e| self.labels.get(e).ok()) else {
            return;
        };
        if let Ok(mut t) = self.colors.get_mut(l.0) {
            t.set_if_neq(TextColor(c));
        }
    }
    pub fn tint(&mut self, e: Option<Entity>, c: Color) {
        let Some(e) = e else { return };
        if let Ok(mut i) = self.images.get_mut(e) {
            if i.color != c {
                i.color = c;
            }
        } else if let Ok(mut f) = self.fills.get_mut(e) {
            f.set_if_neq(BackgroundColor(c));
        }
    }

    /// `PlayerLeaderboardItem.InitLeaderboardItem` on the item at `item`; hidden without a row.
    fn item(&mut self, at: &dyn Fn(&str) -> Option<Entity>, item: &str, row: Option<&Row>) {
        self.show(at(item), row.is_some());
        let Some(r) = row else { return };
        let p = |x: &str| at(&format!("{item}/{x}"));
        let c = arena_board::color(r.color, true);
        self.text(p("NameText (TMP)"), &r.name);
        self.text(p("DetailsText (TMP)"), &r.details);
        for x in ["PositionText (TMP)", "NameText (TMP)", "DetailsText (TMP)"] {
            self.color(p(x), c);
        }
        // No ranks without the backend: the rank icon stays off.
        self.show(p("RankIcon"), false);
        self.show(p("WinnerContainer"), r.result == MatchResult::Win);
        self.show(p("TieContainer"), r.result == MatchResult::Tie);
    }
}

/// The boards under `ResultScreensContainer` (`ResultScreenManager._1v1Leaderboard`, `_teamsLeaderboard`,
/// `_defaultLeaderboard`).
const ONE_V_ONE: &str = "1v1LeaderboardResults";
/// `SoloMatchResultScreen` (`UseSoloMatchResultScreen`), and its bots practice copy (`IsBotsPractice`:
/// `BotsPracticeMatch`, `BotsPracticeMatchFTUE`, `ResultScreenManager.cs:249`).
const SOLO: &str = "SoloEndGameResults";
const BOTS_PRACTICE: &str = "BotsPracticeEndGameResults";
/// The placement texts of `SoloMatchResultScreen` (table `097eeda1...`, `NormalMap` #6690).
const PLACEMENTS: &str = "097eeda111407fb4ba4da0377d7c7774";
const SOLO_PLACEMENT: (u64, &str) = (5557738438553600, "You are <size=80><color=#E7AE1A>#{0}");
const TEAM_PLACEMENT: (u64, &str) = (
    5557789479038976,
    "Your team is <size=70><color=#E7AE1A>#{0}",
);
const NO_PLACEMENT: (u64, &str) = (5557821573853184, "No Placement");
const TEAMS: &str = "TeamLeaderboardResults";
const DEFAULT: &str = "DefaultLeaderboardResults";

fn spawn(
    mut commands: Commands,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    mut state: ResMut<MatchUi>,
) {
    let Some(ui) = ui else { return };
    // The original locks the mouse when the match loads; a browser only lets a click do that, so
    // there the pause menu's "click to resume" comes first.
    *state = MatchUi {
        grab: cfg!(not(target_arch = "wasm32")),
        ..MatchUi::default()
    };
    // Roots of their own: the match's entities, gone with it (`menu::leave`).
    let root = |commands: &mut Commands, z: i32| {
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
    };
    let (r, p) = (root(&mut commands, 20), root(&mut commands, 21));
    let results = ui.spawn(&mut commands, &server, "results", r, true);
    let pause = ui.spawn_part(
        &mut commands,
        &server,
        "pause",
        "",
        "pause",
        p,
        party_button_text,
    );
    let spectate = ui.spawn(&mut commands, &server, "spectate", r, true);
    if let (Some(results), Some(pause)) = (results, pause) {
        commands.insert_resource(Screens {
            results,
            pause,
            spectate,
        });
    }
}

/// The host button's label is a legacy `UnityEngine.UI.Text` ("Destroy All\nBuildings", 30, white;
/// `NormalMap` #5582) that `ui.ron` does not convert. Font: the UI's fallback **(inferred)**.
fn party_button_text(n: &mut rusty1v1_data::ui::UiNode) {
    if n.name == "PartyIngameSettings" {
        if let Some(t) = n.children.iter_mut().find(|c| c.name == "Text") {
            t.text = Some(rusty1v1_data::ui::UiText {
                key: None,
                font: "Blinker-Bold SDF".into(),
                size: 30.0,
                auto_size: None,
                color: [1.0, 1.0, 1.0, 1.0],
                align: [2, 512],
                style: 0,
                wrap: true,
                shadow: None,
            });
        }
        return;
    }
    n.children.iter_mut().for_each(party_button_text);
}

#[allow(clippy::too_many_arguments)]
fn update(
    sim: Res<Sim>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    mut paint: Paint,
    ui: Res<Ui>,
    grab: Res<Grab>,
    mut state: ResMut<MatchUi>,
    mut profile: ResMut<Profile>,
    flow: Res<Flow>,
    account: Option<Res<crate::account::Account>>,
    (progress, server, without): (
        Option<Res<crate::progression::Progress>>,
        Res<AssetServer>,
        Res<Without>,
    ),
) {
    let signed_in = account.is_some_and(|a| a.signed_in());
    // The result screens' animator plays the transition and the popup (`transition`); without it, still frames.
    let animated = without.on("transitions");
    // The signed-in player's progression before this match (`RankRoadManager.PreviousXP`), for the trophies shown.
    let progress = progress.and_then(|p| p.me.clone());
    let Some(screens) = screens else { return };
    let (Ok(res), Ok(pause)) = (trees.get(screens.results), trees.get(screens.pause)) else {
        return;
    };
    let w = sim.world();
    let me = sim.me;
    let mode = &w.cfg.mode;
    let game = w.game.as_ref();
    let phase = game.map(|g| g.phase);
    for e in &sim.events {
        if let SimEvent::Killed { victim, killer, .. } = e {
            state.deaths.retain(|d| d.0 != *victim);
            state.deaths.push((*victim, w.tick));
            // The Battle Royale family only (`w.br`): the other modes keep their end-of-match screen.
            if *victim == me && ends_on_death(mode) && w.br.is_some() && state.died.is_none() {
                state.died = Some((w.tick, *killer));
            }
            if Some(*victim) == state.spectating {
                state.target_killer = *killer;
            }
        }
        if let SimEvent::Respawned { player, .. } = e {
            state.deaths.retain(|d| d.0 != *player);
            // A new match in place (Play Again): my new life.
            if *player == me {
                (state.died, state.spectating, state.at_death) = (None, None, false);
            }
        }
        match e {
            SimEvent::Killed {
                victim,
                killer: Some(k),
                ..
            // `ResultScreenManager.cs:412`: only a killer with a `PlayerInfo` (not a zombie).
            } if *victim == me && *k != me && rusty1v1_sim::bot::has_player_info(w, *k) => {
                let name = sim
                    .roster()
                    .iter()
                    .find(|r| r.player == *k)
                    .map_or_else(|| format!("Player {k}"), |r| r.name.clone());
                // The killer's name in `PlayerColors.GetPlayerColor(killer)`.
                let c = game.map_or(0, |g| arena_board::player_color_index(mode, g, *k, me));
                let hex = arena_board::color(c, false).to_srgba().to_hex();
                state.eliminated_by = Some((name, hex.trim_start_matches('#')[..6].to_owned()));
            }
            // `ResultScreenManager.OnPlayerSpawned`: my respawn during the match hides it.
            SimEvent::Respawned { player, .. }
                if *player == me && matches!(phase, Some(Phase::InProgress { .. })) =>
            {
                state.eliminated_by = None;
            }
            _ => {}
        }
    }
    let ended = matches!(phase, Some(Phase::Ended));
    let ending = matches!(phase, Some(Phase::Ending { .. }));
    let waiting = matches!(phase, Some(Phase::Waiting));
    let mine = result_of(mode, game.and_then(|g| g.outcome.as_ref()), me, false);
    let won = mine == MatchResult::Win;
    // The stats, once per match (`GameManager.PostGameUpdates` → `UpdateLocalStats`).
    // Signed in, the game server writes them and the account brings them back (`account.rs`).
    if let (Some(g), false) = (game, state.counted) {
        if g.outcome.is_some() && counts(mode) && !signed_in {
            let row = sim.roster().iter().find(|r| r.player == me);
            let (kills, deaths) = row.map_or((0, 0), |r| (r.kills, r.deaths));
            profile.stats.update(mine, &mode.mode_name, deaths, kills);
            state.counted = true;
        }
    }
    // After the kill cam (`SpectateManager.OnKillCamFinished`): without spectating (`HasSpectate` off: the
    // offline modes) or with my team gone (`ExitSpectateIfTeamDead`), the result screen at once
    // (`ResultScreenManager.ExitSpectate`); otherwise spectate (`BeginSpectating`) until Continue or the end.
    // The match's end stops spectating (`ResultScreenDisplayed` → `StopSpectating`).
    if ended || ending {
        state.spectating = None;
    } else if let (Some((t0, killer)), Some(g), false) = (state.died, game, state.at_death) {
        if (w.tick - t0) as f32 * w.cfg.dt >= KILL_CAM - 1e-4 {
            let living = |p: &EntityId| w.avatar(*p).is_some_and(|a| a.alive);
            let alive: Vec<EntityId> = g.players.iter().copied().filter(living).collect();
            let mine = g.team_of(me);
            let mates: Vec<EntityId> = alive
                .iter()
                .copied()
                .filter(|&p| mine.is_some() && g.team_of(p) == mine)
                .collect();
            if !mode.has_spectate || (mode.exit_spectate_if_team_dead && mates.is_empty()) {
                (state.at_death, state.spectating) = (true, None);
            } else {
                let current = state.spectating;
                let k = if current.is_some() {
                    state.target_killer
                } else {
                    killer
                };
                state.spectating = spectate_target(&alive, &mates, mode.is_teams, current, k);
            }
        }
    }
    let shown = ended || state.at_death;
    state.result = shown;
    let at = |p: &str| res.get(&format!("Container/{p}"));
    paint.show(res.get("Container"), true);
    for x in [
        "BlackBG",
        "Lost",
        "Timeout",
        "Placement",
        "Spectators",
        "ReportHolder",
    ] {
        paint.show(at(x), false);
    }
    // Waiting for players (`WaitingForPlayersHUD`): "Waiting for players (1/2)".
    paint.show(at("Waiting"), waiting);
    if waiting {
        let n = sim.roster().iter().filter(|r| r.connected).count();
        let max = mode.max_players;
        paint.text(at("Waiting/NumOfPlayers (TMP)"), &format!("({n}/{max})"));
    }
    // Eliminated (until the result screen).
    // `HideAllResultsScreens` once spectating starts.
    let elim = state
        .eliminated_by
        .clone()
        .filter(|_| !shown && state.spectating.is_none());
    // Animated, `EliminatedPopup` shows the two (and the dark `BlackBG`) for its 2.17 s and hides them again.
    paint.show(at("Eliminated"), elim.is_some() && !animated);
    paint.show(at("Eliminated/Container"), elim.is_some() && !animated);
    paint.show(at("BlackBG"), elim.is_some() && animated);
    if let Some((by, color)) = &elim {
        let s = crate::ui::text::format(&entry(&ui, ELIMINATED), &[color, by]);
        paint.text(at("Eliminated/Container/EliminationText (TMP)"), &s);
    }
    // The transition between the end and the result screen (`MatchWinTransition` / `...Defeat...`).
    // None in Clash (`ResultScreenManager.cs:491`): its VS screen ends the match.
    let clash = mode.game_mode_type == rusty1v1_sim::data::modes::GameModeType::Clash;
    // Animated, the clips show their holder (`m_IsActive`) while they play.
    let still = ending && !clash && !state.at_death && !animated;
    paint.show(at("WinFxHolder"), still && won);
    paint.show(at("DefeatFxHolder"), still && !won);
    // The result screen (`ResultScreenManager.ShowEndgameScreen`). A `ui.ron` without the team and
    // default boards falls back to the 1v1 board.
    paint.show(at("ResultScreensContainer"), shown);
    let kind = arena_board::board(mode);
    let bots_practice =
        ["BotsPracticeMatch", "BotsPracticeMatchFTUE"].contains(&mode.mode_name.as_str());
    let name = match kind {
        Board::Teams => TEAMS,
        Board::Default => DEFAULT,
        Board::Solo if bots_practice => BOTS_PRACTICE,
        Board::Solo => SOLO,
        Board::OneVsOne => ONE_V_ONE,
    };
    let name = if at(&format!("ResultScreensContainer/{name}")).is_some() {
        name
    } else {
        ONE_V_ONE
    };
    state.solo = (shown && matches!(name, SOLO | BOTS_PRACTICE))
        .then(|| {
            at(&format!(
                "ResultScreensContainer/{name}/LeftSidePanel/PlayerTexture"
            ))
        })
        .flatten();
    for b in [ONE_V_ONE, TEAMS, DEFAULT, SOLO, BOTS_PRACTICE] {
        paint.show(
            at(&format!("ResultScreensContainer/{b}")),
            shown && b == name,
        );
    }
    if let (true, Some(g), true) = (shown, game, matches!(name, SOLO | BOTS_PRACTICE)) {
        let b = |p: &str| at(&format!("ResultScreensContainer/{name}/{p}"));
        let panel = "LeftSidePanel/ResultPanel/BG";
        paint.text(
            b(&format!("{panel}/ModeText (TMP)")),
            &crate::menu::mode_display(&ui, &mode.mode_name),
        );
        let text = placement_text(mode, g, me, mine, &state.deaths).map_or_else(
            |((key, english), place)| {
                let t = ui.texts.entry(PLACEMENTS, key).unwrap_or(english);
                crate::ui::text::plain(&t.replace("{0}", &place.to_string()))
            },
            |r| entry(&ui, r),
        );
        paint.text(b(&format!("{panel}/ResultText (TMP)")), &text);
        paint.show(b(&format!("{panel}/LeaverBadge")), false);
        // `ShouldGainTrophiesForKills`: my kills and my team's.
        paint.show(
            b(&format!("{panel}/ElimsPanel")),
            mode.should_gain_trophies_for_kills,
        );
        let kills: u32 = sim
            .roster()
            .iter()
            .filter(|r| r.player == me || (mode.is_teams && g.team_of(r.player) == g.team_of(me)))
            .map(|r| r.kills)
            .sum();
        paint.text(
            b(&format!("{panel}/ElimsPanel/bg/ElimsCount (TMP)")),
            &kills.to_string(),
        );
        // `RankRoadResultScreen`: only for modes that count and a signed-in player (Task 14).
        let rr = format!("{panel}/RankRoadResultPanel");
        let mine =
            rusty1v1_protocol::api::results(mode, g, sim.roster(), &[(me, 0)], &state.deaths);
        let ranked = progress.as_ref().zip(mine.first()).filter(|_| counts(mode));
        paint.show(b(&rr), ranked.is_some());
        if let Some((p, r)) = ranked {
            use rusty1v1_protocol::api::progression as pr;
            let at = |x: &str| b(&format!("{rr}/{x}"));
            let place = pr::placement_gain(pr::table(), p.trophies, mode, r);
            let kills = pr::kill_gain(mode, r);
            let signed = crate::progression::signed;
            paint.text(at("PlacementTrophies/Text (TMP)"), &signed(place));
            paint.show(at("PerElimTrophies"), mode.should_gain_trophies_for_kills);
            paint.text(
                at("PerElimTrophies/PerElimHolder/Text (TMP)"),
                &signed(kills),
            );
            paint.text(at("SumTrophies/Text (TMP)"), &signed(place + kills));
            // The bar at the new trophies (shortcut: the original tweens it from the old ones after 2.5 s,
            // `_rankProgressBarAnimationDelay`, and pops `RankUpPopUp` on a new rank; neither is ported).
            let after = (p.trophies + place + kills).max(0);
            let (fill, text) = pr::bar(pr::table(), after);
            paint.show(at("RankBar/RankBarFTUE"), false);
            paint.show(at("RankBar/Content/NotificationParent"), false);
            paint.text(
                at("RankBar/Content/RankTextContainer/RankText (TMP)"),
                &text,
            );
            if let Some(mut i) =
                at("RankBar/Content/RankSprite").and_then(|e| paint.images.get_mut(e).ok())
            {
                i.image = crate::progression::icon(&server, after);
            }
            if let Some(mut n) =
                at("RankBar/Content/RankSlider/Fill").and_then(|e| paint.nodes.get_mut(e).ok())
            {
                n.right = Val::Percent((1.0 - fill) * 100.0);
            }
        }
        paint.show(b("BottomPanel/BarContainer/PlayAgain"), true);
    } else if let (true, Some(g)) = (shown, game) {
        let board = format!("ResultScreensContainer/{name}");
        let b = |p: &str| at(&format!("{board}/{p}"));
        paint.text(b("TopPanel/ResultText (TMP)"), &entry(&ui, title(mine)));
        paint.text(
            b("TopPanel/Details/ModeText (TMP)"),
            &crate::menu::mode_display(&ui, &mode.mode_name),
        );
        // Rank gain only with `ShouldUpdateRank`.
        paint.show(b("TopPanel/Details/Trophies"), mode.should_update_rank);
        // `MatchResultInfo.RankChange`: the legacy rating step, signed in only (`RatingSettings`, Task 14).
        let mine =
            rusty1v1_protocol::api::results(mode, g, sim.roster(), &[(me, 0)], &state.deaths);
        let change = progress.as_ref().zip(mine.first()).map_or(0, |(p, r)| {
            p.rating_gain(rusty1v1_protocol::api::progression::table(), mode, r)
        });
        paint.text(
            b("TopPanel/Details/Trophies/TrophyText (TMP)"),
            &crate::progression::signed(change),
        );
        let list = "MiddlePanel/LeaderboardContainer";
        if name == TEAMS {
            draw_teams(&mut paint, &b, list, mode, g, sim.roster(), me);
        } else {
            let rows = rows(mode, g, sim.roster(), me);
            let n = if name == ONE_V_ONE { 2 } else { 16 };
            for i in 0..n {
                let item = format!("{list}/ResultsLeaderboardItem ({})", i + 1);
                paint.item(&b, &item, rows.get(i));
            }
        }
        // `ShouldShowPlayAgainButton`: no party here, `DisablePlayAgain` is not set for these modes.
        paint.show(b("BottomPanel/BarContainer/PlayAgain"), true);
    }
    // The pause menu (`PausePanel.PauseGame`): the mouse was let go during the match.
    let alive = w.avatar(me).is_some_and(|a| a.alive);
    let paused =
        !grab.captured && alive && !shown && !waiting && flow.phase == crate::menu::Phase::Match;
    if paused != state.paused {
        state.paused = paused;
        if !paused {
            state.settings = false;
        }
    }
    paint.show(pause.get("Container"), state.paused && !state.settings);
    // `PartyIngameSettings.Start`: only `ActorNumber` 1 (our first player, inferred) in a party mode.
    let host = game.and_then(|g| g.players.first().copied()) == Some(me);
    paint.show(
        pause.get("Container/Container/PartyIngameSettings"),
        mode.is_special_party_mode && host,
    );
    paint.text(
        pause.get("Container/Container/PartyIngameSettings/Text"),
        "Destroy All\nBuildings",
    );
    paint.show(pause.get("Container/Container/ColorSettings"), false);
    if let Some(sp) = screens.spectate.and_then(|e| trees.get(e).ok()) {
        let placement = game.map(|g| placement(mode, g, me, &state.deaths));
        draw_spectate(&mut paint, sp, &sim, state.spectating, placement);
    }
}

/// `SpectateManager.SetScreenVisibility`, `SetSpectateTarget`, `ShowPlayerPlacement`: the spectated player's
/// name and bars, the players (solo) or teams left, the Continue button (no respawn here), "You placed: #n"
/// (`UseSoloMatchResultScreen`, solo). The target arrows are off: switching targets is not ported (inferred).
fn draw_spectate(
    paint: &mut Paint,
    sp: &Tree,
    sim: &Sim,
    target: Option<EntityId>,
    place: Option<usize>,
) {
    let w = sim.world();
    let mode = &w.cfg.mode;
    let at = |p: &str| sp.get(&format!("Container/{p}"));
    let on = target.is_some();
    paint.show(sp.get("Container"), on);
    let Some(t) = target else { return };
    let teams = mode.is_teams;
    let alive: Vec<EntityId> = w
        .avatars
        .iter()
        .filter(|a| a.alive && a.kind == rusty1v1_sim::player::AvatarKind::Human)
        .map(|a| a.id)
        .collect();
    paint.show(at("PlayerCounter"), !teams);
    paint.text(
        at("PlayerCounter/PlayersAliveCounter/CounterText (TMP)"),
        &alive.len().to_string(),
    );
    paint.show(at("TeamsCounter"), teams);
    if let Some(g) = &w.game {
        let mut left: Vec<u8> = alive.iter().filter_map(|&p| g.team_of(p)).collect();
        left.sort_unstable();
        left.dedup();
        paint.text(
            at("TeamsCounter/PlayersAliveCounter/CounterText (TMP)"),
            &left.len().to_string(),
        );
    }
    paint.show(at("SpectateTitle"), true);
    paint.show(at("Spectate"), true);
    paint.show(at("Spectate/Arrow"), false);
    paint.show(at("Spectate/Arrow (1)"), false);
    let name = sim
        .roster()
        .iter()
        .find(|r| r.player == t)
        .map_or_else(|| format!("Player {t}"), |r| r.name.clone());
    paint.text(at("Spectate/Container/PlayerName"), &name);
    if let Some(a) = w.avatar(t) {
        for (bar, v) in [("HealthBar", a.health), ("ArmorBar", a.armor)] {
            paint.text(
                at(&format!(
                    "Spectate/Container/WebStatBars/{bar}/IconTextHolder/Text (TMP)"
                )),
                &v.to_string(),
            );
        }
    }
    paint.show(at("RespawnTimerText"), false);
    paint.show(at("Continue/Container/ExitButton"), true);
    let solo = mode.use_solo_match_result_screen && !mode.respawn_on_death && !teams;
    paint.show(at("Placement"), solo);
    if let Some(n) = place {
        paint.text(at("Placement/CounterText (TMP)"), &format!("#{n}"));
    }
}

/// `TeamsLeaderboardManager.DisplayResults`: team `k` in `Row{k / 2 + 1}/TeamResultItem ({k % 2 + 1})`
/// (`_leaderboardRows`, `_leaderboardItems`), `TeamLeaderboardItem.InitTeamItem`: the header in the
/// team's UI colour, "<colour> Team", winner / tie by the result of its first player; then its players.
fn draw_teams(
    paint: &mut Paint,
    b: &dyn Fn(&str) -> Option<Entity>,
    list: &str,
    mode: &ModeInfo,
    g: &Match,
    roster: &[RosterEntry],
    me: EntityId,
) {
    let teams = team_rows(mode, g, roster, me);
    for k in 0..4 {
        let row = format!("{list}/Row{}", k / 2 + 1);
        let item = format!("{row}/TeamResultItem ({})", k % 2 + 1);
        let team = teams.get(k);
        if k % 2 == 0 {
            paint.show(b(&row), team.is_some());
        }
        paint.show(b(&item), team.is_some());
        let Some((t, players)) = team else { continue };
        let color = arena_board::team_color_index(mode, g, *t as usize, me);
        let p = |x: &str| b(&format!("{item}/{x}"));
        paint.tint(p("TopBar"), arena_board::color(color, true));
        paint.text(p("TopBar/TeamText (TMP)"), &arena_board::team_name(color));
        let result = players.first().map_or(MatchResult::None, |r| r.result);
        paint.show(p("TopBar/Winner"), result == MatchResult::Win);
        paint.show(p("TopBar/Tie"), result == MatchResult::Tie);
        for j in 0..8 {
            let at = format!("{item}/PlayerList/ResultsLeaderboardItem ({})", j + 1);
            paint.item(b, &at, players.get(j));
        }
    }
}

fn clicks(
    mut clicked: MessageReader<Clicked>,
    mut leave: MessageWriter<Leave>,
    mut state: ResMut<MatchUi>,
    mut flow: ResMut<Flow>,
    mut controls: ResMut<crate::input::Controls>,
    mut bp: ResMut<crate::bp_results::BpResults>,
) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            // `MoveToBattlePassScreen` (the boards' Continue): the unranked progress screen first, signed in and for
            // a mode that counts (`bp_results.rs`), else `ExitGameSession`.
            ("results", "Continue") => {
                if !bp.take_continue() {
                    leave.write(Leave::ToLobby);
                }
            }
            ("results", "Exit") => {
                leave.write(Leave::ToLobby);
            }
            ("results", "PlayAgain") => {
                leave.write(Leave::PlayAgain);
            }
            // `OnExitSpectatePressed` → `ExitSpectate` → the result screen (the teammate-alive popup of
            // ranked team matches is not ported, inferred).
            ("spectate", "ExitButton") => {
                (state.at_death, state.spectating) = (true, None);
            }
            ("pause", "ExitButton") => {
                leave.write(Leave::ToLobby);
            }
            ("pause", "ClickToResumeArea") => state.grab = true,
            ("pause", "PartyIngameSettings") => {
                controls.observe(crate::input::Action::ClearBuilds, false, true);
            }
            ("pause", "Settings") => {
                state.settings = true;
                flow.show_settings_over_match(true);
            }
            ("top_panel", "BackButton" | "HomeButton") if state.settings => {
                state.settings = false;
                flow.show_settings_over_match(false);
            }
            _ => {}
        }
    }
}

/// Escape on the result screen is Continue (`ResultScreenManager.Update`); the result screen and the
/// pause menu need the mouse.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<MatchUi>,
    mut leave: MessageWriter<Leave>,
    mut cursor: Query<&mut CursorOptions>,
) {
    // Spectating needs the mouse for Continue (inferred: the original's PC cursor there is not known);
    // Escape is Continue, as Android's back key (`SpectateManager.Update`).
    if state.spectating.is_some() && keys.just_pressed(KeyCode::Escape) {
        (state.at_death, state.spectating) = (true, None);
    }
    if state.result || state.spectating.is_some() {
        for mut c in &mut cursor {
            if c.grab_mode != CursorGrabMode::None {
                c.grab_mode = CursorGrabMode::None;
                c.visible = true;
            }
        }
        if keys.just_pressed(KeyCode::Escape) && state.result {
            leave.write(Leave::ToLobby);
        }
    }
    if state.grab {
        state.grab = false;
        for mut c in &mut cursor {
            c.grab_mode = CursorGrabMode::Locked;
            c.visible = false;
        }
    }
}

pub struct MatchUiPlugin;

impl Plugin for MatchUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MatchUi>()
            .init_resource::<SlowMotion>()
            // Before the clocks advance: this frame's game time already runs at the new speed.
            .add_systems(First, slow_motion.before(bevy::time::TimeSystems))
            .add_systems(
                Update,
                transition
                    .after(update)
                    .before(crate::scene::SceneSet::Frame)
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            )
            .add_systems(Update, spawn.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (clicks, update, keys)
                    .chain()
                    // After the tick brings the frame's events and before `fx::events` takes them
                    // (`SceneSet::Frame`): the deaths, the eliminated banner and the result at my death
                    // read them.
                    .after(crate::scene::SceneSet::Sync)
                    .before(crate::scene::SceneSet::Frame)
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Ui>),
            )
            .add_systems(
                Update,
                solo_stage
                    .after(update)
                    .run_if(resource_exists::<crate::skins::Skins>),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_sim::game::Outcome;

    #[test]
    fn the_slow_motion_and_the_transition_follow_the_original() {
        // `_slowMotionCurve` at its keys: 0.099 at the start, 0.373 at 0.803 x 1.5 s, then 1 from 1.5 s on.
        assert!((time_scale(0.0) - 0.099_060_06).abs() < 1e-6);
        assert!((time_scale(0.802_934_1 * 1.5) - 0.372_910_35).abs() < 1e-5);
        assert_eq!(time_scale(1.5), 1.0);
        // Half way (curve time 0.5): Hermite between the first two keys, s = 0.5 / 0.80293 = 0.62272,
        // h00 = 0.31962, h01 = 0.68038, h11 = s^3 - s^2 = -0.14630 (x the span 0.80293 x the in slope 0.98195):
        // 0.31962 x 0.09906 + 0.68038 x 0.37291 - 0.14630 x 0.80293 x 0.98195 = 0.17003.
        assert!(
            (time_scale(0.75) - 0.170_031).abs() < 1e-4,
            "{}",
            time_scale(0.75)
        );
        // `WinFx` (2.8833 s) plays its first half in 1.5 s: speed 2.8833 / 3 = 0.9611, then 1.
        assert!((transition_speed(2.883_333, 0.5) - 0.961_111).abs() < 1e-5);
        assert_eq!(transition_speed(2.883_333, 1.5), 1.0);
    }

    #[test]
    fn the_bumpers_step_through_the_living_by_id() {
        // [5, 2, 9] sorted is [2, 5, 9]: after 5 comes 9, after 9 wraps to 2, before 2 wraps to 9.
        let list = [5, 2, 9];
        assert_eq!(spectate_step(&list, 5, false), Some(9));
        assert_eq!(spectate_step(&list, 9, false), Some(2));
        assert_eq!(spectate_step(&list, 2, true), Some(9));
        // A target no longer in the list (index -1): forward the first, back the last.
        assert_eq!(spectate_step(&list, 7, false), Some(2));
        assert_eq!(spectate_step(&list, 7, true), Some(9));
        assert_eq!(spectate_step(&[], 7, false), None);
    }

    fn entry(player: EntityId, name: &str, kills: u32, deaths: u32) -> RosterEntry {
        RosterEntry {
            player,
            name: name.into(),
            skin: String::new(),
            pickaxe: String::new(),
            champion: String::new(),
            kills,
            deaths,
            connected: true,
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn results_count_like_the_original() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("1v1").unwrap();
        let won = Outcome {
            winners: vec![1],
            tie: false,
            timed_out: false,
        };
        assert_eq!(result_of(m, Some(&won), 1, false), MatchResult::Win);
        assert_eq!(result_of(m, Some(&won), 0, false), MatchResult::Loss);
        assert_eq!(
            result_of(m, Some(&won), 1, true),
            MatchResult::Loss,
            "left mid-game"
        );
        let tie = Outcome {
            winners: vec![0, 1],
            tie: true,
            timed_out: true,
        };
        assert_eq!(result_of(m, Some(&tie), 0, false), MatchResult::Tie);
        let practice = data.modes.mode("Practice").unwrap();
        assert_eq!(result_of(practice, Some(&won), 1, false), MatchResult::None);
        assert!(!counts(m), "1v1 is a custom game");
        assert!(!counts(practice));
        assert!(counts(data.modes.mode("1v1_Competitive").unwrap()));
        let mut g = Match::new();
        g.players = vec![0, 1];
        g.scores = vec![(0, 0), (1, 1)];
        g.outcome = Some(won);
        let roster = [entry(0, "Ann", 0, 1), entry(1, "Bob", 1, 0)];
        // I am 0: the other is Red (index 0), I am Blue (8).
        let r = rows(m, &g, &roster, 0);
        let view = |r: &Row| (r.name.clone(), r.details.clone(), r.result, r.color);
        assert_eq!(
            view(&r[0]),
            ("Bob".into(), "(1/0)".into(), MatchResult::Win, 0)
        );
        assert_eq!(
            view(&r[1]),
            ("Ann".into(), "(0/1)".into(), MatchResult::Loss, 8)
        );
    }

    /// Task 12 reported a Zone Wars board titled "Defeat" for the winner (`docs/port/modes-clashmaps.md` §6.7):
    /// City_ZoneWars_Custom as in that run (Bravo joins first, Alpha shoots Bravo down), played through the sim
    /// to the result screen. The winner's title is "Victory!", the loser's "Defeat", on the default board; the
    /// team and 1v1 boards take the same title (`title`).
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_zone_wars_winner_reads_victory_and_the_loser_defeat() {
        use rusty1v1_sim::game::Phase;
        use rusty1v1_sim::{PlayerInput, SimEvent, World};
        let data = crate::sim::tests::data();
        let play = |mode: &str, seed: u64| {
            let mut w = World::new(&data, mode, seed).unwrap();
            w.game.as_mut().unwrap().expected = 2;
            let mut ev = Vec::new();
            let (bravo, alpha) = (w.add_player(&mut ev), w.add_player(&mut ev));
            let idle = |w: &World, p: EntityId| {
                let a = w.avatar(p).unwrap();
                PlayerInput {
                    player: p,
                    yaw: a.yaw,
                    pitch: a.pitch,
                    ..Default::default()
                }
            };
            let mut ended = false;
            for t in 0..2000 {
                let started = matches!(w.game.as_ref().unwrap().phase, Phase::InProgress { .. });
                let mut cmd = vec![idle(&w, bravo), idle(&w, alpha)];
                if started && w.avatar(bravo).unwrap().alive {
                    // Bravo 3 m in front of Alpha with 1 health left; Alpha fires its slot 1.
                    let a = w.avatar(alpha).unwrap();
                    let at = a.pos + bevy::math::Vec3::new(-a.yaw.sin(), 0.0, -a.yaw.cos()) * 3.0;
                    let b = &mut w.avatars[bravo as usize];
                    (b.pos, b.vel, b.health, b.armor, b.immune_ticks) =
                        (at, bevy::math::Vec3::ZERO, 1, 0, 0);
                    let (yaw, pitch) = w.look_to(alpha, at + bevy::math::Vec3::Y).unwrap();
                    cmd[1] = PlayerInput {
                        yaw,
                        pitch,
                        fire: t % 2 == 0,
                        slot: Some(1),
                        ..cmd[1]
                    };
                }
                let events: Vec<SimEvent> = w.step(&cmd);
                ended |= w.game.as_ref().unwrap().phase == Phase::Ended;
                if ended && events.is_empty() {
                    break;
                }
            }
            assert!(ended, "{mode}: the match ended");
            let g = w.game.clone().unwrap();
            let mode = w.cfg.mode.clone();
            let t = |p| title(result_of(&mode, g.outcome.as_ref(), p, false));
            (
                crate::arena_board::board(&mode),
                t(alpha),
                t(bravo),
                w.state_hash(),
            )
        };
        let (board, alpha, bravo, h) = play("City_ZoneWars_Custom", 11);
        assert_eq!(board, crate::arena_board::Board::Default);
        assert_eq!((alpha, bravo), (VICTORY, DEFEAT));
        assert_eq!(
            h,
            play("City_ZoneWars_Custom", 11).3,
            "same seed, same state"
        );
        // The other boards: 1v1 (`1v1`) and the solo board's two-player title (`1v1_Competitive`'s is 1v1).
        for mode in ["1v1", "1v1_Competitive"] {
            let (_, alpha, bravo, _) = play(mode, 11);
            assert_eq!((alpha, bravo), (VICTORY, DEFEAT), "{mode}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_team_board_groups_players_by_team() {
        let data = crate::sim::tests::data();
        let m = data.modes.mode("2v2").unwrap();
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        g.teams = vec![(0, 0), (1, 1), (2, 1), (3, 0)];
        g.team_scores = vec![2, 0];
        g.scores = vec![(0, 1), (1, 0), (2, 0), (3, 1)];
        g.outcome = Some(Outcome {
            winners: vec![0, 3],
            tie: false,
            timed_out: false,
        });
        let roster: Vec<RosterEntry> = (0..4).map(|p| entry(p, "P", 0, 0)).collect();
        let t = team_rows(m, &g, &roster, 1);
        assert_eq!(t.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 1]);
        assert!(t[0].1.iter().all(|r| r.result == MatchResult::Win));
        // I am on team 1 (Blue); team 0 is Red.
        assert_eq!(t[0].1[0].color, 0);
        assert_eq!(t[1].1[0].color, 8);
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn spectating_follows_the_killer_or_the_team() {
        let alive = [1, 3, 5, 6];
        // Solo: the killer while alive, else the next living player.
        assert_eq!(spectate_target(&alive, &[], false, None, Some(5)), Some(5));
        assert_eq!(spectate_target(&alive, &[], false, None, Some(2)), Some(1));
        assert_eq!(
            spectate_target(&alive, &[], false, Some(5), Some(1)),
            Some(5)
        );
        // The target died: its killer, else the next after it.
        assert_eq!(
            spectate_target(&alive, &[], false, Some(4), Some(6)),
            Some(6)
        );
        assert_eq!(spectate_target(&alive, &[], false, Some(4), None), Some(5));
        // Teams with a teammate alive: the teammates, never the killer.
        assert_eq!(spectate_target(&alive, &[3], true, None, Some(5)), Some(3));
        assert_eq!(spectate_target(&[], &[], false, None, None), None);
        let data = crate::sim::tests::data();
        for m in [
            "Showdown",
            "Showdown_Duos",
            "BotsPracticeMatch",
            "MiniBattleRoyale",
        ] {
            assert!(ends_on_death(data.modes.mode(m).unwrap()), "{m}");
        }
        for m in ["1v1", "Practice"] {
            assert!(!ends_on_death(data.modes.mode(m).unwrap()), "{m}");
        }
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn solo_placements_follow_death_times() {
        let data = crate::sim::tests::data();
        let br = data.modes.mode("Showdown").unwrap();
        let mut g = Match::new();
        g.players = vec![0, 1, 2, 3];
        let deaths = [(0, 5), (1, 10), (2, 20)];
        let places: Vec<usize> = (0..4).map(|p| placement(br, &g, p, &deaths)).collect();
        assert_eq!(
            places,
            [4, 3, 2, 1],
            "the living first, then the latest death"
        );
        // Two players: the result itself, not a placement (`GetPlacementText`).
        let one = data.modes.mode("1v1_Competitive").unwrap();
        g.players = vec![0, 1];
        assert_eq!(
            placement_text(one, &g, 0, MatchResult::Win, &[]),
            Ok(VICTORY)
        );
        g.players = vec![0, 1, 2];
        assert_eq!(
            placement_text(br, &g, 1, MatchResult::Loss, &[(1, 3)]),
            Err((SOLO_PLACEMENT, 3))
        );
    }
}
