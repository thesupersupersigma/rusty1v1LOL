//! The abilities' sounds, particle effects and models (Task 17, `docs/port/abilities.md` "Sounds and effects"):
//! `abilities/abilities.ron` and the files next to it, written by `tools/scripts/ability_assets.py` from the
//! original's MasterAudio groups, `ParticleSystem`s and prefab meshes. **Optional**: without the folder the abilities
//! are silent and the owners draw their stand-ins (one log line says so).
//!
//! The owners (`ability_fx_*.rs`) decide what plays when; this module plays the sounds (2D, or 3D with the group's
//! Unity rolloff from the camera), runs the effects on a small CPU particle emitter (one dynamic mesh per particle
//! system, rebuilt each frame) and spawns the prefab models.
use bevy::asset::RenderAssetUsages;
use bevy::audio::Volume;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::gltf::{Gltf, GltfMaterialName, GltfMesh};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;
use serde::Deserialize;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::hash::Hash;

use crate::boot::TextFile;
use crate::scene::MainCamera;

const FILE: &str = "abilities/abilities.ron";

/// `abilities.ron` (field meanings: `ability_assets.py`).
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ArtFile {
    pub sounds: HashMap<String, SoundDef>,
    pub effects: HashMap<String, Vec<Emitter>>,
    pub textures: HashMap<String, String>,
    pub models: HashMap<String, ModelDef>,
}

