//! What the offence abilities look like (Task 16 B2, `rusty1v1_sim::abilities::offence`): Combust's heat wave and
//! burns, the Electro Orb and its plasma zone, Dragon's Grasp's chain, the Aqua Cannon's beam, Ocean's Fury,
//! the Electrostorm and the Smoke Cloud, drawn from the sim's state every frame.
//!
//! All stand-ins: the original's effects are particle systems (`CombustAura`, `ElectroField`,
//! `DragonsGraspProjectile`, `PoseidonAquaCannon` prefabs, `ignored/ripped/.../GameObject/`) that are not ported,
//! so they are coloured translucent spheres, discs, a beam and chain lines. The sounds (`CombustAppearSFX`,
//! `ElectroOrbFireSFX`, `DragonsGraspHitSFX`, `AquaCannonBlastSFX`... in `ignored/ripped/primary/Assets/AudioClip/`)
//! are not in `ignored/assets/` yet, so there are none. Short one-off flashes come from the family's events.
use bevy::color::Alpha as _;
use bevy::prelude::*;
use rusty1v1_sim::abilities::{offence, AbilityEvent, StatusKind};
use rusty1v1_sim::SimEvent;

use crate::scene::{Alpha, SceneSet};
use crate::sim::Sim;

const FIRE: Color = Color::srgb(1.0, 0.45, 0.1);
const PLASMA: Color = Color::srgb(0.45, 0.75, 1.0);
const JADE: Color = Color::srgb(0.2, 0.95, 0.45);
const WATER: Color = Color::srgb(0.2, 0.55, 1.0);
const SMOKE: Color = Color::srgb(0.55, 0.55, 0.6);
/// How long an event's flash shows, seconds.
const FLASH_TIME: f32 = 0.35;

#[derive(Resource)]
struct Assets3d {
    sphere: Handle<Mesh>,
    cylinder: Handle<Mesh>,
    fire: Handle<StandardMaterial>,
    plasma: Handle<StandardMaterial>,
    storm: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    jade: Handle<StandardMaterial>,
}

/// An entity drawn for this frame only (the state is redrawn each frame).
#[derive(Component)]
struct Drawn;

/// A one-off flash from an event: where, how big, what colour, how long it has shown.
#[derive(Component)]
struct Flash {
    at: Vec3,
    radius: f32,
    color: Color,
    age: f32,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glass = |c: Color, alpha: f32, glow: f32| {
        let l = c.to_linear();
        materials.add(StandardMaterial {
            base_color: c.with_alpha(alpha),
            emissive: LinearRgba::rgb(l.red * glow, l.green * glow, l.blue * glow),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    let a = Assets3d {
        sphere: meshes.add(Sphere::new(1.0).mesh().uv(24, 16)),
        cylinder: meshes.add(Cylinder::new(1.0, 1.0)),
        fire: glass(FIRE, 0.16, 1.5),
        plasma: glass(PLASMA, 0.28, 1.5),
        storm: glass(PLASMA, 0.14, 1.0),
        water: glass(WATER, 0.55, 2.5),
        smoke: glass(SMOKE, 0.6, 0.2),
        jade: glass(JADE, 0.9, 3.0),
    };
    commands.insert_resource(a);
}

/// The family's events: short flashes where something happened (`ChainSnapVFX`, the zone's spawn, the
/// grasp's return, Conductivity's heal).
fn events(mut commands: Commands, sim: Res<Sim>) {
    let w = sim.world();
    for e in &sim.events {
        let SimEvent::Ability {
            what: AbilityEvent::Offence(o),
            ..
        } = *e
        else {
            continue;
        };
        let (at, radius, color) = match o {
            offence::Event::Grasped { victim, .. } => (center(w, victim), 1.2, JADE),
            offence::Event::GraspMissed { pos, .. } => (pos, 0.8, JADE),
            offence::Event::OrbFired { pos, .. } => (pos, 0.5, PLASMA),
            offence::Event::Zone { pos, radius, .. } => (pos, radius * 0.5, PLASMA),
            offence::Event::Conductivity { player, .. } => (center(w, player), 1.0, PLASMA),
            offence::Event::Fury { player, on: true } => (center(w, player), 1.6, WATER),
            offence::Event::Cloud { pos, radius, .. } => (pos, radius * 0.5, SMOKE),
            _ => continue,
        };
        commands.spawn(Flash {
            at,
            radius,
            color,
            age: 0.0,
        });
    }
}

fn center(w: &rusty1v1_sim::World, p: u32) -> Vec3 {
    w.avatars
        .get(p as usize)
        .map_or(Vec3::ZERO, |a| a.pos + Vec3::Y * 0.9)
}

fn flashes(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    mut q: Query<(Entity, &mut Flash)>,
) {
    for (e, mut f) in &mut q {
        f.age += time.delta_secs();
        if f.age > FLASH_TIME {
            commands.entity(e).despawn();
            continue;
        }
        let k = f.age / FLASH_TIME;
        gizmos.sphere(
            Isometry3d::from_translation(f.at),
            f.radius * (0.4 + 0.6 * k),
            f.color.with_alpha(1.0 - k),
        );
    }
}

fn mesh(
    commands: &mut Commands,
    mesh: &Handle<Mesh>,
    mat: &Handle<StandardMaterial>,
    t: Transform,
) {
    commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), t, Drawn));
}

