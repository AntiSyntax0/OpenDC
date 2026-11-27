struct View {
    // Viewport size in screen pixels.
    size: vec2<f32>,
    _padding: vec2<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Instance {
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) origin: vec2<f32>,
    @location(3) extent: vec2<f32>,
    @location(4) tint: vec4<f32>,
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) tint: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let pixel = instance.position + corner * instance.size;
    let ndc = pixel / view.size * 2.0 - 1.0;
    var out: VertexOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.texel = instance.origin + corner * instance.extent;
    out.tint = instance.tint;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Exact texel fetch: no filtering, so zoomed pixels stay square.
    let color = textureLoad(atlas, vec2<i32>(floor(in.texel)), 0);
    if color.a == 0.0 {
        discard;
    }
    return color * in.tint;
}