/// A MasterAudio sound group: its clips (one is picked), `groupMasterVolume` x the variation's volume, looped,
/// how 3D it is and its `AudioSource` rolloff.
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct SoundDef {
    pub clips: Vec<String>,
    pub volume: f32,
    /// Each variation's own volume (`audio18/audio.ron`; empty in `abilities.ron`, whose `volume` has the first
    /// variation's in it).
    pub volumes: Vec<f32>,
    pub looped: bool,
    pub spatial: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    /// `AudioRolloffMode`: 0 logarithmic, 1 linear, 2 custom (`curve` over distance / `max_distance`).
    pub rolloff: u8,
    pub curve: Vec<[f32; 2]>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ModelDef {
    pub path: String,
    pub hide: Vec<String>,
    /// Materials (by glTF name) drawn in this colour (sRGB) and opacity instead: opacity 1 adds the colour over
    /// the texture (glowing), less blends a plain see-through sheet.
    pub glow: HashMap<String, [f32; 4]>,
}

/// One `ParticleSystem` with its renderer, in the effect's frame (Bevy space). Ranges are (min, max).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Emitter {
    pub name: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub duration: f32,
    pub looping: bool,
    pub delay: [f32; 2],
    pub lifetime: [f32; 2],
    pub speed: [f32; 2],
    pub size: [f32; 2],
    pub size3: Option<[f32; 3]>,
    pub rotation: [f32; 2],
    pub rotation3: Option<[f32; 3]>,
    pub align: u8,
    pub color: Vec<[f32; 4]>,
    pub gravity: [f32; 2],
    pub world: bool,
    pub max: u32,
    pub rate: [f32; 2],
    pub rate_distance: f32,
    pub bursts: Vec<Burst>,
    pub shape: Option<Shape>,
    pub color_life: Option<Gradient>,
    pub size_life: Vec<[f32; 2]>,
    pub spin: [f32; 2],
    pub velocity: [f32; 3],
    pub velocity_world: bool,
    pub sheet: [f32; 2],
    pub sheet_cycles: f32,
    pub sheet_random: bool,
    /// `ParticleSystemRenderMode`: 0 billboard, 1 stretched, 2 horizontal, 3 vertical, 4 mesh.
    pub render: u8,
    pub mesh: Option<String>,
    pub length_scale: f32,
    pub velocity_scale: f32,
    pub stretch: f32,
    pub end_point: bool,
    pub end_base: f32,
    /// Resized to the ability's radius (`Effect::radius`): the shape's radius, the start size (x 2), the scale
    /// (radius x this).
    pub radius_param: bool,
    pub size_param: bool,
    pub scale_param: f32,
    pub texture: Option<String>,
    pub tint: [f32; 4],
    pub additive: bool,
    pub premultiplied: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Burst {
    pub time: f32,
    pub count: [f32; 2],
    pub cycles: u32,
    pub interval: f32,
}

/// `ShapeModule`, in Unity's local frame of the emitter (emission along +Z).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Shape {
    /// `ParticleSystemShapeType`: 0/1 sphere, 2/3 hemisphere, 4/7 cone, 8/9 cone volume, 5/15/16 box, 10/11
    /// circle, 12 edge, 17 donut, 18 rectangle; meshes and sprites are taken as a point.
    pub kind: u8,
    pub radius: f32,
    pub thickness: f32,
    pub angle: f32,
    pub arc: f32,
    pub length: f32,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
    pub random_dir: f32,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Gradient {
    pub colors: Vec<[f32; 4]>,
    pub alphas: Vec<[f32; 2]>,
}

/// What the abilities draw and play with, once loaded. Empty (silent, stand-ins) without the folder.
#[derive(Resource, Default)]
pub struct AbilityArt {
    pub file: ArtFile,
    clips: HashMap<String, Handle<AudioSource>>,
    /// Per effect, per emitter: its material and its mesh particle's mesh.
    looks: HashMap<String, Vec<Look>>,
    textures: HashMap<String, Handle<Image>>,
    models: HashMap<String, Handle<Gltf>>,
    /// The camera this frame: 3D sounds are heard from it.
    listener: Vec3,
    seed: u32,
}

impl AbilityArt {
    /// True once `abilities.ron` was read (the owners draw their stand-ins without it).
    pub fn loaded(&self) -> bool {
        !self.file.effects.is_empty()
    }

    /// A texture of the folder (`textures` in the file), e.g. City Of Gold's.
    pub fn texture(&self, name: &str) -> Option<Handle<Image>> {
        self.textures.get(name).cloned()
    }

    /// Plays group `name`: at `at` in 3D (heard from the camera with the group's rolloff), or 2D. A looped group's
    /// entity is returned for its owner to stop; a one-shot despawns itself.
    pub fn sound(
        &mut self,
        commands: &mut Commands,
        name: &str,
        at: Option<Vec3>,
    ) -> Option<Entity> {
        self.sound_pitched(commands, name, at, 1.0)
    }

    pub fn sound_pitched(
        &mut self,
        commands: &mut Commands,
        name: &str,
        at: Option<Vec3>,
        pitch: f32,
    ) -> Option<Entity> {
        // The proof a sound was asked for in headless runs (no audio device): `RUST_LOG=rusty1v1::ability_art=debug`.
        let def = self.file.sounds.get(name)?;
        debug!("ability sound {name}");
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let i = (self.seed >> 16) as usize % def.clips.len().max(1);
        let source = self.clips.get(def.clips.get(i)?)?.clone();
        let volume = crate::audio::volume(def, i, 1.0, at.map(|p| p.distance(self.listener)));
        let mode = if def.looped {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::DESPAWN
        };
        let mut e = commands.spawn((
            AudioPlayer::new(source),
            mode.with_volume(Volume::Linear(volume)).with_speed(pitch),
        ));
        if let (true, Some(p)) = (def.looped, at) {
            e.insert(SoundAt(name.to_owned(), p, 1.0));
        }
        Some(e.id())
    }

    /// Starts effect `name` placed at `t`; `scale` scales it whole (Unity's hierarchy scaling). The owner moves it
    /// (`Transform`), stops it (`Stop`: its particles live on) or despawns it; a finished effect goes by itself.
    pub fn effect(
        &mut self,
        commands: &mut Commands,
        name: &str,
        t: Transform,
        scale: f32,
    ) -> Option<Entity> {
        self.effect_sized(commands, name, t, scale, 0.0)
    }

    /// [`Self::effect`] whose behaviour sets its size to the ability's `radius` (Combust's heat wave, the plasma
    /// zone; 0: as authored).
    pub fn effect_sized(
        &mut self,
        commands: &mut Commands,
        name: &str,
        t: Transform,
        scale: f32,
        radius: f32,
    ) -> Option<Entity> {
        let emitters = self.file.effects.get(name)?;
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let runs = emitters
            .iter()
            .map(|e| Run {
                prev: -1e-4,
                rate_acc: 0.0,
                particles: Vec::new(),
                view: None,
                delay: e.delay[0],
            })
            .collect();
        Some(
            commands
                .spawn((
                    t,
                    Visibility::default(),
                    Effect {
                        name: name.to_owned(),
                        age: 0.0,
                        stopped: false,
                        scale,
                        radius,
                        rng: Rng(self.seed | 1),
                        runs,
                        last: None,
                    },
                ))
                .id(),
        )
    }

    /// The prefab model `name` (a GLB of `models`, turned like every AssetRipper GLB) under a new entity at `t`.
    pub fn model(
        &self,
        commands: &mut Commands,
        gltfs: &Assets<Gltf>,
        name: &str,
        t: Transform,
    ) -> Option<Entity> {
        let def = self.file.models.get(name)?;
        // `None` until its file has loaded (the owner asks again next frame).
        let scene = gltfs.get(self.models.get(name)?)?.scenes.first()?.clone();
        let root = commands.spawn((t, Visibility::default())).id();
        commands.spawn((
            WorldAssetRoot(scene),
            Hide(def.hide.clone(), def.glow.clone()),
            Transform::from_rotation(Quat::from_rotation_y(PI)),
            Visibility::default(),
            ChildOf(root),
        ));
        Some(root)
    }
}

/// Unity's rolloff for a 3D sound `d` metres away: logarithmic `min / d`, linear to 0 at `max`, or the custom curve
/// over `d / max`.
pub fn heard(def: &SoundDef, d: f32) -> f32 {
    let att = match def.rolloff {
        0 => (def.min_distance / d.max(def.min_distance)).min(1.0),
        1 => ((def.max_distance - d) / (def.max_distance - def.min_distance).max(1e-3))
            .clamp(0.0, 1.0),
        _ => curve(&def.curve, d / def.max_distance.max(1e-3)),
    };
    1.0 - def.spatial + def.spatial * att
}

/// Piecewise-linear value of (t, v) keys at `t`, flat beyond the ends; no keys: 1. shortcut: Unity's curves are
/// Hermite (tangents); linear between keys, enough for these few-key fades.
pub fn curve(keys: &[[f32; 2]], t: f32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return 1.0;
    };
    if t <= first[0] {
        return first[1];
    }
    if t >= last[0] {
        return last[1];
    }
    let i = keys.iter().position(|k| k[0] > t).unwrap_or(keys.len() - 1);
    let (a, b) = (keys[i - 1], keys[i]);
    a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]).max(1e-6)
}

/// A gradient's colour at `t` (colour and alpha keys apart, as Unity blends them).
pub fn gradient(g: &Gradient, t: f32) -> Vec4 {
    let pick = |i: usize| -> Vec<[f32; 2]> { g.colors.iter().map(|c| [c[0], c[i]]).collect() };
    Vec4::new(
        curve(&pick(1), t),
        curve(&pick(2), t),
        curve(&pick(3), t),
        curve(&g.alphas, t),
    )
}

