// The client's toon vertex shaders 1000, 1001, 1004 and 1005, and 1002, 1003, 1007, 1 and 3 for maps and effects, with the texture stages of
// their .CT files.

struct Bone {
    world: mat4x4f,
    // Inverse transpose of `world`; its last number is how opaque the model is.
    normal: mat4x4f,
}

struct Material {
    // 1 if light falls on it.
    lit: f32,
    // What falls on it by its angle, in shaders 1 and 3.
    falling_red: f32,
    falling_green: f32,
    falling_blue: f32,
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
    // The second picture: 0 off, 1 with vertex colour, 2 without.
    mix: u32,
    // Moves the picture.
    uv_offset: vec2f,
    // Gets the opacity of the model.
    fades: u32,
    // Shader 1005 leaves the vertex alpha out.
    no_vertex_alpha: u32,
    // Of two pictures: as opaque as the model, whatever the pictures are.
    own_alpha: u32,
    // The picture does not make it clearer.
    plain_alpha: u32,
}

struct Camera {
    view_projection: mat4x4f,
    // The same for the camera above that the character shadows are drawn from.
    shadow: mat4x4f,
    // Width of the outlines.
    outline: f32,
    // How clear the air is at depth z: z * fog.x + fog.y.
    fog: vec2f,
    fog_color: vec4f,
    // Way the light travels.
    light: vec3f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var ramp: texture_2d<f32>;
@group(0) @binding(2) var shadow_map: texture_2d<f32>;
@group(1) @binding(0) var<storage, read> bones: array<Bone>;
@group(2) @binding(0) var<uniform> material: Material;
@group(2) @binding(1) var image: texture_2d<f32>;
@group(2) @binding(2) var image_sampler: sampler;
@group(2) @binding(3) var ramp_sampler: sampler;
@group(2) @binding(4) var second_image: texture_2d<f32>;

struct Input {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) bgra: vec4f,
    @location(4) weights: vec3f,
    @location(5) bones: vec4u,
    // Only rigid meshes are drawn more than once at a time.
    @builtin(instance_index) copy: u32,
}

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) light: f32,
    @location(3) shadow_uv: vec2f,
    @location(4) clear: f32,
    @location(5) opacity: f32,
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
        position = (bones[in.copy].world * vec4f(in.position, 1)).xyz;
        normal = (bones[in.copy].world * vec4f(in.normal, 0)).xyz;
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

fn opacity(in: Input) -> f32 {
    return bones[select(0, in.copy, material.rigid != 0)].normal[3].w;
}

fn vertex_color(in: Input, light: f32) -> vec4f {
    let falling = vec3f(material.falling_red, material.falling_green, material.falling_blue);
    var color = vec4f(material.color + falling * light, 1);
    if material.vertex_color != 0 {
        color *= in.bgra.bgra;
        if material.no_vertex_alpha != 0 {
            color.a = 1.0;
        }
    }
    if material.fades != 0 {
        color.a *= opacity(in);
    }
    return saturate(color);
}

// `depth` is the distance along the view.
fn clear_air(depth: f32) -> f32 {
    return saturate(depth * camera.fog.x + camera.fog.y);
}

@vertex
fn fill_vertex(in: Input) -> Corner {
    let p = place(in);
    // Shader 1002 divides here, not for each pixel.
    let shadow = camera.shadow * p.world;
    // Direct3D 8 draws half a pixel further than it reads, and the client leaves that in.
    let half_texel = 0.5 / vec2f(textureDimensions(shadow_map));
    let shadow_uv = vec2f(shadow.x, -shadow.y) / shadow.w * 0.5 + 0.5 - half_texel;
    let light = material.lit * max(dot(p.normal, -camera.light), 0.0);
    let uv = in.uv + material.uv_offset;
    return Corner(p.clip, uv, vertex_color(in, light), light, shadow_uv, clear_air(p.clip.w), opacity(in));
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
    return Corner(p.clip + push * camera.outline * p.clip.w, in.uv, vertex_color(in, 0.0), 0.0, vec2f(), clear_air(p.clip.w), 1.0);
}

fn alpha_test(alpha: f32) {
    if round(alpha * 255) <= material.alpha_ref {
        discard;
    }
}

@fragment
fn fill_fragment(in: Corner) -> @location(0) vec4f {
    var color = textureSample(image, image_sampler, in.uv);
    let second = textureSample(second_image, image_sampler, in.uv);
    let shade = textureSample(ramp, ramp_sampler, vec2f(in.light, 0.5));
    let first = select(1.0, 2.0, material.double != 0);
    color = vec4f(saturate(first * color.rgb * in.color.rgb), select(color.a, 1.0, material.plain_alpha != 0) * in.color.a);
    if material.mix != 0 {
        let first = textureSample(image, image_sampler, in.uv);
        let both = mix(first.rgb, second.rgb, in.color.a);
        color = vec4f(both * select(vec3f(1), in.color.rgb, material.mix == 1), select(first.a * second.a, in.opacity, material.own_alpha != 0));
    }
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
    return vec4f(mix(camera.fog_color.rgb, color.rgb, in.clear), color.a);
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
    return vec4f(mix(camera.fog_color.rgb, vec3f(48.0 / 255.0), in.clear), alpha);
}
