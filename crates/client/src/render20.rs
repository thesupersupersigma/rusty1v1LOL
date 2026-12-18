//! The scene's light, shadows and sky from the original's own settings (Task 20, `docs/port/client.md`
//! "Rendering"): each map's `render` block (`rusty1v1_data::map::SceneRender`: its `RenderSettings`, sun and
//! skybox) and the three URP pipeline assets behind the settings screen's quality levels. Drawing only.
//!
//! Three of `--without`'s names end here (`cli::VISUALS`); with one switched off the scene is drawn as before
//! Task 20 in that respect:
//! * `post`: the original's colour pipeline. It has **no** post-processing (its renderer's `postProcessData` is
//!   empty, no camera of a map asks for it, the pipeline assets have HDR off and the build ships no volume
//!   profile) and renders in gamma space: so no tonemapping, the scene's sun with its own colour, intensity
//!   and rotation, and the scene's ambient probe. Off: the fixed sun, bluish ambient and ACES curve of old.
//! * `shadows`: the sun's shadow maps, at the High quality only (the Low and Medium pipeline assets have
//!   `m_MainLightShadowsSupported: 0`).
//! * `skybox`: the scene's sky (`render20/sky/<name>.png`, baked by `tools/scripts/render_assets.py`) instead
//!   of the clear colour.
use bevy::asset::LoadState;
use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster,
    ShadowFilteringMethod, Skybox,
};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureViewDescriptor, TextureViewDimension};
use rusty1v1_data::map::SunShadows;

use crate::cli::Without;
use crate::particles::ParticleMaterial;
use crate::profile::Profile;
use crate::scene::MainCamera;
use crate::sim::Sim;
use crate::storm::StormMaterial;
use crate::toon::ToonMaterial;

/// `Quality.High` (`DEC/Quality.cs`), the settings screen's third level and the PC default
/// (`SettingsPanel.cs:373`): the only one whose pipeline asset draws the sun's shadows and multisamples
/// (`UniversalRP-HighQuality.asset`: `m_MainLightShadowsSupported: 1`, `m_MSAA: 8`; Low and Medium: 0 and 1).
const HIGH: u8 = 2;
/// URP's soft shadows widen both biases by the filter's radius (`ShadowUtils.GetShadowBias`: `kernelRadius`).
const SOFT_KERNEL: f32 = 2.5;

/// The scene's sun (`scene.rs` spawns it with the old look's values).
#[derive(Component)]
pub struct Sun;

/// A sky on its way: the camera gets its [`Skybox`] once the file is in and made a cube.
#[derive(Component)]
struct SkyFile(Handle<Image>);

/// What every toon and storm material is told about the scene (`toon::Toon::scene`, `sh`).
#[derive(Resource, Default, Clone, Copy, PartialEq)]
struct ToonScene {
    scene: Vec4,
    sh: [Vec4; 7],
}

/// The camera's exposure: Bevy lights in lux and scales by it, Unity's numbers are what reaches the screen.
fn exposure() -> f32 {
    Exposure::default().exposure()
}

/// Unity's seven shader constants for an ambient probe (`SphericalHarmonicsL2` of 27 numbers, nine per
/// channel; `SHUtility`: `unity_SHAr` = (c3, c1, c2, c0 - c6), `unity_SHBr` = (c4, c5, 3 c6, c7), `unity_SHC` =
/// c8 of each channel), for a normal in **our** axes: Unity's z is minus ours, so the terms odd in z change sign.
pub fn sh_constants(probe: &[f32]) -> [Vec4; 7] {
    let mut out = [Vec4::ZERO; 7];
    for ch in 0..3 {
        let c = &probe[ch * 9..ch * 9 + 9];
        out[ch] = Vec4::new(c[3], c[1], -c[2], c[0] - c[6]);
        out[3 + ch] = Vec4::new(c[4], -c[5], 3.0 * c[6], -c[7]);
        out[6][ch] = c[8];
    }
    out[6].w = 1.0;
    out
}

