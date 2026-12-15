//! Unity's `ParticleSystem` and `LineRenderer`, ported for the abilities' effects (Task 18, `docs/port/abilities.md`
//! §6). `tools/scripts/ability_assets.py` writes each system's modules as Unity serializes them (`abilities.ron`
//! v2); this module evaluates them as Unity does: keyframed curves are cubic Hermite between keys (`AnimationCurve`),
//! a `MinMaxCurve` is a constant, a curve, a random value between two curves or two constants, a `MinMaxGradient`
//! a colour, a gradient, two colours, two gradients or a random colour of a gradient; start values follow the
//! system's normalized time, over-lifetime values the particle's normalized age. Randomness is per particle from a
//! seed (client-only visuals, deterministic per effect). Drawing: one dynamic mesh per system (and one for its
//! trails), with [`ParticleMaterial`], the original shaders' colour and blending.
use bevy::asset::{embedded_asset, embedded_path, AssetPath, RenderAssetUsages};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use serde::Deserialize;
use std::f32::consts::PI;

// ------------------------------------------------------------------------------------------------ curves

/// Slopes at least this big are infinite (`ability_assets.py` writes Unity's `Infinity` as 1e9): a stepped key.
const STEP: f32 = 1e8;

/// A Unity `MinMaxCurve` as serialized: `m` (`minMaxState`) 0 constant `s`, 1 `s` x the `max` curve, 2 `s` x a
/// random point between the `min` and `max` curves, 3 random between the constants `lo` and `s`. Keys are
/// (time, value, inSlope, outSlope).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Curve {
    pub m: u8,
    pub s: f32,
    pub lo: f32,
    pub max: Vec<[f32; 4]>,
    pub min: Vec<[f32; 4]>,
}

impl Default for Curve {
    fn default() -> Self {
        Self::constant(0.0)
    }
}

impl Curve {
    pub const fn constant(v: f32) -> Self {
        Self {
            m: 0,
            s: v,
            lo: v,
            max: Vec::new(),
            min: Vec::new(),
        }
    }

    /// `MinMaxCurve.Evaluate(t, r)`: at time `t` (0..1), `r` (0..1) the random point between min and max.
    pub fn eval(&self, t: f32, r: f32) -> f32 {
        match self.m {
            1 => self.s * hermite(&self.max, t),
            2 => self.s * lerp(hermite(&self.min, t), hermite(&self.max, t), r),
            3 => lerp(self.lo, self.s, r),
            _ => self.s,
        }
    }
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// `AnimationCurve.Evaluate`: cubic Hermite between the two keys around `t` with the left key's out-slope and the
/// right key's in-slope (each x the keys' time apart), a stepped tangent holding the left value; clamped before
/// the first and after the last key (`m_PreInfinity`/`m_PostInfinity` 2); no keys is 0. Weighted tangents are
/// taken as plain ones (one key in all the effects has them).
pub fn hermite(keys: &[[f32; 4]], t: f32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return 0.0;
    };
    if t <= first[0] {
        return first[1];
    }
    if t >= last[0] {
        return last[1];
    }
    let i = keys.partition_point(|k| k[0] <= t);
    let (a, b) = (keys[i - 1], keys[i]);
    let dt = b[0] - a[0];
    if dt <= 0.0 {
        return b[1];
    }
    let (m0, m1) = (a[3], b[2]);
    if m0.abs() >= STEP || m1.abs() >= STEP {
        return a[1];
    }
    let s = (t - a[0]) / dt;
    let (s2, s3) = (s * s, s * s * s);
    (2.0 * s3 - 3.0 * s2 + 1.0) * a[1]
        + (s3 - 2.0 * s2 + s) * m0 * dt
        + (3.0 * s2 - 2.0 * s3) * b[1]
        + (s3 - s2) * m1 * dt
}

/// A Unity `Gradient`: colour keys (t, r, g, b) and alpha keys (t, a) blended apart; `fixed` (`m_Mode` 1) holds
/// each key's value back to the key before it. Values are the project's (gamma) colours.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Gradient {
    pub colors: Vec<[f32; 4]>,
    pub alphas: Vec<[f32; 2]>,
    pub fixed: bool,
}

impl Default for Gradient {
    fn default() -> Self {
        Self {
            colors: vec![[0.0, 1.0, 1.0, 1.0]],
            alphas: vec![[0.0, 1.0]],
            fixed: false,
        }
    }
}

/// The two keys around `t` (by `time(i)`) and how far between them: before the first key the first, after the
/// last the last, `fixed` the key at or after `t`.
fn around(n: usize, time: impl Fn(usize) -> f32, t: f32, fixed: bool) -> (usize, usize, f32) {
    if n == 0 {
        return (0, 0, 0.0);
    }
    let i = (0..n).position(|i| time(i) >= t).unwrap_or(n);
    if i == 0 {
        return (0, 0, 0.0);
    }
    if i == n {
        return (n - 1, n - 1, 0.0);
    }
    if fixed {
        return (i, i, 0.0);
    }
    let (a, b) = (time(i - 1), time(i));
    (i - 1, i, if b > a { (t - a) / (b - a) } else { 1.0 })
}

impl Gradient {
    /// `Gradient.Evaluate(t)`.
    pub fn eval(&self, t: f32) -> Vec4 {
        let t = t.clamp(0.0, 1.0);
        let (i, j, k) = around(self.colors.len(), |i| self.colors[i][0], t, self.fixed);
        let rgb = match (self.colors.get(i), self.colors.get(j)) {
            (Some(a), Some(b)) => Vec3::new(a[1], a[2], a[3]).lerp(Vec3::new(b[1], b[2], b[3]), k),
            _ => Vec3::ONE,
        };
        let (i, j, k) = around(self.alphas.len(), |i| self.alphas[i][0], t, self.fixed);
        let a = match (self.alphas.get(i), self.alphas.get(j)) {
            (Some(a), Some(b)) => lerp(a[1], b[1], k),
            _ => 1.0,
        };
        rgb.extend(a)
    }
}

/// A Unity `MinMaxGradient`: `m` 0 the colour `max_color`, 1 the gradient `max` at `t`, 2 random between the two
/// colours, 3 random between the two gradients at `t`, 4 the gradient `max` at a random point.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Colors {
    pub m: u8,
    pub max_color: [f32; 4],
    pub min_color: [f32; 4],
    pub max: Gradient,
    pub min: Gradient,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            m: 0,
            max_color: [1.0; 4],
            min_color: [1.0; 4],
            max: Gradient::default(),
            min: Gradient::default(),
        }
    }
}

impl Colors {
    /// `MinMaxGradient.Evaluate(t, r)`.
    pub fn eval(&self, t: f32, r: f32) -> Vec4 {
        match self.m {
            1 => self.max.eval(t),
            2 => Vec4::from(self.min_color).lerp(Vec4::from(self.max_color), r),
            3 => self.min.eval(t).lerp(self.max.eval(t), r),
            4 => self.max.eval(r),
            _ => Vec4::from(self.max_color),
        }
    }
}

// -------------------------------------------------------------------------------------------------- data

/// One `ParticleSystem` with its renderer, in the effect's frame (Bevy space); module fields as Unity's (field
/// meanings: `ability_assets.py`).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Emitter {
    pub name: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub duration: f32,
    pub looping: bool,
    /// A sub-emitter: emits only for its parent's particles (`subs`).
    pub sub: bool,
    pub delay: Curve,
    pub lifetime: Curve,
    pub speed: Curve,
    /// One curve, or x, y, z (`size3D`).
    pub size: Vec<Curve>,
    /// One curve (the billboard's), or x, y, z (`rotation3D`); radians.
    pub rotation: Vec<Curve>,
    /// `randomizeRotationDirection`: this fraction of particles turn the other way.
    pub flip_rotation: f32,
    pub color: Colors,
    pub gravity: Curve,
    pub world: bool,
    pub max: u32,
    pub rate: Curve,
    pub rate_distance: Curve,
    pub bursts: Vec<Burst>,
    pub shape: Option<Shape>,
    pub color_life: Option<Colors>,
    pub size_life: Option<Vec<Curve>>,
    /// Rotation over lifetime (radians per second): one curve (z) or x, y, z.
    pub spin: Option<Vec<Curve>>,
    pub velocity: Option<Velocity>,
    pub limit: Option<Limit>,
    pub inherit: Option<Inherit>,
    pub noise: Option<Noise>,
    /// Task 20 (`docs/port/abilities.md` §6): force over lifetime, rotation by speed, collision, lights.
    pub force: Option<Force>,
    pub spin_speed: Option<SpinSpeed>,
    pub collision: Option<Collision>,
    pub lights: Option<Lights>,
    pub sheet: Option<Sheet>,
    pub trail: Option<Trail>,
    pub subs: Vec<Sub>,
    /// `ParticleSystemRenderMode`: 0 billboard, 1 stretched, 2 horizontal, 3 vertical, 4 mesh, 5 none (trails only).
    pub render: u8,
    pub mesh: Option<String>,
    pub length_scale: f32,
    pub velocity_scale: f32,
    pub max_size: f32,
    pub stretch: f32,
    pub end_point: bool,
    pub end_base: f32,
    /// Resized to the ability's radius (`Effect::radius`): the shape's radius, the start size (x 2), the scale
    /// (radius x this).
    pub radius_param: bool,
    pub size_param: bool,
    pub scale_param: f32,
    pub material: Mat,
}

/// A particle material: texture x `tint` x the vertex colour, plus `emission` x `emission_color` (Particles/Standard
/// Unlit's `_EMISSION`), blended: 0 alpha, 1 additive, 2 premultiplied, 3 multiply, 4 opaque. Colours are sRGB.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Mat {
    pub texture: Option<String>,
    pub tint: [f32; 4],
    pub blend: u8,
    pub emission: Option<String>,
    pub emission_color: [f32; 4],
}

impl Default for Mat {
    fn default() -> Self {
        Self {
            texture: None,
            tint: [1.0; 4],
            blend: 0,
            emission: None,
            emission_color: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Burst {
    pub time: f32,
    pub count: Curve,
    /// `cycleCount`: 0 repeats for the whole duration.
    pub cycles: u32,
    pub interval: f32,
    pub probability: f32,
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

/// `VelocityOverLifetimeModule`: linear (x, y, z), orbital (radians per second about x, y, z) around the offset,
/// radial (away from it), and the speed modifier; in the system's local axes or the world's.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Velocity {
    pub linear: Vec<Curve>,
    pub orbital: Vec<Curve>,
    pub offset: Vec<Curve>,
    pub radial: Curve,
    pub speed: Curve,
    pub world: bool,
}

/// `LimitVelocityOverLifetimeModule` (`ClampVelocityModule`).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Limit {
    pub separate: bool,
    pub axes: Vec<Curve>,
    pub magnitude: Curve,
    pub world: bool,
    pub dampen: f32,
    pub drag: Curve,
    pub drag_size: bool,
    pub drag_velocity: bool,
}

/// `InheritVelocityModule`: the emitter's velocity x the curve, at birth or (`current`) all along.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Inherit {
    pub current: bool,
    pub curve: Curve,
}

/// `NoiseModule` (see [`curl_noise`]; [`noise`] is the Task 18 stand-in, kept for `--without ability-fx`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Noise {
    pub strength: Vec<Curve>,
    pub frequency: f32,
    pub damping: bool,
    pub octaves: u32,
    pub octave_multiplier: f32,
    pub octave_scale: f32,
    pub scroll: Curve,
    pub position: Curve,
    pub rotation: Curve,
    pub size: Curve,
    /// `quality`: 0 low (1D noise), 1 medium (2D), 2 high (3D).
    pub quality: u32,
    /// `remapEnabled`: the noise value (-1..1 as 0..1) through one curve, or one per axis.
    pub remap: Option<Vec<Curve>>,
}

impl Default for Noise {
    fn default() -> Self {
        Self {
            strength: Vec::new(),
            frequency: 0.5,
            damping: true,
            octaves: 1,
            octave_multiplier: 0.5,
            octave_scale: 2.0,
            scroll: Curve::default(),
            position: Curve::constant(1.0),
            rotation: Curve::default(),
            size: Curve::default(),
            // Unity's default; a file from before Task 20 has no `quality`.
            quality: 2,
            remap: None,
        }
    }
}

