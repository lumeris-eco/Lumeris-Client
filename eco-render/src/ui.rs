//! Flat pictures over the finished scene: windows, text and fades. States as in `0x54eab0` and `0x516f30`: blended, no
//! depth, nearest texel. The client shifts by half a pixel for Direct3D 8 (`0x518040`); wgpu needs none.

use crate::material::Blend;
use crate::{COLOR_FORMAT, Renderer, blend_state, layout_entry, upload_texture};
use eco_assets::tex::Texture;
use wgpu::util::DeviceExt;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextureId(usize);

/// One white texel, for areas of a single colour.
const WHITE: TextureId = TextureId(0);

/// Left, top, right and bottom in pixels.
pub type Rect = [i32; 4];

struct Quad {
    texture: TextureId,
    to: Rect,
    from: Rect,
    color: u32,
    /// In radians, clockwise around its middle.
    turn: f32,
    /// Added to what is below it.
    glows: bool,
}

/// Collects quads until [`Self::draw`]; later ones are on top.
pub struct Ui {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Over what is there, and added to it.
    pipelines: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
    /// Nearest texel, and smooth.
    samplers: [wgpu::Sampler; 2],
    textures: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    quads: Vec<Quad>,
}

impl Ui {
    pub fn new(renderer: &Renderer) -> Self {
        let device = renderer.device.clone();
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let image = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                layout_entry(0, fragment, image),
                layout_entry(1, fragment, sampler),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("ui.wgsl"));
        let pipelines = [Blend::Alpha, Blend::Add].map(|blend| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("corner"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 20,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("texel"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: blend_state(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        }));
        let mut ui = Self {
            samplers: [true, false].map(|nearest| renderer.sampler(true, nearest)),
            queue: renderer.queue.clone(),
            device,
            pipelines,
            layout,
            textures: Vec::new(),
            quads: Vec::new(),
        };
        ui.add(&Texture {
            width: 1,
            height: 1,
            bgra: vec![255; 4],
        });
        ui
    }

    pub fn count(&self) -> usize {
        self.textures.len()
    }

    /// Forgets the pictures that came after the first `count`. Nobody may use their ids any more.
    pub fn truncate(&mut self, count: usize) {
        self.quads.clear();
        self.textures.truncate(count);
    }

    pub fn add(&mut self, texture: &Texture) -> TextureId {
        let view = upload_texture(&self.device, &self.queue, texture);
        self.add_view(view, false)
    }

    /// Like [`Self::add`], for a picture that is drawn in another size than its own.
    pub fn add_smooth(&mut self, texture: &Texture) -> TextureId {
        let view = upload_texture(&self.device, &self.queue, texture);
        self.add_view(view, true)
    }

    /// A picture to draw on, also with a [`Renderer`], and then to draw in any size.
    pub fn canvas(&mut self, width: u32, height: u32) -> (TextureId, wgpu::Texture) {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let id = self.add_view(texture.create_view(&Default::default()), true);
        (id, texture)
    }

    /// Puts another picture in the place of one from [`Self::add_smooth`].
    pub fn replace(&mut self, id: TextureId, texture: &Texture) {
        self.add_smooth(texture);
        self.textures.swap_remove(id.0);
    }

    fn add_view(&mut self, view: wgpu::TextureView, smooth: bool) -> TextureId {
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.samplers[usize::from(smooth)]),
                },
            ],
        });
        self.textures.push((view, group));
        TextureId(self.textures.len() - 1)
    }

    /// Replaces the part of a texture that starts at `x`, `y`.
    pub fn write(&self, id: TextureId, x: u32, y: u32, part: &Texture) {
        let mut to = self.textures[id.0].0.texture().as_image_copy();
        to.origin = wgpu::Origin3d { x, y, z: 0 };
        let size = wgpu::Extent3d {
            width: part.width,
            height: part.height,
            depth_or_array_layers: 1,
        };
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(part.width * 4),
            rows_per_image: None,
        };
        self.queue.write_texture(to, &part.bgra, layout, size);
    }

    /// Puts the texels `from` over the pixels `to`, multiplied by `color` (0xAARRGGBB).
    pub fn picture(&mut self, texture: TextureId, to: Rect, from: Rect, color: u32) {
        self.turned(texture, to, from, color, 0.0);
    }

    /// The same, turned clockwise around its middle by `turn` radians.
    pub fn turned(&mut self, texture: TextureId, to: Rect, from: Rect, color: u32, turn: f32) {
        self.quads.push(Quad {
            texture,
            to,
            from,
            color,
            turn,
            glows: false,
        });
    }

    /// Like [`Self::picture`], but added to what is below it.
    pub fn glow(&mut self, texture: TextureId, to: Rect, from: Rect, color: u32) {
        self.quads.push(Quad {
            texture,
            to,
            from,
            color,
            turn: 0.0,
            glows: true,
        });
    }

    pub fn fill(&mut self, to: Rect, color: u32) {
        self.picture(WHITE, to, [0, 0, 1, 1], color);
    }

    /// Draws everything collected since the last call over what is on `target`. A pixel of the interface is `scale`
    /// pixels wide.
    pub fn draw(&mut self, target: &wgpu::Texture, scale: u32) {
        let quads = std::mem::take(&mut self.quads);
        if quads.is_empty() {
            return;
        }
        let [width, height] =
            [target.width(), target.height()].map(|n| n as f32 / scale.max(1) as f32);
        let mut vertices = Vec::with_capacity(quads.len() * 6 * 20);
        for q in &quads {
            let image = self.textures[q.texture.0].0.texture();
            let (u, v) = (image.width() as f32, image.height() as f32);
            let middle = [0, 1].map(|i| (q.to[i] + q.to[i + 2]) as f32 / 2.0);
            let (sin, cos) = q.turn.sin_cos();
            for (x, y) in [(0, 1), (2, 1), (0, 3), (0, 3), (2, 1), (2, 3)] {
                let mut at = [q.to[x] as f32, q.to[y] as f32];
                if q.turn != 0.0 {
                    let [dx, dy] = [at[0] - middle[0], at[1] - middle[1]];
                    at = [
                        middle[0] + dx * cos - dy * sin,
                        middle[1] + dx * sin + dy * cos,
                    ];
                }
                for f in [
                    at[0] / width * 2.0 - 1.0,
                    1.0 - at[1] / height * 2.0,
                    q.from[x] as f32 / u,
                    q.from[y] as f32 / v,
                ] {
                    vertices.extend_from_slice(&f.to_le_bytes());
                }
                vertices.extend_from_slice(&q.color.to_le_bytes());
            }
        }
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ui"),
                contents: &vertices,
                usage: wgpu::BufferUsages::VERTEX,
            });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_vertex_buffer(0, vertices.slice(..));
        let mut start = 0;
        for run in quads.chunk_by(|a, b| (a.texture, a.glows) == (b.texture, b.glows)) {
            let end = start + run.len() as u32 * 6;
            pass.set_pipeline(&self.pipelines[usize::from(run[0].glows)]);
            pass.set_bind_group(0, &self.textures[run[0].texture.0].1, &[]);
            pass.draw(start..end, 0..1);
            start = end;
        }
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}
