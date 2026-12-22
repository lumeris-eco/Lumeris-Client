//! Draws what `eco-assets` reads. The original uses Direct3D 8; this uses wgpu with the same render states.

pub mod material;
pub mod pose;

use eco_assets::{attr, mrb::Mesh, tex::Texture};
use glam::Mat4;
use material::{Context, Pass};
use wgpu::util::DeviceExt;

/// Not sRGB: the client blends the stored values as they are.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// Position, normal, UV, colour, weights and bones.
const VERTEX_SIZE: usize = 12 + 12 + 8 + 4 + 12 + 4;

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    fill: wgpu::RenderPipeline,
    fill_cull_back: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    camera: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    bones_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
}

/// A mesh on the GPU with its material.
pub struct Drawable {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    bones: wgpu::Buffer,
    bones_group: wgpu::BindGroup,
    context: Context,
    fill: wgpu::BindGroup,
    outline: Option<wgpu::BindGroup>,
}

fn matrix_bytes(m: Mat4) -> impl Iterator<Item = u8> {
    m.to_cols_array().into_iter().flat_map(f32::to_le_bytes)
}

/// `Bone` structs of the shader. The client's normals also use the inverse transpose (`0x522670`).
fn bone_bytes(bones: &[Mat4]) -> Vec<u8> {
    let each = bones
        .iter()
        .flat_map(|b| [*b, b.inverse().transpose()].map(matrix_bytes));
    each.flatten().collect()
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
    let image = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: texture.width,
                height: texture.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        Default::default(),
        &texture.bgra,
    );
    image.create_view(&Default::default())
}

impl Renderer {
    /// `ramp` is `toon.bmp`: brightness by how much a surface faces the light.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, ramp: &Texture) -> Self {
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
            layout_entry(0, ShaderStages::VERTEX, buffer_type(Uniform)),
            layout_entry(1, ShaderStages::FRAGMENT, image),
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
        let pipeline = |kind: &str, cull_mode| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(kind),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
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
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(&format!("{kind}_fragment")),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&upload_texture(
                        &device, &queue, ramp,
                    )),
                },
            ],
        });
        Self {
            fill: pipeline("fill", None),
            fill_cull_back: pipeline("fill", Some(wgpu::Face::Back)),
            // Only the far side is drawn, so just its rim shows around the model.
            outline: pipeline("outline", Some(wgpu::Face::Front)),
            device,
            queue,
            camera,
            camera_group,
            bones_layout,
            material_layout,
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

    /// The model is invisible until [`Self::set_bones`] places it.
    pub fn upload(
        &self,
        mesh: &Mesh,
        texture: &Texture,
        material: &attr::Material,
        context: &Context,
    ) -> Drawable {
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
            &bone_bytes(&vec![Mat4::ZERO; mesh.palette.len().max(1)]),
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
        let image = upload_texture(&self.device, &self.queue, texture);
        let group = |pass: &Pass| {
            let uniform = self.buffer(&pass.uniform(material), wgpu::BufferUsages::UNIFORM);
            let image_sampler = self.sampler(pass.clamp, pass.nearest);
            let ramp_sampler = self.sampler(true, pass.nearest_ramp);
            let entries = [
                uniform.as_entire_binding(),
                wgpu::BindingResource::TextureView(&image),
                wgpu::BindingResource::Sampler(&image_sampler),
                wgpu::BindingResource::Sampler(&ramp_sampler),
            ];
            let mut binding = 0..;
            let entries = entries.map(|resource| wgpu::BindGroupEntry {
                binding: binding.next().unwrap_or_default(),
                resource,
            });
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.material_layout,
                entries: &entries,
            })
        };
        Drawable {
            vertices: self.buffer(&vertices, wgpu::BufferUsages::VERTEX),
            indices: self.buffer(&indices, wgpu::BufferUsages::INDEX),
            index_count: mesh.indices.len() as u32,
            bones,
            bones_group,
            fill: group(&context.fill),
            outline: context.outline.as_ref().map(group),
            context: context.clone(),
        }
    }

    /// `bones` is what [`pose::Pose::palette`] gives for the same mesh.
    pub fn set_bones(&self, drawable: &Drawable, bones: &[Mat4]) {
        self.queue
            .write_buffer(&drawable.bones, 0, &bone_bytes(bones));
    }

    /// Clears `target` to black, as the client does, and draws in the given order.
    pub fn draw(&self, target: &wgpu::Texture, view_projection: Mat4, drawables: &[Drawable]) {
        let camera: Vec<u8> = matrix_bytes(view_projection).collect();
        self.queue.write_buffer(&self.camera, 0, &camera);
        let depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: target.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.create_view(&Default::default()),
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
        pass.set_bind_group(0, &self.camera_group, &[]);
        // As in `0x518a50`: all meshes of one context get its first pass, then its second.
        for (i, d) in drawables.iter().enumerate() {
            if drawables[..i].iter().any(|e| e.context == d.context) {
                continue;
            }
            let same = || drawables[i..].iter().filter(|e| e.context == d.context);
            pass.set_pipeline(match d.context.fill.cull_back {
                true => &self.fill_cull_back,
                false => &self.fill,
            });
            for e in same() {
                e.draw(&mut pass, &e.fill);
            }
            pass.set_pipeline(&self.outline);
            for e in same() {
                if let Some(outline) = &e.outline {
                    e.draw(&mut pass, outline);
                }
            }
        }
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}

impl Drawable {
    fn draw(&self, pass: &mut wgpu::RenderPass, material: &wgpu::BindGroup) {
        pass.set_bind_group(1, &self.bones_group, &[]);
        pass.set_bind_group(2, material, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count, 0, 0..1);
    }
}
