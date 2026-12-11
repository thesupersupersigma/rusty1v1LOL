//! What the offence abilities look like (Task 16 B2, `rusty1v1_sim::abilities::offence`): Combust's heat wave and
//! burns, the Electro Orb and its plasma zone, Dragon's Grasp's chain, the Aqua Cannon's beam, Ocean's Fury,
//! the Electrostorm and the Smoke Cloud, drawn from the sim's state every frame.
//!
//! Task 17: the original's sounds (their MasterAudio groups) and particle effects (the `CombustAura`,
//! `BurnStatusVFX`, `ElectroOrbMuzzle`, `ElectroOrbProjectile`, `ElectroField`, `DragonsGraspProjectile`,
//! `DragonsGraspImmobilizeVFX`, `DragonsGraspPullVFX`, `PoseidonAquaCannon`, `PoseidonOceansFury` prefabs) through
//! `ability_art.rs`; each is cited where it plays. Without `ignored/assets/abilities/` (optional) they are silent
//! and drawn as the Task 16 stand-ins: coloured translucent spheres, discs, a beam and chain lines, and short
//! flashes from the family's events. The chain itself (a `LineRenderer` of the Jade Dragon skin's
//! `JadeDragonSkinVFX`) and the Smoke Cloud (no prefab in the export) stay stand-ins.
use bevy::color::Alpha as _;
use bevy::prelude::*;
use rusty1v1_sim::abilities::{offence, AbilityEvent, StatusKind};
use rusty1v1_sim::{EntityId, SimEvent};
use std::collections::HashMap;

use crate::ability_art::{AbilityArt, Kept, Laser};
use crate::scene::{Alpha, SceneSet};
use crate::sim::Sim;

/// `Combust UX.asset` `TickBombIntervals`: seconds after the press when `CombustTick` plays (and the white tint).
const TICK_BOMBS: [f32; 9] = [1.0, 1.5, 2.0, 2.25, 2.5, 2.6, 2.7, 2.8, 2.9];

/// What a kept effect or loop stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Aura(EntityId),
    Burn(EntityId),
    Orb(u32),
    Zone(u32),
    Grasp(u32),
    Hold(EntityId),
    Pull(EntityId),
    Cannon(EntityId),
    Fury(EntityId),
}

#[derive(Resource, Default)]
struct Art {
    effects: Kept<Key>,
    loops: Kept<Key>,
    /// Each heat wave's age last frame (the tick bombs fire as it passes their times).
    ticks: HashMap<EntityId, f32>,
}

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

