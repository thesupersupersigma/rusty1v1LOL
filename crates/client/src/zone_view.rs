//! The zone's drawing (`docs/port/modes-zone.md`): `ZoneCircle`'s wall and its fade-in, and the
//! `StormOverlay` while the own player is out of the zone. The zone itself is the sim's
//! (`rusty1v1_sim::zone`, `World::zone`); the HUD's zone warnings (`ShouldShowZoneWarnings`) and
//! the minimap belong to the Battle Royale modes (wave 2) and are not drawn.
use bevy::math::Affine2;
use bevy::prelude::*;
use rusty1v1_sim::zone::Stage;

use crate::sim::Sim;

/// The `ZoneWall`'s `localScale.y` (100 in NormalMapZone and Cubes) and its mesh child `default`
/// (`Cylinder1_Cylinder_001_Fixed_2`, radius 39.37 × 0.0254 = 1, height 78.64 × 0.0254 = 2, turned
/// upside down at local y 1.974): the wall spans y -0.024..1.974 of the zone's local space.
const HEIGHT_SCALE: f32 = 100.0;
const BOTTOM: f32 = -0.024;
const TOP: f32 = 1.974;
/// `Zone_Material.mat`: `Vector2_Tiling` (3, 1), `scroll_speed` -0.05 per second. The Shader
/// Graph is not in the rip: unlit, scrolling along the height and see-through at this alpha
/// (inferred).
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

/// Spawned with the match's entities (gone with them, `menu::leave`).
fn setup(
    mut commands: Commands,
    sim: Res<Sim>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    server: Res<AssetServer>,
) {
    if sim.world().zone.is_none() {
        return;
    }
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
    commands.spawn((
        Wall::default(),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(material)),
        Transform::default(),
        Visibility::Hidden,
    ));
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

fn draw(
    time: Res<Time>,
    sim: Res<Sim>,
    mut walls: Query<(
        &mut Wall,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut overlays: Query<&mut Visibility, (With<Overlay>, Without<Wall>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = sim.world();
    let (Some(z), Some(def)) = (&w.zone, &w.cfg.map.zone) else {
        return;
    };
    for (mut wall, mut at, mut vis, mat) in &mut walls {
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
        if let Some(mut m) = materials.get_mut(&mat.0) {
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
