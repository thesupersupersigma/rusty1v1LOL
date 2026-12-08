//! First-use GPU work moved behind "Starting..." (Task 12, Step 0: the lag spikes). Every model part
//! of the library with its own material, and a cube with every other material, are drawn once by an
//! offscreen camera with the main camera's view settings. Their pipelines are compiled before the
//! game clock starts (`main.rs` `Warm`) instead of the first time a shot, a build, a ghost or a weapon
//! switch shows them in play: seconds on a software GPU, a hitch in WebGL. The camera and its models
//! go away with the "Starting..." text.
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::boot::{Library, LoadingText};
use crate::scene::MainCamera;
use crate::toon::ToonMaterial;

/// The layer only the warm-up camera sees.
const LAYER: usize = 6;

#[derive(Component)]
struct Warmup;

/// Parts in a grid in front of the warm-up camera, each scaled down to fit a cell.
fn place(i: usize, scale: f32) -> Transform {
    let (x, y) = ((i % 16) as f32 - 7.5, (i / 16) as f32 - 7.5);
    Transform::from_xyz(x * 0.25, y * 0.25, -4.0).with_scale(Vec3::splat(scale))
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    mut commands: Commands,
    added: Query<(&Msaa, Option<&Tonemapping>, &Projection), Added<MainCamera>>,
    screen: Query<(), With<LoadingText>>,
    lib: Res<Library>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut toons: ResMut<Assets<ToonMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok((msaa, tonemapping, projection)) = added.single() else {
        return;
    };
    if screen.is_empty() {
        return; // lockstep runs (screenshots) start drawing at once
    }
    let target = images.add(Image::new_target_texture(
        64,
        64,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));
    let layer = RenderLayers::layer(LAYER);
    commands.spawn((
        Warmup,
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        RenderTarget::Image(target.into()),
        *msaa,
        tonemapping.copied().unwrap_or_default(),
        projection.clone(),
        layer.clone(),
        Transform::default(),
    ));
    let mut i = 0;
    for p in lib.parts() {
        let mut e = commands.spawn((
            Warmup,
            Mesh3d(p.mesh.clone()),
            place(i, 0.05),
            layer.clone(),
        ));
        match &p.toon {
            Some(t) => e.insert(MeshMaterial3d(t.clone())),
            None => e.insert(MeshMaterial3d(p.material.clone())),
        };
        i += 1;
    }
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let ids: Vec<_> = standard.ids().collect();
    for h in ids
        .into_iter()
        .filter_map(|id| standard.get_strong_handle(id))
    {
        commands.spawn((
            Warmup,
            Mesh3d(cube.clone()),
            MeshMaterial3d(h),
            place(i, 0.1),
            layer.clone(),
        ));
        i += 1;
    }
    let ids: Vec<_> = toons.ids().collect();
    for h in ids.into_iter().filter_map(|id| toons.get_strong_handle(id)) {
        commands.spawn((
            Warmup,
            Mesh3d(cube.clone()),
            MeshMaterial3d(h),
            place(i, 0.1),
            layer.clone(),
        ));
        i += 1;
    }
    info!("warm-up: {i} models drawn offscreen");
}

fn end(
    mut commands: Commands,
    screen: Query<(), With<LoadingText>>,
    warm: Query<Entity, With<Warmup>>,
) {
    if screen.is_empty() {
        warm.iter().for_each(|e| commands.entity(e).despawn());
    }
}

pub struct WarmupPlugin;

impl Plugin for WarmupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (spawn.run_if(resource_exists::<Library>), end).chain(),
        );
    }
}