/// The family's events: their sounds and one-shot effects; without the art, short flashes where something
/// happened (`ChainSnapVFX`, the zone's spawn, the grasp's return, Conductivity's heal).
fn events(mut commands: Commands, sim: Res<Sim>, mut art: ResMut<AbilityArt>) {
    let w = sim.world();
    let feet = |p: EntityId| w.avatars.get(p as usize).map_or(Vec3::ZERO, |a| a.pos);
    for e in &sim.events {
        let SimEvent::Ability {
            what: AbilityEvent::Offence(o),
            ..
        } = *e
        else {
            continue;
        };
        let mine = |p: EntityId| p == sim.me;
        let sound = match o {
            // `CombustBehaviour.cs:82`: `AppearSound` at the player.
            offence::Event::Combust { player } => Some(("CombustAppear", Some(feet(player)))),
            // `ElectroOrbAbility.cs:78`: `FireProjectileSound` at the player.
            offence::Event::OrbFired { player, .. } => Some(("ElectroOrbFire", Some(feet(player)))),
            // `ElectroOrbZone.cs:92` / `ElectrostormBehaviour.cs:61`: `_fxSpawnSound` (the storm's group name is
            // inferred: its prefab is not in the export).
            offence::Event::Zone {
                pos, storm, player, ..
            } => Some(if storm {
                ("ElectrostormSpawn", Some(feet(player)))
            } else {
                ("PlasmaFieldSpawn", Some(pos))
            }),
            // `ConductivityBehaviour.cs:59-61`: `HealSound`, 2D, the owner only.
            offence::Event::Conductivity { player, .. } if mine(player) => {
                Some(("ConductivitySFX", None))
            }
            // `DragonsGraspBehaviour.cs:103, 125, 146`: at the grasper, the hit and pull at the victim unless mine.
            offence::Event::GraspFired { player } => {
                Some(("DragonsGraspActivationSFX", Some(feet(player))))
            }
            offence::Event::Grasped { player, victim } => Some((
                "DragonsGraspChainSFX",
                Some(feet(if mine(player) { player } else { victim })),
            )),
            offence::Event::Pulled { player, victim } => Some((
                "DragonsGraspPullSFX",
                Some(feet(if mine(player) { player } else { victim })),
            )),
            // `AquaCannonBehaviour.cs:160`: the wind-up at the player's position (the blast is kept, `art`).
            offence::Event::CannonCharge { player } => {
                Some(("CannonWindUpSFX", Some(feet(player))))
            }
            // `OceansFuryBehaviour.cs:89`: `StartSound` at the player.
            offence::Event::Fury { player, on: true } => {
                Some(("OceansFuryStartSFX", Some(feet(player))))
            }
            // `SmokeCloudAbility.cs:17`: `CloudSpawnSound` at the cloud (group name inferred: no UX asset on disk).
            offence::Event::Cloud { pos, .. } => Some(("SmokeCloudSpawn", Some(pos))),
            _ => None,
        };
        if let Some((name, at)) = sound {
            art.sound(&mut commands, name, at);
        }
        // `ElectroOrbAbility.cs:74-79`: `FireProjectileVFX` where the orb leaves, along the shot.
        if let offence::Event::OrbFired { pos, player } = o {
            let dir = w
                .avatars
                .get(player as usize)
                .map_or(Vec3::NEG_Z, |a| a.look_dir());
            art.effect(
                &mut commands,
                "ElectroOrbMuzzle",
                Transform::from_translation(pos).looking_to(dir, Vec3::Y),
                1.0,
            );
        }
        if art.loaded() {
            continue;
        }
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
    art: Res<AbilityArt>,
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
    // The chain (the Jade Dragon skin's `LineRenderer`, not in the export) and the cloud are drawn either way.
    for s in &o.grasps {
        let t = ((s.age as f32 - 1.0 + alpha.0) * w.cfg.dt).max(0.0);
        gizmos.line(center(w, s.owner), offence::shot_position(w, s, t), JADE);
    }
    for p in &o.pulls {
        gizmos.line(center(w, p.grasper), center(w, p.victim), JADE);
    }
    for c in &o.clouds {
        let t = Transform::from_translation(c.pos).with_scale(Vec3::splat(c.radius));
        mesh(&mut commands, &a.sphere, &a.smoke, t);
    }
    if art.loaded() {
        return;
    }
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
}

/// The state's effects and looping sounds, kept while what they show lasts; the tick bombs.
fn art(
    mut commands: Commands,
    sim: Res<Sim>,
    alpha: Res<Alpha>,
    mut art: ResMut<AbilityArt>,
    mut kept: ResMut<Art>,
) {
    let w = sim.world();
    let Some(st) = w.abilities.as_ref() else {
        return;
    };
    let o = &st.offence;
    let feet = |p: EntityId| sim.feet(p, alpha.0);
    let at = |s: &offence::Shot| {
        let t = ((s.age as f32 - 1.0 + alpha.0) * w.cfg.dt).max(0.0);
        offence::shot_position(w, s, t)
    };
    let here = |p: Vec3| Transform::from_translation(p);
    let mut fx: Vec<(Key, &'static str, Transform, f32, f32)> = Vec::new();
    let mut loops: Vec<(Key, &'static str, Vec3, f32)> = Vec::new();
    for au in &o.auras {
        // `CombustBehaviour.Perform`: the aura follows the player (`_followPos`), sized to `HeatWaveRange`
        // (`SetAuraSize`); `LoopSound` follows him until it goes.
        fx.push((
            Key::Aura(au.owner),
            "CombustAura",
            here(feet(au.owner)),
            1.0,
            au.radius,
        ));
        loops.push((Key::Aura(au.owner), "CombustLoop", feet(au.owner), 1.0));
        // `CombustBehaviour.Update` / `ApplyBombTintEffect`: `TickBombSound` at each `TickBombIntervals` time.
        let prev = kept.ticks.insert(au.owner, au.age).unwrap_or(0.0);
        for _ in TICK_BOMBS.into_iter().filter(|&t| prev < t && t <= au.age) {
            art.sound(&mut commands, "CombustTick", Some(feet(au.owner)));
        }
    }
    kept.ticks
        .retain(|p, _| o.auras.iter().any(|a| a.owner == *p));
    // `BurnStatus`: `BurnVFX` at the burning player's feet, following him (`BurnStatus.cs:33`).
    for (&p, k) in &st.kits {
        if k.statuses.iter().any(|s| s.kind == StatusKind::Burn)
            && w.avatars.get(p as usize).is_some_and(|a| a.alive)
        {
            fx.push((Key::Burn(p), "BurnStatusVFX", here(feet(p)), 1.0, 0.0));
        }
    }
    // `ElectroOrbProjectile`: the orb and its `_ambientSound` loop.
    for s in &o.orbs {
        let p = at(s);
        fx.push((
            Key::Orb(s.id),
            "ElectroOrbProjectile",
            here(p).looking_to(s.dir, Vec3::Y),
            1.0,
            0.0,
        ));
        loops.push((Key::Orb(s.id), "ElectroOrbProjectileLoopSFX", p, 1.0));
    }
    // `ElectroOrbZone` (`SetRadius(ZoneSize)`) and its `_continuousSound`; the Electrostorm's prefab is not in the
    // export: the plasma zone's effect at its radius stands in **(inferred)**, with `ElectrostormLoop`.
    for z in &o.zones {
        fx.push((Key::Zone(z.id), "ElectroField", here(z.pos), 1.0, z.radius));
        let name = if z.storm {
            "ElectrostormLoop"
        } else {
            "PlasmaFieldLoop"
        };
        loops.push((Key::Zone(z.id), name, z.pos, 1.0));
    }
    // `DragonsGraspProjectile` flying along the shot.
    for s in &o.grasps {
        let t = here(at(s)).looking_to(s.dir, Vec3::Y);
        fx.push((Key::Grasp(s.id), "DragonsGraspProjectile", t, 1.0, 0.0));
    }
    // A grasped player: `ImmobilizeVFX` while held, `PullVFX` while pulled.
    for p in &o.pulls {
        let (key, name) = if p.to.is_some() {
            (Key::Pull(p.victim), "DragonsGraspPullVFX")
        } else {
            (Key::Hold(p.victim), "DragonsGraspImmobilizeVFX")
        };
        fx.push((key, name, here(feet(p.victim)), 1.0, 0.0));
    }
    // `AquaCannonBehaviour.HandleCannonMovement`: the VFX at the nozzle, `LookRotation(-direction)`, stretched to
    // the beam (`LaserLengthController.ChangeLength`); `CannonBlastSound` follows Poseidon until it stops (`:164-179`).
    for c in o.cannons.iter().filter(|c| c.firing) {
        let d = c.to - c.from;
        let t = here(c.from).looking_to(-d.normalize_or(Vec3::NEG_Z), Vec3::Y);
        fx.push((Key::Cannon(c.owner), "PoseidonAquaCannon", t, 1.0, 0.0));
        loops.push((Key::Cannon(c.owner), "CannonBlastSFX", feet(c.owner), 1.0));
    }
    // `OceansFuryBehaviour`: `OceansFuryVFX` on Poseidon while it is on.
    for &p in &o.fury {
        fx.push((Key::Fury(p), "PoseidonOceansFury", here(feet(p)), 1.0, 0.0));
    }
    let kept = &mut *kept;
    kept.effects.effects(&mut commands, &mut art, fx);
    kept.loops.sounds(&mut commands, &mut art, loops);
    for c in o.cannons.iter().filter(|c| c.firing) {
        if let Some(e) = kept.effects.get(Key::Cannon(c.owner)) {
            commands
                .entity(e)
                .try_insert(Laser(c.to.distance(c.from), c.to));
        }
    }
}

/// A new match starts with nothing kept.
fn reset(mut kept: ResMut<Art>) {
    kept.effects.clear();
    kept.loops.clear();
    kept.ticks.clear();
}

pub struct AbilityFxOffencePlugin;

impl Plugin for AbilityFxOffencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Art>()
            .add_systems(Startup, setup)
            .add_systems(Update, reset.run_if(resource_added::<Sim>))
            // Before `fx.rs` takes the step's events (`SceneSet::Frame`).
            .add_systems(
                Update,
                events.in_set(SceneSet::Sync).run_if(resource_exists::<Sim>),
            )
            .add_systems(Update, (draw, flashes).in_set(SceneSet::Draw))
            .add_systems(
                Update,
                art.in_set(SceneSet::Draw)
                    .after(reset)
                    .run_if(resource_exists::<Sim>),
            );
    }
}
