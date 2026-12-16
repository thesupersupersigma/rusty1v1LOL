# External game modes (Task 26, v0.24.0)

Another program can add a game mode of its own to rusty1v1LOL without changing this repository: it depends on these
crates by path, builds its own binary on top of the client and registers its mode. The mode borrows every rule from a
`modes.ron` row, brings its own world (solids, spawn points, weapons; its own meshes, sky and sound drawn by its own
Bevy systems), may hold the match until it is ready, changes how the match is drawn, moves the player with **player
hooks**, and ends the match. Everything here is generic and tested in this repository with its own content only
(`crates/client/examples/test_event/`).

**Offline only.** An external mode plays in the player's own process, in the local room the offline modes use. Hooks
are commands to that room: they are never part of the network protocol, every network room refuses them
(`Room::hook` → `HooksRefused`), the state they leave is not in snapshots, and a party or the online queue never offers
an external mode. Protocol 10 is unchanged.

**The rule for this repository: no event content, ever.** No event, show, artist or game names other than
rusty1v1LOL/1v1.LOL, no assets and no values from anyone's game files, in code, docs, commit messages or test data.
Names say what a thing does (`GravityScale`, `camera_roll`). A mode with real content lives in its own (private)
repository.

Units everywhere: **metres, seconds, degrees, +Y up** (Bevy's axes; the sim's `player.ron` units). The sim runs at
20 Hz (`player.ron` `fixed_delta_time` 0.05).

## 1. Building your own binary

```toml
# your-repo/Cargo.toml
[dependencies]
rusty1v1-client = { path = "../rusty1v1LOL/crates/client" }
rusty1v1-sim = { path = "../rusty1v1LOL/crates/sim" }
bevy = { version = "=0.20.1", default-features = false, features = [...] }  # the same Bevy as the client
```

```rust
fn main() -> bevy::app::AppExit {
    let args = std::env::args().skip(1).filter(|a| a != "--my-flag"); // strip your own flags first
    let cli = rusty1v1_client::parse(args).expect("the rusty1v1 options");
    let hooks = rusty1v1_client::ClientHooks {
        before_default_plugins: vec![Box::new(|app| {
            // e.g. a bigger I/O stack for a heavy loader, an asset source of your own
            bevy::tasks::IoTaskPool::get_or_init(|| {
                bevy::tasks::TaskPoolBuilder::new().stack_size(16 << 20).build()
            });
            app.register_asset_source("mine", bevy::asset::io::AssetSourceBuilder::platform_default("my/assets", None));
        })],
        default_plugins: |g| g, // or .set(GltfPlugin { .. }) etc.
        plugins: vec![Box::new(|app| { app.add_plugins(MyModePlugin); })],
        data: Some("../rusty1v1LOL/data/original".into()), // default for --data
    };
    rusty1v1_client::app(cli, hooks).run()
}
```

* `rusty1v1_client::app(cli: Cli, hooks: ClientHooks) -> App` builds the whole client (`crates/client/src/lib.rs`);
  `rusty1v1_client::main(hooks)` is the `rusty1v1` binary itself (command line, `--help`, errors).
* `ClientHooks::before_default_plugins` run on the bare `App` before the client's `data` asset source and
  `DefaultPlugins` (so before `TaskPoolPlugin` and `AssetPlugin`); `default_plugins` changes the group after the
  client's Asset, Window and Render settings; `plugins` run after every client plugin; `data` is the data folder when
  `--data` is not given. `crates/client/tests/hooks.rs` proves the 16 MB I/O stack and the extra source;
  `examples/extra_plugin.rs` adds a plugin and reaches the menu.
* **Data and assets:** `--data <dir>` and `--assets <dir>` (or `ClientHooks::data`). Without them the client looks
  next to the binary (`dist/` builds), then in this repository's tree through `CARGO_MANIFEST_DIR` at run time, which
  points into *your* crate when you `cargo run` there: pass them.
* **WebGL2 and WebGPU.** The public web build stays WebGL2 (`crates/client/Cargo.toml`). Your binary may enable
  Bevy's `webgpu` feature. The client assumes nothing WebGL2-only: its one WebGL2 limit, a single shadow cascade, is
  read from the device at run time (`render20::gl_class`: no storage buffers in shaders), its shaders use no storage
  buffers and fixed uniform sizes only, and it adds one directional light (none with `LiveEventView::own_sun`). The
  web build's low quality and no MSAA are performance choices for small GPUs, not WebGL2 limits.

