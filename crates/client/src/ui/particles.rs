//! Particle systems inside the UI (Task 23, `docs/port/ui.md` §21.3): what `UIParticle` (Coffee.UIParticle) does in
//! the original, the HUD effects' speed lines, sparks, shields and flames and the roulette's lights. The systems and
//! the converted nodes they belong to come from `fx_hud/fx.ron` (`tools/scripts/ui_particle_assets.py`); without it
//! nothing is drawn. `particles.rs` simulates them; each particle is drawn as a UI node of its own under its
//! `UIParticle`'s node, so it has that node's place in the UI's order.
//!
//! A system plays while its node is shown and starts over when it is shown again (`playOnAwake`).
use bevy::asset::{embedded_asset, embedded_path, AssetPath};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendState, RenderPipelineDescriptor, ShaderType,
};
use bevy::shader::ShaderRef;
use bevy::ui::{UiTransform, Val2};
use bevy::ui_render::prelude::{MaterialNode, UiMaterial, UiMaterialKey, UiMaterialPlugin};
use serde::Deserialize;

use super::Tree;
use crate::ability_art::AbilityArt;
use crate::particles::{self, ParticleMaterial};

/// A quad node's side before its transform sizes it, canvas pixels (big enough that layout rounding does not show).
const SIDE: f32 = 100.0;
/// The bake camera looks along the canvas's normal without perspective (`UIParticle.GetBakeCamera`).
const EYE: Vec3 = Vec3::new(0.0, 0.0, 1e6);
/// Steps a `prewarm` system runs in when it appears, seconds.
const WARM_STEP: f32 = 0.05;

/// One `UIParticle` of `fx_hud/fx.ron`.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct UiSystem {
    pub screen: String,
    pub node: String,
    pub effect: String,
    /// `m_Scale3D`: canvas pixels per particle unit.
    pub scale: f32,
    pub prewarm: f32,
}

/// The `UIParticle` of a converted node.
#[derive(Component)]
pub struct UiParticles {
    def: UiSystem,
    sim: Option<particles::Sim>,
    /// `ParticleSystem.Stop`: nothing new, what is there lives on.
    pub stopped: bool,
    quads: Vec<(Entity, Handle<UiParticle>)>,
}

impl UiParticles {
    /// `UIParticle.Play`: from the start.
    pub fn restart(&mut self) {
        self.sim = None;
    }
}

/// A particle's node.
#[derive(Component)]
struct Quad;

/// The tree has its particles.
#[derive(Component)]
struct Attached;

#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
struct QuadUniform {
    color: Vec4,
    corner: Vec4,
    axes: Vec4,
    cover: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
struct UiParticle {
    #[uniform(0)]
    quad: QuadUniform,
    #[texture(1)]
    #[sampler(2)]
    image: Option<Handle<Image>>,
}

impl UiMaterial for UiParticle {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("ui_particle.wesl")).with_source("embedded"),
        )
    }

    fn specialize(descriptor: &mut RenderPipelineDescriptor, _: UiMaterialKey<Self>) {
        let targets = descriptor.fragment.iter_mut().flat_map(|f| &mut f.targets);
        for t in targets.flatten() {
            t.blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        }
    }
}

pub(super) fn build(app: &mut App) {
    embedded_asset!(app, "ui_particle.wesl");
    app.add_plugins(UiMaterialPlugin::<UiParticle>::default())
        .add_systems(
            PostUpdate,
            (attach, draw)
                .chain()
                .before(bevy::ui::UiSystems::Prepare)
                .run_if(resource_exists::<AbilityArt>),
        );
}

/// A new screen's `UIParticle` nodes get their systems (once the table is loaded).
fn attach(
    mut commands: Commands,
    art: Res<AbilityArt>,
    trees: Query<(Entity, &Tree), Without<Attached>>,
    mut transforms: Query<&mut UiTransform>,
) {
    if art.file.ui.is_empty() {
        return;
    }
    for (id, tree) in &trees {
        commands.entity(id).try_insert(Attached);
        for def in art.file.ui.iter().filter(|s| s.screen == tree.screen) {
            let Some(node) = tree.get(&def.node) else {
                warn!("ui particles: no node {} in {}", def.node, def.screen);
                continue;
            };
            // `UIParticle.UpdateTransformScale`: whatever scale the scene saved, its content is drawn at the canvas's.
            if let Ok(mut t) = transforms.get_mut(node) {
                t.scale = Vec2::ONE;
            }
            commands.entity(node).try_insert(UiParticles {
                def: def.clone(),
                sim: None,
                stopped: false,
                quads: Vec::new(),
            });
        }
    }
}

/// Where a particle's quad goes: `p` its corners (bottom left, bottom right, top right, top left; particle units, y
/// up), `scale` canvas pixels a unit.
fn place(p: &[[f32; 3]; 4], scale: f32) -> UiTransform {
    let at = |i: usize| Vec2::new(p[i][0], -p[i][1]) * scale;
    let (across, down, mid) = (at(2) - at(3), at(0) - at(3), (at(0) + at(2)) / 2.0);
    UiTransform {
        translation: Val2::px(mid.x, mid.y),
        scale: Vec2::new(across.length(), down.length()) / SIDE,
        rotation: Rot2::radians(across.to_angle()),
    }
}

