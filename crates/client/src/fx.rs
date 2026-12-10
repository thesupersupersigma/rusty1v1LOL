//! What the sim's events look and sound like: muzzle flashes, tracers, damage numbers, dummy
//! flashes, messages and sounds (the hit marker is the HUD's, `hud.rs`). All placeholders; none of it feeds back.
use bevy::audio::Volume;
use bevy::prelude::*;
use rusty1v1_data::combat::AttackType;
use rusty1v1_data::combat::WeaponType;
use rusty1v1_sim::event::{BuildReject, Target};
use rusty1v1_sim::{combat, projectile, SimEvent};

use crate::boot::Library;
use crate::input::Look;
use crate::scene::{muzzle, Alpha, Avatars, MainCamera, MapProp, SceneSet};
use crate::sim::Sim;

const DUMMY_FLASH: f32 = 0.12;
const NUMBER_TIME: f32 = 0.9;
const TRACER_TIME: f32 = 0.1;
const FLASH_TIME: f32 = 0.08;
const TRACER_MAX: f32 = 80.0;

const BODY: Color = Color::WHITE;
const HEADSHOT: Color = Color::srgb(1.0, 0.85, 0.1);

pub fn play(commands: &mut Commands, lib: &Library, name: &str) {
    if let Some((source, volume)) = lib.sound(name) {
        commands.spawn((
            AudioPlayer::new(source),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
        ));
    }
}

/// A short message in the middle of the screen.
#[derive(Resource, Default)]
pub struct Toast {
    pub text: String,
    pub left: f32,
}

impl Toast {
    pub fn show(&mut self, text: &str) {
        self.text = text.into();
        self.left = 2.0;
    }
}

#[derive(Resource, Default)]
pub(crate) struct Tracers(Vec<(Vec3, Vec3, f32)>);

#[derive(Resource)]
struct FlashAssets(Handle<Mesh>, Handle<StandardMaterial>);

#[derive(Component)]
struct Expires(f32);

#[derive(Component)]
struct DamageNumber {
    at: Vec3,
    /// Sideways offset so numbers of rapid fire do not sit on each other, pixels.
    nudge: f32,
    age: f32,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let glow = StandardMaterial {
        base_color: Color::srgb(1.0, 0.85, 0.35),
        unlit: true,
        ..default()
    };
    commands.insert_resource(FlashAssets(
        meshes.add(Sphere::new(0.09)),
        materials.add(glow),
    ));
    let fire = StandardMaterial {
        base_color: Color::srgba(1.0, 0.55, 0.15, 0.55),
        emissive: LinearRgba::rgb(4.0, 1.6, 0.3),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    };
    commands.insert_resource(BlastAssets(
        meshes.add(Sphere::new(1.0)),
        materials.add(fire),
    ));
}

/// Task 13 placeholders (the original's explosion prefabs, projectile meshes and trails are not ported):
/// a fireball growing to the blast radius and fading.
#[derive(Resource)]
struct BlastAssets(Handle<Mesh>, Handle<StandardMaterial>);

#[derive(Component)]
struct Blast {
    radius: f32,
    age: f32,
}

const BLAST_TIME: f32 = 0.45;

fn number(commands: &mut Commands, at: Vec3, damage: i32, color: Color, size: f32, nudge: f32) {
    commands.spawn((
        DamageNumber {
            at,
            nudge,
            age: 0.0,
        },
        Text::new(damage.to_string()),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::splat(1.5),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(-1000),
            ..default()
        },
    ));
}

fn rejection(r: BuildReject) -> &'static str {
    match r {
        BuildReject::Disabled => "Building is off in this mode",
        BuildReject::NoMaterials => "Not enough materials",
        BuildReject::OutOfRange => "Too far away",
        BuildReject::Occupied => "That slot is taken",
        BuildReject::NonBuildable => "You cannot build here",
        BuildReject::Unsupported => "Nothing to build on",
    }
}

