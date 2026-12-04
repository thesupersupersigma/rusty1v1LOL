//! rusty1v1: the Bevy client. It turns input into `PlayerInput`, steps the authoritative sim at
//! its fixed rate and draws the `World` and `SimEvent`s (`docs/port/client.md`).
#![forbid(unsafe_code)]

#[cfg(all(feature = "dev", not(target_os = "linux")))]
compile_error!("the `dev` feature (Bevy dynamic linking) is for native Linux only");

mod boot;
mod capture;
mod cli;
mod edit;
mod fx;
mod hud;
mod input;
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
    let cli = match cli::parse(std::env::args().skip(1)) {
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
    let lockstep = cli.lockstep();
    let (width, height) = cli.window.unwrap_or((1280, 720));
    let window = Window {
        title: "rusty1v1LOL".into(),
        resolution: (width, height).into(),
        present_mode: if lockstep {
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
    if lockstep || script.is_some() {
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
                    synchronous_pipeline_compilation: lockstep,
                    ..default()
                }),
        )
        .insert_resource(boot::MatchSetup {
            mode: cli.mode,
            seed: cli.seed,
            script,
        })
        .insert_resource(scene::Lockstep(lockstep))
        .insert_resource(capture::Capture::new(cli.screenshots, cli.exit_at))
        .add_plugins((
            boot::BootPlugin,
            input::InputPlugin,
            scene::ScenePlugin,
            pieces::PiecesPlugin,
            edit::EditPlugin,
            fx::FxPlugin,
            hud::HudPlugin,
            capture::CapturePlugin,
        ))
        .add_systems(FixedUpdate, tick.run_if(resource_exists::<sim::Sim>));
    if lockstep {
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    }
    app
}

/// One sim tick at the sim's fixed rate.
fn tick(
    mut sim: ResMut<sim::Sim>,
    mut controls: ResMut<input::Controls>,
    look: Res<input::Look>,
    capture: Res<capture::Capture>,
) {
    if !capture.finished(sim.world.tick) {
        let input = controls.take(look.yaw, look.pitch);
        sim.step(input);
    }
}
