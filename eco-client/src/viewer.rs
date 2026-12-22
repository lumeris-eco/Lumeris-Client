//! Window that shows one character at a time: drag to turn it, scroll to zoom, left and right arrow for the next.

use crate::character::{Character, Wardrobe};
use eco_assets::tex::Texture;
use eco_protocol::login;
use eco_render::{COLOR_FORMAT, Drawable, Renderer};
use glam::camera::lh::proj::directx;
use glam::{Mat4, Quat, Vec3};
use std::io::{Error, Result};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{
    ElementState, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// Camera of the character creation screen: init `0x6616f0`, update `0x6641d0`, zoom `0x664460`. The camera only moves
/// back and forth; dragging turns the character.
struct Camera {
    /// 0 is near, 1 is far.
    zoom: f32,
    /// Degrees; at 0 the character faces the camera.
    turn: f32,
}

impl Camera {
    const START: Self = Self {
        zoom: 1.0,
        turn: 0.0,
    };

    fn view(&self) -> Mat4 {
        let eye = Vec3::new(0.0, 100.0, -400.0 - 400.0 * self.zoom);
        let target = Vec3::new(0.0, 70.0 + 50.0 * self.zoom, 0.0);
        let d = (eye - target).normalize();
        // Not aimed at the target: the client tilts by this instead.
        let (sin, cos) = (d.y * 0.5).sin_cos();
        let tilt = Quat::from_xyzw(d.z * sin, 0.0, -d.x * sin, cos);
        Mat4::from_rotation_translation(tilt, eye).inverse()
    }

    /// The field of view is 30 degrees across, whatever the window's shape (`0x431848`).
    fn projection(aspect: f32) -> Mat4 {
        let across = 30f32.to_radians();
        let down = 2.0 * ((across / 2.0).tan() / aspect).atan();
        directx::perspective(down, aspect, 100.0, 5000.0)
    }

    fn root(&self) -> Mat4 {
        Mat4::from_rotation_y(self.turn.to_radians())
    }
}

/// Adapter, device and queue; `surface` must be able to show what they draw.
fn gpu(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
    ramp: &Texture,
) -> Result<(wgpu::Adapter, Renderer)> {
    let options = wgpu::RequestAdapterOptions {
        compatible_surface: surface,
        ..Default::default()
    };
    pollster::block_on(async {
        let adapter = instance
            .request_adapter(&options)
            .await
            .map_err(Error::other)?;
        let (device, queue) = adapter
            .request_device(&Default::default())
            .await
            .map_err(Error::other)?;
        Ok((adapter, Renderer::new(device, queue, ramp)))
    })
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    drawables: Vec<Drawable>,
}

impl Screen {
    fn open(events: &ActiveEventLoop, ramp: &Texture) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_title("ECO")
            .with_inner_size(LogicalSize::new(800, 600));
        let window = Arc::new(events.create_window(attributes).map_err(Error::other)?);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(window.clone())
            .map_err(Error::other)?;
        let (adapter, renderer) = gpu(&instance, Some(&surface), ramp)?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| Error::other("layar tidak didukung"))?;
        config.format = COLOR_FORMAT;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&renderer.device, &config);
        Ok(Self {
            window,
            surface,
            config,
            renderer,
            drawables: Vec::new(),
        })
    }

    /// Changes which character [`Self::draw`] draws.
    fn show(&mut self, name: &str, character: &Character) {
        self.window.set_title(&format!("ECO - {name}"));
        self.drawables = character.upload(&self.renderer);
    }

    /// Draws and asks for the next frame. False if the window is hidden: then nothing would slow the loop down.
    fn draw(&self, camera: &Camera, character: &Character) -> bool {
        use wgpu::CurrentSurfaceTexture::{Lost, Occluded, Outdated, Suboptimal, Success};
        let frame = match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => frame,
            Outdated | Lost => {
                self.surface.configure(&self.renderer.device, &self.config);
                self.window.request_redraw();
                return true;
            }
            Occluded => return false,
            _ => {
                self.window.request_redraw();
                return true;
            }
        };
        let aspect = self.config.width as f32 / self.config.height as f32;
        let r = &self.renderer;
        character.place(r, &self.drawables, camera.root());
        let view = Camera::projection(aspect) * camera.view();
        r.draw(&frame.texture, view, &self.drawables);
        r.queue.present(frame);
        self.window.request_redraw();
        true
    }
}

/// How often a hidden window checks whether it can be seen again.
const HIDDEN_RETRY: Duration = Duration::from_millis(100);

struct Viewer {
    ramp: Texture,
    /// With their names; never empty.
    characters: Vec<(String, Character)>,
    shown: usize,
    camera: Camera,
    /// When the last frame was drawn.
    last: Instant,
    screen: Option<Screen>,
    dragging: bool,
    cursor: f64,
    /// Wheel steps since the last frame; a trackpad gives fractions.
    scrolled: f32,
    failure: Option<Error>,
}

