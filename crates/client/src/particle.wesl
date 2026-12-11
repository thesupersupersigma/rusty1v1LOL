// The original's particle shaders (Task 18, docs/port/abilities.md §6), unlit, as their passes in the build:
// Particles/Standard Unlit (texture x _Color x vertex colour, + _EmissionMap x _EmissionColor with _EMISSION),
// the legacy particle shaders (x 2 _TintColor, folded into the tint), the mobile ones (texture x vertex colour),
// UI/Default and UI/Additive (x _Color). `mode.x` is the blending (`particles.rs` `Mat::blend`): 0 alpha, 1 additive,
// 2 premultiplied, 3 multiply, 4 opaque. Bevy's pipelines for additive, premultiplied and multiply blend
// (One, OneMinusSrcAlpha) / (Dst, OneMinusSrcAlpha): the colour is premultiplied here as Bevy's own shaders do.
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
@if(TONEMAP_IN_SHADER) import bevy_core_pipeline::tonemapping::tone_mapping;

struct Particle {
    tint: vec4<f32>,
    emission: vec4<f32>,
    mode: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> particle: Particle;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var base_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var base_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var emission_texture: texture_2d<f32>;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var c = textureSample(base_texture, base_sampler, in.uv) * particle.tint;
    @if(VERTEX_COLORS) {
        c = c * in.color;
    }
    let glow = textureSample(emission_texture, base_sampler, in.uv).rgb * particle.emission.rgb;
    c = vec4<f32>(c.rgb + glow, clamp(c.a, 0.0, 1.0));
    // Tonemapped like every other material of the scene (the camera's ACES, in the shader as Bevy's own do).
    @if(TONEMAP_IN_SHADER) {
        c = tone_mapping(c, view.color_grading);
    }
    let mode = particle.mode.x;
    var out: FragmentOutput;
    if mode > 0.5 && mode < 1.5 {
        out.color = vec4<f32>(c.rgb * c.a, 0.0);
    } else if mode > 1.5 && mode < 3.5 {
        out.color = vec4<f32>(c.rgb * c.a, c.a);
    } else {
        out.color = c;
    }
    return out;
}
