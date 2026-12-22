//! The zone's drawing (`docs/port/modes-zone.md`): `ZoneCircle`'s wall and its fade-in, and the
//! `StormOverlay` while the own player is out of the zone. The zone itself is the sim's
//! (`rusty1v1_sim::zone`, `World::zone`); the HUD's zone warnings (`ShouldShowZoneWarnings`) and
//! the minimap belong to the Battle Royale modes (wave 2) and are not drawn.
use bevy::asset::RenderAssetUsages;
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rusty1v1_sim::zone::Stage;

use crate::cli;
use crate::sim::Sim;
use crate::storm::StormMaterial;

/// The `ZoneWall`'s `localScale.y` (100 in NormalMapZone and Cubes) and its mesh child `default`
/// (`Cylinder1_Cylinder_001_Fixed_2`, radius 39.37 × 0.0254 = 1, height 78.64 × 0.0254 = 2, turned
/// upside down at local y 1.974): the wall spans y -0.024..1.974 of the zone's local space.
const HEIGHT_SCALE: f32 = 100.0;
const BOTTOM: f32 = -0.024;
const TOP: f32 = 1.974;
/// The mesh child's own scale under the `ZoneWall` (`default`: `m_LocalScale` 0.0254, the mesh is in inches):
/// the wall's shader sizes its texture by the renderer's scale.
const MESH_SCALE: f32 = 0.0254;
/// The wall of before Task 20 (`--without storm`): `Zone_Material.mat`'s `Vector2_Tiling` (3, 1) and
/// `scroll_speed` -0.05 per second on an unlit, half see-through surface (inferred; the real shader is
/// `storm.wesl`).
const TILING: Vec2 = Vec2::new(3.0, 1.0);
const SCROLL: f32 = -0.05;
const ALPHA: f32 = 0.5;
/// `StormOverlay` (Cubes.unity #2): a full-screen `Image`, colour (0, 0.031, 0.6, 0.298). Under
/// the HUD (inferred).
const OVERLAY: Color = Color::srgba(0.0, 0.031_372_55, 0.6, 0.298_039_23);

/// The wall; `fade`: seconds since its fade-in started (`StartZoneFadeIn`).
#[derive(Component, Default)]
struct Wall {
    fade: Option<f32>,
}

#[derive(Component)]
struct Overlay;

pub struct ZoneViewPlugin;

impl Plugin for ZoneViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, setup.run_if(resource_added::<Sim>))
            .add_systems(Update, draw.run_if(resource_exists::<Sim>));
    }
}

/// The wall's side with the original mesh's mapping (`Cylinder1_Cylinder_001_Fixed_2`: 64 segments, u once
/// round; the mesh hangs upside down, so Unity's v runs from 1.0009 at the ground to 0.0009 at the top).
fn wall_mesh() -> Mesh {
    const SEGMENTS: u32 = 64;
    let half = (TOP - BOTTOM) / 2.0;
    let (mut positions, mut normals, mut uvs) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..=SEGMENTS {
        let u = i as f32 / SEGMENTS as f32;
        let (z, x) = (u * std::f32::consts::TAU).sin_cos();
        for (y, v) in [(-half, 1.0009), (half, 0.0009)] {
            positions.push([x, y, z]);
            normals.push([x, 0.0, z]);
            uvs.push([u, v]);
        }
    }
    let indices = (0..SEGMENTS)
        .flat_map(|i| [2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 2, 2 * i + 1, 2 * i + 3])
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// Spawned with the match's entities (gone with them, `menu::leave`).
#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    sim: Res<Sim>,
    without: Res<cli::Without>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut storms: ResMut<Assets<StormMaterial>>,
    server: Res<AssetServer>,
) {
    if sim.world().zone.is_none() {
        return;
    }
    let mut wall = commands.spawn((Wall::default(), Transform::default(), Visibility::Hidden));
    if without.on("storm") {
        // The wall's own shader; its texture repeats.
        let texture = crate::boot::map_texture(&server, "zone_texture");
        wall.insert((
            Mesh3d(meshes.add(wall_mesh())),
            MeshMaterial3d(storms.add(StormMaterial::wall(texture))),
        ));
    } else {
        let mesh = Cylinder::new(1.0, TOP - BOTTOM)
            .mesh()
            .resolution(64)
            .without_caps();
        let material = StandardMaterial {
            base_color: Color::WHITE.with_alpha(ALPHA),
            base_color_texture: Some(server.load("maps/textures/zone_texture.png")),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        wall.insert((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(material)),
        ));
    }
    commands.spawn((
        Overlay,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(OVERLAY),
        GlobalZIndex(4),
        Visibility::Hidden,
    ));
}