impl ApplicationHandler for Viewer {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(screen)) = (cause, &self.screen) {
            screen.window.request_redraw();
        }
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match Screen::open(events, &self.ramp) {
            Ok(mut screen) => {
                let (name, character) = &self.characters[self.shown];
                screen.show(name, character);
                self.screen = Some(screen);
            }
            Err(e) => {
                self.failure = Some(e);
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(screen) = &mut self.screen else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let character = &mut self.characters[self.shown].1;
                character.advance(now.duration_since(self.last).as_secs_f32());
                self.last = now;
                // At most one step a frame, like the client.
                if self.scrolled.abs() >= 1.0 {
                    let zoom = self.camera.zoom + 0.1 * self.scrolled.signum();
                    self.camera.zoom = zoom.clamp(0.0, 1.0);
                    self.scrolled = 0.0;
                }
                events.set_control_flow(match screen.draw(&self.camera, character) {
                    true => ControlFlow::Wait,
                    false => ControlFlow::WaitUntil(now + HIDDEN_RETRY),
                });
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                (screen.config.width, screen.config.height) = (size.width, size.height);
                screen
                    .surface
                    .configure(&screen.renderer.device, &screen.config);
                screen.window.request_redraw();
            }
            // The client turns with the right button only; the left one is for trackpads.
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left | MouseButton::Right,
                ..
            } => self.dragging = state == ElementState::Pressed,
            WindowEvent::CursorMoved { position, .. } => {
                let x = position.x / screen.window.scale_factor();
                if self.dragging {
                    self.camera.turn += (self.cursor - x) as f32 * 0.5;
                }
                self.cursor = x;
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(key @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let count = self.characters.len();
                let step = if key == NamedKey::ArrowRight {
                    1
                } else {
                    count - 1
                };
                self.shown = (self.shown + step) % count;
                let (name, character) = &self.characters[self.shown];
                screen.show(name, character);
            }
            WindowEvent::MouseWheel { delta, .. } => match delta {
                MouseScrollDelta::LineDelta(_, y) if y != 0.0 => self.scrolled = y.signum(),
                MouseScrollDelta::LineDelta(..) => {}
                MouseScrollDelta::PixelDelta(PhysicalPosition { y, .. }) => {
                    self.scrolled += y as f32 / 40.0;
                }
            },
            _ => {}
        }
    }
}

/// Shows `looks`, each with the item ids it wears; without any, a bare male Emil.
pub fn run(data: &Path, looks: &[(login::Character, Vec<u32>)]) -> Result<()> {
    let mut wardrobe = Wardrobe::open(data)?;
    let emil = [(emil(), Vec::new())];
    let looks = if looks.is_empty() { &emil } else { looks };
    let mut characters = Vec::new();
    for (look, worn) in looks {
        match wardrobe.dress(look, worn) {
            Ok(character) => characters.push((look.name.clone(), character)),
            Err(e) => eprintln!("{} tidak bisa digambar: {e}", look.name),
        }
    }
    if characters.is_empty() {
        return Err(Error::other("tidak ada karakter yang bisa digambar"));
    }
    let mut viewer = Viewer {
        ramp: wardrobe.ramp()?,
        characters,
        shown: 0,
        camera: Camera::START,
        last: Instant::now(),
        screen: None,
        dragging: false,
        cursor: 0.0,
        scrolled: 0.0,
        failure: None,
    };
    let events = EventLoop::new().map_err(Error::other)?;
    events.run_app(&mut viewer).map_err(Error::other)?;
    viewer.failure.map_or(Ok(()), Err)
}

fn emil() -> login::Character {
    login::Character {
        name: "Emil".into(),
        hair_color: 50,
        wig: 0xFFFF,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::tests::{DOMINION, EMIL, look};

    const SIZE: u32 = 512;

    /// Draws into memory. Set `ECO_SNAPSHOT` to a file name to keep the pictures (raw BGRA, 512x512 each).
    #[test]
    fn characters_are_drawn_and_move() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let (_, renderer) = gpu(&instance, None, &wardrobe.ramp().unwrap()).unwrap();
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut all = Vec::new();
        // Meshes: body pieces, then face, hair and what is worn.
        for (look, worn, meshes) in [
            (emil(), &[][..], 6),
            (look(2, 1), &DOMINION, 12),
            (look(0, 1), &EMIL, 10),
        ] {
            let mut character = wardrobe.dress(&look, worn).unwrap();
            let drawables = character.upload(&renderer);
            let picture = |character: &Character, turn| {
                let camera = Camera { zoom: 1.0, turn };
                character.place(&renderer, &drawables, camera.root());
                renderer.draw(&target, Camera::projection(1.0) * camera.view(), &drawables);
                read_back(&renderer, &target)
            };
            let mut pictures: Vec<_> = [0.0, 90.0, 180.0]
                .map(|turn| picture(&character, turn))
                .into();
            character.advance(1.0);
            pictures.push(picture(&character, 0.0));
            all.push(pictures);
            assert!(drawables.len() >= meshes, "{}", drawables.len());
        }
        if let Some(path) = std::env::var_os("ECO_SNAPSHOT") {
            std::fs::write(path, all.concat().concat()).unwrap();
        }
        all.iter().for_each(|pictures| check(pictures));
        // Only the front shows the whites of the eyes, in the upper half of the picture.
        let white = |p: &[u8]| {
            let top = p[..p.len() / 2].chunks(4);
            top.filter(|c| c[..3].iter().all(|&v| v > 225)).count()
        };
        assert!(white(&all[0][0]) > white(&all[0][2]) + 5);
    }

    /// Front, side and back, and the front a second later.
    fn check(pictures: &[Vec<u8>]) {
        let background = &pictures[0][..4];
        let covered = |p: &[u8]| p.chunks(4).filter(|c| *c != background).count();
        let counts: Vec<_> = pictures.iter().map(|p| covered(p)).collect();
        // About as tall as the camera sees, and as wide from behind as from the front.
        assert!(counts.iter().all(|&c| c > 3_000), "{counts:?}");
        assert!(counts[0].abs_diff(counts[2]) < counts[0] / 10, "{counts:?}");
        // A second later it has moved, but not far.
        assert!(pictures[0] != pictures[3]);
        assert!(counts[0].abs_diff(counts[3]) < counts[0] / 10, "{counts:?}");
    }

    fn read_back(r: &Renderer, texture: &wgpu::Texture) -> Vec<u8> {
        let buffer = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (SIZE * SIZE * 4).into(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = r.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        r.queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    }
}