#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    mut sim: ResMut<Sim>,
    lib: Res<Library>,
    alpha: Res<Alpha>,
    mut look: ResMut<Look>,
    mut avatars: ResMut<Avatars>,
    mut tracers: ResMut<Tracers>,
    mut toast: ResMut<Toast>,
    flash: Res<FlashAssets>,
    blast: Res<BlastAssets>,
) {
    let events = std::mem::take(&mut sim.events);
    let (me, tick) = (sim.me, sim.world().tick);
    let weapon = |player: u32, slot: u8| {
        let w = sim.world().avatar(player)?.weapons.get(usize::from(slot))?;
        sim.world().cfg.kit.get(w.def)
    };
    for (i, event) in events.iter().enumerate() {
        match *event {
            SimEvent::ShotFired {
                player,
                slot,
                origin,
                dir,
            } => {
                let Some(def) = weapon(player, slot) else {
                    continue;
                };
                if combat::is_melee(def) {
                    play(
                        &mut commands,
                        &lib,
                        if tick % 2 == 0 {
                            "audio/melee_swing_1"
                        } else {
                            "audio/melee_swing_2"
                        },
                    );
                    continue;
                }
                play(
                    &mut commands,
                    &lib,
                    match def.weapon_type {
                        WeaponType::Shotgun => "audio/shot_shotgun",
                        WeaponType::SniperRifle => "audio/shot_sniper",
                        WeaponType::Pistol => "audio/shot_pistol",
                        _ => "audio/shot_ar",
                    },
                );
                let (yaw, pitch) = if player == me {
                    (look.yaw, look.pitch)
                } else {
                    ((-dir.x).atan2(-dir.z), dir.y.asin())
                };
                let from = muzzle(&sim, player, alpha.0, yaw, pitch);
                commands.spawn((
                    Mesh3d(flash.0.clone()),
                    MeshMaterial3d(flash.1.clone()),
                    Transform::from_translation(from),
                    Expires(FLASH_TIME),
                ));
                // A projectile draws itself (`projectiles`): no tracer.
                if def.attack_type == AttackType::Projectile {
                    continue;
                }
                // This shot's hits follow it in the event list; a miss flies on.
                let hits = events[i + 1..]
                    .iter()
                    .take_while(|e| !matches!(e, SimEvent::ShotFired { .. }))
                    .filter_map(|e| match *e {
                        SimEvent::Hit { shooter, point, .. } if shooter == player => Some(point),
                        _ => None,
                    });
                let mut ends: Vec<Vec3> = hits.collect();
                if ends.is_empty() {
                    ends.push(origin + dir * def.range.min(TRACER_MAX));
                }
                tracers
                    .0
                    .extend(ends.into_iter().map(|to| (from, to, TRACER_TIME)));
            }
            SimEvent::Hit {
                shooter,
                slot,
                target,
                point,
                headshots,
                damage,
                ..
            } if shooter == me => {
                let melee = weapon(shooter, slot).is_some_and(combat::is_melee);
                let nudge = ((tick % 5) as f32 - 2.0) * 14.0;
                match target {
                    Target::Avatar(v) => {
                        let color = if headshots > 0 { HEADSHOT } else { BODY };
                        number(
                            &mut commands,
                            point,
                            damage,
                            color,
                            if headshots > 0 { 34.0 } else { 28.0 },
                            nudge,
                        );
                        if let Some(view) = avatars.views.get_mut(v as usize) {
                            view.flash = DUMMY_FLASH;
                        }
                        play(
                            &mut commands,
                            &lib,
                            if melee {
                                "audio/melee_hit"
                            } else if headshots > 0 {
                                "audio/hit_head"
                            } else {
                                "audio/hit_body"
                            },
                        );
                    }
                    Target::Piece(_) => {
                        number(
                            &mut commands,
                            point,
                            damage,
                            Color::srgb(0.75, 0.75, 0.75),
                            20.0,
                            nudge,
                        );
                        play(
                            &mut commands,
                            &lib,
                            if tick % 2 == 0 {
                                "audio/hit_building_1"
                            } else {
                                "audio/hit_building_2"
                            },
                        );
                    }
                    Target::World | Target::Prop(_) | Target::Construct(_) | Target::Decoy(_) => {}
                }
            }
            SimEvent::Damaged { victim, .. } if victim == me => play(
                &mut commands,
                &lib,
                if tick % 2 == 0 {
                    "audio/hit_me_1"
                } else {
                    "audio/hit_me_2"
                },
            ),
            SimEvent::Exploded {
                pos,
                radius,
                visible: true,
                ..
            } => {
                commands.spawn((
                    Mesh3d(blast.0.clone()),
                    MeshMaterial3d(blast.1.clone()),
                    Transform::from_translation(pos).with_scale(Vec3::splat(0.01)),
                    Blast { radius, age: 0.0 },
                ));
                play(&mut commands, &lib, "audio/build_destroy");
            }
            SimEvent::PieceBuilt { .. } => play(&mut commands, &lib, "audio/build_place"),
            SimEvent::PieceRemoved { .. } => play(&mut commands, &lib, "audio/build_destroy"),
            SimEvent::PieceEdited { .. } => play(&mut commands, &lib, "audio/edit_finish"),
            // Holding the button over a filled slot is refused every tick; that needs no message.
            SimEvent::BuildRejected { player, reason, .. }
                if player == me && reason != BuildReject::Occupied =>
            {
                toast.show(rejection(reason))
            }
            SimEvent::EditRejected { player, .. } if player == me => toast.show("Edit refused"),
            SimEvent::Respawned { player, .. } if player == me => {
                if let Some(a) = sim.world().avatar(me) {
                    *look = Look {
                        yaw: a.yaw,
                        pitch: a.pitch,
                    };
                }
            }
            _ => {}
        }
    }
}