/// `ForceModule` (force over lifetime): an acceleration per axis in the emitter's or the world's axes;
/// `randomize` (`randomizePerFrame`) draws a new random between the two constants or curves every frame.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Force {
    pub axes: Vec<Curve>,
    pub world: bool,
    pub randomize: bool,
}

/// `RotationBySpeedModule`: an angular velocity (one curve: z; or x, y, z) read where the particle's speed lies
/// in `range` (0 at its low end, 1 at its high end).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct SpinSpeed {
    pub axes: Vec<Curve>,
    pub range: [f32; 2],
}

/// `CollisionModule`: against `planes` (in the effect's frame) or the world (`world`: the match's colliders, when
/// the caller gives a ray, [`Env::collide`]).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Collision {
    pub world: bool,
    pub planes: Vec<Plane>,
    pub dampen: Curve,
    pub bounce: Curve,
    pub lifetime_loss: Curve,
    pub min_kill: f32,
    pub max_kill: f32,
    pub radius_scale: f32,
}

/// A collision plane: a point on it and its normal (the plane Transform's up axis).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Plane {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
}

/// `LightsModule`: a copy of `light` (its colour, intensity and range) on `ratio` of the particles, at most `max`.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Lights {
    pub light_color: [f32; 3],
    pub light_intensity: f32,
    pub light_range: f32,
    pub ratio: f32,
    /// `randomDistribution`: each particle has a light with probability `ratio`; else every 1/`ratio`-th has.
    pub random: bool,
    pub use_color: bool,
    pub size_range: bool,
    pub alpha_intensity: bool,
    pub range_curve: Curve,
    pub intensity_curve: Curve,
    pub max: u32,
}

/// `TextureSheetAnimationModule` (grid mode): `frame` over the cycle and `start` are fractions of the frames.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Sheet {
    pub tiles: [f32; 2],
    pub row: bool,
    pub row_mode: u8,
    pub row_index: u32,
    pub frame: Curve,
    pub start: Curve,
    pub cycles: f32,
}

/// `TrailModule` (particles mode): a ribbon behind each particle, drawn with the renderer's second material.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Trail {
    pub ratio: f32,
    /// Of the particle's lifetime.
    pub lifetime: Curve,
    pub min_vertex_distance: f32,
    /// 0 stretch, 1 tile, 2 distribute per segment, 3 repeat per segment.
    pub texture_mode: u8,
    pub world: bool,
    pub die_with_particles: bool,
    pub size_affects_width: bool,
    pub size_affects_lifetime: bool,
    pub inherit_color: bool,
    /// The trail's colour over the particle's lifetime.
    pub life_color: Colors,
    pub width: Curve,
    pub color_trail: Colors,
    pub material: Mat,
}

/// A sub-emitter: `kind` 0 birth, 1 collision, 2 death, 3 trigger, 4 manual; `system` its index in the effect;
/// `properties` what it inherits (1 colour, 2 size, ..).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Sub {
    pub kind: u8,
    pub system: usize,
    pub probability: f32,
    pub properties: u32,
}

/// A `LineRenderer` effect (`DragonsGraspChainSnapVFX`): its points (Unity space, its own frame), width (x the
/// width curve along it), colour gradient along it, texture mode (0 stretch, 1 tile per world unit), material, and
/// its legacy animation clip's curves (`scale`, `material._Color.r/g/b/a`, `m_Parameters.widthMultiplier`).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct LineDef {
    pub points: Vec<[f32; 3]>,
    pub width: f32,
    pub width_curve: Vec<[f32; 4]>,
    pub color: Gradient,
    pub texture_mode: u8,
    pub texture_scale: [f32; 2],
    pub material: Mat,
    pub clip: std::collections::HashMap<String, Vec<[f32; 4]>>,
    pub clip_length: f32,
    /// The Tesla Cannon's bolt shader (`special_weapon_assets.py`): its texture is this many rows, one shown at a
    /// time, this many a second, and runs along the line this many times a second. 0 rows: a plain texture.
    pub flipbook: [f32; 3],
}

impl LineDef {
    /// Where `uv` of the line is in the sheet at `time` seconds (Unity's V goes up, Bevy's down).
    pub fn in_sheet(&self, [u, v]: [f32; 2], time: f32) -> [f32; 2] {
        let [rows, flips, scroll] = self.flipbook;
        if rows <= 0.0 {
            return [u, v];
        }
        // Whole turns of the texture (it repeats) are left out: the numbers stay small.
        let row = (time * flips).ceil().rem_euclid(rows);
        [u + (time * scroll).fract(), 1.0 - (1.0 - v + row) / rows]
    }
}

// ------------------------------------------------------------------------------------------------ random

/// A small integer hash (lowbias32): the per-particle randoms come from the particle's seed and a module's salt.
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// The particle's random 0..1 for one use (`salt`), the same every frame.
fn rnd(seed: u32, salt: u32) -> f32 {
    (hash(seed ^ salt.wrapping_mul(0x9e37_79b9)) >> 8) as f32 / (1u32 << 24) as f32
}

// Salts: one random per module and particle, as Unity keeps one per particle for each module.
const LIFE: u32 = 1;
const SPEED: u32 = 2;
const SIZE: u32 = 3;
const ROTATION: u32 = 4;
const COLOR: u32 = 5;
const GRAVITY: u32 = 6;
const COLOR_LIFE: u32 = 7;
const SIZE_LIFE: u32 = 8;
const SPIN: u32 = 9;
const VELOCITY: u32 = 10;
const ORBITAL: u32 = 11;
const RADIAL: u32 = 12;
const SPEED_MOD: u32 = 13;
const LIMIT: u32 = 14;
const DRAG: u32 = 15;
const FRAME: u32 = 16;
const START_FRAME: u32 = 17;
const ROW: u32 = 18;
const TRAIL: u32 = 19;
const TRAIL_LIFE: u32 = 20;
const TRAIL_WIDTH: u32 = 21;
const TRAIL_COLOR: u32 = 22;
const NOISE: u32 = 23;
const FLIP: u32 = 24;
const INHERIT: u32 = 25;
const SUB: u32 = 26;
const FORCE: u32 = 27;
const SPIN_SPEED: u32 = 28;
const COLLISION: u32 = 29;
const LIGHT: u32 = 30;
const LIGHT_CURVE: u32 = 31;

/// xorshift32 for the effect's own draws (bursts, rates, seeds).
#[derive(Clone, Copy, Debug)]
pub struct Rng(pub u32);

impl Rng {
    pub fn f(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
    fn unit(&mut self) -> Vec3 {
        let z = self.f() * 2.0 - 1.0;
        let a = self.f() * 2.0 * PI;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }
}

// ---------------------------------------------------------------------------------------------- emission

/// A start position and direction for shape `s` (its radius `radius`), in Unity's local frame of the shape
/// (emission along +Z).
pub fn sample(s: &Shape, radius: f32, rng: &mut Rng) -> (Vec3, Vec3) {
    let arc = |rng: &mut Rng| rng.f() * s.arc.to_radians();
    // `radiusThickness`: 0 emits from the edge only, 1 from the whole volume.
    let r = radius * (1.0 - s.thickness * rng.f());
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
            let lean = s.angle.to_radians().tan() * r / radius.max(1e-4);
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
            (d * if s.kind == 10 { r } else { radius }, d)
        }
        12 => (Vec3::X * (rng.f() * 2.0 - 1.0) * radius, Vec3::Y),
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
pub fn mirror(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, -v.z)
}

/// An axial vector (a rotation axis x speed) mirrored likewise: the reflection flips its sign.
fn mirror_axis(w: Vec3) -> Vec3 {
    Vec3::new(-w.x, -w.y, w.z)
}

/// The system's normalized time at emitter time `now` (start values and rates follow it).
fn system_time(e: &Emitter, now: f32) -> f32 {
    let d = e.duration.max(1e-3);
    if e.looping {
        (now.max(0.0) / d).fract()
    } else {
        (now / d).clamp(0.0, 1.0)
    }
}

/// How many particles the emitter starts in its time (`prev`, `now`]: the bursts (per cycle when looping, with
/// their probability) and the rate over time.
pub fn births(e: &Emitter, prev: f32, now: f32, acc: &mut f32, dt: f32, rng: &mut Rng) -> u32 {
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
            let interval = b.interval.max(1e-3);
            let count = if b.cycles == 0 {
                ((dur - b.time) / interval).ceil().max(1.0) as u32
            } else {
                b.cycles
            };
            for k in 0..count {
                let t = c as f32 * dur + b.time + k as f32 * interval;
                if t > prev && t <= now && (e.looping || t <= dur) && rng.f() < b.probability {
                    n += b.count.eval(system_time(e, t), rng.f()).round().max(0.0) as u32;
                }
            }
        }
    }
    if e.looping || now <= dur {
        *acc += e.rate.eval(system_time(e, now), rng.f()).max(0.0) * dt;
        n += acc.floor() as u32;
        *acc = acc.fract();
    }
    n
}

// -------------------------------------------------------------------------------------------- simulation

#[derive(Clone, Debug, Default)]
pub struct Particle {
    /// In the effect's frame (local simulation) or the world.
    pub pos: Vec3,
    /// Its own velocity (gravity, limits); the velocity over lifetime is added each step.
    pub vel: Vec3,
    pub age: f32,
    pub life: f32,
    /// Start size per axis and start rotation (x, y, z radians; z the billboard's), with the effect's scale.
    pub size: Vec3,
    pub rot: Vec3,
    /// -1 when it turns the other way (`randomizeRotationDirection`).
    pub flip: f32,
    pub color: Vec4,
    pub seed: u32,
    pub id: u32,
    /// The noise module's size amount this frame (1 without it).
    pub size_mul: f32,
    /// Its trail's points (where, the effect's age then): in the trail's space (the world for a world-space
    /// trail, else the particle's).
    pub trail: Option<Vec<(Vec3, f32)>>,
}

/// A trail left behind by a dead particle (`dieWithParticles` off): it fades as its points expire.
#[derive(Clone, Debug)]
pub struct Orphan {
    points: Vec<(Vec3, f32)>,
    life: f32,
    color: Vec4,
    width: f32,
    seed: u32,
}

/// A sub-emitter playing for one parent particle: where (the sub's simulation space), the parent it follows
/// (birth sub-emitters) and its own clock.
#[derive(Clone, Debug)]
struct Inst {
    at: Vec3,
    follow: Option<u32>,
    age: f32,
    prev: f32,
    acc: f32,
    color: Vec4,
    size: f32,
}

/// One emitter's state.
#[derive(Default)]
pub struct Run {
    pub particles: Vec<Particle>,
    pub orphans: Vec<Orphan>,
    insts: Vec<Inst>,
    acc: f32,
    /// Emitter time of the last frame (bursts fire when it passes their time).
    prev: f32,
    delay: f32,
    /// The particles' and the trails' meshes, once made.
    pub view: Option<(Handle<Mesh>, Option<Handle<Mesh>>)>,
}

/// The emitter's placement this frame (the ability's radius and the beam's length applied), in the effect's
/// frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: Vec3,
    pub radius: f32,
    pub size: Option<f32>,
}

/// Where the emitter is this frame: `radius` > 0 resizes the parts the behaviour resizes; `laser` (length, end
/// point in the effect's frame) stretches the beam's parts and moves its end point (`LaserLengthController`).
pub fn frame(e: &Emitter, radius: f32, laser: Option<(f32, Vec3)>) -> Frame {
    let mut f = Frame {
        pos: Vec3::from(e.pos),
        rot: Quat::from_array(e.rot).normalize(),
        scale: Vec3::from(e.scale),
        radius: e.shape.as_ref().map_or(1.0, |s| s.radius),
        size: None,
    };
    if radius > 0.0 {
        if e.radius_param {
            f.radius = radius;
        }
        if e.size_param {
            f.size = Some(radius * 2.0);
        }
        if e.scale_param > 0.0 {
            f.scale = Vec3::splat(radius * e.scale_param);
        }
    }
    if let Some((len, end)) = laser {
        if e.stretch > 0.0 {
            f.scale.z *= len * e.stretch;
        }
        if e.end_point {
            f.pos.z += end.z - e.end_base;
        }
    }
    f
}

