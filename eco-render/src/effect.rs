//! Flat pictures of effects in the world: states `0x9c0640`, how they go over what is there `0x9c03b0`.

use crate::material::Blend;
use crate::{COLOR_FORMAT, DEPTH_FORMAT, Renderer, blend_state, layout_entry, upload_texture};
use eco_assets::tex::Texture;
use glam::Vec3;
use wgpu::ShaderStages;

/// A picture on the GPU.
#[derive(Clone, PartialEq)]
pub struct Picture(wgpu::BindGroup);

/// How a [`Quad`] is drawn.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    /// See [`eco_assets::spr::Sprite::blend`].
    pub blend: u8,
    /// The picture starts over at its edges.
    pub wrap: bool,
    pub smooth: bool,
}

pub struct Corner {
    pub at: Vec3,
    pub uv: [f32; 2],
    /// Red, green, blue, alpha.
    pub color: [f32; 4],
}

pub struct Quad {
    /// Around the edge.
    pub corners: [Corner; 4],
    pub picture: Picture,
    pub look: Look,
}

/// What all of them need.
pub(crate) struct Kit {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    picture_layout: wgpu::BindGroupLayout,
    /// By [`Look::wrap`], then [`Look::smooth`].
    samplers: [wgpu::BindGroup; 4],
}

impl Kit {
    pub fn new(device: &wgpu::Device, camera: &wgpu::BindGroupLayout) -> Self {
        let layout = |ty| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[layout_entry(0, ShaderStages::FRAGMENT, ty)],
            })
        };
        let picture_layout = layout(wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        });
        let sampler_layout = layout(wgpu::BindingType::Sampler(
            wgpu::SamplerBindingType::Filtering,
        ));
        let samplers = [0, 1, 2, 3].map(|i| {
            let address = match i & 1 != 0 {
                true => wgpu::AddressMode::Repeat,
                false => wgpu::AddressMode::ClampToEdge,
            };
            let filter = match i & 2 != 0 {
                true => wgpu::FilterMode::Linear,
                false => wgpu::FilterMode::Nearest,
            };
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            });
            bind(
                device,
                &sampler_layout,
                wgpu::BindingResource::Sampler(&sampler),
            )
        });
        Self {
            shader: device.create_shader_module(wgpu::include_wgsl!("effect.wgsl")),
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(camera), Some(&picture_layout), Some(&sampler_layout)],
                immediate_size: 0,
            }),
            picture_layout,
            samplers,
        }
    }

    pub fn pipelines(&self, device: &wgpu::Device, samples: u32) -> [wgpu::RenderPipeline; 4] {
        let pipeline = |fragment, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("corner"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 36,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x2, 2 => Float32x4
                        ],
                    })],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fragment),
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
        };
        [
            pipeline("blend_0", Blend::Alpha),
            pipeline("blend_1", Blend::Add),
            pipeline("blend_2", Blend::Alpha),
            pipeline("blend_1", Blend::Alpha),
        ]
    }
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resource: wgpu::BindingResource,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource,
        }],
    })
}

impl Renderer {
    pub fn picture(&self, texture: &Texture) -> Picture {
        let view = upload_texture(&self.device, &self.queue, texture);
        let resource = wgpu::BindingResource::TextureView(&view);
        Picture(bind(&self.device, &self.quads.picture_layout, resource))
    }

    pub(crate) fn draw_quads(
        &self,
        pass: &mut wgpu::RenderPass,
        pipelines: &[wgpu::RenderPipeline; 4],
        quads: &[Quad],
    ) {
        if quads.is_empty() {
            return;
        }
        let corners = quads
            .iter()
            .flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| &q.corners[i]));
        let floats = corners.flat_map(|c| c.at.to_array().into_iter().chain(c.uv).chain(c.color));
        let bytes: Vec<u8> = floats.flat_map(f32::to_le_bytes).collect();
        let vertices = self.buffer(&bytes, wgpu::BufferUsages::VERTEX);
        pass.set_vertex_buffer(0, vertices.slice(..));
        let mut first = 0;
        for same in quads.chunk_by(|a, b| a.look == b.look && a.picture == b.picture) {
            let Quad { picture, look, .. } = &same[0];
            pass.set_pipeline(&pipelines[usize::from(look.blend & 3)]);
            pass.set_bind_group(1, &picture.0, &[]);
            let sampler = usize::from(look.wrap) | usize::from(look.smooth) << 1;
            pass.set_bind_group(2, &self.quads.samplers[sampler], &[]);
            let next = first + same.len() as u32 * 6;
            pass.draw(first..next, 0..1);
            first = next;
        }
    }
}
