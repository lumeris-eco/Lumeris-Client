@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

@vertex
fn corner(@location(0) position: vec2f, @location(1) uv: vec2f, @location(2) color: vec4f) -> Corner {
    return Corner(vec4f(position, 0.0, 1.0), uv, color.bgra);
}

@fragment
fn texel(in: Corner) -> @location(0) vec4f {
    return textureSample(image, filtering, in.uv) * in.color;
}