/// A running effect: its emitters' runs and clock.
pub struct Sim {
    pub age: f32,
    pub stopped: bool,
    pub scale: f32,
    pub radius: f32,
    pub rng: Rng,
    pub runs: Vec<Run>,
    /// Where it was last frame (rate over distance, inherited velocity).
    last: Option<Vec3>,
    next_id: u32,
    frames: u32,
}

/// A ray against the world's colliders, world space: from, to -> how far along (0..1) it hits and the surface's
/// normal there.
pub type Collide<'a> = &'a dyn Fn(Vec3, Vec3) -> Option<(f32, Vec3)>;

/// What a step runs in: whether Task 20's modules are on (`--without ability-fx` switches force, rotation by
/// speed, collision and the curl noise off: the Task 18 look), and the world's colliders for world collisions.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub modules: bool,
    pub collide: Option<Collide<'a>>,
}

impl Default for Env<'_> {
    fn default() -> Self {
        Self {
            modules: true,
            collide: None,
        }
    }
}

/// Per frame, per emitter: what the particles' steps need.
struct Ctx<'a> {
    env: Env<'a>,
    /// The step's number (the force module's per-frame randoms).
    frame: u32,
    /// The collision planes (point, normal) in the particles' space.
    planes: Vec<(Vec3, Vec3)>,
    /// The particles' space -> the world, when they differ (world collisions).
    to_world: Option<Transform>,
    dt: f32,
    sys_t: f32,
    /// The effect's age (trail points are stamped with it).
    time: f32,
    /// Down x 9.81 in the particles' space.
    gravity: Vec3,
    /// The emitter's local axes in the particles' space; the world's axes in it.
    local: Quat,
    world: Quat,
    /// The emitter's origin in the particles' space.
    centre: Vec3,
    /// The emitter's velocity in the particles' space.
    velocity: Vec3,
    /// The particles' space -> the trail's (world) space, when they differ.
    to_trail: Option<Transform>,
}

impl Sim {
    pub fn new(defs: &[Emitter], seed: u32, scale: f32, radius: f32) -> Self {
        let mut rng = Rng(seed | 1);
        let runs = defs
            .iter()
            .map(|e| Run {
                prev: -1e-4,
                delay: e.delay.eval(0.0, rng.f()),
                ..default()
            })
            .collect();
        Self {
            age: 0.0,
            stopped: false,
            scale,
            radius,
            rng,
            runs,
            last: None,
            next_id: 0,
            frames: 0,
        }
    }

    /// From the start, with nothing alive (a GameObject switched on again: `playOnAwake`).
    pub fn restart(&mut self) {
        for r in &mut self.runs {
            *r = Run {
                prev: -1e-4,
                delay: r.delay,
                view: r.view.take(),
                ..default()
            };
        }
        (self.age, self.stopped, self.last) = (0.0, false, None);
    }

    /// Advances `dt` seconds with the effect placed at `place` (`laser`: the beam, in the effect's frame). False
    /// once nothing is left to emit or draw.
    /// `env`: the visual switch and the world's colliders.
    pub fn step_in(
        &mut self,
        defs: &[Emitter],
        place: &Transform,
        laser: Option<(f32, Vec3)>,
        dt: f32,
        env: Env,
    ) -> bool {
        self.age += dt;
        self.frames = self.frames.wrapping_add(1);
        let moved = self.last.map_or(Vec3::ZERO, |l| place.translation - l);
        self.last = Some(place.translation);
        let emitter_vel = if dt > 0.0 { moved / dt } else { Vec3::ZERO };
        let inv = place.rotation.inverse();
        let mut alive = false;
        // Sub-emitters to start: (system, where in the world, the parent's id if it follows it, colour, size).
        let mut starts: Vec<(usize, Vec3, Option<u32>, Vec4, f32)> = Vec::new();
        let mut gone: Vec<u32> = Vec::new();
        for (i, e) in defs.iter().enumerate() {
            let fr = frame(e, self.radius, laser);
            let run = &mut self.runs[i];
            let now = self.age - run.delay;
            let sys_t = system_time(e, now);
            let to_world = |p: Vec3| place.transform_point(p);
            let ctx = Ctx {
                env,
                frame: self.frames,
                planes: e.collision.as_ref().map_or(Vec::new(), |c| {
                    c.planes
                        .iter()
                        .map(|p| {
                            let (at, n) = (Vec3::from(p.pos) * self.scale, Vec3::from(p.normal));
                            if e.world {
                                (to_world(at), (place.rotation * n).normalize_or(Vec3::Y))
                            } else {
                                (at, n.normalize_or(Vec3::Y))
                            }
                        })
                        .collect()
                }),
                to_world: (!e.world).then_some(*place),
                dt,
                sys_t,
                time: self.age,
                gravity: if e.world {
                    Vec3::NEG_Y * 9.81
                } else {
                    inv * Vec3::NEG_Y * 9.81
                },
                local: if e.world {
                    place.rotation * fr.rot
                } else {
                    fr.rot
                },
                world: if e.world { Quat::IDENTITY } else { inv },
                centre: if e.world {
                    to_world(fr.pos * self.scale)
                } else {
                    fr.pos * self.scale
                },
                velocity: if e.world {
                    emitter_vel
                } else {
                    inv * emitter_vel
                },
                to_trail: e
                    .trail
                    .as_ref()
                    .filter(|t| t.world && !e.world)
                    .map(|_| *place),
            };
            // Births: the emitter's own (not a sub-emitter's) while it plays.
            let mut n = 0;
            if !self.stopped && !e.sub {
                n = births(e, run.prev, now, &mut run.acc, dt, &mut self.rng);
                if now >= 0.0 && (e.looping || now <= e.duration) {
                    let d = moved.length() * e.rate_distance.eval(sys_t, self.rng.f()).max(0.0);
                    run.acc += d;
                    n += run.acc.floor() as u32;
                    run.acc = run.acc.fract();
                }
            }
            run.prev = now;
            let room = |run: &Run| e.max.saturating_sub(run.particles.len() as u32);
            for _ in 0..n.min(room(run)) {
                let p = spawn(
                    e,
                    &fr,
                    place,
                    sys_t,
                    self.scale,
                    &mut self.rng,
                    self.next_id,
                    None,
                    &ctx,
                );
                self.next_id += 1;
                note(e, &p, place, true, &mut starts);
                run.particles.push(p);
            }
            // A sub-emitter's instances emit as the sub-emitter would on its own, from where they are.
            if e.sub {
                let mut made = Vec::new();
                for inst in &mut run.insts {
                    inst.age += dt;
                    let k = births(e, inst.prev, inst.age, &mut inst.acc, dt, &mut self.rng);
                    inst.prev = inst.age;
                    for _ in 0..k {
                        made.push((inst.at, inst.color, inst.size, system_time(e, inst.age)));
                    }
                }
                run.insts
                    .retain(|s| s.follow.is_some() || e.looping || s.age <= e.duration);
                for (at, color, size, st) in made {
                    if room(run) == 0 {
                        break;
                    }
                    let mut p = spawn(
                        e,
                        &fr,
                        place,
                        st,
                        self.scale,
                        &mut self.rng,
                        self.next_id,
                        Some(at),
                        &ctx,
                    );
                    p.color *= color;
                    p.size *= size;
                    self.next_id += 1;
                    run.particles.push(p);
                }
            }
            let mut dead = Vec::new();
            run.particles.retain_mut(|p| {
                let on = step(p, e, &ctx);
                if !on {
                    dead.push(p.clone());
                }
                on
            });
            for p in dead {
                note(e, &p, place, false, &mut starts);
                gone.push(p.id);
                if let (Some(t), Some(points)) = (&e.trail, &p.trail) {
                    if !t.die_with_particles && points.len() > 1 {
                        run.orphans.push(Orphan {
                            points: points.clone(),
                            life: trail_life(t, &p),
                            color: trail_color(t, &p, e),
                            width: trail_width_base(t, &p, e),
                            seed: p.seed,
                        });
                    }
                }
            }
            run.orphans.retain_mut(|o| {
                let keep = o
                    .points
                    .iter()
                    .take_while(|q| self.age - q.1 > o.life)
                    .count();
                o.points.drain(..keep);
                o.points.len() > 1
            });
            let emitting = !self.stopped && !e.sub && (e.looping || now <= e.duration);
            alive |= emitting
                || !run.particles.is_empty()
                || !run.orphans.is_empty()
                || !run.insts.is_empty();
        }
        // Parents' births and deaths start their sub-emitters; birth sub-emitters follow their parent until it dies.
        for (i, e) in defs.iter().enumerate() {
            if !e.sub {
                continue;
            }
            let run = &mut self.runs[i];
            run.insts
                .retain(|s| s.follow.is_none_or(|id| !gone.contains(&id)));
            let to_sim = |w: Vec3| {
                if e.world {
                    w
                } else {
                    place.compute_affine().inverse().transform_point3(w)
                }
            };
            for &(_, at, follow, color, size) in starts.iter().filter(|s| s.0 == i) {
                run.insts.push(Inst {
                    at: to_sim(at),
                    follow,
                    age: 0.0,
                    prev: -1e-4,
                    acc: 0.0,
                    color,
                    size,
                });
            }
        }
        // Followed parents moved: their birth sub-emitters go with them.
        let positions: Vec<(u32, Vec3)> = defs
            .iter()
            .zip(&self.runs)
            .flat_map(|(e, r)| {
                r.particles.iter().map(move |p| {
                    (
                        p.id,
                        if e.world {
                            p.pos
                        } else {
                            place.transform_point(p.pos)
                        },
                    )
                })
            })
            .collect();
        for (e, run) in defs.iter().zip(&mut self.runs) {
            for inst in run.insts.iter_mut() {
                if let Some(w) = inst
                    .follow
                    .and_then(|id| positions.iter().find(|q| q.0 == id))
                {
                    inst.at = if e.world {
                        w.1
                    } else {
                        place.compute_affine().inverse().transform_point3(w.1)
                    };
                }
            }
            alive |= !run.insts.is_empty();
        }
        alive
    }
}