## 2. Registering a mode (`GameModes`, `ExternalMode`)

```rust
app.world_mut().resource_mut::<GameModes>().register(ExternalMode {
    id: "my_mode".into(),           // not a modes.ron name
    title: "My mode".into(),        // the card and the lobby button
    category: "Casual".into(),      // Competitive | Casual | Practice | Custom (the mode select's tabs)
    card_art: None,                 // a Handle<Image>, or the base row's picture
    base: "Practice".into(),        // the modes.ron row whose rules it plays by: an offline one
    world: my_world,                // fn(&mut WorldSetup)
    offline_only: true,             // must be true for now
})?;
```

`register` refuses a taken or empty id, an unknown category and `offline_only: false`; once the data pack is loaded a
mode named like a `modes.ron` row, or whose base is missing or not offline, is dropped with an error. A registered
mode gets a small card at the end of its tab (a copy of the scene's own cards: no new art), the lobby's mode button
shows its title, Play starts it offline, `--mode <id>` starts it straight away (screenshots), and the result, pause
and Exit flows are its base row's. No Rust enum, no `modes.ron` change, `datagen` unchanged.

**When it runs.** `Flow::mode` is the mode's id from Play (or `--mode`) on; the match exists while the `Sim` resource
does (`resource_added::<Sim>` is the start, `resource_removed::<Sim>` the end). `Leave` (Exit, Continue, the end)
despawns every root entity spawned after the match started, and resets `LiveEventView` and `MatchGate`: spawn your
world when the `Sim` appears.

## 3. The world (`WorldSetup`, sim side)

```rust
pub struct WorldSetup {
    pub solids: Vec<(GroupId, Solid)>,   // boxes, capsules, triangle meshes (Solid::Box/Capsule/Mesh), in groups
    pub spawns: Vec<(Vec3, f32)>,        // feet position, yaw in degrees (0 faces -Z, grows to the left)
    pub kit: Vec<String>,                // weapons.ron ids, one per hotbar slot; empty: no weapons
    pub step_height: Option<f32>,        // the highest ledge walked up onto; None (default): none, as 1v1.LOL
    pub swim: Swim,                      // Locomotion::Swim's speed (4 m/s) and easing (2/s), ours
}
```

`World::with_setup` (`crates/sim/src/world.rs`) builds a match of the base row's rules in it, with no 1v1.LOL map: no
dummies, props, items, storm or map edge; `Room::local` and the client's `Session` both build it, so what is drawn
and what is simulated agree. Every group starts switched on. A heightmap is best passed as small triangle-mesh chunks
(e.g. 4 m x 4 m), so each touches few grid cells.

**Many solids.** The static solids sit in a uniform grid over X and Z (`crates/sim/src/broadphase.rs`, 8 m cells,
bigger for huge worlds; a solid over 256 cells is in every query): movement, shots, the camera, melee, projectiles and
building ask only for the solids near them, in list order, so every result is bit for bit the flat list's (all 30
`simcli` scenario hashes and the pinned tests unchanged). Benchmark (`cargo test --release -p rusty1v1-sim --test
setup -- --ignored --nocapture broadphase`, 18,000 solids, 10 players): flat list 119 ticks/s, grid 2,783 ticks/s.
Switching a group rebuilds the list and the grid once (a few ms for 18,000 solids).

## 4. Holding the start (`MatchGate`)

`gate.hold("name", "Loading the world...")` / `gate.release("name")`: while any is held the sim's clock stands still
(the warm-up starts over afterwards) and the loading text shows the first reason.

## 5. How it is drawn (`LiveEventView`)

