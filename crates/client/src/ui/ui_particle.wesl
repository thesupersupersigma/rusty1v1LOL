// One particle of a `UIParticle` (ui/particles.rs): texture x tint x vertex colour, as particle.wesl. The pipeline
// blends premultiplied colours; `cover.x` 0 adds (`blend` 1), 1 covers by the alpha.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Quad {
    color: vec4<f32>,
    // The texture coordinates of the quad's top left corner; what they grow by across it and down it.
    corner: vec4<f32>,
    axes: vec4<f32>,
    cover: vec4<f32>,
}

@group(1) @binding(0) var<uniform> quad: Quad;
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var image_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let uv = quad.corner.xy + in.uv.x * quad.axes.xy + in.uv.y * quad.axes.zw;
    let c = textureSample(image, image_sampler, uv) * quad.color;
    let a = clamp(c.a, 0.0, 1.0);
    return vec4<f32>(c.rgb * a, a * quad.cover.x);
}
