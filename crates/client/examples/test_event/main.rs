//! A public test of the external game mode API (`docs/port/external-modes.md`), our own content only: a mode
//! "Test event" in the Casual tab whose world is `world.rs`, held by a `MatchGate` while it "loads", drawn with
//! its own light and a 50 km far plane and no HUD, and ended by `LiveEventEnd`.
//!
//! `cargo run -p rusty1v1-client --example test_event -- --server ws://127.0.0.1:<port>/ws` (a local server),
//! or straight into the event: `-- --mode test_event`.
use bevy::prelude::*;
use rusty1v1_client::{
    ClientHooks, ExternalMode, Flow, GameModes, HudMask, LiveEventEnd, LiveEventView, MatchGate,
    Phase, Sim,
};

mod world;

const ID: &str = "test_event";
/// The frames the gate is held after the match appears (a stand-in for loading a world).
const LOADING_FRAMES: u32 = 30;

/// The view at the start, and its switches by sim tick (`world::hooks_at` has the hooks that go with them).
fn view_at(tick: u64) -> LiveEventView {
    let mut v = LiveEventView {
        own_sun: true,
        far: 50_000.0,
        clear: Some(Color::srgb(0.05, 0.07, 0.15)),
        hud: HudMask::ALL,
        // Back level over half a second after a roll.
        camera_roll: (0.0, 0.5),
        ..default()
    };
    if (230..270).contains(&tick) {
        (v.camera_roll, v.body_upside_down) = ((30.0, 1.0), true);
    }
    v.hide_body = (270..320).contains(&tick);
    if (300..320).contains(&tick) {
        let at =
            Transform::from_xyz(60.0, 70.0, 140.0).looking_at(Vec3::new(0.0, 0.0, 30.0), Vec3::Y);
        v.camera_override = Some((at, 55.0));
    }
    v
}

/// What the event spawned: drawn parts of a solid group.
#[derive(Component)]
struct Part(rusty1v1_client::GroupId);

/// The event's state in a match: frames since it appeared, the last tick whose hooks were sent, whether the end
/// was sent.
#[derive(Resource, Default)]
struct Event {
    frames: u32,
    tick: u64,
    ended: bool,
}

struct TestEventPlugin;

impl Plugin for TestEventPlugin {
    fn build(&self, app: &mut App) {
        let mode = ExternalMode {
            id: ID.into(),
            title: "Test event".into(),
            category: "Casual".into(),
            card_art: None,
            base: "Practice".into(),
            world: world::world,
            offline_only: true,
        };
        if let Err(e) = app.world_mut().resource_mut::<GameModes>().register(mode) {
            error!("{e}");
        }
        app.add_systems(Update, prepare)
            .add_systems(Update, start.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                run.run_if(resource_exists::<Event>)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(Update, show_groups.run_if(resource_exists::<Sim>))
            .add_systems(Update, stop.run_if(resource_removed::<Sim>));
    }
}

fn ours(flow: &Flow) -> bool {
    flow.mode == ID && flow.phase != Phase::Menu
}

/// Before the match appears: the view `scene` sets it up with (a later change applies too).
fn prepare(flow: Res<Flow>, sim: Option<Res<Sim>>, mut view: ResMut<LiveEventView>) {
    if ours(&flow) && sim.is_none() && *view != view_at(0) {
        *view = view_at(0);
    }
}

/// The match is there: hold it, draw the world, light it.
fn start(
    mut commands: Commands,
    flow: Res<Flow>,
    mut gate: ResMut<MatchGate>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !ours(&flow) {
        return;
    }
    gate.hold(ID, "Building the test world...");
    commands.insert_resource(Event::default());
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, 0.8, -0.7, 0.0)),
    ));
    let mut material = |c: Color| materials.add(StandardMaterial::from_color(c));
    let (grey, blue, green) = (
        material(Color::srgb(0.55, 0.55, 0.6)),
        material(Color::srgb(0.3, 0.45, 0.8)),
        material(Color::srgb(0.35, 0.6, 0.3)),
    );
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let mut hill = Vec::new();
    for (group, solid) in world::solids() {
        match solid {
            rusty1v1_sim::collide::Solid::Box(b) => {
                let m = if group == world::FIELD {
                    blue.clone()
                } else {
                    grey.clone()
                };
                commands.spawn((
                    Part(group),
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(m),
                    Transform::from_translation(b.center)
                        .with_rotation(b.rot)
                        .with_scale(b.half * 2.0),
                ));
            }
            rusty1v1_sim::collide::Solid::Mesh(m) => hill.extend_from_slice(m.triangles()),
            rusty1v1_sim::collide::Solid::Capsule { .. } => {}
        }
    }
    let positions: Vec<[f32; 3]> = hill.iter().flatten().map(|p| p.to_array()).collect();
    let mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_computed_flat_normals();
    commands.spawn((
        Part(world::HILL),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(green),
        Transform::default(),
    ));
}

/// Releases the gate once "loaded", sends each tick's hooks, switches the view, and ends the event at
/// `world::END`.
fn run(
    mut event: ResMut<Event>,
    mut gate: ResMut<MatchGate>,
    mut sim: ResMut<Sim>,
    mut view: ResMut<LiveEventView>,
    mut end: MessageWriter<LiveEventEnd>,
) {
    event.frames += 1;
    if event.frames == LOADING_FRAMES {
        gate.release(ID);
    }
    let now = sim.world().tick;
    for t in event.tick + 1..=now {
        for h in world::hooks_at(t) {
            if let Err(e) = sim.hook(None, h) {
                error!("test_event: {e}");
            }
        }
    }
    event.tick = event.tick.max(now);
    let want = view_at(now);
    if *view != want {
        *view = want;
    }
    if now >= world::END && !event.ended {
        event.ended = true;
        info!("test_event: the end at tick {now}");
        end.write(LiveEventEnd);
    }
}

/// A switched-off solid group is not drawn either.
fn show_groups(sim: Res<Sim>, mut parts: Query<(&Part, &mut Visibility)>) {
    let off = &sim.world().solid_groups_off;
    for (part, mut v) in &mut parts {
        v.set_if_neq(if off.contains(&part.0) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

fn stop(mut commands: Commands) {
    commands.remove_resource::<Event>();
}

fn main() -> AppExit {
    let cli = match rusty1v1_client::parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("test_event: {e}");
            return AppExit::from_code(2);
        }
    };
    let hooks = ClientHooks {
        plugins: vec![Box::new(|app: &mut App| {
            app.add_plugins(TestEventPlugin);
        })],
        ..default()
    };
    rusty1v1_client::app(cli, hooks).run()
}
