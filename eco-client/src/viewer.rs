//! The game window with the character select screen.

use crate::character::Wardrobe;
use crate::info::Texts;
use crate::online::{Dressed, Event, Online};
use crate::select::SelectScreen;
use crate::select_ui::{Action, Pose, SelectUi};
use crate::ui::Painter;
use eco_assets::tex::Texture;
use eco_protocol::login;
use eco_render::ui::TextureId;
use eco_render::{COLOR_FORMAT, Renderer};
use std::io::{Error, Result};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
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
    fn draw(&self, stage: &mut Stage) -> bool {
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
        stage.draw(&self.renderer, &frame.texture, self.scale());
        self.renderer.queue.present(frame);
        self.window.request_redraw();
        true
    }
}

/// How often a hidden window checks whether it can be seen again.
const HIDDEN_RETRY: Duration = Duration::from_millis(100);

/// Everything on the screen.
struct Stage {
    scene: SelectScreen,
    ui: SelectUi,
    painter: Painter,
    strip: TextureId,
}

impl Stage {
    fn load(
        wardrobe: &mut Wardrobe,
        data: &Path,
        characters: &[Dressed],
        can_delete: bool,
        renderer: &Renderer,
    ) -> Result<Self> {
        let mut painter = Painter::open(renderer, data)?;
        let ui = SelectUi::new(Texts::open(data)?, &names(characters), can_delete);
        Ok(Self {
            scene: SelectScreen::load(wardrobe, characters, ui.slot(), renderer)?,
            strip: painter.ui.add(&wardrobe.strip()?),
            painter,
            ui,
        })
    }

    fn update(&mut self, dt: f32, held: bool) -> Option<Action> {
        let pose = self.ui.pose();
        let slot = self.ui.slot();
        self.scene.update(dt, slot, pose);
        let confirmed = pose == Pose::Confirm && self.scene.confirmed(slot);
        self.ui.update(dt, confirmed, held, &self.painter.text)
    }

    /// The mouse button went down or up where the cursor is; `x` and `y` are that place from 0 to 1.
    fn mouse(&mut self, down: bool, x: f32, y: f32, aspect: f32) {
        if !down {
            if let Some(command) = self.ui.desktop.mouse_up() {
                self.ui.command(command, &self.painter.text);
            }
        } else if !self.ui.desktop.mouse_down()
            && self.ui.can_pick()
            && let Some(slot) = self.scene.pick(x, y, aspect)
        {
            self.ui.select(slot);
        }
    }

    fn key(&mut self, event: &KeyEvent, held: ModifiersState) {
        let shortcut = held.super_key() || held.control_key() && !held.alt_key();
        let command = match (&event.logical_key, event.state) {
            // A button is pressed once, however long the key is down (`0x9aa360`).
            (Key::Named(NamedKey::Enter | NamedKey::Escape), _) if event.repeat => None,
            (Key::Named(key), ElementState::Released) => self.ui.desktop.key_up(*key),
            (Key::Named(key), _) if *key != NamedKey::Space => {
                self.ui.desktop.key_down(*key, held.shift_key())
            }
            (_, ElementState::Pressed) if !shortcut => {
                self.ui.desktop.typed(event.text.as_deref().unwrap_or(""));
                None
            }
            _ => None,
        };
        if let Some(command) = command {
            self.ui.command(command, &self.painter.text);
        }
    }

    /// `scale`: how many pixels of the target one of the interface takes.
    fn draw(&mut self, renderer: &Renderer, target: &wgpu::Texture, scale: u32) {
        self.scene.draw(renderer, target);
        let (width, height) = self.ui.desktop.size;
        for x in (0..width).step_by(128) {
            for y in [0, height - 64] {
                let to = [x, y, x + 128, y + 64];
                let white = 0xFFFF_FFFF;
                self.painter
                    .ui
                    .picture(self.strip, to, [0, 0, 128, 64], white);
            }
        }
        self.ui.desktop.draw(&mut self.painter, &self.ui.fade);
        self.painter.ui.draw(target, scale);
    }
}