/// A Unity light for Bevy: the colour and the illuminance (lux) that make a white Lambert surface facing it as
/// bright as `(color * intensity) ^ 2.2`. The game lights in gamma space; the scene's standard materials are lit
/// in linear space with each number made linear on its own **(inferred)**, and the toon shader takes the
/// power back and gets `color * intensity` exactly.
pub fn sun_light(color: [f32; 3], intensity: f32) -> (Color, f32) {
    let [r, g, b] = color.map(|c| c.powf(2.2));
    (
        Color::linear_rgb(r, g, b),
        intensity.powf(2.2) * std::f32::consts::PI / exposure(),
    )
}

/// The cascades and the side of one cascade's map. URP shares one atlas of `resolution` between the cascades:
/// two of them get half its side each (`ShadowUtils.GetMaxTileResolutionInAtlas`). WebGL2 has one cascade in
/// Bevy, which then gets the whole atlas **(inferred)**. URP does not blend cascades: no overlap.
pub fn cascades(s: &SunShadows, web: bool) -> (CascadeShadowConfig, usize) {
    let n = if web { 1 } else { s.cascades as usize };
    let config = CascadeShadowConfigBuilder {
        num_cascades: n,
        minimum_distance: 0.1,
        maximum_distance: s.distance,
        first_cascade_far_bound: s.cascade_split * s.distance,
        overlap_proportion: 0.0,
    }
    .build();
    let side = if n == 1 {
        s.resolution
    } else {
        s.resolution / 2
    };
    (config, side as usize)
}

/// A WebGL2-class device (Bevy gives it one shadow cascade): no storage buffers in shaders, read from the device
/// at run time, so a WebGPU build gets its cascades. Without a device (tests), the web build is WebGL2.
pub fn gl_class(device: Option<&bevy::render::renderer::RenderDevice>) -> bool {
    device.map_or(cfg!(target_arch = "wasm32"), |d| {
        d.limits().max_storage_buffers_per_shader_stage == 0
    })
}

/// The graphics backend as players know it, from wgpu's `Backend::to_str` (Settings → Graphics, the F3 overlay):
/// WebGPU or WebGL2 in a browser.
pub fn backend_name(backend: &str) -> &str {
    match backend {
        "webgpu" => "WebGPU",
        "gl" if cfg!(target_arch = "wasm32") => "WebGL2",
        "gl" => "OpenGL",
        "vulkan" => "Vulkan",
        "metal" => "Metal",
        "dx12" => "DirectX 12",
        other => other,
    }
}

/// Tells the page the game has started (`window.rusty1v1Started`): until then the page's loader takes an error of the
/// WebGPU build for a failed start and reloads into WebGL2 (`crates/client/web/index.html`). Started = five seconds of
/// frames, not the first one: a lost device is reported a few frames late (Dawn, Task 27), and the loading screen shows
/// far longer than that anyway.
#[cfg(target_arch = "wasm32")]
fn started(time: Res<Time<Real>>, mut done: Local<bool>) {
    if !*done && time.elapsed_secs() >= 5.0 {
        *done = true;
        info!("graphics: started");
        if let Some(w) = web_sys::window() {
            let _ = js_sys::Reflect::set(&w, &"rusty1v1Started".into(), &true.into());
        }
    }
}

/// A render error (a lost device, a refused pipeline) throws nothing in the page, so it is told
/// (`window.rusty1v1Failed`; before the game has started its loader reloads a WebGPU build into WebGL2); then Bevy's default:
/// quit.
#[cfg(target_arch = "wasm32")]
fn render_error(
    error: &bevy::render::error_handler::RenderError,
    main: &mut World,
    _: &mut World,
) -> bevy::render::error_handler::RenderErrorPolicy {
    use wasm_bindgen::JsCast;
    error!("Quitting the application due to {:?} RenderError", error.ty);
    let tell = web_sys::window()
        .and_then(|w| js_sys::Reflect::get(&w, &"rusty1v1Failed".into()).ok())
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    if let Some(f) = tell {
        let why = format!("{:?}: {}", error.ty, error.description);
        let _ = f.call1(&wasm_bindgen::JsValue::NULL, &why.into());
    }
    main.write_message(AppExit::error());
    bevy::render::error_handler::RenderErrorPolicy::StopRendering
}