#[allow(clippy::type_complexity)]
fn draw(
    time: Res<Time>,
    sim: Res<Sim>,
    mut walls: Query<(
        &mut Wall,
        &mut Transform,
        &mut Visibility,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<StormMaterial>>,
    )>,
    mut overlays: Query<&mut Visibility, (With<Overlay>, Without<Wall>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut storms: ResMut<Assets<StormMaterial>>,
) {
    let w = sim.world();
    let (Some(z), Some(def)) = (&w.zone, &w.cfg.map.zone) else {
        return;
    };
    for (mut wall, mut at, mut vis, mat, storm) in &mut walls {
        at.translation = z.center + Vec3::Y * (BOTTOM + TOP) / 2.0 * HEIGHT_SCALE;
        at.scale = Vec3::new(z.scale, HEIGHT_SCALE, z.scale);
        // `UpdateWaitingToShrink` / `StartShrinking`: the fade starts `_fadeInOffsetTime` before
        // the first shrink, or with it.
        let due = match z.stage {
            Stage::Idle => false,
            Stage::WaitingToShrink => {
                z.waited >= z.time_until_closing_starts - def.fade_in_offset_time
            }
            Stage::Shrinking | Stage::FinishedShrinking => true,
        };
        if wall.fade.is_none() && due {
            wall.fade = Some(0.0);
        }
        if let Some(f) = &mut wall.fade {
            *f += time.delta_secs();
        }
        // `InitZone`: invisible until the fade unless `_isZoneVisibleOnStart`.
        let alpha = if def.is_zone_visible_on_start {
            1.0
        } else {
            wall.fade
                .map_or(0.0, |f| (f / def.zone_fade_in_duration).min(1.0))
        };
        *vis = if alpha > 0.0 && z.scale > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        // `zone_total_alpha` is the fade-in; the renderer's scale is the zone's times the mesh child's.
        // Written only when they change: a written material goes to the GPU again.
        let scale = Vec2::new(z.scale, HEIGHT_SCALE) * MESH_SCALE;
        let stale = |s: &&MeshMaterial3d<StormMaterial>| {
            storms.get(&s.0).is_some_and(|m| !m.is_wall(alpha, scale))
        };
        if let Some(s) = storm.filter(stale) {
            if let Some(mut m) = storms.get_mut(&s.0) {
                m.set_wall(alpha, scale);
            }
        }
        if let Some(mut m) = mat.and_then(|m| materials.get_mut(&m.0)) {
            m.base_color.set_alpha(ALPHA * alpha);
            m.uv_transform = Affine2::from_scale_angle_translation(
                TILING,
                0.0,
                Vec2::new(0.0, SCROLL * time.elapsed_secs()),
            );
        }
    }
    // `ToggleStormEffect`: on while the own player is out of the zone once the first shrink began
    // (`_isOurPlayerInsideZone`: the trigger's last word on it, inside until it leaves), on for
    // everyone once fully shrunk, off when dead.
    let alive = w.avatar(sim.me).is_some_and(|a| a.alive);
    let inside = z.status.iter().find(|s| s.0 == sim.me).is_none_or(|s| s.1);
    let shrunk_once =
        matches!(z.stage, Stage::Shrinking | Stage::FinishedShrinking) || z.scale < def.radius;
    let on = alive && (z.fully_shrunk || (shrunk_once && !inside));
    for mut vis in &mut overlays {
        *vis = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}