/// A sound placed in the world (group, where, a gain its owner sets): its volume follows the camera's distance.
#[derive(Component)]
pub struct SoundAt(pub String, pub Vec3, pub f32);

/// Nodes of a model to keep hidden (inactive in the prefab, or drawn elsewhere), and its glowing materials.
#[derive(Component)]
struct Hide(Vec<String>, HashMap<String, [f32; 4]>);

/// Stop emitting; the effect goes once its particles are gone.
#[derive(Component)]
pub struct Stop;

/// `LaserLengthController.ChangeLength`: the beam's length and the world point it stops at.
#[derive(Component)]
pub struct Laser(pub f32, pub Vec3);

/// A running effect.
#[derive(Component)]
pub struct Effect {
    name: String,
    age: f32,
    stopped: bool,
    scale: f32,
    radius: f32,
    rng: Rng,
    runs: Vec<Run>,
    /// Where it was last frame (rate over distance).
    last: Option<Vec3>,
}

struct Run {
    particles: Vec<Particle>,
    rate_acc: f32,
    /// Emitter time of the last frame (bursts fire when it passes their time).
    prev: f32,
    delay: f32,
    view: Option<(Entity, Handle<Mesh>)>,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    /// In the effect's frame (local simulation) or the world.
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
    rot: f32,
    spin: f32,
    color: Vec4,
    frame: f32,
}

#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    /// xorshift32, 0..1.
    fn f(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, r: [f32; 2]) -> f32 {
        r[0] + (r[1] - r[0]) * self.f()
    }
    fn unit(&mut self) -> Vec3 {
        let z = self.f() * 2.0 - 1.0;
        let a = self.f() * 2.0 * PI;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }
}

/// A start position and direction for shape `s`, in Unity's local frame of the shape (emission along +Z).
fn sample(s: &Shape, rng: &mut Rng) -> (Vec3, Vec3) {
    let arc = |rng: &mut Rng| rng.f() * s.arc.to_radians();
    // `radiusThickness`: 0 emits from the edge only, 1 from the whole volume.
    let r = s.radius * (1.0 - s.thickness * rng.f());
    let (p, d) = match s.kind {
        0 | 1 => {
            let d = rng.unit();
            (d * r, d)
        }
        2 | 3 => {
            let mut d = rng.unit();
            d.z = d.z.abs();
            (d * r, d)
        }
        4 | 7 | 8 | 9 => {
            let a = arc(rng);
            let p = Vec3::new(a.cos(), a.sin(), 0.0) * r;
            // The direction leans out by the cone's angle at the rim, straight up the axis at the centre.
            let lean = s.angle.to_radians().tan() * r / s.radius.max(1e-4);
            let d = Vec3::new(a.cos() * lean, a.sin() * lean, 1.0).normalize();
            if s.kind >= 8 {
                (p + d * s.length * rng.f(), d)
            } else {
                (p, d)
            }
        }
        5 | 15 | 16 | 18 => {
            let v = Vec3::new(
                rng.f() - 0.5,
                rng.f() - 0.5,
                if s.kind == 18 { 0.0 } else { rng.f() - 0.5 },
            );
            (v, Vec3::Z)
        }
        10 | 11 | 17 => {
            let a = arc(rng);
            let d = Vec3::new(a.cos(), a.sin(), 0.0);
            (d * if s.kind == 10 { r } else { s.radius }, d)
        }
        12 => (Vec3::X * (rng.f() * 2.0 - 1.0) * s.radius, Vec3::Y),
        _ => (Vec3::ZERO, rng.unit()),
    };
    let rot = Quat::from_euler(
        EulerRot::YXZ,
        s.rot[1].to_radians(),
        s.rot[0].to_radians(),
        s.rot[2].to_radians(),
    );
    let scale = Vec3::from(s.scale);
    let d = if s.random_dir > 0.0 {
        d.lerp(rng.unit(), s.random_dir).normalize_or(d)
    } else {
        d
    };
    (
        Vec3::from(s.pos) + rot * (scale * p),
        (rot * d).normalize_or(Vec3::Z),
    )
}

/// Unity local -> Bevy local (mirror Z, `docs/port/coordinates.md`).
fn mirror(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, -v.z)
}

/// How many particles the emitter starts in its time (`prev`, `now`]: the bursts (per cycle when looping) and the
/// rate.
fn births(e: &Emitter, prev: f32, now: f32, rate_acc: &mut f32, dt: f32, rng: &mut Rng) -> u32 {
    if now < 0.0 {
        return 0;
    }
    let mut n = 0;
    let dur = e.duration.max(1e-3);
    let cycles = if e.looping {
        (prev.max(0.0) / dur).floor() as i32..=(now / dur).floor() as i32
    } else {
        0..=0
    };
    for c in cycles {
        for b in &e.bursts {
            for k in 0..b.cycles.max(1) {
                let t = c as f32 * dur + b.time + k as f32 * b.interval;
                if t > prev && t <= now && (e.looping || t <= dur) {
                    n += rng.range(b.count).round() as u32;
                }
            }
        }
    }
    if e.looping || now <= dur {
        *rate_acc += (e.rate[0] + e.rate[1]) * 0.5 * dt;
        n += rate_acc.floor() as u32;
        *rate_acc = rate_acc.fract();
    }
    n
}

