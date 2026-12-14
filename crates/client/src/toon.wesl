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
//
// Task 20 (docs/port/client.md "Rendering"): with `scene.y` set (`render20.rs` writes `scene` and `sh` into every
// material) the fragment is `original()` instead: the shaders' own sums, read from the build's compiled DX11
// code of BasicToonShader, FadeToonShader and PlayerToonShader (docs/port/character.md "Toon shading, exactly").
// The game renders in gamma space: textures and colours are used as authored, the ambient light is the scene's
// probe, nothing is tonemapped. With `scene.x` the sun's shadow map dims the ramp in both ("ramp *= atten").
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import bevy_pbr::render::shadows::fetch_directional_shadow;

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
    // 1 draws the rim, 1 when the texture alpha is the opacity, 1 for PlayerToonShader (no ramp step),
    // 1 when the colour's alpha is the opacity (a building piece, Task 20)
    flags: vec4<f32>,
    // texture tiling: scale, offset
    uv: vec4<f32>,
    // Task 20: _TintColor and _TintAlpha (PlayerEffects)
    tint: vec4<f32>,
    // Task 20: _DissolvePhase, _EdgeWidth, noise scale, 1 = the mask texture
    dissolve: vec4<f32>,
    // Task 20: _EdgeColor (HDR)
    edge: vec4<f32>,
    // the scene: shadow strength (0: no shadows), 1 for the original's gamma-space light, shadow distance,
    // the share of it over which shadows fade out
    scene: vec4<f32>,
    // unity_SHAr, SHAg, SHAb, SHBr, SHBg, SHBb, SHC: the ambient probe, for a normal in our axes
    sh: array<vec4<f32>, 7>,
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

