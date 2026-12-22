//! Window with the character select screen: click a character, or go to the next slot with the left and right arrow.

use crate::character::Wardrobe;
use crate::select::SelectScreen;
use eco_assets::tex::Texture;
use eco_protocol::login;
use eco_render::{COLOR_FORMAT, Renderer};
use std::io::{Error, Result};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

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
        })
    }

    /// Draws and asks for the next frame. False if the window is hidden: then nothing would slow the loop down.
    fn draw(&self, scene: &SelectScreen) -> bool {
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
        scene.draw(&self.renderer, &frame.texture);
        self.renderer.queue.present(frame);
        self.window.request_redraw();
        true
    }
}

/// How often a hidden window checks whether it can be seen again.
const HIDDEN_RETRY: Duration = Duration::from_millis(100);

struct Viewer<'a> {
    wardrobe: Wardrobe,
    looks: &'a [(login::Character, Vec<u32>)],
    /// When the last frame was drawn.
    last: Instant,
    screen: Option<(Screen, SelectScreen)>,
    cursor: PhysicalPosition<f64>,
    failure: Option<Error>,
}

impl Viewer<'_> {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(Screen, SelectScreen)> {
        let screen = Screen::open(events, &self.wardrobe.ramp()?)?;
        let scene = SelectScreen::load(&mut self.wardrobe, self.looks, &screen.renderer)?;
        self.last = Instant::now();
        Ok((screen, scene))
    }
}

impl ApplicationHandler for Viewer<'_> {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some((screen, _))) = (cause, &self.screen) {
            screen.window.request_redraw();
        }
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        match self.open(events) {
            Ok(screen) => self.screen = Some(screen),
            Err(e) => {
                self.failure = Some(e);
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((screen, scene)) = &mut self.screen else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                scene.update(now.duration_since(self.last).as_secs_f32());
                self.last = now;
                events.set_control_flow(match screen.draw(scene) {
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
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (width, height) = (screen.config.width as f32, screen.config.height as f32);
                let (x, y) = (self.cursor.x as f32 / width, self.cursor.y as f32 / height);
                scene.click(x, y, width / height);
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor = position,
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(key @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => scene.step(key == NamedKey::ArrowRight),
            _ => {}
        }
    }
}

/// Shows `looks`, each with the item ids it wears; without any, a bare male Emil.
pub fn run(data: &Path, looks: &[(login::Character, Vec<u32>)]) -> Result<()> {
    let emil = [(emil(), Vec::new())];
    let looks = if looks.is_empty() { &emil } else { looks };
    let mut viewer = Viewer {
        wardrobe: Wardrobe::open(data)?,
        looks,
        last: Instant::now(),
        screen: None,
        cursor: PhysicalPosition::default(),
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

    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;

    /// Draws into memory. Set `ECO_SNAPSHOT` to a file name to keep the pictures (raw BGRA, 1024x768 each).
    #[test]
    fn select_screen_is_drawn_and_characters_change_places() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let (_, renderer) = gpu(&instance, None, &wardrobe.ramp().unwrap()).unwrap();
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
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
        let aragon = login::Character {
            slot: 2,
            ..look(0, 1)
        };
        let looks = [(look(2, 1), DOMINION.to_vec()), (aragon, EMIL.to_vec())];
        let mut scene = SelectScreen::load(&mut wardrobe, &looks, &renderer).unwrap();
        let picture = |scene: &SelectScreen| {
            // The shadows come one frame late.
            scene.draw(&renderer, &target);
            scene.draw(&renderer, &target);
            read_back(&renderer, &target)
        };
        scene.draw(&renderer, &target);
        let unshadowed = read_back(&renderer, &target);
        let before = picture(&scene);
        scene.click(875.0 / WIDTH as f32, 300.0 / HEIGHT as f32, 4.0 / 3.0);
        for _ in 0..30 {
            scene.update(1.0 / 60.0);
        }
        let during = picture(&scene);
        for _ in 0..150 {
            scene.update(1.0 / 60.0);
        }
        let after = picture(&scene);
        if let Some(path) = std::env::var_os("ECO_SNAPSHOT") {
            std::fs::write(path, [&*unshadowed, &before, &during, &after].concat()).unwrap();
        }
        // The room fills the whole window except for a few dark spots.
        let black = before.chunks(4).filter(|c| c[..3] == [0; 3]).count();
        assert!(black < before.len() / 4 / 20, "{black}");
        // Shadows only make the picture darker, and somewhere they do.
        let pairs = || unshadowed.iter().zip(&before);
        assert!(pairs().all(|(a, b)| a >= b) && pairs().any(|(a, b)| a > b));
        let changed =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(changed(&before, &during) > 10_000 && changed(&during, &after) > 10_000);
    }

    fn read_back(r: &Renderer, texture: &wgpu::Texture) -> Vec<u8> {
        let buffer = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (WIDTH * HEIGHT * 4).into(),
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
                    bytes_per_row: Some(WIDTH * 4),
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