| Field | Default | Does |
|---|---|---|
| `own_sun` | false | no client sun, and `render20` leaves the light settings alone: the mode lights the scene |
| `far` | 1,000 m | the camera's far plane; up to 50 km and more is fine: Bevy's depth is infinite reverse-Z, `far` only culls and bounds the shadows |
| `clear` | `None` | the background colour (`None`: the client's sky colour) |
| `hud` | nothing off | `HudMask { health, weapons, storm, scoreboard }`, `HudMask::ALL`: those HUD parts stay off |
| `camera_roll` | (0, 0) | (degrees counter-clockwise as seen, seconds to get there from where it is) |
| `camera_override` | `None` | (`Transform`, fov degrees): the camera's place instead of the rig; set it every frame |
| `body_upside_down` | false | the own character drawn turned over about its middle (drawing only) |
| `hide_body` | false | the own character not drawn |

Set it before the match appears for the first frame to be right; later changes apply at once. The HUD mask is not one
of `--without`'s visuals: those switch effects off to compare costs on real GPUs; hiding the HUD is a mode's design.

**A free spectator camera** is `hide_body` + `PlayerHook::Locomotion(Locomotion::Fly)` + `PlayerHook::CollisionOff`:
the camera follows a body that flies through everything, with the game's own controls and pads. Bevy's
`bevy_camera_controller` free camera was not used: its own keys (WASD, Q/E, the right mouse button, M, the numpad)
clash with the game's bindings, it moves the camera apart from the player the event drives, and it needs a Bevy
feature in every build.

## 6. Moving the player (`PlayerHook`)

`sim.hook(to: Option<EntityId>, hook) -> Result<(), HooksRefused>` (`ResMut<Sim>`): queued on the in-process room,
applied **at the start of the next tick** (at most 50 ms later); `None` is every player.

| Hook | Does |
|---|---|
| `GravityScale(f32)` | times the gravity and `player.ron`'s extra gravity; 1 = normal; stays until changed |
| `SpeedScale(f32)` | times the ground and air speed |
| `JumpSpeed(Option<f32>)` | the jump's upward speed (m/s) instead of `jump_height` while `Some` |
| `SetVerticalVelocity(f32)` | the vertical speed (m/s), horizontal kept; leaves the ground |
| `SetVelocity(Vec3)` | the velocity (m/s); leaves the ground |
| `Locomotion(Walk \| Fly \| Swim \| Glide)` | Fly: the god-mode flight at `fly_speed`, no gravity; Swim: steering in 3D at `WorldSetup::swim`'s speed and easing, gravity times `GravityScale` (make it small: the body drifts); Glide: the Battle Royale glide whenever airborne |
| `Bounce(Option<Bounce>)` | every landing: vertical speed `up`, then `up *= decay`; no bounce within `rearm` s of one; `gravity` times the gravity while on |
| `Push(Option<Push>)` | `acceleration` (m/s²) along `direction` for `secs`: its horizontal part builds a push speed the walking and the air control are relative to (a moving floor, a wind) which `friction` (1/s) slows on the ground; the vertical part adds to the gravity; at most `max_acceleration`; the push speed is kept when it ends |
| `InputLock { jump, crouch, steer, fire }` | those inputs ignored (`fire` also places and builds) |
| `CollisionOff(secs)` | through everything, never grounded; 0 = colliding again now |
| `SolidGroup(GroupId, bool)` | a `WorldSetup` group off or on, for everyone |
| `Teleport(Vec3)` | the feet there, at rest, in the air |
| `Reset` | every hook above back to normal |

Fall damage is the base row's (`is_fall_damage_enabled`). Hook state (`Avatar::hooks`, `World::solid_groups_off`)
hashes to nothing while at its default. Tests: `crates/sim/tests/hooks.rs` (one per hook),
`crates/protocol/tests/hooks.rs` (the network refusal, on the made-up pack), `crates/client/tests/test_event.rs`
(the test event's schedule through a local room).

## 7. Ending (`LiveEventEnd`)

Send the `LiveEventEnd` message: the match goes back to the lobby 1 s later (`Leave::ToLobby`). Escape and the pause
menu's Exit work as in any mode.

## 8. The public test event

`cargo run -p rusty1v1-client --example test_event -- --server ws://127.0.0.1:<port>/ws` (a local server: the menus
sign in to the one named), or straight in with `-- --mode test_event`. Our own content: a 400 m plane, a ramp, six
0.4 m steps for a 0.45 m step height, 2,500 boxes and a 900-tile mesh hill (3,408 solids in three groups), held by a
gate for 30 frames, its own light and dark sky, a 50 km far plane, no HUD, and a schedule by sim tick
(`examples/test_event/world.rs`) that fires every hook and view switch and ends at tick 360. CI runs it on the
made-up pack with no art under Xvfb (`docs/port/ci.md`).
