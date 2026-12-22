// The client's toon vertex shaders 1000, 1001, 1004 and 1005, and 1002 for rooms, with the texture stages of their
// .CT files.

struct Bone {
    world: mat4x4f,
    // Inverse transpose of `world`.
    normal: mat4x4f,
}

struct Material {
    // Way the light travels, and the outline width.
    light: vec3f,
    outline: f32,
    // Ambient plus diffuse, and the alpha reference (-1: no test).
    color: vec3f,
    alpha_ref: f32,
    // Second stage: 0 off, 1 toon ramp, 2 white.
    shade: u32,
    vertex_color: u32,
    rigid: u32,
    // First stage: MODULATE2X instead of MODULATE.
    double: u32,
    shadowed: u32,
}

struct Camera {
    view_projection: mat4x4f,
    // The same for the camera above that the character shadows are drawn from.
    shadow: mat4x4f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var ramp: texture_2d<f32>;
@group(0) @binding(2) var shadow_map: texture_2d<f32>;
@group(1) @binding(0) var<storage, read> bones: array<Bone>;
@group(2) @binding(0) var<uniform> material: Material;
@group(2) @binding(1) var image: texture_2d<f32>;
@group(2) @binding(2) var image_sampler: sampler;
@group(2) @binding(3) var ramp_sampler: sampler;

struct Input {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) bgra: vec4f,
    @location(4) weights: vec3f,
    @location(5) bones: vec4u,
}

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) light: f32,
    @location(3) shadow_uv: vec2f,
}

struct Placed {
    world: vec4f,
    clip: vec4f,
    normal: vec3f,
}

fn place(in: Input) -> Placed {
    var position = vec3f();
    var normal = vec3f();
    if material.rigid != 0 {
        // Follows the first bone only, even if the mesh has weights: some skinned meshes have a rigid outline.
        position = (bones[0].world * vec4f(in.position, 1)).xyz;
        normal = (bones[0].world * vec4f(in.normal, 0)).xyz;
    } else {
        for (var i = 0; i < 3; i++) {
            let bone = bones[in.bones[i]];
            position += in.weights[i] * (bone.world * vec4f(in.position, 1)).xyz;
            normal += in.weights[i] * (bone.normal * vec4f(in.normal, 0)).xyz;
        }
    }
    // The client divides by the length even if it is 0; that must not make the vertex disappear here.
    let size = length(normal);
    let world = vec4f(position, 1);
    return Placed(world, camera.view_projection * world, select(vec3f(), normal / size, size > 0));
}

fn vertex_color(in: Input) -> vec4f {
    var color = vec4f(material.color, 1);
    if material.vertex_color != 0 {
        color *= in.bgra.bgra;
        // Shader 1005 leaves the vertex alpha out.
        if material.rigid == 0 {
            color.a = 1.0;
        }
    }
    return saturate(color);
}

@vertex
fn fill_vertex(in: Input) -> Corner {
    let p = place(in);
    // Shader 1002 divides here, not for each pixel.
    let shadow = camera.shadow * p.world;
    // Direct3D 8 draws half a pixel further than it reads, and the client leaves that in.
    let half_texel = 0.5 / vec2f(textureDimensions(shadow_map));
    let shadow_uv = vec2f(shadow.x, -shadow.y) / shadow.w * 0.5 + 0.5 - half_texel;
    return Corner(p.clip, in.uv, vertex_color(in), max(dot(p.normal, -material.light), 0.0), shadow_uv);
}

@vertex
fn shadow_vertex(in: Input) -> @builtin(position) vec4f {
    return place(in).clip;
}

@vertex
fn outline_vertex(in: Input) -> Corner {
    let p = place(in);
    let n = (camera.view_projection * vec4f(p.normal, 0)).xy;
    // The skinned shaders push along z and w as well.
    var push = vec4f(n, 1, 1) / sqrt(dot(n, n) + 1.0);
    if material.rigid != 0 {
        let size = length(n);
        push = select(vec4f(), vec4f(n / size, 0, 0), size > 0);
    }
    return Corner(p.clip + push * material.outline * p.clip.w, in.uv, vertex_color(in), 0.0, vec2f());
}

fn alpha_test(alpha: f32) {
    if round(alpha * 255) <= material.alpha_ref {
        discard;
    }
}

@fragment
fn fill_fragment(in: Corner) -> @location(0) vec4f {
    var color = textureSample(image, image_sampler, in.uv);
    let shade = textureSample(ramp, ramp_sampler, vec2f(in.light, 0.5));
    let first = select(1.0, 2.0, material.double != 0);
    color = vec4f(saturate(first * color.rgb * in.color.rgb), color.a * in.color.a);
    if material.shade == 1 {
        color = vec4f(saturate(2 * shade.rgb * color.rgb), shade.a * color.a);
    } else if material.shade == 2 {
        color = vec4f(saturate(2 * color.rgb), shade.a * color.a);
    }
    let shadow = textureSample(shadow_map, ramp_sampler, in.shadow_uv);
    if material.shadowed != 0 {
        color = vec4f(color.rgb * shadow.rgb, color.a);
    }
    alpha_test(color.a);
    return color;
}

// TEXTUREFACTOR 0xffa0a0a0 (`0x967ef0`).
@fragment
fn shadow_fragment() -> @location(0) vec4f {
    return vec4f(vec3f(160.0 / 255.0), 1);
}

@fragment
fn outline_fragment(in: Corner) -> @location(0) vec4f {
    let alpha = textureSample(image, image_sampler, in.uv).a * in.color.a;
    alpha_test(alpha);
    // TEXTUREFACTOR 0x10303030.
    return vec4f(vec3f(48.0 / 255.0), alpha);
}