fn spawn_particle(e: &Emitter, place: &Transform, scale: f32, rng: &mut Rng) -> Particle {
    let (p, d) = e
        .shape
        .as_ref()
        .map_or((Vec3::ZERO, Vec3::Z), |s| sample(s, rng));
    let local = Transform {
        translation: Vec3::from(e.pos) * scale,
        rotation: Quat::from_array(e.rot).normalize(),
        scale: Vec3::from(e.scale) * scale,
    };
    let pos = local.transform_point(mirror(p));
    let vel = local.rotation * mirror(d) * rng.range(e.speed) * scale;
    let (pos, vel) = if e.world {
        (place.transform_point(pos), place.rotation * vel)
    } else {
        (pos, vel)
    };
    let c0 = e.color.first().copied().unwrap_or([1.0; 4]);
    let c1 = e.color.last().copied().unwrap_or(c0);
    let k = rng.f();
    let color = Vec4::from(c0).lerp(Vec4::from(c1), k);
    let tiles = (e.sheet[0] * e.sheet[1]).max(1.0);
    Particle {
        pos,
        vel,
        age: 0.0,
        life: rng.range(e.lifetime).max(1e-3),
        // The start size with the effect's scale; the emitter's own (hierarchy) scale applies when drawn.
        size: rng.range(e.size) * scale,
        rot: rng.range(e.rotation),
        spin: rng.range(e.spin),
        color,
        frame: if e.sheet_random {
            (rng.f() * tiles).floor()
        } else {
            0.0
        },
    }
}

/// Advances one particle `dt` seconds: gravity (`gravityModifier` x 9.81 down, in the frame it lives in) and the
/// velocity over lifetime. Returns false when it died.
fn step(p: &mut Particle, e: &Emitter, gravity: Vec3, extra: Vec3, dt: f32) -> bool {
    p.age += dt;
    if p.age >= p.life {
        return false;
    }
    p.vel += gravity * dt;
    p.pos += (p.vel + extra) * dt;
    p.rot += p.spin * dt;
    let _ = e;
    true
}

/// The emitters run and their meshes are rebuilt.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn simulate(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<AbilityArt>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut effects: Query<(
        Entity,
        &mut Effect,
        &Transform,
        Option<&Stop>,
        Option<&Laser>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<crate::sim::Sim>>,
) {
    // Captures run one sim tick per frame (`--screenshot`): the effects keep the sim's time, so a picture shows
    // them as old as the sim's moment is.
    let dt = match (lockstep.is_some_and(|l| l.0), sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs().min(0.1),
    };
    let eye = camera.map_or(Vec3::ZERO, |c| c.translation());
    for (id, mut fx, place, stop, laser) in &mut effects {
        let Some(defs) = art.file.effects.get(&fx.name) else {
            commands.entity(id).try_despawn();
            continue;
        };
        let looks = art.looks.get(&fx.name);
        fx.stopped |= stop.is_some();
        fx.age += dt;
        let moved = fx.last.map_or(0.0, |l| l.distance(place.translation));
        fx.last = Some(place.translation);
        let fx = &mut *fx;
        let mut alive = false;
        let inv = place.compute_affine().inverse();
        let to_local = |v: Vec3| place.rotation.inverse() * v;
        for (i, (e, run)) in defs.iter().zip(fx.runs.iter_mut()).enumerate() {
            let now = fx.age - run.delay;
            let mut n = 0;
            if !fx.stopped {
                n = births(e, run.prev, now, &mut run.rate_acc, dt, &mut fx.rng);
                n += (moved * e.rate_distance).round() as u32;
            }
            run.prev = now;
            // The beam's stretched parts and its end point (`LaserLengthController`), in the effect's frame.
            let mut e = e.clone();
            if fx.radius > 0.0 {
                if let (true, Some(s)) = (e.radius_param, e.shape.as_mut()) {
                    s.radius = fx.radius;
                }
                if e.size_param {
                    e.size = [fx.radius * 2.0; 2];
                }
                if e.scale_param > 0.0 {
                    e.scale = [fx.radius * e.scale_param; 3];
                }
            }
            if let Some(Laser(len, end)) = laser {
                if e.stretch > 0.0 {
                    e.scale[2] *= len * e.stretch;
                }
                if e.end_point {
                    let z = inv.transform_point3(*end).z;
                    e.pos[2] += z - e.end_base;
                }
            }
            for _ in 0..n.min(e.max.saturating_sub(run.particles.len() as u32)) {
                run.particles
                    .push(spawn_particle(&e, place, fx.scale, &mut fx.rng));
            }
            let g = Vec3::NEG_Y * 9.81 * (e.gravity[0] + e.gravity[1]) * 0.5;
            let (g, extra) = if e.world {
                let v = Vec3::from(e.velocity);
                (
                    g,
                    if e.velocity_world {
                        v
                    } else {
                        place.rotation * mirror(v)
                    },
                )
            } else {
                let v = Vec3::from(e.velocity);
                (
                    to_local(g),
                    if e.velocity_world {
                        to_local(v)
                    } else {
                        mirror(v)
                    },
                )
            };
            run.particles.retain_mut(|p| step(p, &e, g, extra, dt));
            let emitting = !fx.stopped && (e.looping || now <= e.duration);
            alive |= emitting || !run.particles.is_empty();
            // Draw: vertices in the effect's frame (the mesh entity is its child).
            let Some((material, source)) = looks.and_then(|l| l.get(i)) else {
                continue;
            };
            let (entity, handle) = match &run.view {
                Some(v) => v.clone(),
                None => {
                    let h = meshes.add(empty());
                    let ent = commands
                        .spawn((
                            Mesh3d(h.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::IDENTITY,
                            Visibility::default(),
                            NoFrustumCulling,
                            ChildOf(id),
                        ))
                        .id();
                    run.view = Some((ent, h.clone()));
                    (ent, h)
                }
            };
            let _ = entity;
            let mesh_of = |m: &MeshSrc| match m {
                MeshSrc::Mesh(h) => Some(h.clone()),
                MeshSrc::Gltf(g) => gltfs
                    .get(g)
                    .and_then(|g| g.meshes.first())
                    .and_then(|m| gltf_meshes.get(m))
                    .and_then(|m| m.primitives.first())
                    .map(|p| p.mesh.clone()),
            };
            let src = source
                .as_ref()
                .and_then(mesh_of)
                .and_then(|h| meshes.get(&h).map(MeshData::of));
            let eye_local = inv.transform_point3(eye);
            let mesh = build(&e, &run.particles, place, &inv, eye_local, src.as_ref());
            if let Some(mut m) = meshes.get_mut(&handle) {
                *m = mesh;
            }
        }
        if !alive {
            commands.entity(id).try_despawn();
        }
    }
}

/// An emitter's material and its mesh particle's mesh.
type Look = (Handle<StandardMaterial>, Option<MeshSrc>);

/// Where a mesh particle's mesh comes from. A GLB is loaded typed as `Gltf`: the client's `GlbBytesLoader` also
/// claims `.glb`, so a labelled sub-asset path would not reach the glTF loader.
#[derive(Clone)]
enum MeshSrc {
    Mesh(Handle<Mesh>),
    Gltf(Handle<Gltf>),
}

/// A mesh particle's source mesh, read once per frame.
struct MeshData {
    pos: Vec<Vec3>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

impl MeshData {
    fn of(m: &Mesh) -> Self {
        let pos = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from(*p)).collect(),
            _ => Vec::new(),
        };
        let uv = match m.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(v)) => v.clone(),
            _ => vec![[0.5, 0.5]; pos.len()],
        };
        let idx = match m.indices() {
            Some(Indices::U32(i)) => i.clone(),
            Some(Indices::U16(i)) => i.iter().map(|&i| u32::from(i)).collect(),
            None => (0..pos.len() as u32).collect(),
        };
        Self { pos, uv, idx }
    }
}