fn names(characters: &[Dressed]) -> Vec<&login::Character> {
    characters.iter().map(|(c, _)| c).collect()
}

struct Viewer<'a> {
    data: &'a Path,
    wardrobe: Wardrobe,
    characters: Vec<Dressed>,
    online: Option<Online>,
    /// When the last frame was drawn.
    last: Instant,
    screen: Option<(Screen, Stage)>,
    cursor: PhysicalPosition<f64>,
    held: bool,
    modifiers: ModifiersState,
    failure: Option<Error>,
}

impl Screen {
    /// The client has no scaling. Where the system wants everything twice as large, the interface follows, in whole
    /// steps so that its pixels stay sharp.
    fn scale(&self) -> u32 {
        self.window.scale_factor().round().max(1.0) as u32
    }

    fn fit(&self, stage: &mut Stage) {
        let size = [self.config.width, self.config.height].map(|n| n.div_ceil(self.scale()) as i32);
        stage.ui.resize(size[0], size[1]);
    }
}

impl Viewer<'_> {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(Screen, Stage)> {
        let screen = Screen::open(events, &self.wardrobe.ramp()?)?;
        let can_delete = self.online.as_ref().is_some_and(|o| o.local);
        let mut stage = Stage::load(
            &mut self.wardrobe,
            self.data,
            &self.characters,
            can_delete,
            &screen.renderer,
        )?;
        screen.fit(&mut stage);
        self.last = Instant::now();
        Ok((screen, stage))
    }

    /// One frame. False once there is nothing more to do.
    fn frame(&mut self, events: &ActiveEventLoop) -> Result<bool> {
        let Some((screen, stage)) = &mut self.screen else {
            return Ok(true);
        };
        for event in self.online.iter().flat_map(|o| o.events.try_iter()) {
            match event {
                // TODO: the window stands still for about a quarter of a second, mostly while it is black; load on
                // a thread once a screen has to go on meanwhile.
                Event::Characters(characters) => {
                    let slot = stage.ui.slot();
                    stage.scene = SelectScreen::load(
                        &mut self.wardrobe,
                        &characters,
                        slot,
                        &screen.renderer,
                    )?;
                    stage.ui.refresh(&names(&characters));
                    self.last = Instant::now();
                }
                Event::Deleted(code) => stage.ui.delete_result(code, &stage.painter.text),
                Event::Lost(e) => return Err(e),
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        match stage.update(dt, self.held) {
            Some(Action::Quit) => {
                println!("Selesai: keluar lewat tombol Cancel");
                return Ok(false);
            }
            Some(Action::Delete(slot, key)) => {
                if let Some(online) = &self.online {
                    // If the thread is gone, its last event says why.
                    let _ = online.send.send(login::delete_character(slot as u8, &key));
                }
            }
            None => {}
        }
        events.set_control_flow(match screen.draw(stage) {
            true => ControlFlow::Wait,
            false => ControlFlow::WaitUntil(now + HIDDEN_RETRY),
        });
        Ok(true)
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
        if matches!(event, WindowEvent::RedrawRequested) {
            let going = self.frame(events);
            if !matches!(going, Ok(true)) {
                self.failure = going.err();
                events.exit();
            }
            return;
        }
        let Some((screen, stage)) = &mut self.screen else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                println!("Selesai: window ditutup");
                events.exit();
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                (screen.config.width, screen.config.height) = (size.width, size.height);
                screen
                    .surface
                    .configure(&screen.renderer.device, &screen.config);
                screen.fit(stage);
                screen.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.held = state == ElementState::Pressed;
                let (width, height) = (screen.config.width as f32, screen.config.height as f32);
                let (x, y) = (self.cursor.x as f32 / width, self.cursor.y as f32 / height);
                stage.mouse(self.held, x, y, width / height);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                let at = [position.x, position.y].map(|n| (n / f64::from(screen.scale())) as i32);
                stage.ui.desktop.mouse_move(at[0], at[1]);
            }
            WindowEvent::CursorLeft { .. } => stage.ui.desktop.mouse_leave(),
            WindowEvent::ModifiersChanged(keys) => self.modifiers = keys.state(),
            WindowEvent::KeyboardInput { event, .. } => stage.key(&event, self.modifiers),
            _ => {}
        }
    }
}

