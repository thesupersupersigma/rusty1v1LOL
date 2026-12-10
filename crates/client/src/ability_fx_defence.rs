//! The defence abilities as the sim has them (Task 16 B3, `abilities/defence.rs`): Sentinel's barrier and its
//! shockwave, Protective Armor's shield, Caesar's soldiers and their javelins, Frosty's snowball and its burst,
//! Frosty Recovery's ice chunk and goo. Drawing only, read from `World::abilities` and the `AbilityEvent::Defence`
//! events. **Stand-ins (inferred)**: the original's prefabs (`BarrierShockwave`, `RoyalDecree` with
//! `SM_Chr_Captain_Male_01`, `Snowball`, `FrostyRecoveryPickup`) and their VFX and sounds are not in
//! `ignored/assets/` yet, so these are plain translucent shapes in the abilities' colours, without sound.
use bevy::prelude::*;
use rusty1v1_sim::abilities::defence::{Event, ShotKind, SOLDIER_HEIGHT, SOLDIER_RADIUS};
use rusty1v1_sim::abilities::{class_of, AbilityEvent, Class, StatusKind};
use rusty1v1_sim::SimEvent;
use std::collections::HashMap;

use crate::scene::SceneSet;
use crate::sim::Sim;

/// The barrier's front `BoxCollider` (`BarrierShockwave.prefab`): 6.5 x 3 x 0.1 m.
const BARRIER_SIZE: Vec3 = Vec3::new(6.5, 3.0, 0.1);
/// How long a shockwave or burst flash stays, seconds.
const FLASH: f32 = 0.45;

/// What a drawn entity stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Barrier(u32),
    Soldier(u32),
    Snowball(u32),
    Shot(u32),
    Goo(u32),
    Shield(u32),
}

#[derive(Resource, Default)]
struct Drawn {
    things: HashMap<Key, Entity>,
    looks: Option<Looks>,
}

struct Looks {
    cube: Handle<Mesh>,
    ball: Handle<Mesh>,
    soldier: Handle<Mesh>,
    javelin: Handle<Mesh>,
    barrier: Handle<StandardMaterial>,
    shield: Handle<StandardMaterial>,
    gold: Handle<StandardMaterial>,
    building: Handle<StandardMaterial>,
    snow: Handle<StandardMaterial>,
    ice: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
}

/// A flash that fades out and goes.
#[derive(Component)]
struct Flash {
    left: f32,
    grow: f32,
}