fn empty() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new())
    .with_inserted_indices(Indices::U32(Vec::new()))
}

/// The emitter's particles as camera-facing quads (or stretched, flat, upright, or mesh copies), in the effect's
/// frame, coloured by start colour x colour over lifetime x the material's tint, sized by size over lifetime.
fn build(
    e: &Emitter,
    particles: &[Particle],
    place: &Transform,
    inv: &bevy::math::Affine3A,
    eye: Vec3,
    src: Option<&MeshData>,
) -> Mesh {
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let tint = Vec4::from(e.tint);
    let tiles = [e.sheet[0].max(1.0), e.sheet[1].max(1.0)];
    let total = tiles[0] * tiles[1];
    let local_rot = Quat::from_array(e.rot).normalize();
    for p in particles {
        let t = p.age / p.life;
        let mut c = p.color * tint;
        if let Some(g) = &e.color_life {
            c *= gradient(g, t);
        }
        let life = curve(&e.size_life, t);
        let size = p.size * life * e.scale[0].abs();
        if size <= 0.0 || c.w <= 0.0 {
            continue;
        }
        let at = if e.world {
            inv.transform_point3(p.pos)
        } else {
            p.pos
        };
        let vel = if e.world {
            place.rotation.inverse() * p.vel
        } else {
            p.vel
        };
        let frame = ((t * e.sheet_cycles).fract() * total).floor() + p.frame;
        let frame = frame % total;
        let (fx, fy) = (frame % tiles[0], (frame / tiles[0]).floor());
        let uv0 = [fx / tiles[0], fy / tiles[1]];
        let duv = [1.0 / tiles[0], 1.0 / tiles[1]];
        let base = pos.len() as u32;
        // The project is in gamma colour space (`ProjectSettings.asset` `m_ActiveColorSpace: 0`): its colours are
        // sRGB values; Bevy's vertex colours are linear.
        let l = Color::srgba(c.x, c.y, c.z, c.w).to_linear();
        let colour = [l.red, l.green, l.blue, l.alpha];
        if let (4, Some(m)) = (e.render, src) {
            // A copy of the mesh, sized (per axis with `size3D`), turned by the particle's rotation about the
            // emitter's axes (render alignment local), Unity mesh space mirrored (AssetRipper's X mirror -> Bevy).
            let mean = ((e.size[0] + e.size[1]) * 0.5).max(1e-6);
            let s3 = e
                .size3
                .map_or(Vec3::splat(p.size), |s| Vec3::from(s) * p.size / mean);
            let s3 = s3 * life * Vec3::from(e.scale);
            let r3 = e.rotation3.map_or(Quat::from_rotation_z(-p.rot), |r| {
                Quat::from_euler(EulerRot::YXZ, -r[1], -r[0], r[2] - p.rot)
            });
            let rot = local_rot * r3;
            for (v, u) in m.pos.iter().zip(&m.uv) {
                let v = Vec3::new(-v.x, v.y, -v.z);
                pos.push((at + rot * (s3 * v)).to_array());
                uv.push([uv0[0] + u[0] * duv[0], uv0[1] + u[1] * duv[1]]);
                col.push(colour);
            }
            idx.extend(m.idx.iter().map(|i| base + i));
            continue;
        }
        let to_eye = (eye - at).normalize_or(Vec3::Z);
        let (right, up) = match e.render {
            1 => {
                let axis = vel.normalize_or(Vec3::Y);
                let len = size * e.length_scale + vel.length() * e.velocity_scale;
                let side = axis.cross(to_eye).normalize_or(Vec3::X) * size * 0.5;
                (side, axis * len * 0.5)
            }
            2 => {
                let (s, c) = (p.rot.sin(), p.rot.cos());
                (
                    Vec3::new(c, 0.0, -s) * size * 0.5,
                    Vec3::new(s, 0.0, c) * size * 0.5,
                )
            }
            _ => {
                let up_axis = if e.render == 3 {
                    Vec3::Y
                } else {
                    Vec3::Y.reject_from(to_eye).normalize_or(Vec3::Z)
                };
                let right = up_axis.cross(to_eye).normalize_or(Vec3::X);
                let up = to_eye.cross(right).normalize_or(Vec3::Y);
                let up = if e.render == 3 { Vec3::Y } else { up };
                let (s, c) = (p.rot.sin(), p.rot.cos());
                (
                    (right * c + up * s) * size * 0.5,
                    (up * c - right * s) * size * 0.5,
                )
            }
        };
        let centre = if e.render == 1 { at - up } else { at };
        for (k, (a, b)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            pos.push((centre + right * a + up * b).to_array());
            let corner = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]][k];
            uv.push([uv0[0] + corner[0] * duv[0], uv0[1] + corner[1] * duv[1]]);
            col.push(colour);
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    if pos.is_empty() {
        // One invisible, degenerate triangle: an empty mesh makes the renderer warn every frame.
        (pos, uv, col, idx) = (
            vec![[0.0; 3]; 3],
            vec![[0.0; 2]; 3],
            vec![[0.0; 4]; 3],
            vec![0, 1, 2],
        );
    }
    let normals = vec![[0.0, 1.0, 0.0]; pos.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
    .with_inserted_indices(Indices::U32(idx))
}

/// Loads `abilities.ron`, then its clips, textures, meshes and models.
#[derive(Resource)]
struct Loading(Handle<TextFile>);

fn start(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Loading(server.load(FILE)));
    commands.init_resource::<AbilityArt>();
}

