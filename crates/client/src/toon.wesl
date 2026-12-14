// The original's toon shaders (Toony Colors Pro 2: `PlayerToonShader` on characters, `FadeToonShader` on
// building pieces, `BasicToonShader` on the ground), reproduced from their property lists and TCP2's shading
// model; docs/port/character.md "Toon shading" says what differs.
//
// albedo   = _BaseMap * _Color
// ramp     = smoothstep around _RampThreshold, _RampSmoothing wide, of the wrapped N.L (_LightWrapFactor)
// diffuse  = albedo * (ambient + sun * mix(_SColor, _HColor, ramp))
// specular = Blinn-Phong of _SpecularColor with _SpecularRoughnessPBR, weaker in shadow
// rim      = a fresnel edge of _RimColor (an outline: it replaces the colour)
// emission = _Emission * _Emission1
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, lights};

struct Toon {
    color: vec4<f32>,
    h_color: vec4<f32>,
    s_color: vec4<f32>,
    spec_color: vec4<f32>,
    rim_color: vec4<f32>,
    emission: vec4<f32>,
    // threshold, smoothing, wrap, hit flash
    ramp: vec4<f32>,
    // roughness, shadow attenuation, rim min, rim max
    spec: vec4<f32>,
    // 1 draws the rim, 1 when the texture alpha is the opacity, 1 when the colour's alpha is (Task 20)
    flags: vec4<f32>,
    // texture tiling: scale, offset
    uv: vec4<f32>,
    // Task 20: _TintColor and _TintAlpha (PlayerEffects)
    tint: vec4<f32>,
    // Task 20: _DissolvePhase, _EdgeWidth, noise scale, 1 = the mask texture
    dissolve: vec4<f32>,
    // Task 20: _EdgeColor (HDR)
    edge: vec4<f32>,
}

const BRIGHTNESS: f32 = 0.6;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> toon: Toon;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var base_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var base_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var emission_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var dissolve_texture: texture_2d<f32>;