fn blasts(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut Blast, &mut Transform)>,
) {
    for (e, mut b, mut t) in &mut q {
        b.age += time.delta_secs();
        if b.age > BLAST_TIME {
            commands.entity(e).despawn();
            continue;
        }
        // Out to the radius in the first third, then shrinking away.
        let k = b.age / BLAST_TIME;
        let size = if k < 0.33 {
            k / 0.33
        } else {
            1.0 - (k - 0.33) / 0.67 * 0.6
        };
        t.scale = Vec3::splat(b.radius * size.max(0.01));
    }
}

/// Flying projectiles between the last two ticks: a glowing ball of the prefab's `_projectileSize` and a
/// short trail.
fn projectiles(sim: Option<Res<Sim>>, alpha: Res<Alpha>, mut gizmos: Gizmos) {
    let Some(sim) = sim else { return };
    let w = sim.world();
    let Some(st) = &w.projectiles else { return };
    for s in &st.shots {
        let t = ((s.age as f32 - 1.0 + alpha.0) * w.cfg.dt).max(0.0);
        let at = projectile::position(w, s, t);
        let back = projectile::position(w, s, (t - 0.06).max(0.0));
        let size = projectile::table()
            .projectile(&w.cfg.kit[s.def].id)
            .map_or(0.2, |p| p.size);
        gizmos.sphere(
            Isometry3d::from_translation(at),
            size * 0.5,
            Color::srgb(1.0, 0.6, 0.2),
        );
        gizmos.line(back, at, Color::srgb(1.0, 0.85, 0.5));
    }
}

/// What a map mesh is to the props: an explosive prop's body or warning circle, or a platform.
#[derive(Component)]
enum DynProp {
    Body(usize),
    Warning(usize, Transform),
    Platform(usize, Vec3),
}

fn tag_props(
    mut commands: Commands,
    sim: Option<Res<Sim>>,
    q: Query<(Entity, &MapProp, &Transform), Without<DynProp>>,
    mut done: Local<bool>,
) {
    let Some(sim) = sim else { return };
    if *done {
        return;
    }
    let w = sim.world();
    let Some(sp) = projectile::scene(w) else {
        *done = true;
        return;
    };
    for (e, MapProp(i), t) in &q {
        let path = &w.cfg.map.props[*i].path;
        let tag = if let Some(k) = sp
            .explosive
            .iter()
            .position(|p| projectile::owns(&p.path, path))
        {
            if path.contains("/DamageZoneIndicator/") {
                DynProp::Warning(k, *t)
            } else {
                DynProp::Body(k)
            }
        } else if let Some(k) = sp
            .platforms
            .iter()
            .position(|p| projectile::owns(&p.path, path))
        {
            DynProp::Platform(k, t.translation)
        } else {
            continue;
        };
        commands.entity(e).insert(tag);
    }
    *done = !q.is_empty();
}

