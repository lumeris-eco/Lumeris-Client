//! Draws what `eco-assets` reads. The original uses Direct3D 8; this uses wgpu with the same render states.

pub mod material;
pub mod pose;
pub mod ui;

use eco_assets::{attr, mrb::Mesh, tex::Texture};
use glam::Mat4;
use material::{Context, Pass};
use wgpu::util::DeviceExt;

/// Not sRGB: the client blends the stored values as they are.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// Width and height of the texture with the character shadows, `0x9745b0`.
const SHADOW_SIZE: u32 = 512;
/// Position, normal, UV, colour, weights and bones.
const VERTEX_SIZE: usize = 12 + 12 + 8 + 4 + 12 + 4;

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// See [`fill_index`].
    fills: Vec<wgpu::RenderPipeline>,
    outline: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    shadow_map: wgpu::TextureView,
    camera: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    /// The camera above the characters that draws `shadow_map`.
    shadow_camera: wgpu::Buffer,
    shadow_camera_group: wgpu::BindGroup,
    bones_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
}

/// A mesh on the GPU with its material.
pub struct Drawable {
    order: u32,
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

fn fill_index(cull_back: bool, blend: bool, depth_write: bool) -> usize {
    usize::from(cull_back) | usize::from(blend) << 1 | usize::from(depth_write) << 2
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        Default::default(),
        &texture.bgra,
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
        let pipeline = |kind: &str, cull_back, blend: bool, depth_write: Option<bool>| {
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
                    cull_mode: cull_back,
                    ..Default::default()
                },
                depth_stencil: depth_write.map(|write| wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(write),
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
                        blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let ramp = upload_texture(&device, &queue, ramp);
        let camera = |shadow_map: &wgpu::TextureView| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("camera"),
                size: 128,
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
        // While the shadows are drawn their texture cannot be read; nothing reads this stand-in.
        let (shadow_camera, shadow_camera_group) = camera(&ramp);
        let back = Some(wgpu::Face::Back);
        let fills = (0..8).map(|i| {
            let cull = back.filter(|_| i & 1 != 0);
            pipeline("fill", cull, i & 2 != 0, Some(i & 4 != 0))
        });
        Self {
            fills: fills.collect(),
            // Only the far side is drawn, so just its rim shows around the model.
            outline: pipeline("outline", Some(wgpu::Face::Front), true, Some(true)),
            shadow: pipeline("shadow", back, false, None),
            shadow_map,
            device,
            queue,
            camera: main_camera,
            camera_group,
            shadow_camera,
            shadow_camera_group,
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

    /// The model is invisible until [`Self::set_bones`] places it. Lower `order`s are drawn first.
    pub fn upload(
        &self,
        order: u32,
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
            order,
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

    /// Clears `target` to black, as the client does, and draws the room, then all characters together. `shadow` is
    /// `view_projection` for the camera above, which draws the characters' shadows for the room of the next frame:
    /// the client is one frame late as well (`0x607d70`).
    pub fn draw<'a>(
        &self,
        target: &wgpu::Texture,
        view_projection: Mat4,
        shadow: Mat4,
        room: &'a [Drawable],
        characters: impl Iterator<Item = &'a Drawable>,
    ) {
        let bytes = |m: [Mat4; 2]| m.into_iter().flat_map(matrix_bytes).collect::<Vec<_>>();
        self.queue
            .write_buffer(&self.camera, 0, &bytes([view_projection, shadow]));
        self.queue
            .write_buffer(&self.shadow_camera, 0, &bytes([shadow, shadow]));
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
        let mut room: Vec<&Drawable> = room.iter().collect();
        let mut characters: Vec<&Drawable> = characters.collect();
        for list in [&mut room, &mut characters] {
            // As in `0x518900`, but that has the address of the context where this has its first place in the list,
            // and then compares the addresses of the textures.
            let contexts: Vec<&Context> = list.iter().map(|d| &d.context).collect();
            let first = |d: &Drawable| contexts.iter().position(|c| **c == d.context);
            list.sort_by_cached_key(|d| (d.order, first(d)));
            self.draw_sorted(&mut pass, list);
        }
        drop(pass);
        self.draw_shadows(&mut encoder, &characters);
        self.queue.submit([encoder.finish()]);
    }

    /// As in `0x518a50`: neighbours with the same context all get its first pass, then its second.
    fn draw_sorted(&self, pass: &mut wgpu::RenderPass, drawables: &[&Drawable]) {
        for same in drawables.chunk_by(|a, b| a.context == b.context) {
            let fill = &same[0].context.fill;
            let index = fill_index(fill.cull_back, fill.blend, fill.depth_write);
            pass.set_pipeline(&self.fills[index]);
            for d in same {
                d.draw(pass, &d.fill);
            }
            pass.set_pipeline(&self.outline);
            for d in same {
                if let Some(outline) = &d.outline {
                    d.draw(pass, outline);
                }
            }
        }
    }

    /// Grey silhouettes on white, `0x8efae0` with `ShadowType` 2.
    fn draw_shadows(&self, encoder: &mut wgpu::CommandEncoder, characters: &[&Drawable]) {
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
        pass.set_bind_group(0, &self.shadow_camera_group, &[]);
        pass.set_pipeline(&self.shadow);
        for d in characters {
            d.draw(&mut pass, &d.fill);
        }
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
