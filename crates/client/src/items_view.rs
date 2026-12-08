//! Pickups and supply crates as the sim has them (`World::items`, Task 12): a weapon pickup is its weapon's
//! model lying where it rests, the other pickups and the crates are plain shapes in their colours
//! **(inferred: the `*Pickupable` and `SupplyCrate` prefabs' art is not converted yet; the families
//! replace these with it)**. Drawing only.
use bevy::prelude::*;
use rusty1v1_sim::items::{CrateState, PickupId, PickupKind};
use std::collections::HashMap;
use std::f32::consts::PI;

use crate::boot::Library;
use crate::sim::Sim;

#[derive(Resource, Default)]
struct Drawn {
    pickups: HashMap<PickupId, Entity>,
    crates: HashMap<u32, Entity>,
    mats: Option<Mats>,
}

struct Mats {
    cube: Handle<Mesh>,
    ammo: Handle<StandardMaterial>,
    materials: Handle<StandardMaterial>,
    cube_mat: Handle<StandardMaterial>,
    tag: Handle<StandardMaterial>,
    crate_mat: Handle<StandardMaterial>,
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    sim: Res<Sim>,
    lib: Res<Library>,
    mut drawn: ResMut<Drawn>,
    mut transforms: Query<&mut Transform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
) {
    let w = sim.world();
    let Some(items) = &w.items else {
        return;
    };
    let mats = drawn.mats.get_or_insert_with(|| {
        let mut m = |c: Color| {
            materials.add(StandardMaterial {
                base_color: c,
                perceptual_roughness: 0.8,
                ..default()
            })
        };
        Mats {
            cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            ammo: m(Color::srgb(0.95, 0.75, 0.2)),
            materials: m(Color::srgb(0.6, 0.42, 0.25)),
            cube_mat: m(Color::srgb(0.3, 0.8, 1.0)),
            tag: m(Color::srgb(0.85, 0.85, 0.9)),
            crate_mat: m(Color::srgb(0.55, 0.36, 0.2)),
        }
    });
    let (cube, ammo, mat, cube_mat, tag, crate_mat) = (
        mats.cube.clone(),
        mats.ammo.clone(),
        mats.materials.clone(),
        mats.cube_mat.clone(),
        mats.tag.clone(),
        mats.crate_mat.clone(),
    );
    // Gone pickups.
    drawn.pickups.retain(|id, e| {
        let keep = items.pickups.contains_key(id);
        if !keep {
            commands.entity(*e).try_despawn();
        }
        keep
    });
    let spin = time.elapsed_secs() * 1.5;
    for (id, p) in &items.pickups {
        let at = Transform::from_translation(p.pos + Vec3::Y * 0.3)
            .with_rotation(Quat::from_rotation_y(spin));
        if let Some(&e) = drawn.pickups.get(id) {
            if let Ok(mut t) = transforms.get_mut(e) {
                *t = at;
            }
            continue;
        }
        let root = commands.spawn((at, Visibility::default())).id();
        match &p.kind {
            PickupKind::Weapon { def, .. } => {
                let parts = w.cfg.kit.get(*def).map_or(&[][..], |d| lib.weapon(d));
                // GLB models are mirrored: turned half round (`docs/port/coordinates.md`).
                let fix = commands
                    .spawn((
                        Transform::from_rotation(Quat::from_rotation_y(PI)),
                        Visibility::default(),
                        ChildOf(root),
                    ))
                    .id();
                for part in parts {
                    commands.spawn((
                        Mesh3d(part.mesh.clone()),
                        MeshMaterial3d(part.material.clone()),
                        part.transform,
                        ChildOf(fix),
                    ));
                }
                if parts.is_empty() {
                    commands.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(cube_mat.clone()),
                        Transform::from_scale(Vec3::new(0.15, 0.2, 0.8)),
                        ChildOf(root),
                    ));
                }
            }
            kind => {
                let (m, size) = match kind {
                    PickupKind::Ammo => (ammo.clone(), Vec3::new(0.5, 0.35, 0.35)),
                    PickupKind::Materials(_) => (mat.clone(), Vec3::new(0.6, 0.3, 0.6)),
                    PickupKind::PowerCube => (cube_mat.clone(), Vec3::splat(0.4)),
                    _ => (tag.clone(), Vec3::new(0.3, 0.45, 0.05)),
                };
                commands.spawn((
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(m),
                    Transform::from_scale(size),
                    ChildOf(root),
                ));
            }
        }
        drawn.pickups.insert(*id, root);
    }
    // Crates until they are gone.
    let defs = w
        .cfg
        .map
        .loot
        .as_ref()
        .map_or(&[][..], |l| l.crates.as_slice());
    for (i, (state, def)) in items.crates.iter().zip(defs).enumerate() {
        let i = i as u32;
        let shown = *state != CrateState::Gone;
        match (shown, drawn.crates.get(&i)) {
            (true, None) => {
                let e = commands
                    .spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(crate_mat.clone()),
                        Transform {
                            translation: def.position + Vec3::Y * 0.4,
                            rotation: def.rotation,
                            scale: Vec3::new(1.1, 0.8, 0.75),
                        },
                    ))
                    .id();
                drawn.crates.insert(i, e);
            }
            (false, Some(&e)) => {
                commands.entity(e).try_despawn();
                drawn.crates.remove(&i);
            }
            _ => {}
        }
    }
}

/// A new match starts with nothing drawn (its entities went with the last one, `menu::leave`).
fn reset(mut drawn: ResMut<Drawn>) {
    drawn.pickups.clear();
    drawn.crates.clear();
}

pub struct ItemsViewPlugin;

impl Plugin for ItemsViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drawn>()
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                draw.after(reset)
                    .run_if(resource_exists::<Sim>)
                    .run_if(resource_exists::<Library>),
            );
    }
}