/// Shows the account's characters; a bare male Emil without an account.
pub fn run(data: &Path, characters: Option<Vec<Dressed>>, online: Option<Online>) -> Result<()> {
    let mut viewer = Viewer {
        data,
        wardrobe: Wardrobe::open(data)?,
        characters: characters.unwrap_or_else(|| vec![(emil(), Vec::new())]),
        online,
        last: Instant::now(),
        screen: None,
        cursor: PhysicalPosition::default(),
        held: false,
        modifiers: ModifiersState::empty(),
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
        let named = |slot, name: &str, job, look| login::Character {
            slot,
            name: name.into(),
            job,
            level: 60,
            map_id: 10_023_000,
            ..look
        };
        let characters = [
            (named(0, "Lumeris", 0, look(2, 1)), DOMINION.to_vec()),
            (named(2, "Aragon", 3, look(0, 1)), EMIL.to_vec()),
        ];
        let data = Path::new("../../data");
        let mut stage = Stage::load(&mut wardrobe, data, &characters, true, &renderer).unwrap();
        stage.ui.resize(WIDTH as i32, HEIGHT as i32);
        let mut pictures = Vec::new();
        let mut picture = |stage: &mut Stage| {
            // The shadows come one frame late.
            stage.draw(&renderer, &target, 1);
            stage.draw(&renderer, &target, 1);
            let picture = read_back(&renderer, &target);
            pictures.extend_from_slice(&picture);
            picture
        };
        let wait = |stage: &mut Stage, seconds: usize| {
            (0..seconds * 60).for_each(|_| assert_eq!(stage.update(1.0 / 60.0, false), None));
        };
        let click = |stage: &mut Stage, x: i32, y: i32| {
            stage.ui.desktop.mouse_move(x, y);
            let part = |n: i32, all: u32| n as f32 / all as f32;
            for down in [true, false] {
                stage.mouse(down, part(x, WIDTH), part(y, HEIGHT), 4.0 / 3.0);
            }
        };
        let black = picture(&mut stage);
        wait(&mut stage, 2);
        let before = picture(&mut stage);
        click(&mut stage, 875, 300);
        assert_eq!(stage.ui.slot(), 2);
        wait(&mut stage, 3);
        let after = picture(&mut stage);
        // Delete, a key, and then the answer that it was wrong.
        click(&mut stage, 240, 730);
        stage.ui.desktop.typed("1234");
        wait(&mut stage, 1);
        let asking = picture(&mut stage);
        stage.ui.delete_result(-100, &stage.painter.text);
        picture(&mut stage);
        if let Some(path) = std::env::var_os("ECO_SNAPSHOT") {
            std::fs::write(path, pictures).unwrap();
        }
        let dark = |p: &[u8]| p.chunks(4).filter(|c| c[..3] == [0; 3]).count();
        assert!(dark(&black) > 0);
        assert!(dark(&before) < before.len() / 4 / 20, "{}", dark(&before));
        let changed =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(changed(&before, &after) > 10_000 && changed(&after, &asking) > 10_000);
        // The name of the character that is in front, in brown on the window's yellow.
        let brown = |p: &[u8]| {
            let rows = p.chunks(WIDTH as usize * 4).skip(448).take(14);
            let field = rows.flat_map(|row| row[110 * 4..245 * 4].chunks(4));
            field.filter(|c| c[..3] == [0x1F, 0x41, 0x86]).count()
        };
        assert!(brown(&before) > 5 && brown(&after) > 5);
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
