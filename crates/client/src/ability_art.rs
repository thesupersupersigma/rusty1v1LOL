//! The abilities' sounds, particle effects and models (Task 17, `docs/port/abilities.md` "Sounds and effects"):
//! `abilities/abilities.ron` and the files next to it, written by `tools/scripts/ability_assets.py` from the
//! original's MasterAudio groups, `ParticleSystem`s and prefab meshes. **Optional**: without the folder the abilities
//! are silent and the owners draw their stand-ins (one log line says so).
//!
//! The owners (`ability_fx_*.rs`) decide what plays when; this module plays the sounds (2D, or 3D with the group's
//! Unity rolloff from the camera), runs the effects' particle systems (`particles.rs`, Task 18: Unity's modules,
//! curves and shaders; one dynamic mesh per system and one for its trails, rebuilt each frame), the line effects
//! (the Dragon's Grasp chain) and spawns the prefab models.
use bevy::audio::Volume;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::gltf::{Gltf, GltfMaterialName, GltfMesh};
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;
use serde::Deserialize;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::hash::Hash;

use crate::boot::TextFile;
use crate::particles::{self, Emitter, LineDef, Mat, MeshData, ParticleMaterial};
use crate::scene::MainCamera;

const FILE: &str = "abilities/abilities.ron";
/// More effect tables in the same layout (Task 20; only `effects`, `textures`, `repeat` and `lines` are read):
/// the building pieces' (`tools/scripts/building_fx_assets.py`), the skins' (`skin_fx_assets.py`), the
/// weapons' (`weapon_fx_assets.py`), the UI's (`ui_particle_assets.py`) and the railgun's and the Tesla Cannon's
/// (`special_weapon_assets.py`). Each is optional; its files are next to it.
const PACKS: [&str; 5] = [
    "fx_building/fx.ron",
    "fx_skins/fx.ron",
    "fx_weapons/fx.ron",
    "fx_hud/fx.ron",
    "fx_special/fx.ron",
];
/// A Unity point light of intensity 1 lights a surface 1 m away as a directional light of intensity 1 does
/// (URP's inverse-square falloff); the scene's sun is 7500 lux for Unity's 1 (`scene.rs`), and a point light's
/// lumens are 4 pi x its candela.
const LIGHT_LUMENS: f32 = 7_500.0 * 4.0 * PI;
/// The `abilities.ron` layout this client reads (Task 18: Unity's curves and modules as serialized); an older file
/// is not used (rerun `ability_assets.py`).
const VERSION: u32 = 2;

/// `abilities.ron` (field meanings: `ability_assets.py`).
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ArtFile {
    pub version: u32,
    pub sounds: HashMap<String, SoundDef>,
    pub effects: HashMap<String, Vec<Emitter>>,
    pub textures: HashMap<String, String>,
    pub models: HashMap<String, ModelDef>,
    pub lines: HashMap<String, LineDef>,
    /// Textures whose Unity wrap mode is Repeat (the others clamp): tiled lines and trails repeat them.
    pub repeat: Vec<String>,
    /// The UI nodes that draw particles (`fx_hud/fx.ron` only).
    pub ui: Vec<crate::ui::particles::UiSystem>,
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
    /// `abilities.ron` itself was read (the packs alone do not make the abilities' art).
    abilities: bool,
}

impl AbilityArt {
    /// True once `abilities.ron` was read (the owners draw their stand-ins without it).
    pub fn loaded(&self) -> bool {
        self.abilities
    }

    /// Is effect `name` there (of any table)?
    pub fn has_effect(&self, name: &str) -> bool {
        self.file.effects.contains_key(name)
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
        let sim = particles::Sim::new(emitters, self.seed, scale, radius);
        Some(
            commands
                .spawn((
                    t,
                    Visibility::default(),
                    Effect {
                        name: name.to_owned(),
                        sim,
                        lights: Vec::new(),
                    },
                ))
                .id(),
        )
    }