#[allow(clippy::too_many_arguments)]
fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<Res<Loading>>,
    files: Res<Assets<TextFile>>,
    mut art: ResMut<AbilityArt>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(l) = loading else { return };
    if server.load_state(l.0.id()).is_loading() {
        return;
    }
    commands.remove_resource::<Loading>();
    let Some(file) = files.get(&l.0).and_then(|f| {
        ron::from_str::<ArtFile>(&f.0)
            .map_err(|e| warn!("{FILE}: {e}"))
            .ok()
    }) else {
        info!(
            "no {FILE} (tools/scripts/ability_assets.py): abilities are silent and draw stand-ins"
        );
        return;
    };
    let art = &mut *art;
    for def in file.sounds.values() {
        for c in &def.clips {
            art.clips
                .entry(c.clone())
                .or_insert_with(|| server.load(format!("abilities/{c}")));
        }
    }
    for (name, path) in &file.textures {
        art.textures
            .insert(name.clone(), server.load(format!("abilities/{path}")));
    }
    for (name, def) in &file.models {
        art.models
            .insert(name.clone(), server.load(format!("abilities/{}", def.path)));
    }
    let mut mats: HashMap<(Option<String>, bool), Handle<StandardMaterial>> = HashMap::new();
    let dot = images.add(soft_dot());
    let mut sources: HashMap<String, MeshSrc> = HashMap::new();
    for (name, emitters) in &file.effects {
        let looks = emitters
            .iter()
            .map(|e| {
                let mat = mats
                    .entry((e.texture.clone(), e.additive))
                    .or_insert_with(|| {
                        materials.add(StandardMaterial {
                            base_color: Color::WHITE,
                            // Unity's `Default-Particle` (a soft dot) when the material has no texture.
                            base_color_texture: Some(
                                e.texture
                                    .as_ref()
                                    .and_then(|t| art.textures.get(t).cloned())
                                    .unwrap_or_else(|| dot.clone()),
                            ),
                            unlit: true,
                            alpha_mode: if e.additive {
                                AlphaMode::Add
                            } else {
                                AlphaMode::Blend
                            },
                            cull_mode: None,
                            double_sided: true,
                            ..default()
                        })
                    })
                    .clone();
                let source = e.mesh.as_ref().map(|m| {
                    sources
                        .entry(m.clone())
                        .or_insert_with(|| match m.as_str() {
                            "sphere" => {
                                MeshSrc::Mesh(meshes.add(Sphere::new(0.5).mesh().uv(12, 8)))
                            }
                            "cube" => MeshSrc::Mesh(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
                            "cylinder" => MeshSrc::Mesh(meshes.add(Cylinder::new(0.5, 2.0))),
                            "capsule" => MeshSrc::Mesh(meshes.add(Capsule3d::new(0.5, 1.0))),
                            "quad" | "plane" => MeshSrc::Mesh(meshes.add(Rectangle::new(1.0, 1.0))),
                            path => MeshSrc::Gltf(server.load::<Gltf>(format!("abilities/{path}"))),
                        })
                        .clone()
                });
                (mat, source)
            })
            .collect();
        art.looks.insert(name.clone(), looks);
    }
    info!(
        "{FILE}: {} sounds, {} effects, {} models",
        file.sounds.len(),
        file.effects.len(),
        file.models.len()
    );
    art.file = file;
}