fn looks(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Looks {
    let mut glow = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    let (barrier, shield, building, ice) = (
        glow(Color::srgba(0.35, 0.75, 1.0, 0.45)),
        glow(Color::srgba(0.45, 0.8, 1.0, 0.22)),
        glow(Color::srgba(1.0, 0.8, 0.3, 0.35)),
        glow(Color::srgba(0.7, 0.92, 1.0, 0.85)),
    );
    let mut solid = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    Looks {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        ball: meshes.add(Sphere::new(1.0)),
        soldier: meshes.add(Capsule3d::new(
            SOLDIER_RADIUS,
            SOLDIER_HEIGHT - 2.0 * SOLDIER_RADIUS,
        )),
        javelin: meshes.add(Cylinder::new(0.04, 1.6)),
        barrier,
        shield,
        gold: solid(Color::srgb(0.95, 0.72, 0.2)),
        building,
        snow: solid(Color::srgb(0.95, 0.97, 1.0)),
        ice,
        wood: solid(Color::srgb(0.6, 0.45, 0.25)),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    sim: Res<Sim>,
    mut drawn: ResMut<Drawn>,
    mut transforms: Query<&mut Transform>,
    mut mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = sim.world();
    let l = drawn
        .looks
        .get_or_insert_with(|| looks(&mut meshes, &mut materials));
    let (cube, ball, soldier, javelin) = (
        l.cube.clone(),
        l.ball.clone(),
        l.soldier.clone(),
        l.javelin.clone(),
    );
    let (barrier, shield, gold, building, snow, ice, wood) = (
        l.barrier.clone(),
        l.shield.clone(),
        l.gold.clone(),
        l.building.clone(),
        l.snow.clone(),
        l.ice.clone(),
        l.wood.clone(),
    );
    // Everything to draw this frame: (what, where, mesh, material).
    let mut want: Vec<(Key, Transform, Handle<Mesh>, Handle<StandardMaterial>)> = Vec::new();
    if let Some(st) = &w.abilities {
        let d = &st.defence;
        for b in &d.barriers {
            let t = Transform::from_translation(b.pos)
                .looking_to(b.dir, Vec3::Y)
                .with_scale(BARRIER_SIZE);
            want.push((Key::Barrier(b.id), t, cube.clone(), barrier.clone()));
        }
        for s in &d.soldiers {
            // Building or dissolving: see-through gold (the dissolve material); standing: gold.
            let mat = if s.progress < 1.0 || s.dead_until.is_some() {
                building.clone()
            } else {
                gold.clone()
            };
            let t = Transform::from_translation(s.pos + Vec3::Y * SOLDIER_HEIGHT * 0.5)
                .with_rotation(Quat::from_rotation_y(s.yaw));
            want.push((Key::Soldier(s.id), t, soldier.clone(), mat));
        }
        for b in &d.snowballs {
            let r = rusty1v1_sim::abilities::defence::BALL_RADIUS * b.scale;
            let t = Transform::from_translation(b.pos).with_scale(Vec3::splat(r));
            want.push((Key::Snowball(b.id), t, ball.clone(), snow.clone()));
        }
        for s in &d.shots {
            let t = match s.kind {
                ShotKind::Javelin => Transform::from_translation(s.pos).with_rotation(
                    Quat::from_rotation_arc(Vec3::Y, s.vel.normalize_or(Vec3::Y)),
                ),
                ShotKind::Ice => Transform::from_translation(s.pos).with_scale(Vec3::splat(0.2)),
            };
            let (mesh, mat) = match s.kind {
                ShotKind::Javelin => (javelin.clone(), wood.clone()),
                ShotKind::Ice => (ball.clone(), ice.clone()),
            };
            want.push((Key::Shot(s.id), t, mesh, mat));
        }
        for g in &d.goo {
            let t = Transform::from_translation(g.pos + Vec3::Y * 0.15)
                .with_scale(Vec3::new(0.5, 0.25, 0.5));
            want.push((Key::Goo(g.id), t, ball.clone(), ice.clone()));
        }
        // Protective Armor's `ShieldVFX` while its status is on.
        for (&id, k) in &st.kits {
            let on = k.statuses.iter().any(|s| {
                s.kind == StatusKind::Defence
                    && class_of(w, s.ability) == Some(Class::ProtectiveArmor)
            });
            if on && w.avatars.get(id as usize).is_some_and(|a| a.alive) {
                let at = sim.feet(id, sim.alpha()) + Vec3::Y * 0.9;
                let t = Transform::from_translation(at).with_scale(Vec3::new(0.75, 1.1, 0.75));
                want.push((Key::Shield(id), t, ball.clone(), shield.clone()));
            }
        }
    }
    let keep: Vec<Key> = want.iter().map(|x| x.0).collect();
    drawn.things.retain(|k, e| {
        let stay = keep.contains(k);
        if !stay {
            commands.entity(*e).try_despawn();
        }
        stay
    });
    for (key, t, mesh, mat) in want {
        match drawn.things.get(&key) {
            Some(&e) => {
                if let Ok(mut tr) = transforms.get_mut(e) {
                    *tr = t;
                }
                if let Ok(mut m) = mats.get_mut(e) {
                    if m.0 != mat {
                        m.0 = mat;
                    }
                }
            }
            None => {
                let e = commands
                    .spawn((Mesh3d(mesh), MeshMaterial3d(mat), t, Visibility::default()))
                    .id();
                drawn.things.insert(key, e);
            }
        }
    }
}

/// The moments: the shockwave's box and the snowball's burst flash.
fn moments(
    mut commands: Commands,
    sim: Res<Sim>,
    mut drawn: ResMut<Drawn>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut flashes = Vec::new();
    for e in &sim.events {
        let SimEvent::Ability {
            what: AbilityEvent::Defence(d),
            ..
        } = e
        else {
            continue;
        };
        match *d {
            // `CalculateHits`' box: 6.5 x 3 x 6 m ahead of the barrier.
            Event::Shockwave { pos, dir, .. } => {
                let t = Transform::from_translation(pos + dir * 3.0)
                    .looking_to(dir, Vec3::Y)
                    .with_scale(Vec3::new(6.5, 3.0, 6.0));
                flashes.push((t, false));
            }
            Event::Crashed { pos, radius, .. } => {
                flashes.push((
                    Transform::from_translation(pos).with_scale(Vec3::splat(radius)),
                    true,
                ));
            }
            _ => {}
        }
    }
    if flashes.is_empty() {
        return;
    }
    let l = drawn
        .looks
        .get_or_insert_with(|| looks(&mut meshes, &mut materials));
    let (cube, ball) = (l.cube.clone(), l.ball.clone());
    for (t, round) in flashes {
        let mat = materials.add(StandardMaterial {
            base_color: if round {
                Color::srgba(1.0, 1.0, 1.0, 0.6)
            } else {
                Color::srgba(0.4, 0.8, 1.0, 0.5)
            },
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            Mesh3d(if round { ball.clone() } else { cube.clone() }),
            MeshMaterial3d(mat),
            t,
            Flash {
                left: FLASH,
                grow: if round { 1.0 } else { 0.0 },
            },
        ));
    }
}

fn fade(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(
        Entity,
        &mut Flash,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    for (e, mut f, mut t, m) in &mut q {
        f.left -= dt;
        if f.left <= 0.0 {
            materials.remove(&m.0);
            commands.entity(e).try_despawn();
            continue;
        }
        t.scale *= 1.0 + f.grow * dt;
        if let Some(mut mat) = materials.get_mut(&m.0) {
            mat.base_color.set_alpha(0.6 * f.left / FLASH);
        }
    }
}

/// A new match starts with nothing drawn.
fn reset(mut drawn: ResMut<Drawn>) {
    drawn.things.clear();
}

pub struct AbilityFxDefencePlugin;

impl Plugin for AbilityFxDefencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drawn>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                moments
                    .in_set(SceneSet::Sync)
                    .run_if(resource_exists::<Sim>),
            )
            .add_systems(
                Update,
                (draw, fade)
                    .in_set(SceneSet::Draw)
                    .after(reset)
                    .run_if(resource_exists::<Sim>),
            );
    }
}
