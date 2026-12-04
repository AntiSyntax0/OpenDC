struct View {
    // Viewport size in screen pixels.
    size: vec2<f32>,
    // 0 as drawn, 1 reds and greens apart, 2 blues apart, 3 more contrast.
    vision: f32,
    _padding: f32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Instance {
    // In art pixels.
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) origin: vec2<f32>,
    @location(3) extent: vec2<f32>,
    @location(4) tint: vec4<f32>,
    // Screen pixels per art pixel.
    @location(5) zoom: f32,
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) tint: vec4<f32>,
    // The first and last texel that may be read.
    @location(2) @interpolate(flat) bounds: vec4<f32>,
    @location(3) @interpolate(flat) zoom: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    // Scaled last, so that sprites which touch still touch at any zoom.
    let pixel = (instance.position + corner * instance.size) * instance.zoom;
    let ndc = pixel / view.size * 2.0 - 1.0;
    var out: VertexOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.texel = instance.origin + corner * instance.extent;
    out.tint = instance.tint;
    out.bounds = vec4<f32>(instance.origin, instance.origin + instance.extent - 1.0);
    out.zoom = instance.zoom;
    return out;
}

// A texel with its color weighted by how solid it is, so that clear ones lend
// no color to their neighbors.
fn fetch(at: vec2<f32>, bounds: vec4<f32>) -> vec4<f32> {
    let inside = clamp(at, bounds.xy, bounds.zw);
    let color = textureLoad(atlas, vec2<i32>(inside), 0);
    return vec4<f32>(color.rgb * color.a, color.a);
}

// At a whole zoom each screen pixel shows exactly one texel, so zoomed pixels
// stay square and crisp. In between, only the screen pixels that straddle two
// texels blend them, in proportion; below full size this averages neighbors.
@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let from_center = in.texel - 0.5;
    let base = floor(from_center);
    let share = clamp(
        (from_center - base - 0.5) * in.zoom + 0.5,
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    let top = mix(
        fetch(base, in.bounds),
        fetch(base + vec2<f32>(1.0, 0.0), in.bounds),
        share.x,
    );
    let bottom = mix(
        fetch(base + vec2<f32>(0.0, 1.0), in.bounds),
        fetch(base + vec2<f32>(1.0, 1.0), in.bounds),
        share.x,
    );
    let color = mix(top, bottom, share.y);
    if color.a <= 0.001 {
        discard;
    }
    let shown = color.rgb / color.a * in.tint.rgb;
    return vec4<f32>(see(shown), color.a * in.tint.a);
}

// Moves what a color-blind eye would lose into what it can tell apart.
fn see(c: vec3<f32>) -> vec3<f32> {
    if view.vision < 0.5 {
        return c;
    }
    if view.vision < 1.5 {
        let seen = vec3<f32>(
            0.625 * c.r + 0.375 * c.g,
            0.7 * c.r + 0.3 * c.g,
            0.3 * c.g + 0.7 * c.b,
        );
        let lost = c - seen;
        return clamp(c + vec3<f32>(0.0, 0.7 * lost.r + lost.g, 0.7 * lost.r + lost.b), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if view.vision < 2.5 {
        let seen = vec3<f32>(
            0.95 * c.r + 0.05 * c.g,
            0.433 * c.g + 0.567 * c.b,
            0.475 * c.g + 0.525 * c.b,
        );
        let lost = c - seen;
        return clamp(c + vec3<f32>(0.7 * lost.b + lost.r, 0.7 * lost.b, 0.0), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return clamp((c - 0.5) * 1.35 + 0.5, vec3<f32>(0.0), vec3<f32>(1.0));
}
