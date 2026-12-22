// Flat pictures of effects. How colour and picture go together is by blend number, `0x9c03b0`.

// The start of the camera in `model.wgsl`.
struct Camera {
    view_projection: mat4x4f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(2) @binding(0) var image_sampler: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

@vertex
fn corner(@location(0) position: vec3f, @location(1) uv: vec2f, @location(2) color: vec4f) -> Corner {
    return Corner(camera.view_projection * vec4f(position, 1), uv, color);
}

@fragment
fn blend_0(in: Corner) -> @location(0) vec4f {
    let texel = textureSample(image, image_sampler, in.uv);
    return vec4f(texel.rgb, texel.a * in.color.a);
}

// Also blend 3, which goes over what is there in another way.
@fragment
fn blend_1(in: Corner) -> @location(0) vec4f {
    return textureSample(image, image_sampler, in.uv) * in.color;
}

@fragment
fn blend_2(in: Corner) -> @location(0) vec4f {
    let texel = textureSample(image, image_sampler, in.uv);
    return vec4f(saturate(in.color.rgb - texel.rgb), texel.a * in.color.a);
}
