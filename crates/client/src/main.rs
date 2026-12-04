//! rusty1v1: the Bevy client. It turns input into `PlayerInput`, steps the authoritative sim at
//! its fixed rate and draws the `World` and `SimEvent`s (`docs/port/client.md`).
#![forbid(unsafe_code)]

#[cfg(all(feature = "dev", not(target_os = "linux")))]
compile_error!("the `dev` feature (Bevy dynamic linking) is for native Linux only");

mod boot;
mod cli;
mod input;
mod sim;

use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::prelude::*;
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
    let mut app = App::new();
    app.register_asset_source("data", AssetSourceBuilder::platform_default(&data, None))
        .add_plugins(DefaultPlugins.set(AssetPlugin { file_path: assets, meta_check: AssetMetaCheck::Never, ..default() }))
        .insert_resource(boot::MatchSetup { mode: cli.mode, seed: cli.seed, script })
        .init_resource::<input::Look>()
        .add_plugins(boot::BootPlugin);
    app
}