    /// Starts line effect `name` (`lines`) from `from` to `to` (world); the owner moves its ends (`LineFx`). It
    /// goes after `LINE_LIFE`.
    pub fn line(
        &self,
        commands: &mut Commands,
        name: &str,
        from: Vec3,
        to: Vec3,
    ) -> Option<Entity> {
        self.file.lines.get(name)?;
        Some(
            commands
                .spawn((
                    Transform::IDENTITY,
                    Visibility::default(),
                    LineFx {
                        name: name.to_owned(),
                        age: 0.0,
                        from,
                        to,
                        path: Vec::new(),
                        keep: false,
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
    sim: particles::Sim,
    /// Its particles' lights (`LightsModule`), children of the effect.
    lights: Vec<Entity>,
}

impl Effect {
    pub fn restart(&mut self) {
        self.sim.restart();
    }
}

/// The effect follows `.0` (a bone, a piece): each frame it is placed at `.1` in that entity's frame; `.2`: its
/// world rotation is held instead (`StaticTransform._freezeRotation`). It goes with the entity.
#[derive(Component)]
pub struct Follow(pub Entity, pub Transform, pub Option<Quat>);

/// A running line effect (`DragonsGraspChainSnapVFX`): its clip's time and its ends (world), which its owner
/// updates (`DragonsGraspChainSnapVFX.LateUpdate`: the root follows the grasper, the end the victim).
#[derive(Component)]
pub struct LineFx {
    pub name: String,
    pub age: f32,
    pub from: Vec3,
    pub to: Vec3,
    /// A line through these world points instead (a `LineRenderer` its owner keeps filling: the Jade Dragon's
    /// body, Task 20).
    pub path: Vec<Vec3>,
    /// It stays until its owner despawns it (no pool takes it back).
    pub keep: bool,
}

/// `DragonsGraspChainSnapVFX.prefab`'s `PoolObjectDespawner._delay`: the line goes back to its pool after 2 s.
pub const LINE_LIFE: f32 = 2.0;

/// The emitters run and their meshes are rebuilt.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn simulate(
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
    without: Option<Res<crate::cli::Without>>,
    mut lit: Query<(&mut Transform, &mut PointLight), Without<Effect>>,
) {
    let dt = frame_time(&time, lockstep.as_deref(), sim.as_deref());
    let eye = camera.map_or(Vec3::ZERO, |c| c.translation());
    // Task 20's particle modules (`--without ability-fx`: the Task 18 look).
    let modules = without.is_none_or(|w| w.on("ability-fx"));
    // World collisions: the sim's solid map colliders and build pieces; the surface's normal from two rays
    // beside the first.
    let ray = |a: Vec3, b: Vec3| -> Option<(f32, Vec3)> {
        let world = sim.as_deref()?.world();
        let dir = (b - a).try_normalize()?;
        let len = a.distance(b);
        let t = world.solid_ray(a, dir, len)?;
        let (u, v) = dir.any_orthonormal_pair();
        let beside = |o: Vec3| {
            world
                .solid_ray(a + o, dir, len + 0.1)
                .map(|t| a + o + dir * t)
        };
        let at = a + dir * t;
        let n = match (beside(u * 0.01), beside(v * 0.01)) {
            (Some(p), Some(q)) => (p - at).cross(q - at).normalize_or(-dir),
            _ => -dir,
        };
        Some((t / len, if n.dot(dir) > 0.0 { -n } else { n }))
    };
    let env = particles::Env {
        modules,
        collide: Some(&ray),
    };
    for (id, mut fx, place, stop, laser) in &mut effects {
        let Some(defs) = art.file.effects.get(&fx.name) else {
            commands.entity(id).try_despawn();
            continue;
        };
        let looks = art.looks.get(&fx.name);
        let fx = &mut *fx;
        fx.sim.stopped |= stop.is_some();
        let inv = place.compute_affine().inverse();
        // The beam's length and its end point in the effect's frame (`LaserLengthController`).
        let laser = laser.map(|Laser(len, end)| (*len, inv.transform_point3(*end)));
        let alive = fx.sim.step_in(defs, place, laser, dt, env);
        // The particles' lights: a pool of point lights under the effect.
        let mut glow = Vec::new();
        if modules {
            for (e, run) in defs.iter().zip(&fx.sim.runs) {
                let fr = particles::frame(e, fx.sim.radius, laser);
                for l in particles::lights(e, &run.particles, fr.scale) {
                    let at = if e.world {
                        inv.transform_point3(l.pos)
                    } else {
                        l.pos
                    };
                    glow.push((at, l));
                }
            }
        }
        while fx.lights.len() > glow.len() {
            if let Some(e) = fx.lights.pop() {
                commands.entity(e).try_despawn();
            }
        }
        for (i, (at, l)) in glow.into_iter().enumerate() {
            let light = PointLight {
                color: Color::linear_rgb(l.color.x, l.color.y, l.color.z),
                intensity: l.intensity * LIGHT_LUMENS,
                range: l.range.max(0.01),
                shadow_maps_enabled: false,
                ..default()
            };
            match fx.lights.get(i).and_then(|&e| lit.get_mut(e).ok()) {
                Some((mut t, mut p)) => {
                    t.translation = at;
                    *p = light;
                }
                // A light spawned last frame is not in the query yet; a new one waits a frame.
                None if i < fx.lights.len() => {}
                None => fx.lights.push(
                    commands
                        .spawn((light, Transform::from_translation(at), ChildOf(id)))
                        .id(),
                ),
            }
        }
        let eye_local = inv.transform_point3(eye);
        for (i, (e, run)) in defs.iter().zip(fx.sim.runs.iter_mut()).enumerate() {
            let Some(look) = looks.and_then(|l| l.get(i)) else {
                continue;
            };
            let view = run.view.get_or_insert_with(|| {
                let mut part = |m: &Handle<ParticleMaterial>| {
                    let h = meshes.add(particles::empty());
                    commands.spawn((
                        Mesh3d(h.clone()),
                        MeshMaterial3d(m.clone()),
                        Transform::IDENTITY,
                        Visibility::default(),
                        NoFrustumCulling,
                        ChildOf(id),
                    ));
                    h
                };
                (part(&look.0), look.1.as_ref().map(&mut part))
            });
            let (mesh, trail) = view.clone();
            let src = look
                .2
                .as_ref()
                .and_then(|m| mesh_of(m, &gltfs, &gltf_meshes))
                .and_then(|h| meshes.get(&h).map(mesh_data));
            let fr = particles::frame(e, fx.sim.radius, laser);
            let m = particles::particle_mesh(
                e,
                &fr,
                &run.particles,
                place,
                &inv,
                eye_local,
                src.as_ref(),
            );
            if let Some(mut slot) = meshes.get_mut(&mesh) {
                *slot = m;
            }
            if let Some(trail) = trail {
                let m = particles::trail_mesh(e, run, &inv, eye_local, fx.sim.age);
                if let Some(mut slot) = meshes.get_mut(&trail) {
                    *slot = m;
                }
            }
        }
        if !alive {
            commands.entity(id).try_despawn();
        }
    }
}

/// Effects that follow an entity are placed where it is now (its transforms read up the hierarchy, after the
/// animation and before the effects run); they go when it does.
pub(crate) fn follow(
    mut commands: Commands,
    effects: Query<(Entity, &Follow)>,
    // `TransformHelper` reads every `Transform`: the writes wait until all places are known.
    mut set: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    let placed: Vec<_> = effects
        .iter()
        .map(|(id, f)| {
            let at = set.p0().compute_global_transform(f.0).ok().map(|at| {
                let (scale, rot, pos) = at.mul_transform(f.1).to_scale_rotation_translation();
                Transform {
                    translation: pos,
                    rotation: f.2.unwrap_or(rot),
                    scale,
                }
            });
            (id, at)
        })
        .collect();
    let mut transforms = set.p1();
    for (id, at) in placed {
        match (at, transforms.get_mut(id)) {
            (Some(at), Ok(mut t)) => *t = at,
            (None, _) => {
                commands.entity(id).try_despawn();
            }
            _ => {}
        }
    }
}

/// This frame's time step. Captures run one sim tick per frame (`--screenshot`): the effects keep the sim's time,
/// so a picture shows them as old as the sim's moment is.
pub(crate) fn frame_time(
    time: &Time,
    lockstep: Option<&crate::scene::Lockstep>,
    sim: Option<&crate::sim::Sim>,
) -> f32 {
    match (lockstep.is_some_and(|l| l.0), sim) {
        (true, Some(sim)) => sim.world().cfg.dt,
        _ => time.delta_secs().min(0.1),
    }
}

/// The line effects: their clip plays, their mesh follows their ends; gone after [`LINE_LIFE`].
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn lines(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<AbilityArt>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut q: Query<(
        Entity,
        &mut LineFx,
        Option<&Mesh3d>,
        Option<&MeshMaterial3d<ParticleMaterial>>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
    lockstep: Option<Res<crate::scene::Lockstep>>,
    sim: Option<Res<crate::sim::Sim>>,
) {
    let dt = frame_time(&time, lockstep.as_deref(), sim.as_deref());
    let eye = camera.map_or(Vec3::ZERO, |c| c.translation());
    for (id, mut line, mesh, mat) in &mut q {
        let Some(def) = art.file.lines.get(&line.name) else {
            commands.entity(id).try_despawn();
            continue;
        };
        line.age += dt;
        if line.age > LINE_LIFE && !line.keep {
            commands.entity(id).try_despawn();
            continue;
        }
        let (m, tint) = if line.path.is_empty() {
            particles::line_mesh(def, line.from, line.to, line.age, eye)
        } else {
            (
                particles::path_mesh(def, &line.path, eye, time.elapsed_secs()),
                Vec4::from(def.material.tint),
            )
        };
        // The clip animates the material's `_Color`.
        let look = Mat {
            tint: tint.to_array(),
            ..def.material.clone()
        };
        let texture = def
            .material
            .texture
            .as_ref()
            .and_then(|t| art.textures.get(t).cloned());
        match (mesh, mat) {
            (Some(h), Some(mh)) => {
                if let Some(mut slot) = meshes.get_mut(&h.0) {
                    *slot = m;
                }
                if let Some(mut slot) = materials.get_mut(&mh.0) {
                    *slot = ParticleMaterial::of(&look, texture, None);
                }
            }
            _ => {
                commands.entity(id).try_insert((
                    Mesh3d(meshes.add(m)),
                    MeshMaterial3d(materials.add(ParticleMaterial::of(&look, texture, None))),
                    NoFrustumCulling,
                ));
            }
        }
    }
}

/// An emitter's materials (particles, trails) and its mesh particle's mesh.
type Look = (
    Handle<ParticleMaterial>,
    Option<Handle<ParticleMaterial>>,
    Option<MeshSrc>,
);

/// Where a mesh particle's mesh comes from. A GLB is loaded typed as `Gltf`: the client's `GlbBytesLoader` also
/// claims `.glb`, so a labelled sub-asset path would not reach the glTF loader.
#[derive(Clone)]
enum MeshSrc {
    Mesh(Handle<Mesh>),
    Gltf(Handle<Gltf>),
}

fn mesh_of(
    m: &MeshSrc,
    gltfs: &Assets<Gltf>,
    gltf_meshes: &Assets<GltfMesh>,
) -> Option<Handle<Mesh>> {
    match m {
        MeshSrc::Mesh(h) => Some(h.clone()),
        MeshSrc::Gltf(g) => gltfs
            .get(g)
            .and_then(|g| g.meshes.first())
            .and_then(|m| gltf_meshes.get(m))
            .and_then(|m| m.primitives.first())
            .map(|p| p.mesh.clone()),
    }
}

/// A mesh particle's source mesh, read once per frame.
fn mesh_data(m: &Mesh) -> MeshData {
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
    MeshData { pos, uv, idx }
}

/// Loads `abilities.ron` and the packs, then their clips, textures, meshes and models.
#[derive(Resource)]
struct Loading(Vec<(&'static str, Handle<TextFile>)>);

fn start(mut commands: Commands, server: Res<AssetServer>) {
    let files = std::iter::once(FILE).chain(PACKS);
    commands.insert_resource(Loading(files.map(|f| (f, server.load(f))).collect()));
}

#[allow(clippy::too_many_arguments)]
fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<ResMut<Loading>>,
    files: Res<Assets<TextFile>>,
    mut art: ResMut<AbilityArt>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(mut l) = loading else { return };
    let Some(i) =
        l.0.iter()
            .position(|(_, h)| !server.load_state(h.id()).is_loading())
    else {
        return;
    };
    let (from, handle) = l.0.remove(i);
    if l.0.is_empty() {
        commands.remove_resource::<Loading>();
    }
    // The files' own paths are relative to their folder.
    let folder = from.split('/').next().unwrap_or_default();
    let Some(file) = files.get(&handle).and_then(|f| {
        ron::from_str::<ArtFile>(&f.0)
            .map_err(|e| warn!("{from}: {e}"))
            .ok()
            .filter(|f| {
                let ok = f.version == VERSION;
                if !ok {
                    warn!(
                        "{from} is version {}, not {VERSION}: rerun its script (tools/scripts/)",
                        f.version
                    );
                }
                ok
            })
    }) else {
        if from == FILE {
            info!("no {FILE} (tools/scripts/ability_assets.py): abilities are silent and draw stand-ins");
        } else {
            info!("no {from}: its effects are not drawn");
        }
        return;
    };
    let art = &mut *art;
    for def in file.sounds.values() {
        for c in &def.clips {
            art.clips
                .entry(c.clone())
                .or_insert_with(|| server.load(format!("{folder}/{c}")));
        }
    }
    for (name, path) in &file.textures {
        let repeat = file.repeat.contains(name);
        let handle = server
            .load_builder()
            .with_settings(move |s: &mut ImageLoaderSettings| {
                if repeat {
                    s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        address_mode_u: ImageAddressMode::Repeat,
                        address_mode_v: ImageAddressMode::Repeat,
                        ..ImageSamplerDescriptor::linear()
                    });
                }
            })
            .load::<Image>(format!("{folder}/{path}"));
        art.textures.insert(name.clone(), handle);
    }
    for (name, def) in &file.models {
        art.models
            .insert(name.clone(), server.load(format!("{folder}/{}", def.path)));
    }
    let mut mats: Vec<(Mat, Handle<ParticleMaterial>)> = Vec::new();
    let mut material = |m: &Mat| {
        if let Some((_, h)) = mats.iter().find(|(k, _)| k == m) {
            return h.clone();
        }
        let tex = |t: &Option<String>| t.as_ref().and_then(|t| art.textures.get(t).cloned());
        let h = materials.add(ParticleMaterial::of(m, tex(&m.texture), tex(&m.emission)));
        mats.push((m.clone(), h.clone()));
        h
    };
    let mut sources: HashMap<String, MeshSrc> = HashMap::new();
    for (name, emitters) in &file.effects {
        let looks = emitters
            .iter()
            .map(|e| {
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
                            path => MeshSrc::Gltf(server.load::<Gltf>(format!("{folder}/{path}"))),
                        })
                        .clone()
                });
                (
                    material(&e.material),
                    e.trail.as_ref().map(|t| material(&t.material)),
                    source,
                )
            })
            .collect();
        art.looks.insert(name.clone(), looks);
    }
    info!(
        "{from}: {} sounds, {} effects, {} models",
        file.sounds.len(),
        file.effects.len(),
        file.models.len()
    );
    art.abilities |= from == FILE;
    art.file.sounds.extend(file.sounds);
    art.file.effects.extend(file.effects);
    art.file.textures.extend(file.textures);
    art.file.models.extend(file.models);
    art.file.lines.extend(file.lines);
    art.file.ui.extend(file.ui);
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
        self.keep(commands, art, want, false);
    }

    /// [`Self::effects`] for pooled projectiles: one no longer wanted goes at once with all its particles and
    /// trails (`MF_AutoPool.Despawn` deactivates its GameObject, Task 18).
    pub fn shots(
        &mut self,
        commands: &mut Commands,
        art: &mut AbilityArt,
        want: impl IntoIterator<Item = (K, &'static str, Transform, f32, f32)>,
    ) {
        self.keep(commands, art, want, true);
    }

    fn keep(
        &mut self,
        commands: &mut Commands,
        art: &mut AbilityArt,
        want: impl IntoIterator<Item = (K, &'static str, Transform, f32, f32)>,
        despawn: bool,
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
            if !stay && despawn {
                commands.entity(*e).try_despawn();
            } else if !stay {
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
        app.init_resource::<AbilityArt>()
            .add_systems(crate::boot::Boot, start)
            .add_plugins(particles::ParticlePlugin)
            .add_systems(Update, (finish, listen, hide, glow))
            .add_systems(
                PostUpdate,
                (follow, simulate, lines)
                    .chain()
                    .after(bevy::app::AnimationSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

/// Panics when a system's parameters conflict (Bevy's B0001, which only shows when the app first runs it).
#[cfg(test)]
pub(crate) fn assert_no_conflicts<M>(system: impl IntoSystem<(), (), M>) {
    let mut system = IntoSystem::into_system(system);
    system.initialize(&mut World::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effect_systems_can_run() {
        assert_no_conflicts(follow);
        assert_no_conflicts(simulate);
        assert_no_conflicts(lines);
    }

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
    fn the_extracted_file_parses() {
        // The folder is optional (CI has none); when present every effect, sound and model must read. An older
        // layout (before Task 18's `version: 2`) is skipped: it waits for `ability_assets.py` to be rerun.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ignored/assets/abilities/abilities.ron"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        if !text.contains("version: 2") {
            return;
        }
        let f: ArtFile = ron::from_str(&text).expect("abilities.ron parses");
        assert!(f.effects.contains_key("CombustAura") && f.sounds.contains_key("CombustLoop"));
        assert!(f.sounds.values().all(|s| !s.clips.is_empty()));
        assert!(f.lines.contains_key("DragonsGraspChainSnapVFX"));
    }
}
