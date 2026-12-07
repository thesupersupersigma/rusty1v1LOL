//! rusty1v1: the Bevy client. It turns input into `PlayerInput`, steps the authoritative sim at
//! its fixed rate and draws the `World` and `SimEvent`s (`docs/port/client.md`).
#![forbid(unsafe_code)]

#[cfg(all(feature = "dev", not(target_os = "linux")))]
compile_error!("the `dev` feature (Bevy dynamic linking) is for native Linux only");

mod boot;
mod capture;
mod cli;
mod debug;
mod edit;
mod fx;
mod hud;
mod input;
mod net;
mod pieces;
mod scene;
mod sim;

use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::PresentMode;
use bevy::winit::WinitSettings;
use rusty1v1_sim::script::Scenario;

fn main() -> AppExit {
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
    let script = match cli.script.as_deref().map(read_script).transpose() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("rusty1v1: {e}");
            return AppExit::from_code(2);
        }
    };
    app(cli, script).run()
}

fn read_script(path: &std::path::Path) -> Result<Scenario, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn app(cli: cli::Cli, script: Option<Scenario>) -> App {
    let (assets, data) = boot::roots(cli.assets.as_deref());
    let (lockstep, capturing, online) = (cli.lockstep(), cli.capturing(), cli.connect.is_some());
    let (width, height) = cli.window.unwrap_or((1280, 720));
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

    let mut app = App::new();
    // Unattended runs must not be throttled for lacking focus.
    if capturing || script.is_some() {
        app.insert_resource(WinitSettings::continuous());
    }
    app.register_asset_source("data", AssetSourceBuilder::platform_default(&data, None))
        .add_plugins(
            DefaultPlugins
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
        )
        .insert_resource(boot::MatchSetup {
            mode: cli.mode,
            seed: cli.seed,
            script,
            connect: cli.connect,
            name: cli.name.unwrap_or_else(|| "Player".into()),
            netsim: cli.netsim,
        })
        .insert_resource(scene::Lockstep(lockstep))
        .insert_resource(capture::Capture::new(cli.screenshots, cli.exit_at))
        .insert_resource(debug::Recorder::new(cli.record))
        .add_plugins((
            boot::BootPlugin,
            input::InputPlugin,
            scene::ScenePlugin,
            pieces::PiecesPlugin,
            edit::EditPlugin,
            fx::FxPlugin,
            hud::HudPlugin,
            capture::CapturePlugin,
            net::NetPlugin,
            debug::DebugPlugin,
        ))
        .add_systems(
            Update,
            tick.before(scene::SceneSet::Sync)
                .run_if(resource_exists::<sim::Sim>),
        );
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

/// The sim ticks due this frame, at the sim's fixed rate (`Sim::advance`).
fn tick(
    time: Res<Time<Virtual>>,
    mut sim: ResMut<sim::Sim>,
    mut controls: ResMut<input::Controls>,
    look: Res<input::Look>,
    capture: Res<capture::Capture>,
) {
    sim.advance(time.delta(), capture.exit_at(), || {
        controls.take(look.yaw, look.pitch)
    });
}
