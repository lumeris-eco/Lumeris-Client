//! Draws what `eco-assets` reads. The original uses Direct3D 8; this uses wgpu with the same render states.

pub mod effect;
pub mod material;
pub mod pose;
pub mod ui;

use eco_assets::{attr, ese::Fog, mrb::Mesh, mrb::Vertex, tex::Texture};
use glam::{Mat4, Vec3, Vec4};
use material::{Blend, Context, LIGHT, Pass};
use wgpu::util::DeviceExt;

/// Not sRGB: the client blends the stored values as they are.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// Width and height of the texture with the character shadows, `0x9745b0`.
const SHADOW_SIZE: u32 = 512;
/// Half the side of a round shadow, in the room's units (`0x8eaed0`).
const ROUND_SHADOW: f32 = 32.0;
/// Two matrices, the outline width and the fog.
const CAMERA_SIZE: u64 = 128 + 48;
/// Of `uv_offset` in the shader's material.
const UV_OFFSET: u64 = 56;
const BLENDS: [Blend; 5] = [
    Blend::Off,
    Blend::Alpha,
    Blend::Add,
    Blend::Tint,
    Blend::Light,
];
/// Position, normal, UV, colour, weights and bones.
const VERTEX_SIZE: usize = 12 + 12 + 8 + 4 + 12 + 4;

/// Outline width for a camera at this distance (`0x8bae10`, `0x967e50`).
pub fn outline_width(distance: f32) -> f32 {
    (1.0 - (distance - 600.0) * 0.000_135_135_14) * 0.003
}

/// What the characters throw on the floor, the client's `ShadowType` 0 to 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shadows {
    None,
    /// The same round spot under everyone.
    Round,
    /// Their own shape.
    Shape,
}

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub shadows: Shadows,
    /// Whether the ground is made with smaller pictures for afar.
    pub mips: bool,
    /// Whether the characters have a dark rim.
    pub outlines: bool,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    quads: effect::Kit,
    /// For the screen.
    screen: Pipelines,
    /// For pictures with one sample in a pixel.
    plain: Pipelines,
    shadow: wgpu::RenderPipeline,
    round: wgpu::RenderPipeline,
    round_group: wgpu::BindGroup,
    shadow_map: wgpu::TextureView,
    /// Bound where a mesh has only one picture.
    white: wgpu::TextureView,
    camera: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    /// Sees further, and through the fog.
    sky_camera: wgpu::Buffer,
    sky_camera_group: wgpu::BindGroup,
    /// Like `camera`, but without fog.
    clear_camera: wgpu::Buffer,
    clear_camera_group: wgpu::BindGroup,
    /// The camera above the characters that draws `shadow_map`.
    shadow_camera: wgpu::Buffer,
    shadow_camera_group: wgpu::BindGroup,
    bones_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
}

/// Those that draw what the player sees.
struct Pipelines {
    samples: u32,
    /// See [`fill_index`].
    fills: Vec<wgpu::RenderPipeline>,
    outline: wgpu::RenderPipeline,
    /// By their blend.
    quads: [wgpu::RenderPipeline; 4],
}

/// A mesh on the GPU with its material.
pub struct Drawable {
    order: u32,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    bones: wgpu::Buffer,
    bones_group: wgpu::BindGroup,
    /// How many times it stands somewhere, and how many of these are see-through; those come last.
    copies: u32,
    faint: u32,
    context: Context,
    uniform: wgpu::Buffer,
    fill: wgpu::BindGroup,
    outline: Option<wgpu::BindGroup>,
}

/// What a mesh looks like.
pub struct Cover<'a> {
    pub texture: &'a Texture,
    /// Only for materials that mix two.
    pub second: Option<&'a Texture>,
    pub material: &'a attr::Material,
    pub context: &'a Context,
    /// With smaller copies of the picture, each the mean of four (`0x99b5c0`).
    pub mips: bool,
}

/// How a map is seen.
pub struct MapView {
    pub view_projection: Mat4,
    /// The same with a far plane behind the sky.
    pub sky: Mat4,
    /// For the camera above that draws the characters' shadows.
    pub shadow: Mat4,
    pub outline: f32,
    pub fog: Option<Fog>,
    /// The way the light travels.
    pub light: Vec3,
}

