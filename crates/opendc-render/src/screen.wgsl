struct Params {
    // The target, in screen pixels.
    viewport: vec2<f32>,
    // The picture to cover the screen with, in its own pixels.
    image: vec2<f32>,
    // The way to blur, in screen pixels between taps.
    direction: vec2<f32>,
    // What the blurred picture is multiplied by.
    dim: f32,
    // 0 covers the screen with the picture; 1 blurs it.
    mode: f32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var taker: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// One triangle that covers the whole screen.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Out {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Out;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    if params.mode < 0.5 {
        // Scaled to fill the screen, with what sticks out cut off. Where the
        // picture is shrunk, each pixel takes the average of four samples.
        let pixel = in.uv * params.viewport;
        let scale = max(params.viewport.x / params.image.x, params.viewport.y / params.image.y);
        let reach = 0.25 / scale;
        var sum = vec3<f32>(0.0);
        for (var i = 0; i < 4; i = i + 1) {
            let offset = vec2<f32>(f32(i & 1) * 2.0 - 1.0, f32(i >> 1) * 2.0 - 1.0) * reach;
            let uv = ((pixel - params.viewport * 0.5) / scale + offset) / params.image + 0.5;
            sum = sum + textureSampleLevel(picture, taker, uv, 0.0).rgb;
        }
        return vec4<f32>(sum * 0.25, 1.0);
    }
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = -7; i <= 7; i = i + 1) {
        let weight = exp(-f32(i * i) / 24.0);
        let uv = in.uv + f32(i) * params.direction / params.viewport;
        sum = sum + textureSampleLevel(picture, taker, uv, 0.0).rgb * weight;
        total = total + weight;
    }
    return vec4<f32>(sum / total * params.dim, 1.0);
}