/// Exploded props go, primed ones show their blast circle growing (`AreaOfEffectIndicator.ActivateIndicator`
/// over `_damageZoneAppearanceTime`, **inferred**: a disc of the blast's diameter), platforms follow the clock.
fn props(
    sim: Option<Res<Sim>>,
    alpha: Res<Alpha>,
    mut q: Query<(&DynProp, &mut Transform, &mut Visibility)>,
) {
    let Some(sim) = sim else { return };
    let w = sim.world();
    let (Some(st), Some(sp)) = (&w.projectiles, projectile::scene(w)) else {
        return;
    };
    let dt = w.cfg.dt;
    for (d, mut t, mut vis) in &mut q {
        match d {
            DynProp::Body(i) => {
                let gone = st.props.get(*i).is_some_and(|p| p.gone);
                vis.set_if_neq(if gone {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
            DynProp::Warning(i, base) => {
                let (Some(p), Some(def)) = (st.props.get(*i), sp.explosive.get(*i)) else {
                    continue;
                };
                *t = *base;
                if let Some(f) = p.fuse {
                    let total = rusty1v1_sim::world::ticks(def.explosion_delay, dt).max(1);
                    let shown = (total - f) as f32 * dt + alpha.0 * dt;
                    let k = (shown / def.zone_appearance_time.max(1e-3)).min(1.0);
                    let d = def.explosion.radius * 2.0 * k;
                    t.scale = Vec3::new(d, base.scale.y.max(0.01), d);
                }
            }
            DynProp::Platform(i, base) => {
                let time = (w.tick as f64 - 2.0 + alpha.0 as f64) * dt as f64;
                t.translation = *base + projectile::platform_offset(w, *i, time);
            }
        }
    }
}

fn tracers(time: Res<Time>, mut tracers: ResMut<Tracers>, mut gizmos: Gizmos) {
    tracers.0.retain_mut(|(from, to, left)| {
        gizmos.line(*from, *to, Color::srgb(1.0, 0.9, 0.45));
        *left -= time.delta_secs();
        *left > 0.0
    });
}

fn expire(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Expires)>) {
    for (e, mut left) in &mut q {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(e).despawn();
        }
    }
}

fn numbers(
    mut commands: Commands,
    time: Res<Time>,
    camera: Single<(&Camera, &Transform), With<MainCamera>>,
    mut q: Query<(Entity, &mut DamageNumber, &mut Node, &mut Visibility)>,
) {
    // The camera has no parent, so its transform is already the global one for this frame.
    let (camera, at) = (camera.0, GlobalTransform::from(*camera.1));
    for (e, mut n, mut node, mut visible) in &mut q {
        n.age += time.delta_secs();
        if n.age > NUMBER_TIME {
            commands.entity(e).despawn();
            continue;
        }
        match camera.world_to_viewport(&at, n.at + Vec3::Y * (0.25 + n.age)) {
            Ok(p) => {
                node.left = px(p.x + n.nudge - 10.0);
                node.top = px(p.y - 14.0);
                visible.set_if_neq(Visibility::Inherited);
            }
            Err(_) => {
                visible.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

pub struct FxPlugin;

impl Plugin for FxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toast>()
            .init_resource::<Tracers>()
            .add_systems(Startup, setup)
            .add_systems(Update, events.in_set(SceneSet::Frame))
            .add_systems(Update, (tracers, expire, blasts).in_set(SceneSet::Draw))
            .add_systems(
                Update,
                (tag_props, props, projectiles)
                    .chain()
                    .in_set(SceneSet::Draw),
            )
            // After the camera has moved this frame.
            .add_systems(
                PostUpdate,
                numbers
                    .before(bevy::ui::UiSystems::Prepare)
                    .run_if(resource_exists::<Avatars>),
            );
    }
}
