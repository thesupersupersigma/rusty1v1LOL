//! rusty1v1: the Bevy client. It turns input into `PlayerInput`, steps the authoritative sim at
//! its fixed rate and draws the `World` and `SimEvent`s (`docs/port/client.md`). A library, so
//! another binary can add its own plugins and game modes (`docs/port/external-modes.md`).
#![forbid(unsafe_code)]

#[cfg(all(feature = "dev", not(target_os = "linux")))]
compile_error!("the `dev` feature (Bevy dynamic linking) is for native Linux only");

mod ability_art;
mod ability_fx_combust;
mod ability_fx_defence;
mod ability_fx_mobility;
mod ability_fx_offence;
mod account;
mod account_dialog;
mod arena_board;
mod arena_hud;
mod audio;
mod autopilot;
mod ball_view;
mod battle_pass;
mod boot;
mod boxes;
mod bp_results;
mod br_view;
mod building_fx;
mod capture;
mod champions;
mod character;
mod choose_mode;
mod clash_view;
mod cli;
mod currency;
mod debug;
mod edit;
mod emote_view;
mod events;
pub mod external;
mod flying_icons;
mod fx;
mod hud;
mod hud_fx;
mod input;
mod items_view;
#[cfg(not(target_arch = "wasm32"))]
mod join;
mod leaderboards;
mod lobby_player;
mod locker;
mod matchui;
mod menu;
mod net;
mod news;
mod oauth;
mod pad;
mod particles;
mod pieces;
mod profile;
mod profile_screen;
mod progression;
mod quests;
mod render20;
mod roulette;
mod scene;
mod settings;
#[cfg(not(target_arch = "wasm32"))]
mod setup;
#[cfg(windows)]
mod shortcuts;
mod sim;
mod skin_fx;
mod skins;
mod social;
mod spin_results;
mod spins;
mod storm;
mod toon;
mod training_view;
mod ui;
mod wallet;
mod warmup;
mod weapon_fx;
#[cfg(not(target_arch = "wasm32"))]
mod window_fit;
mod zombies_view;
mod zone_view;

use bevy::app::PluginGroupBuilder;
use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::PresentMode;
use bevy::winit::WinitSettings;
use rusty1v1_sim::script::Scenario;

pub use cli::{parse, Cli};
pub use external::{
    Bounce, ExternalMode, GameModes, GroupId, HudMask, LiveEventEnd, LiveEventView, Locomotion,
    MatchGate, PlayerHook, Push, Swim, WorldSetup,
};
pub use menu::{Flow, Leave, Phase};
pub use sim::Sim;

/// Code run on the client's `App` while it is built.
pub type AppHook = Box<dyn FnOnce(&mut App)>;

/// What another binary adds to the client (`docs/port/external-modes.md`).
pub struct ClientHooks {
    /// Run on the bare `App` before the client's asset sources and `DefaultPlugins`: register an
    /// asset source, or initialise a task pool (e.g. a bigger thread stack) before `TaskPoolPlugin` does.
    pub before_default_plugins: Vec<AppHook>,
    /// Changes `DefaultPlugins` after the client's Asset, Window and Render settings.
    pub default_plugins: fn(PluginGroupBuilder) -> PluginGroupBuilder,
    /// Run after every client plugin is added.
    pub plugins: Vec<AppHook>,
    /// The data folder when `--data` is not given (instead of the one next to the binary or in this repo).
    pub data: Option<std::path::PathBuf>,
}

impl Default for ClientHooks {
    fn default() -> Self {
        Self {
            before_default_plugins: Vec::new(),
            default_plugins: |g| g,
            plugins: Vec::new(),
            data: None,
        }
    }
}

