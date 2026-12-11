// Unity's `Image.Type.Filled` with `FillMethod.Radial360` (ui/radial.rs): the sprite, tinted, only inside the
// sector that starts at the top and turns `amount` of a full turn (clockwise or not) about the rect's middle.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> color: vec4<f32>;
// amount, 1 = clockwise, unused, unused.
@group(1) @binding(1) var<uniform> fill: vec4<f32>;
@group(1) @binding(2) var image: texture_2d<f32>;
@group(1) @binding(3) var image_sampler: sampler;

const TAU: f32 = 6.283185307179586;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // The maths of `radial.rs`'s test `turns`: y up from the middle, turns clockwise from straight up.
    // Sampled before the discard: `textureSample` wants uniform control flow.
    let c = textureSample(image, image_sampler, in.uv) * color;
    let p = vec2<f32>(in.uv.x - 0.5, 0.5 - in.uv.y);
    let cw = fract(atan2(p.x, p.y) / TAU);
    let t = select(fract(1.0 - cw), cw, fill.y > 0.5);
    if t >= fill.x {
        discard;
    }
    return c;
}