/// A 64 x 64 white dot fading out to its edge (Unity's `Default-Particle`, approximated).
fn soft_dot() -> Image {
    let n = 64;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / n as f32 * 2.0 - Vec2::ONE;
            let a = (1.0 - d.length()).clamp(0.0, 1.0);
            data.extend([255, 255, 255, (a * a * 255.0) as u8]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// The camera is the listener; looping 3D sounds follow its distance (and the game-sound slider, which a sink's
/// own volume replaces).
fn listen(
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    global: Res<GlobalVolume>,
    mut art: ResMut<AbilityArt>,
    mut sinks: Query<(&SoundAt, &mut AudioSink)>,
) {
    let Some(c) = camera else { return };
    art.listener = c.translation();
    for (at, mut sink) in &mut sinks {
        if let Some(def) = art.file.sounds.get(&at.0) {
            let v = def.volume * at.2 * heard(def, at.1.distance(art.listener));
            sink.set_volume(Volume::Linear(v) * global.volume);
        }
    }
}

/// Nodes of a model the prefab has switched off.
fn hide(
    added: Query<(Entity, &Name), Added<Name>>,
    parents: Query<&ChildOf>,
    lists: Query<&Hide>,
    mut vis: Query<&mut Visibility>,
) {
    for (e, name) in &added {
        let hidden = parents
            .iter_ancestors(e)
            .find_map(|a| lists.get(a).ok())
            .is_some_and(|h| h.0.iter().any(|n| n == name.as_str()));
        if hidden {
            if let Ok(mut v) = vis.get_mut(e) {
                *v = Visibility::Hidden;
            }
        }
    }
}

/// A model's glowing materials: unlit, additive, in their colour over their texture (the barrier's
/// `SentinelShield` shader graph, approximated).
fn glow(
    added: Query<
        (Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>),
        Added<GltfMaterialName>,
    >,
    parents: Query<&ChildOf>,
    lists: Query<&Hide>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (e, name, m) in &added {
        let Some(c) = parents
            .iter_ancestors(e)
            .find_map(|a| lists.get(a).ok())
            .and_then(|h| h.1.get(&name.0))
        else {
            continue;
        };
        let mut glass = materials.get(&m.0).cloned().unwrap_or_default();
        glass.base_color = Color::srgba(c[0], c[1], c[2], c[3]);
        glass.unlit = true;
        if c[3] < 1.0 {
            glass.base_color_texture = None;
            glass.alpha_mode = AlphaMode::Blend;
        } else {
            glass.alpha_mode = AlphaMode::Add;
        }
        glass.cull_mode = None;
        commands
            .entity(e)
            .insert(MeshMaterial3d(materials.add(glass)));
    }
}

/// The effects and sounds one owner keeps alive by key: started when wanted, moved each frame, stopped (sounds
/// silenced, effects left to fade) when no longer wanted.
pub struct Kept<K>(HashMap<K, Entity>);

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Copy + Eq + Hash> Kept<K> {
    /// This frame's wanted effects: (key, effect, placement, scale, radius (0: as authored)).
    pub fn effects(
        &mut self,
        commands: &mut Commands,
        art: &mut AbilityArt,
        want: impl IntoIterator<Item = (K, &'static str, Transform, f32, f32)>,
    ) {
        let mut keep = Vec::new();
        for (k, name, t, scale, radius) in want {
            keep.push(k);
            match self.0.get(&k) {
                Some(&e) => {
                    commands.entity(e).try_insert(t);
                }
                None => {
                    if let Some(e) = art.effect_sized(commands, name, t, scale, radius) {
                        self.0.insert(k, e);
                    }
                }
            }
        }
        self.0.retain(|k, e| {
            let stay = keep.contains(k);
            if !stay {
                commands.entity(*e).try_insert(Stop);
            }
            stay
        });
    }

    /// This frame's wanted lasting sounds: (key, group, where, gain).
    pub fn sounds(
        &mut self,
        commands: &mut Commands,
        art: &mut AbilityArt,
        want: impl IntoIterator<Item = (K, &'static str, Vec3, f32)>,
    ) {
        let mut keep = Vec::new();
        for (k, name, at, gain) in want {
            keep.push(k);
            match self.0.get(&k) {
                Some(&e) => {
                    commands
                        .entity(e)
                        .try_insert(SoundAt(name.to_owned(), at, gain));
                }
                None => {
                    if let Some(e) = art.sound(commands, name, Some(at)) {
                        self.0.insert(k, e);
                    }
                }
            }
        }
        self.0.retain(|k, e| {
            let stay = keep.contains(k);
            if !stay {
                commands.entity(*e).try_despawn();
            }
            stay
        });
    }

    /// The entity kept for `k`.
    pub fn get(&self, k: K) -> Option<Entity> {
        self.0.get(&k).copied()
    }

    /// Forget everything (a new match): the entities went with the old one.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

pub struct AbilityArtPlugin;

impl Plugin for AbilityArtPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, start)
            .add_systems(Update, (finish, listen, hide, glow))
            .add_systems(PostUpdate, simulate.before(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> SoundDef {
        SoundDef {
            volume: 1.0,
            spatial: 1.0,
            min_distance: 10.0,
            max_distance: 40.0,
            rolloff: 2,
            // `CombustSFX.prefab`'s `rolloffCustomCurve` keys.
            curve: vec![[0.2, 1.0], [0.4, 0.5], [0.720_673, 0.143_891], [1.0, 0.0]],
            ..default()
        }
    }

    #[test]
    fn rolloff_follows_unity() {
        let d = custom();
        // Custom: d / max = 4 / 40 = 0.1, before the first key -> 1; 12 / 40 = 0.3, halfway 1 -> 0.5 = 0.75;
        // 40 / 40 = 1 -> 0, beyond -> 0.
        assert_eq!(heard(&d, 4.0), 1.0);
        assert!((heard(&d, 12.0) - 0.75).abs() < 1e-6);
        assert_eq!(heard(&d, 40.0), 0.0);
        assert_eq!(heard(&d, 100.0), 0.0);
        // Logarithmic: min / d = 10 / 20 = 0.5; inside min 1.
        let log = SoundDef {
            rolloff: 0,
            ..custom()
        };
        assert!((heard(&log, 20.0) - 0.5).abs() < 1e-6);
        assert_eq!(heard(&log, 5.0), 1.0);
        // Linear: (40 - 25) / (40 - 10) = 0.5.
        let lin = SoundDef {
            rolloff: 1,
            ..custom()
        };
        assert!((heard(&lin, 25.0) - 0.5).abs() < 1e-6);
        // A 2D group (spatial 0) is heard whole anywhere.
        let flat = SoundDef {
            spatial: 0.0,
            ..custom()
        };
        assert_eq!(heard(&flat, 100.0), 1.0);
    }

    #[test]
    fn curves_and_gradients_blend_linearly() {
        // Keys (0, 0) (1, 2): t 0.25 -> 0.5; outside the keys flat; no keys -> 1.
        assert_eq!(curve(&[[0.0, 0.0], [1.0, 2.0]], 0.25), 0.5);
        assert_eq!(curve(&[[0.5, 3.0]], 0.0), 3.0);
        assert_eq!(curve(&[], 0.7), 1.0);
        // Red -> blue over life, alpha 1 -> 0: at 0.5 purple, half transparent.
        let g = Gradient {
            colors: vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]],
            alphas: vec![[0.0, 1.0], [1.0, 0.0]],
        };
        assert_eq!(gradient(&g, 0.5), Vec4::new(0.5, 0.0, 0.5, 0.5));
    }

    #[test]
    fn bursts_and_rate_count_births() {
        let e = Emitter {
            duration: 1.0,
            looping: true,
            rate: [10.0, 10.0],
            bursts: vec![Burst {
                time: 0.0,
                count: [5.0, 5.0],
                cycles: 1,
                interval: 0.01,
            }],
            ..default()
        };
        let mut rng = Rng(7);
        let mut acc = 0.0;
        // The first frame passes the burst at 0 (5) and 0.05 s of rate 10 (0.5: none yet).
        assert_eq!(births(&e, -1e-4, 0.05, &mut acc, 0.05, &mut rng), 5);
        // The next 0.05 s: the rate's second half makes one.
        assert_eq!(births(&e, 0.05, 0.1, &mut acc, 0.05, &mut rng), 1);
        // Looping: the burst comes again at 1.0 (+ 0.5 particles of rate).
        let n = births(&e, 0.95, 1.0, &mut acc, 0.05, &mut rng);
        assert_eq!(n, 5);
        // Not looping: nothing after the duration.
        let once = Emitter {
            looping: false,
            ..e
        };
        assert_eq!(births(&once, 1.5, 1.6, &mut acc, 0.1, &mut rng), 0);
    }

    #[test]
    fn shapes_emit_where_unity_does() {
        let mut rng = Rng(12345);
        // A sphere's particles start on (thickness 0) its surface and fly out.
        let sphere = Shape {
            kind: 0,
            radius: 2.0,
            thickness: 0.0,
            arc: 360.0,
            scale: [1.0; 3],
            ..default()
        };
        for _ in 0..50 {
            let (p, d) = sample(&sphere, &mut rng);
            assert!((p.length() - 2.0).abs() < 1e-4 && p.normalize().dot(d) > 0.999);
        }
        // A cone of 0 degrees emits straight along +Z from its base disc.
        let cone = Shape {
            kind: 4,
            radius: 1.0,
            thickness: 1.0,
            angle: 0.0,
            arc: 360.0,
            scale: [1.0; 3],
            ..default()
        };
        for _ in 0..50 {
            let (p, d) = sample(&cone, &mut rng);
            assert!(p.z.abs() < 1e-6 && p.length() <= 1.0 + 1e-5 && (d - Vec3::Z).length() < 1e-5);
        }
        // The shape's rotation (-90 about X, Unity Euler) turns +Z to +Y.
        let up = Shape {
            rot: [-90.0, 0.0, 0.0],
            ..cone
        };
        let (_, d) = sample(&up, &mut rng);
        assert!((d - Vec3::Y).length() < 1e-5);
    }

    #[test]
    fn a_particle_falls_with_gravity() {
        let e = Emitter::default();
        let mut p = Particle {
            pos: Vec3::ZERO,
            vel: Vec3::X,
            age: 0.0,
            life: 1.0,
            size: 1.0,
            rot: 0.0,
            spin: 1.0,
            color: Vec4::ONE,
            frame: 0.0,
        };
        // 0.1 s: velocity (1, -0.981, 0) after gravity 9.81, position moved by it, turned by 0.1 rad.
        assert!(step(&mut p, &e, Vec3::NEG_Y * 9.81, Vec3::ZERO, 0.1));
        assert!((p.pos - Vec3::new(0.1, -0.0981, 0.0)).length() < 1e-6);
        assert!((p.rot - 0.1).abs() < 1e-6);
        // Past its life it dies.
        assert!(!step(&mut p, &e, Vec3::ZERO, Vec3::ZERO, 1.0));
    }

    #[test]
    fn the_extracted_file_parses() {
        // The folder is optional (CI has none); when present every effect, sound and model must read.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ignored/assets/abilities/abilities.ron"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let f: ArtFile = ron::from_str(&text).expect("abilities.ron parses");
        assert!(f.effects.contains_key("CombustAura") && f.sounds.contains_key("CombustLoop"));
        assert!(f.sounds.values().all(|s| !s.clips.is_empty()));
    }
}