/// URP's biases are in shadow-map texels; Bevy's normal bias too, its depth bias is in metres for all cascades.
/// A texel of the first cascade is about twice its far bound over the map's side (the sphere round a 50 degree,
/// 16:9 view slice) **(inferred)**.
pub fn biases(s: &SunShadows, config: &CascadeShadowConfig, side: usize) -> (f32, f32) {
    let kernel = if s.soft { SOFT_KERNEL } else { 1.0 };
    let texel = 2.0 * config.bounds[0] / side as f32;
    (s.depth_bias * kernel * texel, s.normal_bias * kernel)
}

/// The scene's light on the sun, the camera and the ambient light: when a match's scene appears and when the
/// settings change (the quality level applies at once, as `QualitySettings.OnQualitySettingsChanged` does).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn apply(
    mut commands: Commands,
    sim: Res<Sim>,
    without: Res<Without>,
    profile: Res<Profile>,
    server: Res<AssetServer>,
    new: Query<(), Added<Sun>>,
    mut suns: Query<
        (
            &mut DirectionalLight,
            &mut Transform,
            &mut CascadeShadowConfig,
        ),
        With<Sun>,
    >,
    cameras: Query<Entity, With<MainCamera>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut toon: ResMut<ToonScene>,
    (view, device): (
        Res<crate::external::LiveEventView>,
        Option<Res<bevy::render::renderer::RenderDevice>>,
    ),
) {
    // An external mode that lights its scene itself keeps its own light settings.
    if new.is_empty() && !profile.is_changed() || view.own_sun {
        return;
    }
    let high = profile.settings.quality >= HIGH;
    let render = sim.world().cfg.map.render.as_ref();
    let original = render.filter(|_| without.on("post"));
    let shadows = render
        .and_then(|r| r.sun.as_ref()?.shadows.as_ref())
        .filter(|_| high && without.on("shadows"));
    *toon = ToonScene::default();
    *ambient = crate::scene::old_ambient();
    if let Some(r) = original {
        toon.scene.y = 1.0;
        toon.sh = sh_constants(&r.ambient);
        // The other materials get the probe's average (its first coefficient per channel), already linear.
        *ambient = GlobalAmbientLight {
            color: Color::linear_rgb(r.ambient[0], r.ambient[9], r.ambient[18]),
            brightness: 1.0 / exposure(),
            ..default()
        };
    }
    for (mut light, mut at, mut config) in &mut suns {
        if let Some(sun) = original.and_then(|r| r.sun.as_ref()) {
            (light.color, light.illuminance) = sun_light(sun.color, sun.intensity);
            at.rotation = sun.rotation;
        }
        light.shadow_maps_enabled = shadows.is_some();
        if let Some(s) = shadows {
            let (c, side) = cascades(s, gl_class(device.as_deref()));
            (light.shadow_depth_bias, light.shadow_normal_bias) = biases(s, &c, side);
            *config = c;
            if shadow_map.size != side {
                shadow_map.size = side;
            }
            toon.scene.x = s.strength;
            toon.scene.z = s.distance;
            toon.scene.w = s.cascade_border;
        }
    }
    for camera in &cameras {
        let mut e = commands.entity(camera);
        // The original's frame is neither tonemapped nor dithered.
        e.insert((
            if original.is_some() {
                (Tonemapping::None, DebandDither::Disabled)
            } else {
                (Tonemapping::AcesFitted, DebandDither::Enabled)
            },
            // Hard shadows are one filtered tap in URP too; its soft ones are a small tent filter.
            if shadows.is_some_and(|s| s.soft) {
                ShadowFilteringMethod::Gaussian
            } else {
                ShadowFilteringMethod::Hardware2x2
            },
            if high {
                crate::scene::msaa()
            } else {
                Msaa::Off
            },
        ));
        if !new.is_empty() {
            if let Some(name) = render
                .and_then(|r| r.sky.as_ref())
                .filter(|_| without.on("skybox"))
            {
                e.insert(SkyFile(server.load(format!("render20/sky/{name}.png"))));
            }
        }
    }
}