// The sRGB transfer functions: what the GPU did to the texture, undone, and done again for the target.
fn to_gamma(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// URP's SampleSH9 in a gamma-space project: the probe is linear, the result is not.
fn ambient_probe(n: vec3<f32>) -> vec3<f32> {
    let n1 = vec4<f32>(n, 1.0);
    let b = n.xyzz * n.yzzx;
    let c = n.x * n.x - n.y * n.y;
    let l = vec3<f32>(
        dot(toon.sh[0], n1) + dot(toon.sh[3], b),
        dot(toon.sh[1], n1) + dot(toon.sh[4], b),
        dot(toon.sh[2], n1) + dot(toon.sh[5], b),
    ) + toon.sh[6].rgb * c;
    return to_gamma(max(l, vec3<f32>(0.0)));
}

// How much of the sun reaches the fragment: URP's MainLightRealtimeShadow (LerpWhiteTo by the strength) and
// GetMainLightShadowFade (squared distance, over the last `border` of the shadow distance).
fn sunlight(in: VertexOutput, n: vec3<f32>) -> f32 {
    if toon.scene.x <= 0.0 {
        return 1.0;
    }
    let view_z = dot(vec4<f32>(
        view.view_from_world[0].z,
        view.view_from_world[1].z,
        view.view_from_world[2].z,
        view.view_from_world[3].z,
    ), in.world_position);
    let lit = fetch_directional_shadow(0u, in.world_position, n, view_z, in.position.xy);
    let to_camera = view.world_position - in.world_position.xyz;
    let far2 = toon.scene.z * toon.scene.z;
    let near2 = (1.0 - toon.scene.w) * (1.0 - toon.scene.w) * far2;
    let fade = clamp((dot(to_camera, to_camera) - near2) / max(far2 - near2, 0.0001), 0.0, 1.0);
    return mix(mix(1.0, lit, toon.scene.x), 1.0, fade);
}

// The shaders' forward pass, from the build (the names are TCP2's and the materials').
fn original(in: VertexOutput, n: vec3<f32>, texel: vec4<f32>, glow: vec3<f32>) -> vec3<f32> {
    let v = normalize(view.world_position - in.world_position.xyz);
    let sun = lights.directional_lights[0];
    let l = sun.direction_to_light;
    // _MainLightColor = m_Color * m_Intensity: `render20.rs` hands the sun over as that to the power of 2.2.
    let light = pow(sun.color.rgb * view.exposure / 3.14159265, vec3<f32>(1.0 / 2.2));
    let albedo = to_gamma(texel.rgb) * to_gamma(toon.color.rgb);
    let atten = sunlight(in, n);

    // ndl = saturate((N.L + _LightWrapFactor) / (1 + _LightWrapFactor))
    let ndl = clamp((dot(n, l) + toon.ramp.z) / (1.0 + toon.ramp.z), 0.0, 1.0);
    // BasicToonShader, FadeToonShader: ramp = smoothstep(threshold -+ smoothing / 2, ndl). PlayerToonShader has
    // no ramp properties: its ramp is ndl itself.
    var ramp = ndl;
    if toon.flags.z < 0.5 {
        let half_smooth = max(toon.ramp.y, 0.0001) * 0.5;
        ramp = smoothstep(toon.ramp.x - half_smooth, toon.ramp.x + half_smooth, ndl);
    }
    ramp *= atten;
    // accumulatedColors = ramp * light; accumulatedRamp = saturate(ramp * max(light.r, light.g, light.b));
    // colour = albedo * accumulatedColors * _HColor + albedo * (1 - accumulatedRamp) * _SColor.
    let lit = ramp * light * to_gamma(toon.h_color.rgb)
        + (1.0 - clamp(ramp * max(light.r, max(light.g, light.b)), 0.0, 1.0)) * to_gamma(toon.s_color.rgb);
    // TCP2_RIM_OUTLINE: the albedo the sun lights turns into _RimColor at the silhouette (the ambient keeps it).
    var lit_albedo = albedo;
    if toon.flags.x > 0.5 {
        let rim = smoothstep(toon.spec.z, toon.spec.w, 1.0 - abs(dot(v, n)));
        lit_albedo = mix(albedo, to_gamma(toon.rim_color.rgb), rim);
    }
    var color = lit_albedo * lit + albedo * ambient_probe(n);

    // TCP2's GGX specular, its gamma-space branch: sqrt(D * pi / 20) * ndl * surfaceReduction *
    // saturate(atten * ndl + _SpecularShadowAttenuation).
    let h = normalize(v + l);
    let ndh = clamp(dot(n, h), 0.0, 1.0);
    let roughness = toon.spec.x * toon.spec.x;
    let a = min(roughness, 1.0);
    let a2 = a * a;
    let d = (ndh * a2 - ndh) * ndh + 1.0;
    let ggx = a2 * 0.31831 / (d * d + 0.0000001);
    let spec = sqrt(max(ggx * 0.15708, 0.0001)) * ndl * (1.0 - 0.28 * roughness * toon.spec.x)
        * clamp(atten * ndl + toon.spec.y, 0.0, 1.0);
    color += spec * light * to_gamma(toon.spec_color.rgb);

    return color + to_gamma(glow) * toon.emission.rgb + vec3<f32>(toon.ramp.w);
}

// Task 20 (B3): PlayerEffects' tint and the dissolve (Shader Graphs/Dissolve), after the light. `gamma` is 1 on
// the original's gamma-space path, whose colours are gamma values. Discards what the dissolve has eaten.
fn effects(in: VertexOutput, lit: vec3<f32>, gamma: bool) -> vec3<f32> {
    var tint = toon.tint.rgb;
    var edge = max(toon.edge.rgb, vec3<f32>(0.0));
    if gamma {
        tint = to_gamma(tint);
        edge = to_gamma(edge);
    }
    // The colour goes to _TintColor by _TintAlpha (inferred: the shader's code is not in the export, only the two
    // properties).
    var color = mix(lit, tint, toon.tint.a);
    // What the mask has under the phase is cut away, and a band _EdgeWidth above it glows in _EdgeColor (inferred
    // wiring, the usual one).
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
            color += edge;
        }
    }
    return color;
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
    let glow = textureSample(emission_texture, base_sampler, uv).rgb;
    var alpha = 1.0;
    if toon.flags.y > 0.5 {
        alpha = texel.a * toon.color.a;
    }
    // Task 20: a building piece's opacity is its colour's alpha (BuildingEffects.SetColor).
    if toon.flags.w > 0.5 {
        alpha = toon.color.a;
    }
    var out: FragmentOutput;
    if toon.scene.y > 0.5 {
        // No HDR, no post-processing: the frame buffer clamps, and takes linear values.
        let color = clamp(effects(in, original(in, n, texel, glow), true), vec3<f32>(0.0), vec3<f32>(1.0));
        out.color = vec4<f32>(to_linear(color), alpha);
        return out;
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
    let ramp = smoothstep(toon.ramp.x - half_smooth, toon.ramp.x + half_smooth, wrapped) * sunlight(in, n);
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

    color += glow * toon.emission.rgb + vec3<f32>(toon.ramp.w);
    out.color = vec4<f32>(aces(effects(in, color, false)), alpha);
    return out;
}