// Shader Graph's Simple Noise node (Unity's documented node code): three octaves of a value noise whose lattice
// values are frac(sin(dot(uv, (12.9898, 78.233))) * 43758.5453), smoothly interpolated.
fn noise_random(uv: vec2<f32>) -> f32 {
    return fract(sin(dot(uv, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn noise_value(uv: vec2<f32>) -> f32 {
    let i = floor(uv);
    var f = fract(uv);
    f = f * f * (3.0 - 2.0 * f);
    let r0 = noise_random(i);
    let r1 = noise_random(i + vec2<f32>(1.0, 0.0));
    let r2 = noise_random(i + vec2<f32>(0.0, 1.0));
    let r3 = noise_random(i + vec2<f32>(1.0, 1.0));
    return mix(mix(r0, r1, f.x), mix(r2, r3, f.x), f.y);
}

fn simple_noise(uv: vec2<f32>, scale: f32) -> f32 {
    var t = 0.0;
    t += noise_value(uv * scale) * 0.125;
    t += noise_value(uv * scale * 0.5) * 0.25;
    t += noise_value(uv * scale * 0.25) * 0.5;
    return t;
}

// Stephen Hill's fit of the ACES curve, which is what the rest of the scene is tonemapped with.
fn aces(v: vec3<f32>) -> vec3<f32> {
    let m1 = mat3x3<f32>(
        vec3<f32>(0.59719, 0.07600, 0.02840),
        vec3<f32>(0.35458, 0.90834, 0.13383),
        vec3<f32>(0.04823, 0.01566, 0.83777),
    );
    let m2 = mat3x3<f32>(
        vec3<f32>(1.60475, -0.10208, -0.00327),
        vec3<f32>(-0.53108, 1.10813, -0.07276),
        vec3<f32>(-0.07367, -0.00605, 1.07602),
    );
    let x = m1 * v;
    let a = x * (x + 0.0245786) - 0.000090537;
    let b = x * (0.983729 * x + 0.4329510) + 0.238081;
    return clamp(m2 * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let uv = in.uv * toon.uv.xy + toon.uv.zw;
    let texel = textureSample(base_texture, base_sampler, uv);
    let albedo = texel.rgb * toon.color.rgb;
    var n = normalize(in.world_normal);
    if !is_front {
        n = -n;
    }
    let v = normalize(view.world_position - in.world_position.xyz);
    let sun = lights.directional_lights[0];
    let l = sun.direction_to_light;
    // The lights come in lux, which the camera's exposure brings down to what the sensor sees; /pi is a
    // Lambert surface.
    // BRIGHTNESS is tuned against the original's beauty renders: Unity lights these materials less than the
    // scene's StandardMaterials are lit.
    let sun_color = sun.color.rgb * view.exposure / 3.14159265 * BRIGHTNESS;
    let ambient = lights.ambient_color.rgb * view.exposure * BRIGHTNESS;

    let wrap = toon.ramp.z;
    let wrapped = (dot(n, l) + wrap) / (1.0 + wrap);
    let half_smooth = max(toon.ramp.y, 0.001) * 0.5;
    let ramp = smoothstep(toon.ramp.x - half_smooth, toon.ramp.x + half_smooth, wrapped);
    let shade = mix(toon.s_color.rgb, toon.h_color.rgb, ramp);
    var color = albedo * (ambient + sun_color * shade);

    // A GGX highlight with the roughness as the spread, fading in shadow (TCP2's PBR-style specular).
    let h = normalize(l + v);
    let spread = max(toon.spec.x * toon.spec.x, 0.01);
    let ndh = clamp(dot(n, h), 0.0, 1.0);
    let d = ndh * ndh * (spread * spread - 1.0) + 1.0;
    let ggx = spread * spread / (3.14159265 * d * d);
    let spec = min(ggx * 0.25, 1.5) * clamp(dot(n, l), 0.0, 1.0) * mix(toon.spec.y, 1.0, ramp);
    color += toon.spec_color.rgb * sun_color * spec;

    // The rim outline: a fresnel edge that colours the silhouette.
    if toon.flags.x > 0.5 {
        let edge = smoothstep(toon.spec.z, toon.spec.w, 1.0 - clamp(dot(n, v), 0.0, 1.0));
        color = mix(color, toon.rim_color.rgb, edge * toon.rim_color.a);
    }

    let glow = textureSample(emission_texture, base_sampler, uv).rgb;
    color += glow * toon.emission.rgb + vec3<f32>(toon.ramp.w);

    // Task 20, PlayerEffects' tint: the colour goes to _TintColor by _TintAlpha (inferred: the shader's code is
    // not in the export, only the two properties).
    color = mix(color, toon.tint.rgb, toon.tint.a);

    // Task 20, the dissolve (Shader Graphs/Dissolve; inferred wiring, the usual one): what the mask has under the
    // phase is cut away, and a band _EdgeWidth above it glows in _EdgeColor.
    let mask_texel = textureSample(dissolve_texture, base_sampler, in.uv).r;
    if toon.dissolve.x > 0.0 {
        var mask = simple_noise(in.uv, toon.dissolve.z);
        if toon.dissolve.w > 0.5 {
            mask = mask_texel;
        }
        if mask < toon.dissolve.x {
            discard;
        }
        if mask < toon.dissolve.x + toon.dissolve.y {
            color += toon.edge.rgb;
        }
    }

    var alpha = 1.0;
    if toon.flags.y > 0.5 {
        alpha = texel.a * toon.color.a;
    }
    // Task 20: a building piece's opacity is its colour's alpha (BuildingEffects.SetColor).
    if toon.flags.z > 0.5 {
        alpha = toon.color.a;
    }
    var out: FragmentOutput;
    out.color = vec4<f32>(aces(color), alpha);
    return out;
}
