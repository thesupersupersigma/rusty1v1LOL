//! What `ClientHooks::before_default_plugins` is for: a bigger I/O thread stack and an extra asset source,
//! set up before `TaskPoolPlugin` and `AssetPlugin` would (the real app: `examples/extra_plugin.rs`).
//! Its own test binary: the task pools are global to a process.
#![cfg(not(target_arch = "wasm32"))]

use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::tasks::{block_on, IoTaskPool, TaskPoolBuilder};
use rusty1v1_client::ClientHooks;

const STACK: usize = 16 << 20;

/// Needs about 12 MB of stack: a thread with Rust's default 2 MB overflows.
#[inline(never)]
fn deep() -> u8 {
    let a = std::hint::black_box([7u8; 12 << 20]);
    a[a.len() - 1]
}

#[test]
fn before_default_plugins_sets_the_io_pool_and_a_source() {
    let dir = std::env::temp_dir().join(format!("rusty1v1-hooks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hello.txt"), "hi").unwrap();
    let root = dir.to_string_lossy().into_owned();
    let hooks = ClientHooks {
        before_default_plugins: vec![
            Box::new(|_: &mut App| {
                IoTaskPool::get_or_init(|| TaskPoolBuilder::new().stack_size(STACK).build());
            }),
            Box::new(move |app: &mut App| {
                app.register_asset_source(
                    "extra",
                    AssetSourceBuilder::platform_default(&root, None),
                );
            }),
        ],
        ..default()
    };
    let mut app = App::new();
    hooks
        .before_default_plugins
        .into_iter()
        .for_each(|f| f(&mut app));
    // What `DefaultPlugins` would set up after them: the pools and the asset server.
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));

    assert_eq!(block_on(IoTaskPool::get().spawn(async { deep() })), 7);
    let server = app.world().resource::<AssetServer>().clone();
    let source = server.get_source("extra").expect("the extra source");
    let bytes = block_on(async {
        let mut reader = source.reader().read("hello.txt".as_ref()).await.unwrap();
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        bytes
    });
    assert_eq!(bytes, b"hi");
    std::fs::remove_dir_all(&dir).unwrap();
}