/// The sky file is six faces one under the other; Bevy's skybox wants a cube.
fn sky(
    mut commands: Commands,
    waiting: Query<(Entity, &SkyFile)>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for (camera, file) in &waiting {
        if matches!(server.load_state(&file.0), LoadState::Failed(_)) {
            warn!(
                "the sky is not in the asset folder (tools/scripts/render_assets.py): none drawn"
            );
            commands.entity(camera).remove::<SkyFile>();
            continue;
        }
        let Some(mut image) = images.get_mut(&file.0) else {
            continue;
        };
        // A sky already shown in an earlier match is a cube already.
        if image.texture_descriptor.array_layer_count() == 1 {
            if let Err(e) = image.reinterpret_stacked_2d_as_array(6) {
                warn!("the sky file is not six stacked faces ({e}): none drawn");
                commands.entity(camera).remove::<SkyFile>();
                continue;
            }
            image.texture_view_descriptor = Some(TextureViewDescriptor {
                dimension: Some(TextureViewDimension::Cube),
                ..default()
            });
        }
        // The file holds the colours the original shows: undo the camera's exposure, nothing else.
        commands.entity(camera).remove::<SkyFile>().insert(Skybox {
            image: Some(file.0.clone()),
            brightness: 1.0 / exposure(),
            rotation: Quat::IDENTITY,
        });
    }
}

/// Every toon and storm material hears about the scene, also those made later (pieces, skins that arrive); the
/// menus' characters (no match) keep the old look.
fn tell_toons(
    sim: Option<Res<Sim>>,
    mut scene: ResMut<ToonScene>,
    mut toons: ResMut<Assets<ToonMaterial>>,
    mut storms: ResMut<Assets<StormMaterial>>,
) {
    if sim.is_none() && *scene != ToonScene::default() {
        *scene = ToonScene::default();
    }
    let stale: Vec<_> = storms
        .iter()
        .filter(|(_, m)| m.storm.scene != scene.scene || m.storm.sh != scene.sh)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut m) = storms.get_mut(id) {
            m.storm.scene = scene.scene;
            m.storm.sh = scene.sh;
        }
    }
    let stale: Vec<_> = toons
        .iter()
        .filter(|(_, m)| m.toon.scene != scene.scene || m.toon.sh != scene.sh)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut m) = toons.get_mut(id) {
            m.toon.scene = scene.scene;
            m.toon.sh = scene.sh;
        }
    }
}

/// A particle material that does throw one: the Tesla Cannon's bolts (`TeslaCannonBoltShader` has a `ShadowCaster` pass
/// and the prefab's `LineRenderer`s `m_CastShadows` 1).
#[derive(Component)]
pub struct Casts;

/// See-through and unlit things throw no shadow: the original's particle and unlit shaders have no shadow
/// pass. shortcut: a material still loading when its mesh appears is taken for solid; if a see-through model
/// of a GLB ever throws a shadow, ask again once it has loaded.
#[allow(clippy::type_complexity)]
fn no_shadow(
    mut commands: Commands,
    standard: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    toon: Query<(Entity, &MeshMaterial3d<ToonMaterial>), Added<MeshMaterial3d<ToonMaterial>>>,
    particles: Query<
        Entity,
        (
            Added<MeshMaterial3d<ParticleMaterial>>,
            bevy::prelude::Without<Casts>,
        ),
    >,
    standards: Res<Assets<StandardMaterial>>,
    toons: Res<Assets<ToonMaterial>>,
) {
    let clear = |mode: AlphaMode| !matches!(mode, AlphaMode::Opaque | AlphaMode::Mask(_));
    let standard = standard.iter().filter(|(_, m)| {
        standards
            .get(&m.0)
            .is_some_and(|m| m.unlit || clear(m.alpha_mode))
    });
    let toon = toon
        .iter()
        .filter(|(_, m)| toons.get(&m.0).is_some_and(|m| m.blend));
    for e in standard
        .map(|(e, _)| e)
        .chain(toon.map(|(e, _)| e))
        .chain(&particles)
    {
        commands.entity(e).insert(NotShadowCaster);
    }
}