/// Everything in a map, in the order it is drawn (`0x607d70`).
#[derive(Default)]
pub struct Layers<'a> {
    pub sky: Vec<&'a Drawable>,
    pub ground: Vec<&'a Drawable>,
    pub characters: Vec<&'a Drawable>,
    /// Those that stand on cells, and those that stand anywhere.
    pub objects: [Vec<&'a Drawable>; 2],
    /// Characters that are not all there.
    pub fading: Vec<&'a Drawable>,
    /// Parts of the ground that one can see through.
    pub over: Vec<&'a Drawable>,
    /// The models of effects, each drawn after the one before.
    pub effects: Vec<&'a [Drawable]>,
    /// And their flat pictures, in the order they are drawn.
    pub quads: &'a [effect::Quad],
    /// The sun, behind everything but the sky, and what its light does in the lens.
    pub sun: Vec<&'a Drawable>,
    pub glare: Vec<&'a Drawable>,
    pub weather: Vec<&'a Drawable>,
}

/// One list of a frame, with the camera that sees it.
struct Layer<'a> {
    camera: &'a wgpu::BindGroup,
    drawables: Vec<&'a Drawable>,
    /// Only the see-through copies instead of only the others.
    faint: bool,
    quads: &'a [effect::Quad],
}

fn matrix_bytes(m: Mat4) -> impl Iterator<Item = u8> {
    m.to_cols_array().into_iter().flat_map(f32::to_le_bytes)
}

/// `Bone` structs of the shader. The client's normals also use the inverse transpose (`0x522670`).
fn bone_bytes(bones: impl Iterator<Item = (Mat4, f32)>) -> Vec<u8> {
    let each = bones.flat_map(|(bone, alpha)| {
        let mut normal = bone.inverse().transpose();
        normal.w_axis.w = alpha;
        [bone, normal].map(matrix_bytes)
    });
    each.flatten().collect()
}

/// The reverse is in [`Model::pipelines`].
fn fill_index(pass: &Pass) -> usize {
    usize::from(pass.cull_back)
        | usize::from(pass.depth_write) << 1
        | usize::from(pass.depth_test) << 2
        | (pass.blend as usize) << 3
}

/// How a pipeline treats the depth.
#[derive(Clone, Copy)]
struct Depth {
    test: bool,
    write: bool,
}

fn blend_state(blend: Blend) -> Option<wgpu::BlendState> {
    let onto = |dst_factor| {
        let component = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        Some(wgpu::BlendState {
            color: component,
            alpha: wgpu::BlendComponent::OVER,
        })
    };
    match blend {
        Blend::Off => None,
        Blend::Alpha => Some(wgpu::BlendState::ALPHA_BLENDING),
        Blend::Add => onto(wgpu::BlendFactor::One),
        Blend::Tint => onto(wgpu::BlendFactor::Src),
        Blend::Light => Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        }),
    }
}

fn layout_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn buffer_type(ty: wgpu::BufferBindingType) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &Texture,
) -> wgpu::TextureView {
    upload_levels(device, queue, texture, 1, &texture.bgra)
}

/// The next smaller copy: every texel is the mean of up to four (`0x433f6b`).
fn halved(texture: &Texture) -> Texture {
    let (w, h) = (texture.width as usize, texture.height as usize);
    let (width, height) = ((w / 2).max(1), (h / 2).max(1));
    let mut bgra = Vec::with_capacity(width * height * 4);
    for i in 0..width * height * 4 {
        let (x, y) = (i / 4 % width * 2, i / 4 / width * 2);
        let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
        let part = |(x, y): (usize, usize)| {
            u32::from(texture.bgra[(y.min(h - 1) * w + x.min(w - 1)) * 4 + i % 4])
        };
        bgra.push(((four.map(part).iter().sum::<u32>() + 2) / 4) as u8);
    }
    Texture {
        width: width as u32,
        height: height as u32,
        bgra,
    }
}

