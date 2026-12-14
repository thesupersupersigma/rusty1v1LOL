// The zone wall (`Shader Graphs/Zone_Shader`, `Zone_Material.mat`) and the Battle Royale waiting platform's
// dissolve (`Shader Graphs/DissolvePlatform`, `BR_Waiting_Platform_Dissolve.mat`): the graphs' sums, read from
// the build's compiled DX11 code (docs/port/modes-zone.md "The wall's shader", modes-br.md). Both are URP Lit
// graphs with the same colour as base and emission, no metal and no smoothness, so the result is
// base + lit(base). The game renders in gamma space: every number here is as authored.
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::{view, lights, globals};

struct Storm {
    // 0 the wall, 1 the dissolve; zone_total_alpha or _DissolvePhase; zone_fade; scroll_speed
    kind: vec4<f32>,
    // the wall: Vector2_Tiling, Vector2_Offset.x, unused
    tiling: vec4<f32>,
    // the wall: the renderer's scale along x and y (its lossy scale: the zone's times the mesh child's)
    scale: vec4<f32>,
    // the dissolve: _Color, _EdgeColor, the base map's tiling (scale, offset)
    color: vec4<f32>,
    edge: vec4<f32>,
    uv: vec4<f32>,
    // as `toon.wesl`: y is 1 for the original's light; the ambient probe
    scene: vec4<f32>,
    sh: array<vec4<f32>, 7>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> storm: Storm;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var base_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var base_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var noise_texture: texture_2d<f32>;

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

// URP's SampleSH9 in a gamma-space project (as `toon.wesl`).
fn ambient_probe(n: vec3<f32>) -> vec3<f32> {
    let n1 = vec4<f32>(n, 1.0);
    let b = n.xyzz * n.yzzx;
    let c = n.x * n.x - n.y * n.y;
    let l = vec3<f32>(
        dot(storm.sh[0], n1) + dot(storm.sh[3], b),
        dot(storm.sh[1], n1) + dot(storm.sh[4], b),
        dot(storm.sh[2], n1) + dot(storm.sh[5], b),
    ) + storm.sh[6].rgb * c;
    return to_gamma(max(l, vec3<f32>(0.0)));
}

// Shader Graph's Voronoi node (its distance output): Unity_Voronoi_RandomVector_float without the 46839.32.
fn voronoi(uv: vec2<f32>, angle: f32, density: f32) -> f32 {
    let g = floor(uv * density);
    let f = fract(uv * density);
    var nearest = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let lattice = vec2<f32>(f32(x), f32(y));
            let p = lattice + g;
            let r = fract(sin(vec2<f32>(dot(p, vec2<f32>(15.27, 99.41)), dot(p, vec2<f32>(47.63, 89.98)))));
            let offset = vec2<f32>(sin(r.y * angle), cos(r.x * angle)) * 0.5 + 0.5;
            nearest = min(nearest, distance(lattice + offset, f));
        }
    }
    return nearest;
}

// URP Lit with metallic 0 and smoothness 0, plus the same colour as emission. Left out: the reflection probe's
// share (2 % of the blurred sky).
fn lit(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let sun = lights.directional_lights[0];
    let l = sun.direction_to_light;
    var light = pow(sun.color.rgb * view.exposure / 3.14159265, vec3<f32>(1.0 / 2.2));
    var ambient = ambient_probe(n);
    if storm.scene.y < 0.5 {
        // The old look's light (`--without post`), brought to gamma.
        light = to_gamma(min(sun.color.rgb * view.exposure / 3.14159265 * 0.6, vec3<f32>(1.0)));
        ambient = to_gamma(min(lights.ambient_color.rgb * view.exposure * 0.6, vec3<f32>(1.0)));
    }
    let v = normalize(view.world_position - world);
    let h = normalize(v + l);
    let loh = clamp(dot(l, h), 0.0, 1.0);
    let diffuse = base * 0.96;
    let specular = 0.04 / (max(loh * loh, 0.1) * 6.00012);
    return base + ambient * diffuse + clamp(dot(n, l), 0.0, 1.0) * light * (diffuse + specular);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var n = normalize(in.world_normal);
    if !is_front {
        n = -n;
    }
    var out: FragmentOutput;
    if storm.kind.x < 0.5 {
        // `in.uv` is Unity's: v is 1 at the ground and 0 at the wall's top.
        let u = in.uv.x;
        let v = in.uv.y;
        let t = globals.time;
        // The texture scrolls up the wall and keeps its size as the zone shrinks (the UV times the object scale).
        let at = vec2<f32>(
            u * storm.tiling.x * storm.scale.x + storm.tiling.z,
            storm.kind.w * t + storm.scale.y * (v * storm.tiling.y + 24.5),
        );
        var c = to_gamma(textureSample(base_texture, base_sampler, vec2<f32>(at.x, 1.0 - at.y)).rgb);
        // Saturation 3.
        let luma = dot(c, vec3<f32>(0.212673, 0.715152, 0.072175));
        c = luma + (c - luma) * 3.0;
        // A bright band along the ground.
        let band = 1.0 - clamp((1.0 - v) * 43.4871, 0.0, 1.0);
        let base = c + band * vec3<f32>(0.321569, 0.831373, 1.96078);
        // Opacity: a gradient that is gone 37 % up the wall, and drifting cells in the lowest 1.8 %.
        let gradient = (1.0 - clamp((0.997055 - v) * 2.67719, 0.0, 1.0)) * 0.433962;
        let low = 1.0 - clamp((1.0 - v) * 56.6422, 0.0, 1.0);
        var cells = pow(voronoi(in.uv + t * vec2<f32>(0.02, -0.08), -2.23, 11.4), 2.35);
        cells = (cells - 0.217638) * 2.21 + 0.217638;
        let alpha = clamp((low * cells + gradient * storm.kind.z) * storm.kind.y, 0.0, 1.0);
        let color = clamp(lit(base, n, in.world_position.xyz), vec3<f32>(0.0), vec3<f32>(1.0));
        out.color = vec4<f32>(to_linear(color), alpha);
        return out;
    }
    // The dissolve: a noise texture laid over the view (view-space x and y, halved) eats the surface as the
    // phase rises, and the surface glows in the edge colour.
    let phase = storm.kind.y;
    let view_position = view.view_from_world * in.world_position;
    let noise = to_gamma(textureSample(noise_texture, base_sampler, view_position.xy * 0.5).rgb).r;
    if noise < phase {
        discard;
    }
    let uv = in.uv * storm.uv.xy + storm.uv.zw;
    let texel = to_gamma(textureSample(base_texture, base_sampler, uv).rgb);
    let base = texel * storm.color.rgb * 0.6 + storm.edge.rgb * sqrt(phase) * 0.666667;
    let color = clamp(lit(base, n, in.world_position.xyz), vec3<f32>(0.0), vec3<f32>(1.0));
    out.color = vec4<f32>(to_linear(color), 1.0);
    return out;
}