/// The systems whose node is shown run, and their particles are put on quad nodes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<AbilityArt>,
    without: Option<Res<crate::cli::Without>>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<crate::sim::Sim>>,
    mut systems: Query<(Entity, &mut UiParticles)>,
    nodes: Query<(&Node, &Visibility, Option<&ChildOf>), Without<Quad>>,
    mut quads: Query<(&mut UiTransform, &mut Visibility), With<Quad>>,
    mut materials: ResMut<Assets<UiParticle>>,
    mut seed: Local<u32>,
) {
    let on = without.is_none_or(|w| w.on("hud-fx"));
    let dt = crate::ability_art::frame_time(&time, lockstep.as_deref(), sim.as_deref());
    let shown = |mut e: Entity| loop {
        match nodes.get(e) {
            Ok((n, v, up)) => {
                if n.display == Display::None || *v == Visibility::Hidden {
                    return false;
                }
                let Some(up) = up else { return true };
                e = up.parent();
            }
            Err(_) => return true,
        }
    };
    for (id, mut p) in &mut systems {
        let p = &mut *p;
        let (drawn, defs) = match art.file.effects.get(&p.def.effect) {
            Some(defs) if on && shown(id) => (true, defs.as_slice()),
            _ => (false, &[][..]),
        };
        if !drawn && p.sim.is_none() {
            continue;
        }
        let mut used = 0;
        if drawn {
            let env = particles::Env {
                modules: true,
                collide: None,
            };
            let place_at = Transform::IDENTITY;
            let warm = if p.sim.is_none() { p.def.prewarm } else { 0.0 };
            let run = p.sim.get_or_insert_with(|| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                particles::Sim::new(defs, *seed, 1.0, 0.0)
            });
            for _ in 0..(warm / WARM_STEP).round() as u32 {
                run.step_in(defs, &place_at, None, WARM_STEP, env);
            }
            run.stopped = p.stopped;
            run.step_in(defs, &place_at, None, dt, env);
            let inv = place_at.compute_affine().inverse();
            for (e, r) in defs.iter().zip(&run.runs) {
                let fr = particles::frame(e, 0.0, None);
                let mesh =
                    particles::particle_mesh(e, &fr, &r.particles, &place_at, &inv, EYE, None);
                let (
                    Some(VertexAttributeValues::Float32x3(pos)),
                    Some(VertexAttributeValues::Float32x2(uv)),
                    Some(VertexAttributeValues::Float32x4(col)),
                ) = (
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                    mesh.attribute(Mesh::ATTRIBUTE_UV_0),
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR),
                )
                else {
                    continue;
                };
                let tint = ParticleMaterial::of(&e.material, None, None).uniform.tint;
                let image = e.material.texture.as_ref().and_then(|t| art.texture(t));
                let (pos, uv, col) = (
                    pos.as_chunks::<4>(),
                    uv.as_chunks::<4>(),
                    col.as_chunks::<4>(),
                );
                for ((c, uv), col) in pos.0.iter().zip(uv.0).zip(col.0) {
                    let at = |i: usize| Vec2::from(uv[i]);
                    let material = UiParticle {
                        quad: QuadUniform {
                            color: Vec4::from(col[0]) * tint,
                            corner: at(3).extend(0.0).extend(0.0),
                            axes: Vec4::from((at(2) - at(3), at(0) - at(3))),
                            cover: Vec4::splat(if e.material.blend == 1 { 0.0 } else { 1.0 }),
                        },
                        image: image.clone(),
                    };
                    let to = place(c, p.def.scale);
                    match p.quads.get(used) {
                        Some((q, m)) => {
                            if let Ok((mut t, mut v)) = quads.get_mut(*q) {
                                *t = to;
                                v.set_if_neq(Visibility::Inherited);
                            }
                            if let Some(mut m) = materials.get_mut(m) {
                                *m = material;
                            }
                        }
                        None => {
                            let m = materials.add(material);
                            let q = commands
                                .spawn((
                                    Quad,
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: percent(50),
                                        top: percent(50),
                                        width: px(SIDE),
                                        height: px(SIDE),
                                        margin: UiRect {
                                            left: px(-SIDE / 2.0),
                                            top: px(-SIDE / 2.0),
                                            ..default()
                                        },
                                        ..default()
                                    },
                                    to,
                                    MaterialNode(m.clone()),
                                    ChildOf(id),
                                ))
                                .id();
                            p.quads.push((q, m));
                        }
                    }
                    used += 1;
                }
            }
        } else {
            p.sim = None;
        }
        for (q, _) in &p.quads[used..] {
            if let Ok((_, mut v)) = quads.get_mut(*q) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_systems_can_run() {
        crate::ability_art::assert_no_conflicts(attach);
        crate::ability_art::assert_no_conflicts(draw);
    }

    #[test]
    fn a_particles_quad_lands_on_the_canvas() {
        // A square 2 units wide whose middle is 3 right and 1 up, at 50 pixels a unit: 100 pixels, 150 right and 50
        // up (y points down in the UI), not turned.
        let sq = [
            [2.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [4.0, 2.0, 0.0],
            [2.0, 2.0, 0.0],
        ];
        let t = place(&sq, 50.0);
        assert_eq!(t.translation, Val2::px(150.0, -50.0));
        assert_eq!(t.scale, Vec2::ONE);
        assert_eq!(t.rotation, Rot2::IDENTITY);
        // A streak flying right, 1 wide and 4 long: its texture's up is to the right, so it is turned a quarter
        // clockwise (positive on a y-down screen) and 4 long down its own height.
        let streak = [
            [0.0, 0.5, 0.0],
            [0.0, -0.5, 0.0],
            [4.0, -0.5, 0.0],
            [4.0, 0.5, 0.0],
        ];
        let t = place(&streak, 10.0);
        assert_eq!(t.translation, Val2::px(20.0, 0.0));
        assert!((t.scale * SIDE - Vec2::new(10.0, 40.0)).length() < 1e-4);
        assert!((t.rotation.as_degrees() - 90.0).abs() < 1e-3);
    }
}