/// With all smaller copies, down to a single texel.
fn upload_mips(device: &wgpu::Device, queue: &wgpu::Queue, texture: &Texture) -> wgpu::TextureView {
    let levels = texture.width.max(texture.height).max(1).ilog2() + 1;
    let mut all = texture.bgra.clone();
    let mut last = halved(texture);
    for _ in 1..levels {
        all.extend_from_slice(&last.bgra);
        last = halved(&last);
    }
    upload_levels(device, queue, texture, levels, &all)
}

fn upload_levels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &Texture,
    levels: u32,
    bytes: &[u8],
) -> wgpu::TextureView {
    let image = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: texture.width,
                height: texture.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        Default::default(),
        bytes,
    );
    image.create_view(&Default::default())
}

/// White: no shadow yet.
fn shadow_map(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: SHADOW_SIZE,
        height: SHADOW_SIZE,
        depth_or_array_layers: 1,
    };
    let map = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("shadow"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        },
        Default::default(),
        &[255; (SHADOW_SIZE * SHADOW_SIZE * 4) as usize],
    );
    map.create_view(&Default::default())
}

/// `kind` names the functions of `model.wgsl`.
struct Model<'a> {
    device: &'a wgpu::Device,
    shader: &'a wgpu::ShaderModule,
    layout: &'a wgpu::PipelineLayout,
    quads: &'a effect::Kit,
    samples: u32,
}