/// The `rusty1v1` binary: the command line, then [`app`].
pub fn main(hooks: ClientHooks) -> AppExit {
    let parsed = cli::parse(std::env::args().skip(1));
    #[cfg(target_arch = "wasm32")]
    let parsed = parsed.map(cli::from_page);
    let cli = match parsed {
        Ok(c) => c,
        Err(e) => {
            eprintln!("rusty1v1: {e}\n{}", cli::USAGE);
            return AppExit::from_code(2);
        }
    };
    if cli.help {
        println!("{}", cli::USAGE);
        return AppExit::Success;
    }
    if let Err(e) = checked(&cli) {
        eprintln!("rusty1v1: {e}");
        return AppExit::from_code(2);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(game) = &cli.setup {
        return setup::headless(game, cli.repair);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(to) = &cli.save_zip {
        return setup::save_headless(to);
    }
    app(cli, hooks).run()
}

/// `--script` read and `--auto` parsed.
type Checked = (Option<Scenario>, Option<Vec<autopilot::Step>>);

fn checked(cli: &Cli) -> Result<Checked, String> {
    let auto = cli.auto.as_deref().map(autopilot::parse).transpose()?;
    let script = cli.script.as_deref().map(read_script).transpose()?;
    Ok((script, auto))
}

fn read_script(path: &std::path::Path) -> Result<Scenario, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The client's `App`, ready to run. Panics on a bad `--script` or `--auto` ([`main`] says why instead).
pub fn app(cli: Cli, hooks: ClientHooks) -> App {
    let (script, auto) = checked(&cli).unwrap_or_else(|e| panic!("rusty1v1: {e}"));
    let data = cli.data.as_deref().or(hooks.data.as_deref());
    let (assets, data) = boot::roots(cli.assets.as_deref(), data);
    // Decided before the App is built: the roots above are where the setup's files will be.
    #[cfg(not(target_arch = "wasm32"))]
    let setup = setup::wanted(&cli, hooks.data.is_some(), &assets, &data);
    let (lockstep, capturing, online) = (cli.lockstep(), cli.capturing(), cli.connect.is_some());
    let unattended = capturing || script.is_some();
    let (width, height) = cli.window.unwrap_or((1280, 720));
    #[cfg(not(target_arch = "wasm32"))]
    let fit_window = cli.window.is_none() && !unattended;
    let window = Window {
        title: "rusty1v1LOL".into(),
        resolution: (width, height).into(),
        present_mode: if capturing {
            PresentMode::AutoNoVsync
        } else {
            PresentMode::AutoVsync
        },
        // Web: draw into the page's canvas and keep the browser's shortcuts off the game keys.
        canvas: Some("#game".into()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        ..default()
    };

    // Unattended runs keep the player's own profile out of it.
    let store = profile::store(cli.capturing() || auto.is_some());
    let mut player = profile::Profile::load(store.0.as_ref());
    if let Some(s) = &cli.server {
        player.server.clone_from(s);
    }
    let menus = cli.menus();
    let mut app = App::new();
    hooks
        .before_default_plugins
        .into_iter()
        .for_each(|f| f(&mut app));
    if let Some(steps) = auto {
        app.insert_resource(autopilot::Autopilot::new(steps));
    }
    // Unattended runs must not be throttled for lacking focus.
    if unattended {
        app.insert_resource(WinitSettings::continuous());
    }
    app.register_asset_source("data", AssetSourceBuilder::platform_default(&data, None))
        .add_plugins((hooks.default_plugins)(
            DefaultPlugins
                .build()
                .set(AssetPlugin {
                    file_path: assets,
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                // A screenshot must not catch pipelines that are still compiling.
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: capturing,
                    ..default()
                }),
        ))
        .insert_resource(boot::MatchSetup {
            mode: cli.mode,
            seed: cli.seed,
            script,
            connect: cli.connect,
            name: cli
                .name
                .or_else(|| player.name.clone())
                .unwrap_or_else(|| "Player".into()),
            skin: cli.skin.clone().or_else(|| player.skin.clone()),
            cli_skin: cli.skin,
            pickaxe: player.pickaxe.clone(),
            champion: cli.champion.clone().or_else(|| player.champion.clone()),
            cli_champion: cli.champion,
            champion_level: cli.champion_level,
            netsim: cli.netsim,
            capsules: cli.capsules,
            menus,
        })
        .insert_resource(player)
        .insert_resource(store)
        .insert_resource(scene::Lockstep(lockstep))
        .insert_resource(scene::HeldCamera(cli.camera.map(|(p, yaw, pitch)| {
            Transform::from_translation(p.into()).with_rotation(
                input::Look {
                    yaw: yaw.to_radians(),
                    pitch: pitch.to_radians(),
                }
                .rotation(),
            )
        })))
        .insert_resource(capture::Capture::new(cli.screenshots, cli.exit_at))
        .insert_resource(debug::Recorder::new(cli.record))
        .insert_resource(cli.without)
        .add_plugins((
            boot::BootPlugin,
            input::InputPlugin,
            scene::ScenePlugin,
            pieces::PiecesPlugin,
            edit::EditPlugin,
            fx::FxPlugin,
            hud::HudPlugin,
            hud_fx::HudFxPlugin,
            capture::CapturePlugin,
            character::CharacterPlugin,
            skins::SkinsPlugin,
            toon::ToonPlugin,
            net::NetPlugin,
            debug::DebugPlugin,
        ))
        // Task 20: building, skin and ability visuals.
        .add_plugins((
            building_fx::BuildingFxPlugin,
            skin_fx::SkinFxPlugin,
            ability_fx_combust::AbilityFxCombustPlugin,
        ))
        .add_plugins(wallet::WalletPlugin)
        // Task 20: the scenes' light, shadows and sky.
        .add_plugins(render20::Render20Plugin)
        // Task 17 B2: the battle pass, daily spins, the top panel's currencies.
        .add_plugins((
            battle_pass::BattlePassPlugin,
            spins::SpinsPlugin,
            currency::CurrencyPlugin,
        ))
        // Task 18: loot boxes, the roulette, the battle pass XP on the result screens.
        .add_plugins((
            boxes::BoxesPlugin,
            roulette::RoulettePlugin,
            spin_results::SpinResultsPlugin,
            flying_icons::FlyingIconsPlugin,
            bp_results::BpResultsPlugin,
        ))
        .add_plugins(account_dialog::AccountDialogPlugin)
        .add_plugins((
            ui::UiPlugin,
            menu::MenuPlugin,
            matchui::MatchUiPlugin,
            arena_hud::ArenaHudPlugin,
            choose_mode::ChooseModePlugin,
            profile::ProfilePlugin,
            profile_screen::ProfileScreenPlugin,
            account::AccountPlugin,
            progression::ProgressionPlugin,
            autopilot::AutopilotPlugin,
            settings::SettingsPlugin,
            locker::LockerPlugin,
            zone_view::ZoneViewPlugin,
            clash_view::ClashViewPlugin,
            warmup::WarmupPlugin,
        ))
        // Wave 2's families (Task 12).
        .add_plugins((
            items_view::ItemsViewPlugin,
            training_view::TrainingViewPlugin,
            zombies_view::ZombiesViewPlugin,
            br_view::BrViewPlugin,
        ))
        .add_plugins((
            ball_view::BallViewPlugin,
            emote_view::EmoteViewPlugin,
            quests::QuestsPlugin,
            social::SocialPlugin,
            lobby_player::LobbyPlayerPlugin,
            ability_fx_offence::AbilityFxOffencePlugin,
            ability_fx_mobility::AbilityFxMobilityPlugin,
            champions::ChampionsPlugin,
        ))
        .add_plugins((
            ability_fx_defence::AbilityFxDefencePlugin,
            ability_art::AbilityArtPlugin,
            audio::AudioPlugin,
            weapon_fx::WeaponFxPlugin,
            news::NewsPlugin,
            leaderboards::LeaderboardsPlugin,
            events::EventsPlugin,
            external::ExternalModesPlugin,
        ))
        .add_systems(
            Update,
            tick.before(scene::SceneSet::Sync)
                .run_if(resource_exists::<sim::Sim>),
        );
    // Join by address: native only (the web build plays on its page's server).
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins((join::JoinPlugin, setup::SetupPlugin));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(s) = setup {
        app.insert_resource(s).insert_resource(boot::Held);
        if !unattended {
            app.insert_resource(setup::calm());
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if fit_window {
        app.add_plugins(window_fit::WindowFitPlugin);
    }
    hooks.plugins.into_iter().for_each(|f| f(&mut app));
    if lockstep {
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    }
    // Online the server keeps time: a slow frame must catch up on every tick, not lose game time
    // to Bevy's default 250 ms cap.
    if online {
        app.add_systems(Startup, |mut t: ResMut<Time<Virtual>>| {
            t.set_max_delta(std::time::Duration::from_secs(1));
        });
    }
    app
}

/// Frames in a row under [`WARM_FRAME`] since the match started, and the real time waited; the
/// game clock starts after [`WARM_FRAMES`] such frames, or after [`WARM_LIMIT`] on a machine that
/// never draws that fast. The first frames draw the arena for the first time (uploads, shader
/// compilation: seconds on a software GPU); that hitch stays behind the "Starting..." text instead
/// of freezing the game and making it catch up.
#[derive(Resource, Default)]
struct Warm(u32, std::time::Duration);
const WARM_FRAMES: u32 = 5;
const WARM_FRAME: std::time::Duration = std::time::Duration::from_millis(100);
const WARM_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The sim ticks due this frame, at the sim's fixed rate (`Sim::advance`).
#[allow(clippy::too_many_arguments)]
fn tick(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    real: Res<Time<Real>>,
    lockstep: Res<scene::Lockstep>,
    mut warm: Local<Warm>,
    screen: Query<Entity, With<boot::LoadingText>>,
    mut sim: ResMut<sim::Sim>,
    mut controls: ResMut<input::Controls>,
    look: Res<input::Look>,
    capture: Res<capture::Capture>,
    props: Query<(), With<scene::PropMesh>>,
    skins: Option<Res<skins::Skins>>,
    (gate, mut texts, mut held): (
        Res<external::MatchGate>,
        Query<&mut Text, With<boot::LoadingText>>,
        Local<bool>,
    ),
) {
    // Every match warms up again (Play again opens a new room, perhaps on another map).
    if sim.is_added() {
        *warm = Warm::default();
    }
    // A mode still getting ready (`MatchGate`): the clock stands still and its reason shows.
    if let Some(why) = gate.reason() {
        if texts.is_empty() {
            commands.spawn(boot::loading_text(why));
        }
        for mut t in &mut texts {
            if t.0 != why {
                t.0 = why.to_owned();
            }
        }
        *warm = Warm::default();
        *held = true;
        sim.advance(std::time::Duration::ZERO, Some(0), default);
        return;
    }
    // Released: lockstep runs have no warm-up to take the text away.
    if std::mem::take(&mut *held) && lockstep.0 {
        screen.iter().for_each(|e| commands.entity(e).despawn());
    }
    // The map's art and the roster's skins first (they load with the match, `skins.rs`): no time
    // limit, a failed file stops waiting too.
    let skins_loading =
        skins.is_some_and(|s| s.any_loading(sim.roster().iter().map(|r| r.skin.as_str())));
    if !lockstep.0 && warm.0 < WARM_FRAMES && (!props.is_empty() || skins_loading) {
        sim.advance(std::time::Duration::ZERO, Some(0), default);
        return;
    }
    if !lockstep.0 && warm.0 < WARM_FRAMES {
        warm.0 = if real.delta() < WARM_FRAME {
            warm.0 + 1
        } else {
            0
        };
        warm.1 += real.delta();
        if warm.1 >= WARM_LIMIT {
            warm.0 = WARM_FRAMES;
        }
        if warm.0 == WARM_FRAMES {
            info!("playing");
            screen.iter().for_each(|e| commands.entity(e).despawn());
        }
        // The clock stands still; the network is read.
        sim.advance(std::time::Duration::ZERO, Some(0), default);
        return;
    }
    // The match end's slow motion slows the game clock (`matchui::slow_motion`), not the sim: its ticks keep
    // real time, as the server does.
    let dt = time.delta().div_f64(time.relative_speed_f64().max(1e-3));
    sim.advance(dt, capture.exit_at(), || {
        controls.take(look.yaw, look.pitch)
    });
}
