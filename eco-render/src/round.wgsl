// The round shadow: one colour wherever the picture is not too clear.

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn corner(@location(0) position: vec4f, @location(1) uv: vec2f) -> Corner {
    return Corner(position, uv);
}

@fragment
fn spot(in: Corner) -> @location(0) vec4f {
    let alpha = textureSample(image, linear, in.uv).a;
    if alpha * 255.0 <= 32.0 {
        discard;
    }
    return vec4f(vec3f(160.0 / 255.0), alpha);
}