/// The state, redrawn every frame.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    sim: Option<Res<Sim>>,
    alpha: Res<Alpha>,
    a: Res<Assets3d>,
    old: Query<Entity, With<Drawn>>,
    mut gizmos: Gizmos,
    time: Res<Time>,
) {
    for e in &old {
        commands.entity(e).despawn();
    }
    let Some(sim) = sim else { return };
    let w = sim.world();
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let o = &st.offence;
    let pulse = 1.0 + 0.04 * (time.elapsed_secs() * 9.0).sin();
    // Combust: the heat wave, 1 m above the feet, at its radius.
    for au in &o.auras {
        let c = w.avatars[au.owner as usize].pos + Vec3::Y;
        let t = Transform::from_translation(c).with_scale(Vec3::splat(au.radius * pulse));
        mesh(&mut commands, &a.sphere, &a.fire, t);
        gizmos.sphere(Isometry3d::from_translation(c), au.radius * pulse, FIRE);
        gizmos.circle(
            Isometry3d::new(
                c - Vec3::Y * 0.95,
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ),
            au.radius,
            FIRE,
        );
    }
    // Burning players: a flame over the head; immobilised ones: a jade ring at the feet.
    for (&p, k) in &st.kits {
        let Some(av) = w.avatars.get(p as usize).filter(|v| v.alive) else {
            continue;
        };
        for s in &k.statuses {
            match s.kind {
                StatusKind::Burn => {
                    let t = Transform::from_translation(av.pos + Vec3::Y * 2.1)
                        .with_scale(Vec3::splat(0.22 * pulse));
                    mesh(&mut commands, &a.sphere, &a.fire, t);
                    gizmos.sphere(
                        Isometry3d::from_translation(av.pos + Vec3::Y * 2.1),
                        0.25,
                        FIRE,
                    );
                }
                StatusKind::Immobilize => {
                    for r in [0.6, 0.75] {
                        gizmos.circle(
                            Isometry3d::new(
                                av.pos + Vec3::Y * 0.1,
                                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                            ),
                            r,
                            JADE,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    // Ocean's Fury: a blue ring around Poseidon.
    for &p in &o.fury {
        if let Some(av) = w.avatars.get(p as usize) {
            gizmos.circle(
                Isometry3d::new(
                    av.pos + Vec3::Y * 1.0,
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                ),
                0.9,
                WATER,
            );
        }
    }
    // Projectiles between the last two ticks.
    let at = |s: &offence::Shot| {
        let t = ((s.age as f32 - 1.0 + alpha.0) * w.cfg.dt).max(0.0);
        offence::shot_position(w, s, t)
    };
    for s in &o.orbs {
        let p = at(s);
        let t = Transform::from_translation(p).with_scale(Vec3::splat(0.35 * pulse));
        mesh(&mut commands, &a.sphere, &a.plasma, t);
        gizmos.sphere(Isometry3d::from_translation(p), 0.2, PLASMA);
    }
    for s in &o.grasps {
        let p = at(s);
        let t = Transform::from_translation(p).with_scale(Vec3::splat(0.45));
        mesh(&mut commands, &a.sphere, &a.jade, t);
        gizmos.line(center(w, s.owner), p, JADE);
    }
    // The chain to a grasped player while held or pulled.
    for p in &o.pulls {
        gizmos.line(center(w, p.grasper), center(w, p.victim), JADE);
    }
    // Plasma zones and storms: a flat dome on the ground and its edge.
    for z in &o.zones {
        let (mat, h) = if z.storm {
            (&a.storm, 0.6)
        } else {
            (&a.plasma, 0.35)
        };
        let t = Transform::from_translation(z.pos)
            .with_scale(Vec3::new(z.radius, z.radius * h, z.radius) * pulse);
        mesh(&mut commands, &a.sphere, mat, t);
        gizmos.circle(
            Isometry3d::new(
                z.pos + Vec3::Y * 0.05,
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ),
            z.radius,
            PLASMA,
        );
    }
    // The Aqua Cannon: a glow at the nozzle while it charges, then the beam to where it stops.
    for c in &o.cannons {
        let owner = &w.avatars[c.owner as usize];
        if !c.firing {
            let nozzle = owner.pos + Vec3::Y * 1.4 + owner.look_dir() * 0.9;
            let charge =
                ((w.tick - c.start) as f32 + alpha.0) / (c.fire_at - c.start).max(1) as f32;
            let t =
                Transform::from_translation(nozzle).with_scale(Vec3::splat(0.15 + 0.25 * charge));
            mesh(&mut commands, &a.sphere, &a.water, t);
            continue;
        }
        let d = c.to - c.from;
        let len = d.length();
        if len < 1e-3 {
            continue;
        }
        let t = Transform::from_translation(c.from + d * 0.5)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, d / len))
            .with_scale(Vec3::new(0.3 * pulse, len, 0.3 * pulse));
        mesh(&mut commands, &a.cylinder, &a.water, t);
        gizmos.line(c.from, c.to, Color::WHITE);
    }
    // Smoke clouds (`_cloudObject` scaled to `CloudRadius`).
    for c in &o.clouds {
        let t = Transform::from_translation(c.pos).with_scale(Vec3::splat(c.radius));
        mesh(&mut commands, &a.sphere, &a.smoke, t);
    }
}

pub struct AbilityFxOffencePlugin;

impl Plugin for AbilityFxOffencePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            // Before `fx.rs` takes the step's events (`SceneSet::Frame`).
            .add_systems(
                Update,
                events.in_set(SceneSet::Sync).run_if(resource_exists::<Sim>),
            )
            .add_systems(Update, (draw, flashes).in_set(SceneSet::Draw));
    }
}