impl Model<'_> {
    fn pipeline(
        &self,
        kind: &str,
        cull: Option<wgpu::Face>,
        blend: Blend,
        depth: Option<Depth>,
    ) -> wgpu::RenderPipeline {
        let &Self {
            device,
            shader,
            layout,
            samples,
            ..
        } = self;
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(kind),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(&format!("{kind}_vertex")),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_SIZE as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm8x4, 4 => Float32x3, 5 => Uint8x4
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: depth.map(|depth| wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth.write && depth.test),
                    depth_compare: Some(match depth.test {
                        true => wgpu::CompareFunction::LessEqual,
                        false => wgpu::CompareFunction::Always,
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(&format!("{kind}_fragment")),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: blend_state(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn pipelines(&self) -> Pipelines {
        let fills = (0..40).map(|i| {
            let cull = Some(wgpu::Face::Back).filter(|_| i & 1 != 0);
            let depth = Depth {
                test: i & 4 != 0,
                write: i & 2 != 0,
            };
            self.pipeline("fill", cull, BLENDS[i >> 3], Some(depth))
        });
        // Only the far side is drawn, so just its rim shows around the model.
        let depth = Depth {
            test: true,
            write: true,
        };
        let front = Some(wgpu::Face::Front);
        let outline = self.pipeline("outline", front, Blend::Alpha, Some(depth));
        Pipelines {
            samples: self.samples,
            fills: fills.collect(),
            outline,
            quads: self.quads.pipelines(self.device, self.samples),
        }
    }
}

/// Pipeline and picture of the round shadows, states as in `0x8eaed0`.
fn round_shadow(
    device: &wgpu::Device,
    picture: &wgpu::TextureView,
) -> (wgpu::RenderPipeline, wgpu::BindGroup) {
    let shader = device.create_shader_module(wgpu::include_wgsl!("round.wgsl"));
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("round shadow"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("corner"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 24,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2],
            })],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("spot"),
            compilation_options: Default::default(),
            targets: &[Some(COLOR_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(picture),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    (pipeline, group)
}

impl Renderer {
    /// `ramp` is `toon.bmp`: brightness by how much a surface faces the light. `spot` is `shadow.tga`, the round shadow.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, ramp: &Texture, spot: &Texture) -> Self {
        use wgpu::{BufferBindingType::Storage, BufferBindingType::Uniform, ShaderStages};
        let both = ShaderStages::VERTEX_FRAGMENT;
        let image = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries,
            })
        };
        let camera_layout = layout(&[
            layout_entry(0, both, buffer_type(Uniform)),
            layout_entry(1, ShaderStages::FRAGMENT, image),
            layout_entry(2, both, image),
        ]);
        let bones_layout = layout(&[layout_entry(
            0,
            ShaderStages::VERTEX,
            buffer_type(Storage { read_only: true }),
        )]);
        let material_layout = layout(&[
            layout_entry(0, both, buffer_type(Uniform)),
            layout_entry(1, ShaderStages::FRAGMENT, image),
            layout_entry(2, ShaderStages::FRAGMENT, sampler),
            layout_entry(3, ShaderStages::FRAGMENT, sampler),
            layout_entry(4, ShaderStages::FRAGMENT, image),
        ]);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[
                Some(&camera_layout),
                Some(&bones_layout),
                Some(&material_layout),
            ],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("model.wgsl"));
        let ramp = upload_texture(&device, &queue, ramp);
        let camera = |shadow_map: &wgpu::TextureView| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("camera"),
                size: CAMERA_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let entries = [
                buffer.as_entire_binding(),
                wgpu::BindingResource::TextureView(&ramp),
                wgpu::BindingResource::TextureView(shadow_map),
            ];
            let mut binding = 0..;
            let entries = entries.map(|resource| wgpu::BindGroupEntry {
                binding: binding.next().unwrap_or_default(),
                resource,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &camera_layout,
                entries: &entries,
            });
            (buffer, group)
        };
        let shadow_map = shadow_map(&device, &queue);
        let (main_camera, camera_group) = camera(&shadow_map);
        let (sky_camera, sky_camera_group) = camera(&shadow_map);
        let (clear_camera, clear_camera_group) = camera(&shadow_map);
        let white = Texture {
            width: 1,
            height: 1,
            bgra: vec![255; 4],
        };
        let white = upload_texture(&device, &queue, &white);
        // While the shadows are drawn their texture cannot be read; nothing reads this stand-in.
        let (shadow_camera, shadow_camera_group) = camera(&ramp);
        let spot = upload_texture(&device, &queue, spot);
        let (round, round_group) = round_shadow(&device, &spot);
        let quads = effect::Kit::new(&device, &camera_layout);
        let model = Model {
            device: &device,
            shader: &shader,
            layout: &pipeline_layout,
            quads: &quads,
            samples: 1,
        };
        Self {
            shadows: Shadows::Shape,
            mips: false,
            outlines: true,
            screen: model.pipelines(),
            plain: model.pipelines(),
            shadow: model.pipeline("shadow", Some(wgpu::Face::Back), Blend::Off, None),
            round,
            round_group,
            shader,
            pipeline_layout,
            quads,
            shadow_map,
            device,
            queue,
            white,
            camera: main_camera,
            camera_group,
            sky_camera,
            sky_camera_group,
            clear_camera,
            clear_camera_group,
            shadow_camera,
            shadow_camera_group,
            bones_layout,
            material_layout,
        }
    }

    /// How many samples a pixel has. The device must support it for [`COLOR_FORMAT`] and [`DEPTH_FORMAT`].
    pub fn set_samples(&mut self, samples: u32) {
        if samples != self.screen.samples {
            let model = Model {
                device: &self.device,
                shader: &self.shader,
                layout: &self.pipeline_layout,
                quads: &self.quads,
                samples,
            };
            self.screen = model.pipelines();
        }
    }

    fn buffer(&self, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let desc = wgpu::util::BufferInitDescriptor {
            label: None,
            contents,
            usage,
        };
        self.device.create_buffer_init(&desc)
    }

    fn sampler(&self, clamp: bool, nearest: bool) -> wgpu::Sampler {
        let address = match clamp {
            true => wgpu::AddressMode::ClampToEdge,
            false => wgpu::AddressMode::Repeat,
        };
        let filter = match nearest {
            true => wgpu::FilterMode::Nearest,
            false => wgpu::FilterMode::Linear,
        };
        self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: address,
            address_mode_v: address,
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        })
    }

    /// The model is invisible until [`Self::set_bones`] or [`Self::set_copies`] places it. Lower `order`s are drawn
    /// first. `room` is how many copies there can be; only a rigid mesh can have more than one.
    pub fn upload(&self, order: u32, mesh: &Mesh, cover: &Cover, room: usize) -> Drawable {
        let mut vertices = Vec::with_capacity(mesh.vertices.len() * VERTEX_SIZE);
        for v in &mesh.vertices {
            for f in v.position.iter().chain(&v.normal).chain(&v.uv) {
                vertices.extend_from_slice(&f.to_le_bytes());
            }
            vertices.extend_from_slice(&v.color);
            for f in v.weights {
                vertices.extend_from_slice(&f.to_le_bytes());
            }
            vertices.extend_from_slice(&[v.bones[0], v.bones[1], v.bones[2], 0]);
        }
        let indices: Vec<u8> = mesh.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
        let bones = self.buffer(
            &bone_bytes(std::iter::repeat_n(
                (Mat4::ZERO, 1.0),
                mesh.palette.len().max(room).max(1),
            )),
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let bones_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.bones_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: bones.as_entire_binding(),
            }],
        });
        let image = match cover.mips {
            true => upload_mips(&self.device, &self.queue, cover.texture),
            false => upload_texture(&self.device, &self.queue, cover.texture),
        };
        let second = cover
            .second
            .map(|t| upload_texture(&self.device, &self.queue, t));
        let context = cover.context;
        let group = |pass: &Pass| {
            let uniform = self.buffer(
                &pass.uniform(cover.material),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            let image_sampler = self.sampler(pass.clamp, pass.nearest);
            let ramp_sampler = self.sampler(true, pass.nearest_ramp);
            let entries = [
                uniform.as_entire_binding(),
                wgpu::BindingResource::TextureView(&image),
                wgpu::BindingResource::Sampler(&image_sampler),
                wgpu::BindingResource::Sampler(&ramp_sampler),
                wgpu::BindingResource::TextureView(second.as_ref().unwrap_or(&self.white)),
            ];
            let mut binding = 0..;
            let entries = entries.map(|resource| wgpu::BindGroupEntry {
                binding: binding.next().unwrap_or_default(),
                resource,
            });
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.material_layout,
                entries: &entries,
            });
            (group, uniform)
        };
        let (fill, uniform) = group(&context.fill);
        Drawable {
            order,
            vertices: self.buffer(&vertices, wgpu::BufferUsages::VERTEX),
            indices: self.buffer(&indices, wgpu::BufferUsages::INDEX),
            index_count: mesh.indices.len() as u32,
            bones,
            bones_group,
            copies: 1,
            faint: 0,
            uniform,
            fill,
            outline: context.outline.as_ref().map(|pass| group(pass).0),
            context: context.clone(),
        }
    }

    /// `bones` is what [`pose::Pose::palette`] gives for the same mesh.
    pub fn set_bones(&self, drawable: &Drawable, bones: &[Mat4], alpha: f32) {
        let bytes = bone_bytes(bones.iter().map(|b| (*b, alpha)));
        self.queue.write_buffer(&drawable.bones, 0, &bytes);
    }

    /// Where the copies of a rigid mesh stand, and where those that one can see through, which have this `alpha`.
    /// Together they must not be more than there is room for.
    pub fn set_copies(&self, drawable: &mut Drawable, solid: &[Mat4], faint: &[Mat4], alpha: f32) {
        drawable.copies = (solid.len() + faint.len()) as u32;
        drawable.faint = faint.len() as u32;
        let all = solid.iter().map(|m| (*m, 1.0));
        let bytes = bone_bytes(all.chain(faint.iter().map(|m| (*m, alpha))));
        self.queue.write_buffer(&drawable.bones, 0, &bytes);
    }

    /// A square of size 1 in the plane of x and y, for any number of copies up to `room`. `color` is blue, green, red.
    pub fn flat(
        &self,
        picture: &Texture,
        context: &Context,
        [b, g, r]: [u8; 3],
        room: usize,
    ) -> Drawable {
        let corner = |x: f32, y: f32| Vertex {
            position: [x, y, 0.0],
            normal: [0.0, 0.0, -1.0],
            uv: [x + 0.5, 0.5 - y],
            color: [b, g, r, 255],
            weights: [1.0, 0.0, 0.0],
            bones: [0; 3],
        };
        let mesh = Mesh {
            name: Vec::new(),
            vertices: [(-0.5, 0.5), (0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)]
                .map(|(x, y)| corner(x, y))
                .into(),
            indices: vec![0, 1, 2, 0, 2, 3],
            palette: Vec::new(),
        };
        let material = attr::Material {
            node: Vec::new(),
            context: Vec::new(),
            textures: [const { Vec::new() }; 4],
            movement: Vec::new(),
            diffuse: [1.0; 4],
            ambient: [1.0; 4],
            specular: [0.0; 4],
            emissive: [0.0; 4],
            power: 0.0,
            visible: true,
        };
        let cover = Cover {
            texture: picture,
            second: None,
            material: &material,
            context,
            mips: false,
        };
        self.upload(0, &mesh, &cover, room)
    }

    /// Places copies that are each solid in their own way.
    pub fn set_flat(&self, drawable: &mut Drawable, copies: &[(Mat4, f32)]) {
        (drawable.copies, drawable.faint) = (copies.len() as u32, 0);
        let bytes = bone_bytes(copies.iter().copied());
        self.queue.write_buffer(&drawable.bones, 0, &bytes);
    }

    /// Whether a skinned mesh is drawn, and if it is see-through.
    pub fn show(&self, drawable: &mut Drawable, visible: bool, faint: bool) {
        drawable.copies = visible.into();
        drawable.faint = (visible && faint).into();
    }

    /// Moves the picture of a mesh over it, for water.
    pub fn move_picture(&self, drawable: &Drawable, offset: [f32; 2]) {
        let bytes = offset.map(f32::to_le_bytes);
        self.queue
            .write_buffer(&drawable.uniform, UV_OFFSET, bytes.as_flattened());
    }

    /// Gives a mesh another material than it was uploaded with, and moves its picture.
    pub fn repaint(&self, drawable: &Drawable, material: &attr::Material, offset: [f32; 2]) {
        let bytes = drawable.context.fill.uniform(material);
        self.queue.write_buffer(&drawable.uniform, 0, &bytes);
        self.move_picture(drawable, offset);
    }

    /// Clears `target` to black, as the client does, and draws the room, then all characters together. `shadow` is
    /// `view_projection` for the camera above, which draws the characters' shadows for the room of the next frame:
    /// the client is one frame late as well (`0x607d70`). `feet` is where the characters stand.
    #[allow(clippy::too_many_arguments)]
    pub fn draw<'a>(
        &self,
        target: &wgpu::Texture,
        view_projection: Mat4,
        shadow: Mat4,
        outline: f32,
        room: &'a [Drawable],
        characters: impl Iterator<Item = &'a Drawable>,
        feet: &[Vec3],
    ) {
        self.set_camera(&self.camera, view_projection, shadow, outline, None, LIGHT);
        self.set_camera(&self.shadow_camera, shadow, shadow, 0.0, None, LIGHT);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let characters: Vec<&Drawable> = characters.collect();
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let layers = [room.iter().collect(), characters.clone()].map(|d| self.layer(d));
        self.draw_layers(&mut encoder, target, &self.screen, clear, layers);
        self.draw_shadows(&mut encoder, &characters, shadow, feet);
        self.queue.submit([encoder.finish()]);
    }

    /// A map with everything in it. Unlike in a room, the shadows are those of this frame. `feet` is where the characters
    /// stand.
    pub fn draw_map(&self, target: &wgpu::Texture, view: &MapView, layers: Layers, feet: &[Vec3]) {
        let &MapView { shadow, .. } = view;
        let camera = |buffer, seen, fog| {
            self.set_camera(buffer, seen, shadow, view.outline, fog, view.light);
        };
        camera(&self.camera, view.view_projection, view.fog.as_ref());
        camera(&self.clear_camera, view.view_projection, None);
        camera(&self.sky_camera, view.sky, None);
        self.set_camera(&self.shadow_camera, shadow, shadow, 0.0, None, LIGHT);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let casting = [&layers.characters[..], &layers.fading].concat();
        self.draw_shadows(&mut encoder, &casting, shadow, feet);
        let [placed, free] = layers.objects;
        // The client draws what is see-through one object at a time, not mesh by mesh.
        let faint = [&placed, &free].map(|drawables| Layer {
            camera: &self.clear_camera_group,
            drawables: drawables.clone(),
            faint: true,
            quads: &[],
        });
        let [sky, sun, glare] = [layers.sky, layers.sun, layers.glare].map(|drawables| Layer {
            camera: &self.sky_camera_group,
            ..self.layer(drawables)
        });
        let weather = Layer {
            camera: &self.clear_camera_group,
            ..self.layer(layers.weather)
        };
        let solid = [
            layers.ground,
            layers.characters,
            placed,
            free,
            layers.fading,
            layers.over,
        ];
        let solid = solid.map(|drawables| self.layer(drawables));
        // Whether they come before or after the ground of the same pass was not traced.
        let models = layers.effects.into_iter();
        // No fog on them (`0x9a0d00`), which would light up what is black in them.
        let models = models.map(|drawables| Layer {
            camera: &self.clear_camera_group,
            ..self.layer(drawables.iter().collect())
        });
        let quads = Layer {
            quads: layers.quads,
            ..self.layer(Vec::new())
        };
        let effects = models.chain([quads]);
        // The order of the client: effects, the light in the lens, weather, then what is see-through (`0x607d70`).
        let all = [sky, sun]
            .into_iter()
            .chain(solid)
            .chain(effects)
            .chain([glare, weather])
            .chain(faint);
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        self.draw_layers(&mut encoder, target, &self.screen, clear, all);
        self.queue.submit([encoder.finish()]);
    }

    fn layer<'a>(&'a self, drawables: Vec<&'a Drawable>) -> Layer<'a> {
        Layer {
            camera: &self.camera_group,
            drawables,
            faint: false,
            quads: &[],
        }
    }

    /// Draws a figure over the picture that is on `target`, without a shadow.
    pub fn draw_figure(
        &self,
        target: &wgpu::Texture,
        view_projection: Mat4,
        outline: f32,
        figure: &[Drawable],
    ) {
        self.set_camera(
            &self.camera,
            view_projection,
            view_projection,
            outline,
            None,
            LIGHT,
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let figure = self.layer(figure.iter().collect());
        let load = wgpu::LoadOp::Load;
        self.draw_layers(&mut encoder, target, &self.plain, load, [figure]);
        self.queue.submit([encoder.finish()]);
    }

    fn set_camera(
        &self,
        camera: &wgpu::Buffer,
        view_projection: Mat4,
        shadow: Mat4,
        outline: f32,
        fog: Option<&Fog>,
        light: Vec3,
    ) {
        let matrices = [view_projection, shadow].into_iter().flat_map(matrix_bytes);
        // `0x509da0`. Without any depth the fog is everywhere.
        let ([slope, base], bgra) = fog.map_or(([0.0, 1.0], [0; 4]), |f| {
            let depth = f.end - f.start;
            let line = match depth > 0.001 {
                true => [-1.0 / depth, f.end / depth],
                false => [0.0; 2],
            };
            (line, f.bgra)
        });
        let [b, g, r, _] = bgra.map(|c| f32::from(c) / 255.0);
        let rest = [outline, 0.0, slope, base, r, g, b, 1.0];
        let rest = rest.into_iter().chain(light.extend(0.0).to_array());
        let rest = rest.map(f32::to_le_bytes);
        let bytes: Vec<u8> = matrices.chain(rest.flatten()).collect();
        self.queue.write_buffer(camera, 0, &bytes);
    }

    /// One list after the other, each in the client's order.
    fn draw_layers<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        pipelines: &Pipelines,
        load: wgpu::LoadOp<wgpu::Color>,
        layers: impl IntoIterator<Item = Layer<'a>>,
    ) {
        let attachment = |format| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: target.size(),
                mip_level_count: 1,
                sample_count: pipelines.samples,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        };
        let depth = attachment(DEPTH_FORMAT);
        let target = target.create_view(&Default::default());
        let samples = (pipelines.samples > 1).then(|| attachment(COLOR_FORMAT));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: samples.as_ref().unwrap_or(&target),
                depth_slice: None,
                resolve_target: samples.as_ref().map(|_| &target),
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        for mut layer in layers {
            pass.set_bind_group(0, layer.camera, &[]);
            let list = &mut layer.drawables;
            list.retain(|d| !d.copies(layer.faint).is_empty());
            // As in `0x518900`, but that has the address of the context where this has its first place in the list,
            // and then compares the addresses of the textures.
            let contexts: Vec<&Context> = list.iter().map(|d| &d.context).collect();
            let first = |d: &Drawable| contexts.iter().position(|c| **c == d.context);
            list.sort_by_cached_key(|d| (d.order, first(d)));
            self.draw_sorted(&mut pass, pipelines, list, layer.faint);
            self.draw_quads(&mut pass, &pipelines.quads, layer.quads);
        }
    }

    /// As in `0x518a50`: neighbours with the same context all get its first pass, then its second.
    fn draw_sorted(
        &self,
        pass: &mut wgpu::RenderPass,
        pipelines: &Pipelines,
        drawables: &[&Drawable],
        faint: bool,
    ) {
        for same in drawables.chunk_by(|a, b| a.context == b.context) {
            let fill = &same[0].context.fill;
            pass.set_pipeline(&pipelines.fills[fill_index(fill)]);
            for d in same {
                d.draw(pass, &d.fill, faint);
            }
            if !self.outlines {
                continue;
            }
            pass.set_pipeline(&pipelines.outline);
            for d in same {
                if let Some(outline) = &d.outline {
                    d.draw(pass, outline, faint);
                }
            }
        }
    }

    /// Grey on white, `0x8efae0`.
    fn draw_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        characters: &[&Drawable],
        camera: Mat4,
        feet: &[Vec3],
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.shadow_map,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // The white rim keeps a shadow at the edge from being stretched over the rest of the floor.
        let inside = (SHADOW_SIZE - 2) as f32;
        pass.set_viewport(1.0, 1.0, inside, inside, 0.0, 1.0);
        pass.set_scissor_rect(1, 1, SHADOW_SIZE - 2, SHADOW_SIZE - 2);
        match self.shadows {
            Shadows::None => {}
            Shadows::Round if feet.is_empty() => {}
            Shadows::Round => {
                let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
                let spots = feet.iter().flat_map(|feet| {
                    [0, 1, 2, 0, 2, 3].map(|i| {
                        let (x, z): (f32, f32) = corners[i];
                        let place: Vec4 =
                            camera * (*feet + ROUND_SHADOW * Vec3::new(x, 0.0, z)).extend(1.0);
                        (place, [x * 0.5 + 0.5, 0.5 - z * 0.5])
                    })
                });
                let bytes: Vec<u8> = spots
                    .flat_map(|(place, uv)| place.to_array().into_iter().chain(uv))
                    .flat_map(f32::to_le_bytes)
                    .collect();
                pass.set_pipeline(&self.round);
                pass.set_bind_group(0, &self.round_group, &[]);
                let vertices = self.buffer(&bytes, wgpu::BufferUsages::VERTEX);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..feet.len() as u32 * 6, 0..1);
            }
            Shadows::Shape => {
                pass.set_bind_group(0, &self.shadow_camera_group, &[]);
                pass.set_pipeline(&self.shadow);
                for d in characters {
                    d.draw(&mut pass, &d.fill, false);
                }
            }
        }
    }
}

impl Drawable {
    fn copies(&self, faint: bool) -> std::ops::Range<u32> {
        let solid = self.copies - self.faint;
        match faint {
            true => solid..self.copies,
            false => 0..solid,
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass, material: &wgpu::BindGroup, faint: bool) {
        pass.set_bind_group(1, &self.bones_group, &[]);
        pass.set_bind_group(2, material, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count, 0, self.copies(faint));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_pictures_are_the_mean() {
        let picture = Texture {
            width: 2,
            height: 4,
            bgra: (0..32).collect(),
        };
        let half = halved(&picture);
        assert_eq!((half.width, half.height), (1, 2));
        assert_eq!(half.bgra, [6, 7, 8, 9, 22, 23, 24, 25]);
        let last = halved(&half);
        assert_eq!((last.width, last.height, last.bgra[0]), (1, 1, 14));
    }
}