pub struct Render20Plugin;

impl Plugin for Render20Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::storm::StormPlugin)
            .init_resource::<ToonScene>()
            .add_systems(
                Update,
                (apply.run_if(resource_exists::<Sim>), sky, tell_toons).chain(),
            )
            .add_systems(PostUpdate, no_shadow);
        #[cfg(target_arch = "wasm32")]
        app.add_systems(Last, started).insert_resource(
            bevy::render::error_handler::RenderErrorHandler(render_error),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader's `ambient_probe` before its gamma step, for a normal in our axes.
    fn sample(sh: &[Vec4; 7], n: Vec3) -> Vec3 {
        let n1 = n.extend(1.0);
        let b = Vec4::new(n.x * n.y, n.y * n.z, n.z * n.z, n.z * n.x);
        let c = n.x * n.x - n.y * n.y;
        Vec3::new(
            sh[0].dot(n1) + sh[3].dot(b),
            sh[1].dot(n1) + sh[4].dot(b),
            sh[2].dot(n1) + sh[5].dot(b),
        ) + sh[6].truncate() * c
    }

    #[test]
    fn backends_have_their_players_names() {
        assert_eq!(backend_name("webgpu"), "WebGPU");
        assert_eq!(backend_name("gl"), "OpenGL"); // natively; WebGL2 in the browser
        assert_eq!(backend_name("dx12"), "DirectX 12");
    }

    #[test]
    fn the_probe_becomes_unitys_constants() {
        // NormalMap's red channel (`m_AmbientProbe` sh[0..9]), green and blue left empty.
        let mut probe = vec![0.0; 27];
        probe[..9].copy_from_slice(&[
            0.160_265_2,
            -0.017_036_1,
            0.001_852_2,
            0.001_950_3,
            0.001_501_2,
            0.001_424_3,
            0.006_404_6,
            0.000_304_5,
            0.019_230_4,
        ]);
        let sh = sh_constants(&probe);
        // unity_SHAr = (c3, c1, c2, c0 - c6), z negated; unity_SHBr = (c4, c5, 3 c6, c7), yz and zx negated.
        assert!(sh[0].abs_diff_eq(
            Vec4::new(0.001_950_3, -0.017_036_1, -0.001_852_2, 0.153_860_6),
            1e-7
        ));
        assert!(sh[3].abs_diff_eq(
            Vec4::new(0.001_501_2, -0.001_424_3, 0.019_213_8, -0.000_304_5),
            1e-7
        ));
        assert_eq!(sh[6], Vec4::new(0.019_230_4, 0.0, 0.0, 1.0));
        // Straight up: c1 + (c0 - c6) - c8 = -0.0170361 + 0.1538606 - 0.0192304 = 0.1175941.
        assert!((sample(&sh, Vec3::Y).x - 0.117_594_1).abs() < 1e-6);
        // Unity's forward (+z there) is our -z: c2 + (c0 - c6) + 3 c6 + 0 = 0.0018522 + 0.1538606 + 0.0192138.
        assert!((sample(&sh, Vec3::NEG_Z).x - 0.174_926_6).abs() < 1e-6);
        // Over all directions the light averages to c0: opposite normals cancel the odd terms.
        let sum = sample(&sh, Vec3::X) + sample(&sh, Vec3::NEG_X) + sample(&sh, Vec3::Y);
        let sum = sum + sample(&sh, Vec3::NEG_Y) + sample(&sh, Vec3::Z) + sample(&sh, Vec3::NEG_Z);
        assert!((sum.x / 6.0 - 0.160_265_2).abs() < 1e-6);
    }

    #[test]
    fn a_flat_ambient_is_the_same_everywhere() {
        let mut probe = vec![0.0; 27];
        (probe[0], probe[9], probe[18]) = (0.2, 0.3, 0.4);
        let sh = sh_constants(&probe);
        for n in [Vec3::X, Vec3::NEG_Y, Vec3::new(0.6, 0.0, -0.8)] {
            assert!(sample(&sh, n).abs_diff_eq(Vec3::new(0.2, 0.3, 0.4), 1e-6));
        }
    }

    #[test]
    fn the_sun_keeps_unitys_numbers() {
        // NormalMap's `Directional Light`: m_Color (1, 0.95686275, 0.8392157), m_Intensity 1.1.
        let (color, lux) = sun_light([1.0, 0.956_862_75, 0.839_215_7], 1.1);
        // Exposure: 2^-9.7 / 1.2 = 1 / 998.095; 1.1^2.2 = 1.233286; lux = 1.233286 * pi * 998.095 = 3867.1.
        assert!((lux - 3867.1).abs() < 1.0, "{lux}");
        // What the toon shader computes back: (colour * lux * exposure / pi) ^ (1 / 2.2) = m_Color * m_Intensity.
        let c = color.to_linear();
        let back = |v: f32| (v * lux * exposure() / std::f32::consts::PI).powf(1.0 / 2.2);
        assert!((back(c.red) - 1.1).abs() < 1e-4);
        assert!((back(c.green) - 1.052_549).abs() < 1e-4);
        assert!((back(c.blue) - 0.923_137_3).abs() < 1e-4);
    }

    #[test]
    fn shadows_follow_the_high_pipeline_asset() {
        // UniversalRP-HighQuality.asset: distance 50, 2 cascades split at 0.25, a 2048 atlas, biases 1 and 1.
        let mut s = SunShadows {
            strength: 0.4,
            soft: false,
            distance: 50.0,
            cascades: 2,
            cascade_split: 0.25,
            cascade_border: 0.1,
            resolution: 2048,
            depth_bias: 1.0,
            normal_bias: 1.0,
        };
        let (config, side) = cascades(&s, false);
        assert_eq!(config.bounds, vec![12.5, 50.0]);
        assert_eq!((config.overlap_proportion, side), (0.0, 1024));
        // One texel of the first cascade: 2 * 12.5 / 1024 = 0.0244 m; hard shadows keep both biases.
        let (depth, normal) = biases(&s, &config, side);
        assert!((depth - 0.024_414).abs() < 1e-5 && normal == 1.0);
        // Soft shadows: both times 2.5.
        s.soft = true;
        let (depth, normal) = biases(&s, &config, side);
        assert!((depth - 0.061_035).abs() < 1e-5 && normal == 2.5);
        // The web: one cascade over the whole distance with the whole atlas; 2 * 50 / 2048 * 2.5 = 0.12207.
        let (config, side) = cascades(&s, true);
        assert_eq!((config.bounds.clone(), side), (vec![50.0], 2048));
        assert!((biases(&s, &config, side).0 - 0.122_07).abs() < 1e-5);
    }

    /// Every map of the real pack: a light, a probe and a sky.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn every_map_is_lit() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original");
        let pack = rusty1v1_data::DataPack::load_dir(&dir).unwrap();
        for map in std::iter::once(&pack.practice_map).chain(&pack.maps) {
            let r = map.render.as_ref().expect("a render block");
            let sun = r.sun.as_ref().expect("a sun");
            assert!(r.sky.is_some(), "{}", map.scene);
            // The sun is above the horizon and shines down.
            assert!((sun.rotation * Vec3::NEG_Z).y < -0.5, "{}", map.scene);
            // The ambient light is positive on every side.
            let sh = sh_constants(&r.ambient);
            for n in [Vec3::Y, Vec3::NEG_Y, Vec3::X, Vec3::Z] {
                assert!(sample(&sh, n).min_element() > 0.0, "{} {n}", map.scene);
            }
        }
        // Practice: NormalMap's sun, soft shadows of strength 0.4.
        let sun = pack.practice_map.render.as_ref().unwrap().sun.as_ref();
        let s = sun.unwrap().shadows.as_ref().unwrap();
        assert_eq!((s.strength, s.soft, s.distance), (0.4, true, 50.0));
        // Unity's light forward (0.186, -0.9317, 0.312), z mirrored.
        let forward = sun.unwrap().rotation * Vec3::NEG_Z;
        assert!(forward.abs_diff_eq(Vec3::new(0.186, -0.9317, -0.312), 1e-3));
    }
}