/// A parent particle born or dead: the sub-emitters of that kind start (with their probability) where it is.
fn note(
    e: &Emitter,
    p: &Particle,
    place: &Transform,
    born: bool,
    starts: &mut Vec<(usize, Vec3, Option<u32>, Vec4, f32)>,
) {
    let kind = if born { 0 } else { 2 };
    for s in e.subs.iter().filter(|s| s.kind == kind) {
        if rnd(p.seed, SUB + s.system as u32) >= s.probability {
            continue;
        }
        let at = if e.world {
            p.pos
        } else {
            place.transform_point(p.pos)
        };
        // `SubEmitterProperties`: 1 inherits the colour, 2 the size.
        let color = if s.properties & 1 != 0 {
            p.color
        } else {
            Vec4::ONE
        };
        let size = if s.properties & 2 != 0 {
            p.size.x.max(1e-4)
        } else {
            1.0
        };
        starts.push((s.system, at, born.then_some(p.id), color, size));
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    e: &Emitter,
    fr: &Frame,
    place: &Transform,
    sys_t: f32,
    scale: f32,
    rng: &mut Rng,
    id: u32,
    at: Option<Vec3>,
    ctx: &Ctx,
) -> Particle {
    let seed = hash(rng.0 ^ id.wrapping_mul(0x2545_f491));
    rng.f();
    let r = |salt| rnd(seed, salt);
    let (p, d) = e
        .shape
        .as_ref()
        .map_or((Vec3::ZERO, Vec3::Z), |s| sample(s, fr.radius, rng));
    let local = Transform {
        translation: fr.pos * scale,
        rotation: fr.rot,
        scale: fr.scale * scale,
    };
    let mut pos = local.transform_point(mirror(p));
    let mut vel = local.rotation * mirror(d) * e.speed.eval(sys_t, r(SPEED)) * scale;
    match at {
        // A sub-emitter's particle: from its instance's point (in its own space), the emitter's axes kept.
        Some(o) => {
            let rot = if e.world {
                place.rotation
            } else {
                Quat::IDENTITY
            };
            pos = o + rot * (pos - local.translation);
            vel = rot * vel;
        }
        None if e.world => {
            pos = place.transform_point(pos);
            vel = place.rotation * vel;
        }
        None => {}
    }
    if let Some(i) = e.inherit.as_ref().filter(|i| !i.current) {
        vel += ctx.velocity * i.curve.eval(sys_t, r(INHERIT));
    }
    let axis = |c: &[Curve], k: usize, salt| c.get(k).map_or(0.0, |c| c.eval(sys_t, r(salt)));
    let size = match (fr.size, e.size.len()) {
        (Some(s), _) => Vec3::splat(s),
        (None, 3) => Vec3::new(
            axis(&e.size, 0, SIZE),
            axis(&e.size, 1, SIZE),
            axis(&e.size, 2, SIZE),
        ),
        _ => Vec3::splat(axis(&e.size, 0, SIZE)),
    } * scale;
    let flip = if r(FLIP) < e.flip_rotation { -1.0 } else { 1.0 };
    let rot = if e.rotation.len() == 3 {
        Vec3::new(
            axis(&e.rotation, 0, ROTATION),
            axis(&e.rotation, 1, ROTATION),
            axis(&e.rotation, 2, ROTATION),
        )
    } else {
        Vec3::new(0.0, 0.0, axis(&e.rotation, 0, ROTATION))
    } * flip;
    let trail = e
        .trail
        .as_ref()
        .filter(|t| r(TRAIL) < t.ratio)
        .map(|_| Vec::new());
    Particle {
        pos,
        vel,
        age: 0.0,
        life: e.lifetime.eval(sys_t, r(LIFE)).max(1e-3),
        size,
        rot,
        flip,
        color: e.color.eval(sys_t, r(COLOR)),
        seed,
        id,
        size_mul: 1.0,
        trail,
    }
}

/// Three curves (x, y, z) at `t`, or one as z (`axis_z`) or for all three.
fn eval3(c: &[Curve], t: f32, r: f32, one_is_z: bool) -> Vec3 {
    match c {
        [x, y, z] => Vec3::new(x.eval(t, r), y.eval(t, r), z.eval(t, r)),
        [v] if one_is_z => Vec3::new(0.0, 0.0, v.eval(t, r)),
        [v] => Vec3::splat(v.eval(t, r)),
        _ => Vec3::ZERO,
    }
}

/// Advances a particle `dt`: rotation over lifetime, gravity (the system's `gravityModifier` x 9.81 down), the
/// speed limit and drag, the velocity over lifetime (linear, orbital, radial, speed modifier), inherited velocity
/// and noise; its trail grows. Returns false when it died.
fn step(p: &mut Particle, e: &Emitter, c: &Ctx) -> bool {
    let dt = c.dt;
    p.age += dt;
    if p.age >= p.life {
        return false;
    }
    let t = p.age / p.life;
    let r = |salt| rnd(p.seed, salt);
    if let Some(s) = &e.spin {
        p.rot += eval3(s, t, r(SPIN), true) * dt * p.flip;
    }
    let on = c.env.modules;
    if let Some(s) = e.spin_speed.as_ref().filter(|_| on) {
        // Rotation by speed: the curve is read where the speed lies in the range (Unity's manual, "Rotation by
        // Speed module": "Speed Range: the low and high ends of the speed range to which the curve is mapped").
        let k =
            ((p.vel.length() - s.range[0]) / (s.range[1] - s.range[0]).max(1e-6)).clamp(0.0, 1.0);
        p.rot += eval3(&s.axes, k, r(SPIN_SPEED), true) * dt * p.flip;
    }
    p.vel += c.gravity * e.gravity.eval(c.sys_t, r(GRAVITY)) * dt;
    if let Some(f) = e.force.as_ref().filter(|_| on) {
        // Force over lifetime: an acceleration (manual, "Force over Lifetime module"); `Randomize` picks a new
        // value between the two constants or curves each frame, else the particle keeps its own.
        let pick = |axis: u32| {
            if f.randomize {
                rnd(
                    p.seed ^ c.frame.wrapping_mul(0x9e37_79b9),
                    FORCE + axis * 64,
                )
            } else {
                r(FORCE)
            }
        };
        let a = match f.axes.as_slice() {
            [x, y, z] => Vec3::new(x.eval(t, pick(0)), y.eval(t, pick(1)), z.eval(t, pick(2))),
            _ => Vec3::ZERO,
        };
        p.vel += if f.world {
            c.world * mirror(a)
        } else {
            c.local * mirror(a)
        } * dt;
    }
    if let Some(l) = &e.limit {
        // Over the limit, the speed is pulled `dampen` of the way down each 1/30 s (framerate independent,
        // inferred); drag slows it by `drag` per second (x size, x speed when asked).
        let k = 1.0 - (1.0 - l.dampen.clamp(0.0, 1.0)).powf(dt * 30.0);
        let to_axes = if l.world { c.world } else { c.local };
        if l.separate {
            let lim = eval3(&l.axes, t, r(LIMIT), false).abs();
            let v = to_axes.inverse() * p.vel;
            let clamp = |v: f32, m: f32| {
                if v.abs() > m {
                    v - (v - m * v.signum()) * k
                } else {
                    v
                }
            };
            p.vel = to_axes * Vec3::new(clamp(v.x, lim.x), clamp(v.y, lim.y), clamp(v.z, lim.z));
        } else {
            let lim = l.magnitude.eval(t, r(LIMIT)).max(0.0);
            let speed = p.vel.length();
            if speed > lim {
                p.vel *= (speed - (speed - lim) * k) / speed;
            }
        }
        let mut drag = l.drag.eval(t, r(DRAG));
        if drag > 0.0 {
            if l.drag_size {
                drag *= p.size.x * p.size.x;
            }
            if l.drag_velocity {
                drag *= p.vel.length();
            }
            p.vel *= (1.0 - drag * dt).max(0.0);
        }
    }
    let mut anim = Vec3::ZERO;
    let mut speed = 1.0;
    if let Some(v) = &e.velocity {
        let lin = eval3(&v.linear, t, r(VELOCITY), false);
        anim += if v.world {
            c.world * lin
        } else {
            c.local * mirror(lin)
        };
        let offset = c.local * mirror(eval3(&v.offset, t, r(ORBITAL), false));
        let centre = c.centre + offset;
        let w = eval3(&v.orbital, t, r(ORBITAL), false);
        if w != Vec3::ZERO {
            let w = if v.world {
                c.world * w
            } else {
                c.local * mirror_axis(w)
            };
            p.pos = centre + Quat::from_scaled_axis(w * dt) * (p.pos - centre);
        }
        let radial = v.radial.eval(t, r(RADIAL));
        if radial != 0.0 {
            anim += (p.pos - centre).normalize_or_zero() * radial;
        }
        speed = v.speed.eval(t, r(SPEED_MOD));
    }
    if let Some(i) = e.inherit.as_ref().filter(|i| i.current) {
        anim += c.velocity * i.curve.eval(t, r(INHERIT));
    }
    p.size_mul = 1.0;
    if let Some(n) = &e.noise {
        if on {
            let v = curl_noise(n, p.pos, p.seed, t, c.time);
            anim += v * n.position.eval(t, r(NOISE));
            // The rotation and size amounts follow the noise's first axis (inferred: Unity does not say which).
            p.rot.z += v.x * n.rotation.eval(t, r(NOISE)) * dt;
            p.size_mul = (1.0 + v.x * n.size.eval(t, r(NOISE))).max(0.0);
        } else {
            anim += noise(n, p, t, c.time) * n.position.eval(t, r(NOISE));
        }
    }
    let before = p.pos;
    p.pos += (p.vel + anim) * speed * dt;
    if let Some(col) = e.collision.as_ref().filter(|_| on) {
        if !collide(p, col, c, before, t) {
            return false;
        }
    }
    if let (Some(tr), Some(points)) = (&e.trail, p.trail.as_mut()) {
        let at = c.to_trail.map_or(p.pos, |w| w.transform_point(p.pos));
        if points
            .last()
            .is_none_or(|q| q.0.distance(at) >= tr.min_vertex_distance)
        {
            points.push((at, c.time));
        }
        let life = tr.lifetime.eval(t, rnd(p.seed, TRAIL_LIFE)) * p.life;
        let old = points.iter().take_while(|q| c.time - q.1 > life).count();
        points.drain(..old);
    }
    true
}

/// A smooth 3D value noise, -1..1 per axis (three decorrelated lattices).
fn value_noise(p: Vec3, salt: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let at = |x: f32, y: f32, z: f32| {
        let h = hash(
            ((i.x + x) as i32 as u32).wrapping_mul(73_856_093)
                ^ ((i.y + y) as i32 as u32).wrapping_mul(19_349_663)
                ^ ((i.z + z) as i32 as u32).wrapping_mul(83_492_791)
                ^ salt,
        );
        (h >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };
    let x00 = lerp(at(0., 0., 0.), at(1., 0., 0.), s.x);
    let x10 = lerp(at(0., 1., 0.), at(1., 1., 0.), s.x);
    let x01 = lerp(at(0., 0., 1.), at(1., 0., 1.), s.x);
    let x11 = lerp(at(0., 1., 1.), at(1., 1., 1.), s.x);
    lerp(lerp(x00, x10, s.y), lerp(x01, x11, s.y), s.z)
}

/// `NoiseModule`, approximated: Unity's curl noise is replaced by a smooth value noise of the particle's position
/// x `frequency`, scrolled by `scrollSpeed`, summed over the octaves, x the strength curve (inferred: the same
/// kind of wander, not the same paths).
fn noise(n: &Noise, p: &Particle, t: f32, time: f32) -> Vec3 {
    let strength = eval3(&n.strength, t, rnd(p.seed, NOISE), false);
    let scroll = n.scroll.eval(t, rnd(p.seed, NOISE)) * time;
    let mut out = Vec3::ZERO;
    let (mut freq, mut amp) = (n.frequency.max(1e-3), 1.0);
    for _ in 0..n.octaves.clamp(1, 4) {
        let q = p.pos * freq + Vec3::splat(scroll + (p.seed % 97) as f32);
        out += Vec3::new(value_noise(q, 1), value_noise(q, 2), value_noise(q, 3)) * amp;
        freq *= n.octave_scale.max(1.0);
        amp *= n.octave_multiplier;
    }
    out * strength
}

/// `NoiseModule` as curl noise (Unity's manual, "Noise module": "the noise algorithm is based on curl noise"):
/// the curl of a potential of three decorrelated smooth noises, so the flow has no sources or sinks. Per octave
/// the frequency grows by `octaveScale` and the strength shrinks by `octaveMultiplier`; `scrollSpeed` moves the
/// field over time; `damping` ties the strength to the frequency ("strength is proportional to frequency", so a
/// field scaled up moves particles as far in its own size); `quality` samples the field in 3D, 2D or 1D; `remap`
/// passes each value through its curve. **(inferred)**: Unity's own noise function and its normalisation are
/// not published, so the paths differ; the field's kind, scale, speed and strength follow the module's numbers.
fn curl_noise(n: &Noise, pos: Vec3, seed: u32, t: f32, time: f32) -> Vec3 {
    let strength = eval3(&n.strength, t, rnd(seed, NOISE), false);
    let scroll = n.scroll.eval(t, rnd(seed, NOISE)) * time;
    let mut out = Vec3::ZERO;
    let base = n.frequency.max(1e-3);
    let (mut freq, mut amp) = (base, 1.0);
    for _ in 0..n.octaves.clamp(1, 4) {
        let mut q = pos * freq + Vec3::splat(scroll);
        match n.quality {
            0 => q = Vec3::new(q.x, 0.0, 0.0),
            1 => q.z = 0.0,
            _ => {}
        }
        out += curl(q) * amp;
        freq *= n.octave_scale.max(1.0);
        amp *= n.octave_multiplier;
    }
    if let Some(r) = &n.remap {
        let through = |c: &Curve, v: f32| c.eval(v.clamp(-1.0, 1.0) * 0.5 + 0.5, 0.0);
        out = match r.as_slice() {
            [x, y, z] => Vec3::new(through(x, out.x), through(y, out.y), through(z, out.z)),
            [c] => Vec3::new(through(c, out.x), through(c, out.y), through(c, out.z)),
            _ => out,
        };
    }
    out * strength * if n.damping { 1.0 / base } else { 1.0 }
}

/// The curl of the potential (`value_noise` with salts 1, 2, 3) at `q`, by central differences:
/// (dPz/dy - dPy/dz, dPx/dz - dPz/dx, dPy/dx - dPx/dy), halved so that its components stay about -1..1.
fn curl(q: Vec3) -> Vec3 {
    const E: f32 = 0.01;
    let d = |salt: u32, axis: Vec3| {
        (value_noise(q + axis * E, salt) - value_noise(q - axis * E, salt)) / (2.0 * E)
    };
    Vec3::new(
        d(3, Vec3::Y) - d(2, Vec3::Z),
        d(1, Vec3::Z) - d(3, Vec3::X),
        d(2, Vec3::X) - d(1, Vec3::Y),
    ) * 0.5
}

/// `CollisionModule` (manual, "Collision module"): the particle, a sphere of half its size x `radiusScale`,
/// against the planes or the world's colliders. On a hit it is put back on the surface, the part of its velocity
/// into the surface bounces back x `bounce`, the whole velocity loses `dampen` of itself, the particle loses
/// `lifetimeLoss` of its total lifetime, and it dies when its speed is then under `minKillSpeed` or over
/// `maxKillSpeed`. **(inferred)**: the order of bounce and dampen, which the manual does not give. False: dead.
fn collide(p: &mut Particle, col: &Collision, c: &Ctx, before: Vec3, t: f32) -> bool {
    let radius = p.size.x.abs() * 0.5 * col.radius_scale;
    // The surface hit this step: where the particle's centre stops and the surface's normal.
    let mut hit: Option<(Vec3, Vec3)> = None;
    for &(at, n) in &c.planes {
        let d = (p.pos - at).dot(n) - radius;
        if d < 0.0 && p.vel.dot(n) < 0.0 {
            hit = Some((p.pos - n * d, n));
            break;
        }
    }
    if let (true, None, Some(ray)) = (col.world, hit, c.env.collide) {
        let step = p.pos - before;
        if let Some(dir) = step.try_normalize() {
            let w = |v: Vec3| c.to_world.map_or(v, |m| m.transform_point(v));
            if let Some((k, n)) = ray(w(before), w(p.pos + dir * radius)) {
                let n = c.to_world.map_or(n, |m| m.rotation.inverse() * n);
                let reach = step.length() + radius;
                hit = Some((before + dir * (reach * k - radius).max(0.0), n));
            }
        }
    }
    let Some((at, n)) = hit else { return true };
    let r = |salt| rnd(p.seed, salt);
    p.pos = at;
    let into = n * p.vel.dot(n);
    p.vel = (p.vel - into - into * col.bounce.eval(t, r(COLLISION)))
        * (1.0 - col.dampen.eval(t, r(COLLISION)).clamp(0.0, 1.0));
    p.age += col.lifetime_loss.eval(t, r(COLLISION)).max(0.0) * p.life;
    let speed = p.vel.length();
    p.age < p.life && speed >= col.min_kill && speed <= col.max_kill
}

/// A light of the `LightsModule`: where (the particles' space), its colour (linear), intensity and range in
/// Unity's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightAt {
    pub pos: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub range: f32,
}

/// `LightsModule` (manual, "Lights module"): which particles carry a light now and what it is. `ratio` of the
/// particles (picked at random, or evenly: every 1/ratio-th), the first `maxLights` of them; the light's colour x
/// the particle's ("Use Particle Color"), its range x the particle's size ("Size Affects Range") x the range
/// curve, its intensity x the particle's alpha ("Alpha Affects Intensity") x the intensity curve, both curves
/// over the particle's life.
pub fn lights(e: &Emitter, particles: &[Particle], scale: Vec3) -> Vec<LightAt> {
    let Some(l) = &e.lights else {
        return Vec::new();
    };
    let has = |p: &Particle| {
        if l.random {
            rnd(p.seed, LIGHT) < l.ratio
        } else {
            let every = (1.0 / l.ratio.max(1e-6)).round().max(1.0) as u32;
            p.id.is_multiple_of(every)
        }
    };
    particles
        .iter()
        .filter(|p| has(p))
        .take(l.max as usize)
        .map(|p| {
            let t = p.age / p.life;
            let c = particle_color(e, p, t);
            let size = e
                .size_life
                .as_ref()
                .map_or(1.0, |s| eval3(s, t, rnd(p.seed, SIZE_LIFE), false).x)
                * p.size.x
                * p.size_mul
                * scale.x.abs();
            let lc = linear(c);
            let tint = if l.use_color {
                Vec3::new(lc[0], lc[1], lc[2])
            } else {
                Vec3::ONE
            };
            let base = linear(Vec4::new(
                l.light_color[0],
                l.light_color[1],
                l.light_color[2],
                1.0,
            ));
            LightAt {
                pos: p.pos,
                color: Vec3::new(base[0], base[1], base[2]) * tint,
                intensity: l.light_intensity
                    * l.intensity_curve.eval(t, rnd(p.seed, LIGHT_CURVE))
                    * if l.alpha_intensity { c.w } else { 1.0 },
                range: l.light_range
                    * l.range_curve.eval(t, rnd(p.seed, LIGHT_CURVE))
                    * if l.size_range { size } else { 1.0 },
            }
        })
        .collect()
}

fn trail_life(t: &Trail, p: &Particle) -> f32 {
    t.lifetime.eval(p.age / p.life, rnd(p.seed, TRAIL_LIFE)) * p.life
}

/// `sizeAffectsWidth`: the trail is as wide as the particle is now (start size x size over lifetime).
fn trail_width_base(t: &Trail, p: &Particle, e: &Emitter) -> f32 {
    if !t.size_affects_width {
        return 1.0;
    }
    let life = e.size_life.as_ref().map_or(1.0, |s| {
        eval3(s, p.age / p.life, rnd(p.seed, SIZE_LIFE), false).x
    });
    p.size.x * life
}

/// The particle's colour as the trail takes it (`inheritParticleColor`) x the trail's colour over lifetime.
fn trail_color(t: &Trail, p: &Particle, e: &Emitter) -> Vec4 {
    let age = p.age / p.life;
    let base = if t.inherit_color {
        particle_color(e, p, age)
    } else {
        Vec4::ONE
    };
    base * t.life_color.eval(age, rnd(p.seed, TRAIL_COLOR))
}

fn particle_color(e: &Emitter, p: &Particle, t: f32) -> Vec4 {
    let mut c = p.color;
    if let Some(g) = &e.color_life {
        c *= g.eval(t, rnd(p.seed, COLOR_LIFE));
    }
    c
}

// ----------------------------------------------------------------------------------------------- drawing

/// A mesh particle's source mesh.
pub struct MeshData {
    pub pos: Vec<Vec3>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
}

/// An empty mesh with the attributes the particle meshes have.
pub fn empty() -> Mesh {
    finish(Vec::new(), Vec::new(), Vec::new(), Vec::new())
}

pub(crate) fn finish(
    mut pos: Vec<[f32; 3]>,
    mut uv: Vec<[f32; 2]>,
    mut col: Vec<[f32; 4]>,
    mut idx: Vec<u32>,
) -> Mesh {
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

/// The project is in gamma colour space (`ProjectSettings.asset` `m_ActiveColorSpace: 0`): its colours are sRGB
/// values; Bevy's vertex colours are linear.
fn linear(c: Vec4) -> [f32; 4] {
    let l = Color::srgba(c.x, c.y, c.z, c.w).to_linear();
    [l.red, l.green, l.blue, l.alpha]
}

/// The emitter's particles as camera-facing quads (or stretched, flat, upright, or mesh copies), in the effect's
/// frame (`inv` world -> effect), coloured by start colour x colour over lifetime, sized by start size x size over
/// lifetime, framed by the texture sheet.
pub fn particle_mesh(
    e: &Emitter,
    fr: &Frame,
    particles: &[Particle],
    place: &Transform,
    inv: &bevy::math::Affine3A,
    eye: Vec3,
    src: Option<&MeshData>,
) -> Mesh {
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    if e.render == 5 {
        return finish(pos, uv, col, idx);
    }
    let (tiles, row) = e.sheet.as_ref().map_or(([1.0, 1.0], false), |s| {
        ([s.tiles[0].max(1.0), s.tiles[1].max(1.0)], s.row)
    });
    for p in particles {
        let t = p.age / p.life;
        let c = particle_color(e, p, t);
        let life = e
            .size_life
            .as_ref()
            .map_or(Vec3::ONE, |s| eval3(s, t, rnd(p.seed, SIZE_LIFE), false));
        let size3 = p.size * life * fr.scale.abs() * p.size_mul;
        let size = size3.x;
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
        // The texture sheet: the frame over the cycle plus the start frame, of the whole sheet or one row.
        let (uv0, duv) = match &e.sheet {
            Some(s) => {
                let frames = if row { tiles[0] } else { tiles[0] * tiles[1] };
                let cyc = (t * s.cycles.max(0.0)).fract();
                let f = (s.frame.eval(cyc, rnd(p.seed, FRAME))
                    + s.start.eval(0.0, rnd(p.seed, START_FRAME)))
                    * frames;
                let f = (f.floor().max(0.0) % frames.max(1.0)) as u32 as f32;
                let (fx, fy) = if row {
                    let r = if s.row_mode == 1 {
                        (rnd(p.seed, ROW) * tiles[1]).floor()
                    } else {
                        (s.row_index as f32).min(tiles[1] - 1.0)
                    };
                    (f, r)
                } else {
                    (f % tiles[0], (f / tiles[0]).floor())
                };
                (
                    [fx / tiles[0], fy / tiles[1]],
                    [1.0 / tiles[0], 1.0 / tiles[1]],
                )
            }
            None => ([0.0, 0.0], [1.0, 1.0]),
        };
        let base = pos.len() as u32;
        let colour = linear(c);
        if let (4, Some(m)) = (e.render, src) {
            // A copy of the mesh, sized per axis, turned by the particle's rotation about the emitter's axes (render
            // alignment local), Unity mesh space mirrored (AssetRipper's X mirror -> Bevy).
            let s3 = p.size * life * fr.scale;
            let r3 = Quat::from_euler(EulerRot::YXZ, -p.rot.y, -p.rot.x, -p.rot.z);
            let rot = fr.rot * r3;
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
        let (w, h) = (size, if e.size.len() == 3 { size3.y } else { size });
        let (right, up) = match e.render {
            1 => {
                let axis = vel.normalize_or(Vec3::Y);
                let len = h * e.length_scale + vel.length() * e.velocity_scale;
                let side = axis.cross(to_eye).normalize_or(Vec3::X) * w * 0.5;
                (side, axis * len * 0.5)
            }
            2 => {
                let (s, c) = (p.rot.z.sin(), p.rot.z.cos());
                (
                    Vec3::new(c, 0.0, -s) * w * 0.5,
                    Vec3::new(s, 0.0, c) * h * 0.5,
                )
            }
            _ => {
                let up_axis = if e.render == 3 {
                    Vec3::Y
                } else {
                    Vec3::Y.reject_from(to_eye).normalize_or(Vec3::Z)
                };
                let right = up_axis.cross(to_eye).normalize_or(Vec3::X);
                let up = if e.render == 3 {
                    Vec3::Y
                } else {
                    to_eye.cross(right).normalize_or(Vec3::Y)
                };
                let (s, c) = (p.rot.z.sin(), p.rot.z.cos());
                (
                    (right * c + up * s) * w * 0.5,
                    (up * c - right * s) * h * 0.5,
                )
            }
        };
        let centre = if e.render == 1 { at - up } else { at };
        for (k, (a, b)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            pos.push((centre + right * a + up * b).to_array());
            let corner = if e.render == 1 {
                // A stretched particle's texture runs along it, U 0 at the particle and 1 at the end of its tail
                // (every such texture of the build that is not square is drawn that way: `spike`, `lightray2`,
                // `lightning2`); which side V 0 is on: not mirrored (inferred).
                [[1.0, 1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0]][k]
            } else {
                [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]][k]
            };
            uv.push([uv0[0] + corner[0] * duv[0], uv0[1] + corner[1] * duv[1]]);
            col.push(colour);
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    finish(pos, uv, col, idx)
}

/// One camera-facing ribbon through `points` (effect frame, oldest first) with a width and colour per point and
/// `u` along it.
pub(crate) fn ribbon(
    points: &[(Vec3, f32, Vec4, f32)],
    eye: Vec3,
    pos: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
    col: &mut Vec<[f32; 4]>,
    idx: &mut Vec<u32>,
) {
    if points.len() < 2 {
        return;
    }
    let base = pos.len() as u32;
    for (i, &(p, w, c, u)) in points.iter().enumerate() {
        let prev = points[i.saturating_sub(1)].0;
        let next = points[(i + 1).min(points.len() - 1)].0;
        let along = (next - prev).normalize_or(Vec3::X);
        let side = along
            .cross((eye - p).normalize_or(Vec3::Y))
            .normalize_or(Vec3::Y)
            * w
            * 0.5;
        pos.push((p - side).to_array());
        pos.push((p + side).to_array());
        uv.push([u, 0.0]);
        uv.push([u, 1.0]);
        let l = linear(c);
        col.push(l);
        col.push(l);
    }
    for i in 0..points.len() as u32 - 1 {
        let a = base + i * 2;
        idx.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
    }
}

/// The emitter's trails (`TrailModule`): from each particle's oldest point to where it is now, `u` 0 at the
/// particle and 1 at the end of its length: width = `widthOverTrail`(u) x the particle's size, colour = the particle's (when
/// inherited) x colour over lifetime x `colorOverTrail`(u). Dead particles' trails fade out as they expire.
#[allow(clippy::too_many_arguments)]
pub fn trail_mesh(
    e: &Emitter,
    run: &Run,
    inv: &bevy::math::Affine3A,
    eye: Vec3,
    time: f32,
) -> Mesh {
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let Some(t) = &e.trail else {
        return finish(pos, uv, col, idx);
    };
    // Points come in the trail's space: the world for world-space particles or trails, else the effect's frame.
    let to_effect = |q: Vec3| {
        if e.world || t.world {
            inv.transform_point3(q)
        } else {
            q
        }
    };
    let head = |p: &Particle| {
        if e.world {
            inv.transform_point3(p.pos)
        } else {
            p.pos
        }
    };
    let mut line = Vec::new();
    let mut draw = |points: &[(Vec3, f32)],
                    now: Option<Vec3>,
                    color: Vec4,
                    width: f32,
                    seed: u32,
                    line: &mut Vec<(Vec3, f32, Vec4, f32)>| {
        line.clear();
        let all = points
            .iter()
            .map(|q| (to_effect(q.0), q.1))
            .chain(now.map(|h| (h, time)));
        let pts: Vec<(Vec3, f32)> = all.collect();
        let n = pts.len();
        let total: f32 = pts.windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
        let mut run_len = 0.0;
        for (i, &(p, _)) in pts.iter().enumerate() {
            if i > 0 {
                run_len += pts[i - 1].0.distance(p);
            }
            // Along the trail's length: 0 at the particle (the newest point), 1 at its end (Unity's "over trail").
            let k = if total > 0.0 {
                1.0 - run_len / total
            } else {
                0.0
            };
            let w = t.width.eval(k, rnd(seed, TRAIL_WIDTH)) * width;
            let c = color * t.color_trail.eval(k, rnd(seed, TRAIL_COLOR));
            let u = match t.texture_mode {
                1 => total - run_len,
                2 => 1.0 - i as f32 / (n - 1).max(1) as f32,
                3 => (n - 1 - i) as f32,
                _ => 1.0 - run_len / total.max(1e-4),
            };
            line.push((p, w, c, u));
        }
        ribbon(line, eye, &mut pos, &mut uv, &mut col, &mut idx);
    };
    for p in &run.particles {
        let Some(points) = &p.trail else { continue };
        draw(
            points,
            Some(head(p)),
            trail_color(t, p, e),
            trail_width_base(t, p, e),
            p.seed,
            &mut line,
        );
    }
    for o in &run.orphans {
        draw(&o.points, None, o.color, o.width, o.seed, &mut line);
    }
    finish(pos, uv, col, idx)
}

/// A `LineRenderer` effect from `from` (its root) to `to` at `age` seconds of its clip, as a camera-facing ribbon
/// in world space: the clip's `scale` grows the line from its root, its `material._Color` replaces the material's
/// colour (returned, sRGB) and its `widthMultiplier` the width.
pub fn line_mesh(def: &LineDef, from: Vec3, to: Vec3, age: f32, eye: Vec3) -> (Mesh, Vec4) {
    let clip = |k: &str, default: f32| {
        def.clip
            .get(k)
            .filter(|c| !c.is_empty())
            .map_or(default, |c| hermite(c, age.min(def.clip_length)))
    };
    let scale = clip("scale", 1.0);
    let width = clip("m_Parameters.widthMultiplier", def.width);
    let tint = Vec4::new(
        clip("material._Color.r", def.material.tint[0]),
        clip("material._Color.g", def.material.tint[1]),
        clip("material._Color.b", def.material.tint[2]),
        clip("material._Color.a", def.material.tint[3]),
    );
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let end = from + (to - from) * scale;
    let len = end.distance(from);
    if width > 0.0 && len > 1e-4 {
        let points: Vec<(Vec3, f32, Vec4, f32)> = [0.0f32, 1.0]
            .into_iter()
            .map(|k| {
                let w = if def.width_curve.is_empty() {
                    1.0
                } else {
                    hermite(&def.width_curve, k)
                };
                let u = if def.texture_mode == 1 {
                    k * len * def.texture_scale[0].max(1e-4)
                } else {
                    k
                };
                (from.lerp(end, k), w * width, def.color.eval(k), u)
            })
            .collect();
        ribbon(&points, eye, &mut pos, &mut uv, &mut col, &mut idx);
    }
    (finish(pos, uv, col, idx), tint)
}

/// A `LineRenderer` through `points` (world): its width (`widthMultiplier` x `widthCurve`) and colour
/// (`colorGradient`) run along its length, its texture is stretched over it or tiled per metre (`textureMode`);
/// `time` (s) picks the row of a sheet.
pub fn path_mesh(def: &LineDef, points: &[Vec3], eye: Vec3, time: f32) -> Mesh {
    let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    if def.width > 0.0 && total > 1e-4 {
        let mut run = 0.0;
        let strip: Vec<(Vec3, f32, Vec4, f32)> = points
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                if i > 0 {
                    run += points[i - 1].distance(p);
                }
                let k = run / total;
                let w = if def.width_curve.is_empty() {
                    1.0
                } else {
                    hermite(&def.width_curve, k)
                };
                let u = if def.texture_mode == 1 {
                    run * def.texture_scale[0].max(1e-4)
                } else {
                    k
                };
                (p, w * def.width, def.color.eval(k), u)
            })
            .collect();
        ribbon(&strip, eye, &mut pos, &mut uv, &mut col, &mut idx);
        uv.iter_mut().for_each(|x| *x = def.in_sheet(*x, time));
    }
    finish(pos, uv, col, idx)
}

// ---------------------------------------------------------------------------------------------- material

/// The numbers the particle shader reads: the material's colour (linear), its emission colour, and the blending
/// (x) as [`Mat::blend`].
#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
pub struct ParticleUniform {
    pub tint: Vec4,
    pub emission: Vec4,
    pub mode: Vec4,
}

/// The original's particle shaders (Particles/Standard Unlit, the legacy and mobile particle shaders, UI/Default,
/// UI/Additive, URP Particles/Unlit), unlit: texture x tint x vertex colour + emission, blended as theirs.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct ParticleMaterial {
    #[uniform(0)]
    pub uniform: ParticleUniform,
    #[texture(1)]
    #[sampler(2)]
    pub base: Option<Handle<Image>>,
    #[texture(3)]
    pub emission: Option<Handle<Image>>,
    pub blend: u8,
}

impl ParticleMaterial {
    /// `m` with its textures (none: Unity's white).
    pub fn of(m: &Mat, base: Option<Handle<Image>>, emission: Option<Handle<Image>>) -> Self {
        let tint = linear(Vec4::from(m.tint));
        let glow = if emission.is_some() {
            linear(Vec4::from(m.emission_color))
        } else {
            [0.0; 4]
        };
        Self {
            uniform: ParticleUniform {
                tint: Vec4::from(tint),
                emission: Vec4::from(glow),
                mode: Vec4::new(f32::from(m.blend), 0.0, 0.0, 0.0),
            },
            base,
            emission,
            blend: m.blend,
        }
    }
}

impl Material for ParticleMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("particle.wesl")).with_source("embedded"),
        )
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // The particle shaders draw both sides (`Cull Off`).
        descriptor.primitive.cull_mode = None;
        Ok(())
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.blend {
            1 => AlphaMode::Add,
            2 => AlphaMode::Premultiplied,
            3 => AlphaMode::Multiply,
            4 => AlphaMode::Opaque,
            _ => AlphaMode::Blend,
        }
    }
}

