//! Another binary built on the client: it adds its own plugin through `ClientHooks` and quits once
//! the menu is up. `cargo run -p rusty1v1-client --example extra_plugin -- --server ws://127.0.0.1:<port>/ws`
//! (`docs/port/external-modes.md`).
use bevy::prelude::*;
use rusty1v1_client::{ClientHooks, Flow, Phase};

struct ExtraPlugin;

impl Plugin for ExtraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, quit_at_menu);
    }
}

fn quit_at_menu(flow: Option<Res<Flow>>, mut exit: MessageWriter<AppExit>) {
    if flow.is_some_and(|f| f.phase == Phase::Menu) {
        info!("extra_plugin: the menu is up");
        exit.write(AppExit::Success);
    }
}

fn main() -> AppExit {
    let mut cli = match rusty1v1_client::parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("extra_plugin: {e}");
            return AppExit::from_code(2);
        }
    };
    cli.menu = true;
    let hooks = ClientHooks {
        plugins: vec![Box::new(|app: &mut App| {
            app.add_plugins(ExtraPlugin);
        })],
        ..default()
    };
    rusty1v1_client::app(cli, hooks).run()
}