pub struct ParticlePlugin;

impl Plugin for ParticlePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "particle.wesl");
        app.add_plugins(MaterialPlugin::<ParticleMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretched_particles_texture_runs_along_it() {
        use bevy::mesh::VertexAttributeValues;
        // Flying up at the origin, 1 wide and 4 long, seen from +z: the quad hangs 4 below the particle; the
        // texture's left edge (U 0) is at the particle, its right edge at the tail.
        let e = Emitter {
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            render: 1,
            length_scale: 4.0,
            size: vec![Curve::default()],
            ..default()
        };
        let p = Particle {
            life: 1.0,
            vel: Vec3::Y,
            size: Vec3::ONE,
            size_mul: 1.0,
            color: Vec4::ONE,
            ..default()
        };
        let at = Transform::IDENTITY;
        let inv = at.compute_affine().inverse();
        let m = particle_mesh(
            &e,
            &frame(&e, 0.0, None),
            &[p],
            &at,
            &inv,
            Vec3::Z * 1e6,
            None,
        );
        let (
            Some(VertexAttributeValues::Float32x3(pos)),
            Some(VertexAttributeValues::Float32x2(uv)),
        ) = (
            m.attribute(Mesh::ATTRIBUTE_POSITION),
            m.attribute(Mesh::ATTRIBUTE_UV_0),
        )
        else {
            panic!("no attributes")
        };
        assert_eq!(pos.len(), 4);
        for (p, uv) in pos.iter().zip(uv) {
            let (y, u) = if p[1] > -2.0 { (0.0, 0.0) } else { (-4.0, 1.0) };
            assert!((p[1] - y).abs() < 1e-4 && uv[0] == u, "{p:?} {uv:?}");
        }
    }

    #[test]
    fn curves_are_hermite_between_keys() {
        // `CombustAura` `Sparks` size over lifetime: keys (0, 0, in 0, out 2.4), (0.17114, 0.970711, 0, 0),
        // (1, 0, -2.1, 0)... here with hand-made slopes: (0, 0, _, 2) and (1, 1, 0, _).
        // At s = 0.5, dt = 1: h00 = 0.5, h10 = 0.125, h01 = 0.5, h11 = -0.125:
        // 0.5 x 0 + 0.125 x 2 + 0.5 x 1 + (-0.125) x 0 = 0.75 (linear would be 0.5).
        let keys = [[0.0, 0.0, 0.0, 2.0], [1.0, 1.0, 0.0, 0.0]];
        assert!((hermite(&keys, 0.5) - 0.75).abs() < 1e-6);
        // Flat tangents make Unity's ease: s = 0.25 -> 3 x 0.0625 - 2 x 0.015625 = 0.15625.
        let flat = [[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]];
        assert!((hermite(&flat, 0.25) - 0.156_25).abs() < 1e-6);
        // A stepped key holds the left value; outside the keys they are clamped; no keys is 0.
        let step = [[0.0, 3.0, 0.0, 1e9], [1.0, 5.0, 0.0, 0.0]];
        assert_eq!(hermite(&step, 0.9), 3.0);
        assert_eq!(hermite(&flat, -1.0), 0.0);
        assert_eq!(hermite(&flat, 2.0), 1.0);
        assert_eq!(hermite(&[], 0.5), 0.0);
    }

    #[test]
    fn a_real_curve_evaluates_as_unity() {
        // `DragonsGraspChainSnapAnim` `m_Parameters.widthMultiplier`: (0.46666667, 0.7, -3.36, -3.36),
        // (0.8333333, 0, 0, 0). At 0.65: dt = 0.36666663, s = 0.18333337/0.36666663 = 0.5;
        // 0.5 x 0.7 + 0.125 x (-3.36 x 0.36666663) + 0.5 x 0 - 0.125 x 0 = 0.35 - 0.154 = 0.196.
        let keys = [
            [0.466_666_67, 0.7, -3.36, -3.36],
            [0.833_333_3, 0.0, 0.0, 0.0],
        ];
        assert!((hermite(&keys, 0.65) - 0.196).abs() < 1e-4);
    }

    #[test]
    fn min_max_curves_follow_their_mode() {
        let c = |m, s, lo| Curve {
            m,
            s,
            lo,
            max: vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.5, 0.0, 0.0]],
            min: vec![[0.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
        };
        // Constant: the scalar.
        assert_eq!(c(0, 2.0, 1.0).eval(0.3, 0.9), 2.0);
        // Two constants (`ChargeupDust` start speed -7 .. -3.626462): r 0.5 -> -5.313231.
        assert!((c(3, -3.626_462, -7.0).eval(0.0, 0.5) + 5.313_231).abs() < 1e-5);
        // A curve x the scalar: at 1, 2 x 0.5 = 1.
        assert_eq!(c(1, 2.0, 0.0).eval(1.0, 0.0), 1.0);
        // Between two curves: at 0, r 0.25 -> 2 x (0 + 0.25 x (1 - 0)) = 0.5.
        assert_eq!(c(2, 2.0, 0.0).eval(0.0, 0.25), 0.5);
    }

    #[test]
    fn gradients_blend_their_keys_apart() {
        // `CombustAura` `ChargeupRays` colour over lifetime: colours (0, 1, 0.384314, 0) -> (1, 1, 1, 1), alphas
        // (0, 0), (0.808026, 1), (1, 0). At 0.5: rgb = (1, 0.692157, 0.5); alpha 0.5 / 0.808026 = 0.618792.
        let g = Gradient {
            colors: vec![[0.0, 1.0, 0.384_314, 0.0], [1.0, 1.0, 1.0, 1.0]],
            alphas: vec![[0.0, 0.0], [0.808_026, 1.0], [1.0, 0.0]],
            fixed: false,
        };
        let v = g.eval(0.5);
        assert!(
            (v - Vec4::new(1.0, 0.692_157, 0.5, 0.618_792))
                .abs()
                .max_element()
                < 1e-5
        );
        // Fixed: each key's value back to the key before.
        let f = Gradient { fixed: true, ..g };
        assert_eq!(f.eval(0.5).w, 1.0);
        assert_eq!(f.eval(0.9).w, 0.0);
        // Before the first key / after the last: those keys.
        assert_eq!(f.eval(0.0).w, 0.0);
    }

    #[test]
    fn min_max_gradients_follow_their_mode() {
        let g = |c: [f32; 3]| Gradient {
            colors: vec![[0.0, c[0], c[1], c[2]], [1.0, c[0], c[1], c[2]]],
            alphas: vec![[0.0, 1.0]],
            fixed: false,
        };
        let m = |m| Colors {
            m,
            max_color: [1.0, 0.0, 0.0, 1.0],
            min_color: [0.0, 0.0, 1.0, 1.0],
            max: g([0.0, 1.0, 0.0]),
            min: g([0.0, 0.0, 0.0]),
        };
        assert_eq!(m(0).eval(0.5, 0.5), Vec4::new(1.0, 0.0, 0.0, 1.0));
        assert_eq!(m(1).eval(0.5, 0.0), Vec4::new(0.0, 1.0, 0.0, 1.0));
        assert_eq!(m(2).eval(0.0, 0.25), Vec4::new(0.25, 0.0, 0.75, 1.0));
        assert_eq!(m(3).eval(0.0, 0.5), Vec4::new(0.0, 0.5, 0.0, 1.0));
        assert_eq!(m(4).eval(0.0, 0.7), Vec4::new(0.0, 1.0, 0.0, 1.0));
    }

    #[test]
    fn bursts_and_rate_count_births() {
        let e = Emitter {
            duration: 1.0,
            looping: true,
            rate: Curve::constant(10.0),
            bursts: vec![Burst {
                time: 0.0,
                count: Curve::constant(5.0),
                cycles: 1,
                interval: 0.01,
                probability: 1.0,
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
        assert_eq!(births(&e, 0.95, 1.0, &mut acc, 0.05, &mut rng), 5);
        // Not looping: nothing after the duration.
        let once = Emitter {
            looping: false,
            ..e.clone()
        };
        assert_eq!(births(&once, 1.5, 1.6, &mut acc, 0.1, &mut rng), 0);
        // A burst of probability 0 never fires; cycles 0 repeat every interval over the duration (0, 0.5: 2).
        let mut never = e.clone();
        never.bursts[0].probability = 0.0;
        never.rate = Curve::constant(0.0);
        assert_eq!(births(&never, -1e-4, 0.05, &mut acc, 0.05, &mut rng), 0);
        let mut every = e.clone();
        every.rate = Curve::constant(0.0);
        every.bursts[0].cycles = 0;
        every.bursts[0].interval = 0.5;
        assert_eq!(births(&every, -1e-4, 0.99, &mut 0.0, 0.99, &mut rng), 10);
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
            let (p, d) = sample(&sphere, 2.0, &mut rng);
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
            let (p, d) = sample(&cone, 1.0, &mut rng);
            assert!(p.z.abs() < 1e-6 && p.length() <= 1.0 + 1e-5 && (d - Vec3::Z).length() < 1e-5);
        }
        // The shape's rotation (-90 about X, Unity Euler) turns +Z to +Y.
        let up = Shape {
            rot: [-90.0, 0.0, 0.0],
            ..cone
        };
        let (_, d) = sample(&up, 1.0, &mut rng);
        assert!((d - Vec3::Y).length() < 1e-5);
    }

    fn ctx() -> Ctx<'static> {
        Ctx {
            env: Env::default(),
            frame: 1,
            planes: Vec::new(),
            to_world: None,
            dt: 0.1,
            sys_t: 0.0,
            time: 0.0,
            gravity: Vec3::NEG_Y * 9.81,
            local: Quat::IDENTITY,
            world: Quat::IDENTITY,
            centre: Vec3::ZERO,
            velocity: Vec3::ZERO,
            to_trail: None,
        }
    }

    fn particle() -> Particle {
        Particle {
            pos: Vec3::ZERO,
            vel: Vec3::X,
            age: 0.0,
            life: 1.0,
            size: Vec3::ONE,
            rot: Vec3::ZERO,
            flip: 1.0,
            color: Vec4::ONE,
            seed: 1,
            id: 0,
            size_mul: 1.0,
            trail: None,
        }
    }

    #[test]
    fn a_particle_falls_and_turns() {
        let e = Emitter {
            gravity: Curve::constant(1.0),
            spin: Some(vec![Curve::constant(1.0)]),
            ..default()
        };
        let mut p = particle();
        // 0.1 s: velocity (1, -0.981, 0) after gravity 9.81, position moved by it, turned 0.1 rad about z.
        assert!(step(&mut p, &e, &ctx()));
        assert!((p.pos - Vec3::new(0.1, -0.0981, 0.0)).length() < 1e-6);
        assert!((p.rot.z - 0.1).abs() < 1e-6);
        // Past its life it dies.
        p.age = 0.95;
        assert!(!step(&mut p, &e, &ctx()));
    }

    #[test]
    fn the_speed_limit_dampens_and_orbits_turn() {
        // Limit 0.5 with dampen 1: the speed drops to the limit at once (1 - (1 - 1)^3 = 1).
        let e = Emitter {
            limit: Some(Limit {
                magnitude: Curve::constant(0.5),
                dampen: 1.0,
                ..default()
            }),
            ..default()
        };
        let mut p = particle();
        step(&mut p, &e, &ctx());
        assert!((p.vel.length() - 0.5).abs() < 1e-6);
        // Dampen 0.1 at dt 0.1: k = 1 - 0.9^3 = 0.271; speed 1 -> 1 - 0.5 x 0.271 = 0.8645.
        let mut e2 = e.clone();
        e2.limit.as_mut().unwrap().dampen = 0.1;
        let mut p = particle();
        step(&mut p, &e2, &ctx());
        assert!((p.vel.length() - 0.8645).abs() < 1e-4);
        // An orbit of pi/2 rad/s about Unity's y (Bevy's -y after the mirror) for 1 s (10 steps) turns a point at
        // (1, 0, 0) to (0, 0, 1): the original's +90 about y takes +X to -Z (Unity), +Z in Bevy.
        let o = Emitter {
            velocity: Some(Velocity {
                orbital: vec![
                    Curve::constant(0.0),
                    Curve::constant(PI / 2.0),
                    Curve::constant(0.0),
                ],
                ..default()
            }),
            ..default()
        };
        let mut p = Particle {
            pos: Vec3::X,
            vel: Vec3::ZERO,
            life: 10.0,
            ..particle()
        };
        for _ in 0..10 {
            step(&mut p, &o, &ctx());
        }
        assert!((p.pos - Vec3::Z).length() < 1e-4, "{:?}", p.pos);
    }

    #[test]
    fn a_force_accelerates_and_speed_turns() {
        // Force over lifetime (0, 2, 0) for 0.1 s: velocity (1, 0.2, 0); no gravity.
        let e = Emitter {
            force: Some(Force {
                axes: vec![
                    Curve::constant(0.0),
                    Curve::constant(2.0),
                    Curve::constant(0.0),
                ],
                ..default()
            }),
            ..default()
        };
        let mut p = particle();
        step(&mut p, &e, &ctx());
        assert!((p.vel - Vec3::new(1.0, 0.2, 0.0)).length() < 1e-6);
        // Unity's +z force is Bevy's -z (the mirror).
        let z = Emitter {
            force: Some(Force {
                axes: vec![
                    Curve::constant(0.0),
                    Curve::constant(0.0),
                    Curve::constant(3.0),
                ],
                world: true,
                ..default()
            }),
            ..default()
        };
        let mut p = particle();
        step(&mut p, &z, &ctx());
        assert!((p.vel - Vec3::new(1.0, 0.0, -0.3)).length() < 1e-6);
        // Randomized between -25 and 25 per frame: the force differs from one frame to the next; without it the
        // particle keeps one value.
        let rnd_force = |randomize| Emitter {
            force: Some(Force {
                axes: vec![
                    Curve {
                        m: 3,
                        s: 25.0,
                        lo: -25.0,
                        ..default()
                    },
                    Curve::constant(0.0),
                    Curve::constant(0.0),
                ],
                randomize,
                ..default()
            }),
            ..default()
        };
        let deltas = |e: &Emitter| {
            let mut p = Particle {
                life: 10.0,
                ..particle()
            };
            let mut out = Vec::new();
            for frame in 1..4 {
                let before = p.vel.x;
                step(&mut p, e, &Ctx { frame, ..ctx() });
                out.push(p.vel.x - before);
            }
            out
        };
        let (kept, drawn) = (deltas(&rnd_force(false)), deltas(&rnd_force(true)));
        assert!((kept[0] - kept[1]).abs() < 1e-6 && (kept[1] - kept[2]).abs() < 1e-6);
        assert!((drawn[0] - drawn[1]).abs() > 1e-3 || (drawn[1] - drawn[2]).abs() > 1e-3);
        assert!(drawn.iter().all(|d| d.abs() <= 2.5 + 1e-6));
        // Rotation by speed: the curve 0 .. 2 rad/s over the speed range 0 .. 4; at speed 1 it reads 0.5 rad/s:
        // 0.05 rad in 0.1 s. Switched off (`--without ability-fx`), nothing turns.
        let spin = Emitter {
            spin_speed: Some(SpinSpeed {
                axes: vec![Curve {
                    m: 1,
                    s: 1.0,
                    max: vec![[0.0, 0.0, 2.0, 2.0], [1.0, 2.0, 2.0, 2.0]],
                    ..default()
                }],
                range: [0.0, 4.0],
            }),
            ..default()
        };
        let mut p = particle();
        step(&mut p, &spin, &ctx());
        assert!((p.rot.z - 0.05).abs() < 1e-6, "{}", p.rot.z);
        let mut p = particle();
        let off = Ctx {
            env: Env {
                modules: false,
                collide: None,
            },
            ..ctx()
        };
        step(&mut p, &spin, &off);
        assert_eq!(p.rot.z, 0.0);
    }

    #[test]
    fn a_particle_bounces_off_a_plane_and_the_world() {
        let floor = |bounce: f32, dampen: f32| Emitter {
            collision: Some(Collision {
                bounce: Curve::constant(bounce),
                dampen: Curve::constant(dampen),
                lifetime_loss: Curve::constant(0.25),
                max_kill: 10_000.0,
                radius_scale: 1.0,
                ..default()
            }),
            ..default()
        };
        let planes = || Ctx {
            planes: vec![(Vec3::ZERO, Vec3::Y)],
            ..ctx()
        };
        // Size 1 (radius 0.5) at height 0.55 falling 2 m/s and drifting 1 m/s: after 0.1 s it would be at 0.35,
        // 0.15 m into the plane: put back at 0.5. Bounce 0.5 turns -2 into +1; dampen 0.2 leaves 0.8 of the
        // whole: (0.8, 0.8, 0). A quarter of its life is gone: age 0.1 + 0.25.
        let mut p = Particle {
            pos: Vec3::new(0.0, 0.55, 0.0),
            vel: Vec3::new(1.0, -2.0, 0.0),
            ..particle()
        };
        assert!(step(&mut p, &floor(0.5, 0.2), &planes()));
        assert!(
            (p.pos - Vec3::new(0.1, 0.5, 0.0)).length() < 1e-6,
            "{:?}",
            p.pos
        );
        assert!(
            (p.vel - Vec3::new(0.8, 0.8, 0.0)).length() < 1e-6,
            "{:?}",
            p.vel
        );
        assert!((p.age - 0.35).abs() < 1e-6);
        // Moving away from the plane it is left alone, even when touching.
        let mut p = Particle {
            pos: Vec3::new(0.0, 0.3, 0.0),
            vel: Vec3::Y,
            ..particle()
        };
        step(&mut p, &floor(0.5, 0.2), &planes());
        assert!((p.vel - Vec3::Y).length() < 1e-6);
        // `minKillSpeed`: slower than it after the hit, the particle dies. (0, -2, 0) with bounce 0.1: 0.2 m/s.
        let mut slow = floor(0.1, 0.0);
        slow.collision.as_mut().unwrap().min_kill = 0.5;
        let mut p = Particle {
            pos: Vec3::new(0.0, 0.55, 0.0),
            vel: Vec3::new(0.0, -2.0, 0.0),
            ..particle()
        };
        assert!(!step(&mut p, &slow, &planes()));
        // The world: a wall at x = 1 (normal -x). From x = 0 at 10 m/s the centre would reach 1.0; with radius
        // 0.5 the ray (to 1.5) hits at 1.0, two thirds along: the centre stops at 0.5, and bounce 1 sends it back.
        let wall = |a: Vec3, b: Vec3| {
            (a.x < 1.0 && b.x >= 1.0).then(|| ((1.0 - a.x) / (b.x - a.x), Vec3::NEG_X))
        };
        let mut world = floor(1.0, 0.0);
        world.collision.as_mut().unwrap().world = true;
        let mut p = Particle {
            vel: Vec3::X * 10.0,
            ..particle()
        };
        let c = Ctx {
            env: Env {
                modules: true,
                collide: Some(&wall),
            },
            ..ctx()
        };
        assert!(step(&mut p, &world, &c));
        assert!((p.pos.x - 0.5).abs() < 1e-5, "{:?}", p.pos);
        assert!((p.vel - Vec3::NEG_X * 10.0).length() < 1e-5);
    }

    #[test]
    fn lights_follow_their_particles() {
        let e = Emitter {
            lights: Some(Lights {
                light_color: [1.0, 1.0, 1.0],
                light_intensity: 2.0,
                light_range: 5.0,
                ratio: 0.5,
                random: false,
                use_color: true,
                size_range: true,
                alpha_intensity: true,
                range_curve: Curve::constant(1.0),
                intensity_curve: Curve::constant(0.5),
                max: 2,
            }),
            ..default()
        };
        let ps: Vec<Particle> = (0..8)
            .map(|id| Particle {
                id,
                size: Vec3::splat(2.0),
                color: Vec4::new(1.0, 0.0, 0.0, 0.5),
                pos: Vec3::X * id as f32,
                ..particle()
            })
            .collect();
        // Ratio 0.5, evenly: every second particle (ids 0, 2, 4, 6), the first `maxLights` 2 of them.
        let l = lights(&e, &ps, Vec3::ONE);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].pos, l[1].pos), (Vec3::ZERO, Vec3::X * 2.0));
        // Intensity 2 x curve 0.5 x alpha 0.5 = 0.5; range 5 x curve 1 x size 2 = 10; the particle's red.
        assert!((l[0].intensity - 0.5).abs() < 1e-6 && (l[0].range - 10.0).abs() < 1e-6);
        assert_eq!(l[0].color, Vec3::X);
        // Ratio 1: all of them up to the cap; none without the module.
        let mut all = e.clone();
        all.lights.as_mut().unwrap().ratio = 1.0;
        all.lights.as_mut().unwrap().max = 20;
        assert_eq!(lights(&all, &ps, Vec3::ONE).len(), 8);
        assert!(lights(&Emitter::default(), &ps, Vec3::ONE).is_empty());
    }

    #[test]
    fn curl_noise_flows_without_sources() {
        let n = Noise {
            strength: vec![Curve::constant(1.0)],
            frequency: 0.5,
            damping: false,
            ..default()
        };
        let v = |p: Vec3| curl_noise(&n, p, 1, 0.0, 0.0);
        // The same place gives the same flow, a place far off another; it is smooth (a small step, a small change).
        let p = Vec3::new(0.3, 1.7, -2.2);
        assert_eq!(v(p), v(p));
        assert!((v(p) - v(p + Vec3::splat(40.3))).length() > 1e-3);
        assert!((v(p) - v(p + Vec3::X * 1e-3)).length() < 0.05);
        assert!(v(p).length() > 1e-4 && v(p).length() < 6.0);
        // A curl has no divergence: dVx/dx + dVy/dy + dVz/dz is about 0 (central differences, in metres;
        // well inside a lattice cell, where the noise's second derivatives exist).
        let h = 0.02;
        let d = |axis: Vec3| (v(p + axis * h) - v(p - axis * h)).dot(axis) / (2.0 * h);
        let div = d(Vec3::X) + d(Vec3::Y) + d(Vec3::Z);
        assert!(div.abs() < 0.05, "divergence {div}");
        // Strength scales it; damping divides by the frequency (0.5: twice as strong).
        let double = Noise {
            strength: vec![Curve::constant(2.0)],
            ..n.clone()
        };
        assert!((curl_noise(&double, p, 1, 0.0, 0.0) - v(p) * 2.0).length() < 1e-5);
        let damped = Noise {
            damping: true,
            ..n.clone()
        };
        assert!((curl_noise(&damped, p, 1, 0.0, 0.0) - v(p) * 2.0).length() < 1e-5);
        // Low quality samples along x only: moving in y or z changes nothing.
        let low = Noise {
            quality: 0,
            ..n.clone()
        };
        let a = curl_noise(&low, p, 1, 0.0, 0.0);
        assert_eq!(
            a,
            curl_noise(&low, p + Vec3::new(0.0, 3.0, -5.0), 1, 0.0, 0.0)
        );
        // The scroll moves the field with time.
        let scrolling = Noise {
            scroll: Curve::constant(1.0),
            ..n.clone()
        };
        assert!(
            (curl_noise(&scrolling, p, 1, 0.0, 0.0) - curl_noise(&scrolling, p, 1, 0.0, 0.7))
                .length()
                > 1e-4
        );
        // A remap curve that holds 0 silences it.
        let flat = Noise {
            remap: Some(vec![Curve {
                m: 1,
                s: 1.0,
                max: vec![[0.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
                ..default()
            }]),
            ..n
        };
        assert_eq!(curl_noise(&flat, p, 1, 0.0, 0.0), Vec3::ZERO);
    }

    #[test]
    fn a_line_runs_through_its_points() {
        let def = LineDef {
            width: 0.5,
            ..default()
        };
        // Three points: a strip of six vertices, 0.5 wide.
        let pts = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0)];
        let m = path_mesh(&def, &pts, Vec3::Z * 5.0, 0.0);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
            m.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        assert_eq!(pos.len(), 6);
        let width = Vec3::from(pos[0]).distance(Vec3::from(pos[1]));
        assert!((width - 0.5).abs() < 1e-5);
        // One point is no line: only `finish`'s invisible placeholder triangle (3 vertices at the origin).
        assert_eq!(path_mesh(&def, &pts[..1], Vec3::Z, 0.0).count_vertices(), 3);
    }

    #[test]
    fn a_sheet_shows_one_row_after_the_other() {
        let mut def = LineDef::default();
        assert_eq!(def.in_sheet([0.3, 0.8], 7.0), [0.3, 0.8]);
        def.flipbook = [11.0, 20.0, 1.0];
        // Unity's uv (0.25, 0) at 0.12 s: row ceil(2.4) = 3 of 11 from the bottom, run along by 0.12.
        let [u, v] = def.in_sheet([0.25, 1.0], 0.12);
        assert!((u - 0.37).abs() < 1e-5 && (v - (1.0 - 3.0 / 11.0)).abs() < 1e-5);
        // Its other edge is the next row's start, and after 11 rows (0.55 s) it begins again.
        assert!((def.in_sheet([0.25, 0.0], 0.12)[1] - (1.0 - 4.0 / 11.0)).abs() < 1e-5);
        assert!((def.in_sheet([0.25, 1.0], 0.67)[1] - v).abs() < 1e-5);
    }

    #[test]
    fn a_trail_keeps_its_recent_points() {
        let e = Emitter {
            trail: Some(Trail {
                ratio: 1.0,
                lifetime: Curve::constant(0.25),
                min_vertex_distance: 0.05,
                ..default()
            }),
            ..default()
        };
        let mut p = Particle {
            trail: Some(Vec::new()),
            vel: Vec3::X,
            ..particle()
        };
        let mut c = ctx();
        for k in 1..=5 {
            c.time = k as f32 * 0.1;
            step(&mut p, &e, &c);
        }
        // Points every 0.1 m (over the 0.05 minimum), kept 0.25 x 1 s: those of 0.3, 0.4 and 0.5 s.
        let pts = p.trail.unwrap();
        assert_eq!(pts.len(), 3);
        assert!((pts[0].0.x - 0.3).abs() < 1e-5);
    }

    #[test]
    fn the_chain_line_plays_its_clip() {
        // `DragonsGraspChainSnapVFX`: width 0.7 x the clip's widthMultiplier; at 0.42 s the flash: scale 1
        // (key 0.41666666), width 1.4 (key 0.41666666 -> 0.4666 flat... about 1.4), colour white.
        let mut clip = std::collections::HashMap::new();
        clip.insert(
            "scale".to_owned(),
            vec![[0.0, 0.0, 0.0, 0.0], [0.416_666_66, 1.0, 0.0, 0.0]],
        );
        clip.insert(
            "material._Color.g".to_owned(),
            vec![
                [0.0, 0.735_849, 0.0, 0.0],
                [0.4, 0.735_849, 0.0, 0.0],
                [0.416_666_66, 1.0, 0.0, 0.0],
            ],
        );
        let def = LineDef {
            points: vec![[0.0; 3], [0.0, 0.0, 10.0]],
            width: 0.7,
            color: Gradient::default(),
            material: Mat {
                tint: [0.080_799_1, 0.735_849, 0.0, 1.0],
                ..default()
            },
            clip,
            clip_length: 1.0,
            texture_scale: [1.0, 1.0],
            texture_mode: 1,
            ..default()
        };
        // Half-way through the growth (s = 0.5 of flat keys: 0.5), the line reaches half of the way.
        let (m, tint) = line_mesh(
            &def,
            Vec3::ZERO,
            Vec3::X * 4.0,
            0.208_333_33,
            Vec3::Y * 10.0,
        );
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
            m.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        assert!((p[2][0] - 2.0).abs() < 1e-4, "{p:?}");
        assert!((tint.y - 0.735_849).abs() < 1e-6);
        // Tiled: the texture repeats once per metre, u = 2 at the end.
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            m.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!()
        };
        assert!((uv[2][0] - 2.0).abs() < 1e-4);
    }
}
