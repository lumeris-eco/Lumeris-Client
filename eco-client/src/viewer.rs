//! The game window and what it shows in turn: the makers' logos, the login screen, the character select screen.
//!
//! From eco.exe: logos `0x75da20`, `0x75d8b0` and `0x75d730`, login pictures `0x75df60`, white behind both `0x54de00`.

use crate::character::{Wardrobe, need};
use crate::info::Texts;
use crate::login_ui::{self, LoginUi};
use crate::net::invalid;
use crate::online::{self, Dressed, Event, Online, Order};
use crate::select::SelectScreen;
use crate::select_ui::{Action, Pose, SelectUi};
use crate::settings::{self, Settings};
use crate::ui::{Command, Desktop, Painter};
use eco_assets::archive::Archive;
use eco_assets::tex::{Texture, parse_texture};
use eco_protocol::login;
use eco_render::ui::TextureId;
use eco_render::{COLOR_FORMAT, Renderer};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::slice::from_mut;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{
    ElementState, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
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
    fn open(events: &ActiveEventLoop, (width, height): (u32, u32), ramp: &Texture) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_title("ECO")
            .with_inner_size(LogicalSize::new(width, height));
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

const WHITE: u32 = 0xFFFF_FFFF;
/// The client counts 90 frames, however fast they come; here they are the frames of a 60 Hz screen.
const LOGOS_SECONDS: f32 = 1.5;

/// The pictures of the logo screen and of the login screen.
const ART: [&str; 6] = [
    "exe_BG.tga",
    "exe_LOGO_title.tga",
    "exe_LOGO_corporation.tga",
    "main_BG.TGA",
    "main_LOGO.TGA",
    "main_COPY.TGA",
];

/// Where they go in a window of this size. They are never scaled.
fn art_places(width: i32, height: i32) -> [(i32, i32); 6] {
    let (x, y) = (width / 2, height / 2);
    [
        (x, y - 244),
        (14, 25),
        (16, height - 127),
        (x - 408, y - 512),
        (10, 10),
        (width - 707, height - 37),
    ]
}

/// The character select screen.
struct Select {
    scene: SelectScreen,
    ui: SelectUi,
}

/// Everything on the screen.
struct Stage {
    painter: Painter,
    texts: Rc<Texts>,
    art: Vec<(TextureId, (i32, i32))>,
    strip: TextureId,
    /// Seconds left for the logos; None once the login screen has taken over.
    logos: Option<f32>,
    login: LoginUi,
    /// In front of the login screen while it is there.
    select: Option<Select>,
    /// Set once the account is in: whether the world runs on this computer.
    local: Option<bool>,
    /// The characters, until the screen is dark.
    arrived: Option<Vec<Dressed>>,
}

impl Stage {
    fn load(
        wardrobe: &mut Wardrobe,
        game: &Path,
        settings: Settings,
        renderer: &Renderer,
    ) -> Result<Self> {
        let data = game.join("data");
        let mut painter = Painter::open(renderer, &data)?;
        let texts = Rc::new(Texts::open(&data)?);
        let mut archive = Archive::open(&data.join("sprite/background/bg"))?;
        let mut art = Vec::new();
        for name in ART {
            let bytes = need(from_mut(&mut archive), name.as_bytes())?;
            let texture = parse_texture(&bytes).ok_or_else(|| invalid(format!("{name}: rusak")))?;
            let size = (texture.width as i32, texture.height as i32);
            art.push((painter.ui.add(&texture), size));
        }
        // Like the client, an empty list says enough.
        let servers = settings::servers(game).unwrap_or_else(|e| {
            eprintln!("server.lst: {e}");
            Vec::new()
        });
        let mut login = LoginUi::new(texts.clone(), settings, servers, &painter.text);
        // `0x923357`
        login.fade.show_in(0.3);
        Ok(Self {
            strip: painter.ui.add(&wardrobe.strip()?),
            painter,
            texts,
            art,
            logos: Some(LOGOS_SECONDS),
            login,
            select: None,
            local: None,
            arrived: None,
        })
    }

    fn resize(&mut self, width: i32, height: i32) {
        self.login.resize(width, height);
        if let Some(select) = &mut self.select {
            select.ui.resize(width, height);
        }
    }

    /// The windows that can be used now.
    fn desktop(&mut self) -> &mut Desktop {
        match &mut self.select {
            Some(select) => &mut select.ui.desktop,
            None => &mut self.login.desktop,
        }
    }

    /// Also for the screen behind, which may come back while the mouse rests.
    fn mouse_move(&mut self, x: i32, y: i32) {
        self.login.desktop.mouse_move(x, y);
        if let Some(select) = &mut self.select {
            select.ui.desktop.mouse_move(x, y);
        }
    }

    /// Something from the servers.
    fn event(&mut self, event: Event, wardrobe: &mut Wardrobe, renderer: &Renderer) -> Result<()> {
        match event {
            Event::Worlds(worlds) => self.login.worlds(worlds),
            Event::LoggedIn { local } => {
                self.local = Some(local);
                // Those of an earlier login may have come late.
                self.arrived = None;
                self.login.logged_in();
            }
            Event::Characters(characters) => match &mut self.select {
                // TODO: the window stands still for about a quarter of a second, mostly while it is black; load on
                // a thread once a screen has to go on meanwhile.
                Some(select) => {
                    let slot = select.ui.slot();
                    select.scene = SelectScreen::load(wardrobe, &characters, slot, renderer)?;
                    select.ui.refresh(&names(&characters));
                }
                None => self.arrived = Some(characters),
            },
            Event::Deleted(code) => {
                if let Some(select) = &mut self.select {
                    select.ui.delete_result(code, &self.painter.text);
                }
            }
            Event::Failed(failure) => {
                (self.local, self.arrived) = (None, None);
                let fade = self.select.take().map(|s| s.ui.fade);
                self.login.failed(failure, fade, &self.painter.text);
            }
        }
        Ok(())
    }

    /// The select screen, once the login screen is dark and the characters are there.
    fn enter(&mut self, wardrobe: &mut Wardrobe, renderer: &Renderer) -> Result<()> {
        if self.local.is_none() || self.login.fade.running() {
            return Ok(());
        }
        let Some(characters) = self.arrived.take() else {
            return Ok(());
        };
        let can_delete = self.local.take() == Some(true);
        let mut ui = SelectUi::new(self.texts.clone(), &names(&characters), can_delete);
        let (width, height) = self.login.desktop.size;
        ui.resize(width, height);
        ui.fade.white = self.login.fade.white;
        ui.desktop.cursor = self.login.desktop.cursor;
        let scene = SelectScreen::load(wardrobe, &characters, ui.slot(), renderer)?;
        self.select = Some(Select { scene, ui });
        self.login.close();
        Ok(())
    }

    fn update(&mut self, dt: f32, held: bool) -> Option<Order> {
        if let Some(Select { scene, ui }) = &mut self.select {
            let (pose, slot) = (ui.pose(), ui.slot());
            scene.update(dt, slot, pose);
            let confirmed = pose == Pose::Confirm && scene.confirmed(slot);
            return match ui.update(dt, confirmed, held, &self.painter.text)? {
                Action::Delete(slot, key) => {
                    Some(Order::Send(login::delete_character(slot as u8, &key)))
                }
                Action::Leave => {
                    self.select = None;
                    self.login.back(&self.painter.text);
                    Some(Order::Leave)
                }
            };
        }
        let Some(left) = &mut self.logos else {
            self.login.update(dt);
            return None;
        };
        let fade = &mut self.login.fade;
        fade.update(dt);
        let before = *left;
        *left -= dt;
        if before > 0.0 && *left <= 0.0 {
            fade.start(true);
            fade.white = true;
        } else if *left <= 0.0 && !fade.running() {
            fade.start(false);
            self.logos = None;
        }
        None
    }

    fn command(&mut self, command: Command) -> Option<login_ui::Action> {
        match &mut self.select {
            Some(select) => {
                select.ui.command(command, &self.painter.text);
                None
            }
            None => self.login.command(command),
        }
    }

    /// The mouse button went down or up where the cursor is; `x` and `y` are that place from 0 to 1.
    fn mouse(&mut self, down: bool, x: f32, y: f32, aspect: f32) -> Option<login_ui::Action> {
        if self.logos.is_some() {
            return None;
        }
        if !down {
            let command = self.desktop().mouse_up()?;
            return self.command(command);
        }
        if !self.desktop().mouse_down()
            && let Some(Select { scene, ui }) = &mut self.select
            && ui.can_pick()
            && let Some(slot) = scene.pick(x, y, aspect)
        {
            ui.select(slot);
        }
        None
    }

    fn key(&mut self, event: &KeyEvent, held: ModifiersState) -> Option<login_ui::Action> {
        if self.logos.is_some() {
            return None;
        }
        let shortcut = held.super_key() || held.control_key() && !held.alt_key();
        let command = match (&event.logical_key, event.state) {
            // A button is pressed once, however long the key is down (`0x9aa360`).
            (Key::Named(NamedKey::Enter | NamedKey::Escape), _) if event.repeat => None,
            (Key::Named(key), ElementState::Released) => self.desktop().key_up(*key),
            (Key::Named(key), _) if *key != NamedKey::Space => {
                self.desktop().key_down(*key, held.shift_key())
            }
            (_, ElementState::Pressed) if !shortcut => {
                self.desktop().typed(event.text.as_deref().unwrap_or(""));
                None
            }
            _ => None,
        };
        self.command(command?)
    }

    /// `scale`: how many pixels of the target one of the interface takes.
    fn draw(&mut self, renderer: &Renderer, target: &wgpu::Texture, scale: u32) {
        let (width, height) = self.login.desktop.size;
        let painter = &mut self.painter;
        if let Some(Select { scene, ui }) = &mut self.select {
            scene.draw(renderer, target);
            for x in (0..width).step_by(128) {
                for y in [0, height - 64] {
                    let to = [x, y, x + 128, y + 64];
                    painter.ui.picture(self.strip, to, [0, 0, 128, 64], WHITE);
                }
            }
            ui.desktop.draw(painter, &ui.fade);
        } else {
            painter.ui.fill([0, 0, width, height], WHITE);
            let shown = if self.logos.is_some() { 0..3 } else { 3..6 };
            let places = art_places(width, height);
            for (&(id, (w, h)), (x, y)) in self
                .art
                .iter()
                .zip(places)
                .take(shown.end)
                .skip(shown.start)
            {
                painter
                    .ui
                    .picture(id, [x, y, x + w, y + h], [0, 0, w, h], WHITE);
            }
            if self.logos.is_some() {
                self.login.fade.draw(painter, (width, height));
            } else {
                self.login.desktop.draw(painter, &self.login.fade);
            }
        }
        painter.ui.draw(target, scale);
    }
}

fn names(characters: &[Dressed]) -> Vec<&login::Character> {
    characters.iter().map(|(c, _)| c).collect()
}

struct Viewer {
    game: PathBuf,
    /// Taken once the window is open.
    settings: Option<Settings>,
    wardrobe: Wardrobe,
    online: Online,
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
        stage.resize(size[0], size[1]);
    }
}

impl Viewer {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(Screen, Stage)> {
        let Some(settings) = self.settings.take() else {
            return Err(Error::other("window sudah pernah dibuka"));
        };
        let screen = Screen::open(events, settings.size, &self.wardrobe.ramp()?)?;
        let mut stage = Stage::load(&mut self.wardrobe, &self.game, settings, &screen.renderer)?;
        screen.fit(&mut stage);
        self.last = Instant::now();
        Ok((screen, stage))
    }

    fn frame(&mut self, events: &ActiveEventLoop) -> Result<()> {
        let Some((screen, stage)) = &mut self.screen else {
            return Ok(());
        };
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.25);
        for event in self.online.events.try_iter() {
            stage.event(event, &mut self.wardrobe, &screen.renderer)?;
        }
        stage.enter(&mut self.wardrobe, &screen.renderer)?;
        // Loading does not count: the first frame after it would skip what is about to start.
        self.last = Instant::now();
        if let Some(order) = stage.update(dt, self.held) {
            send(&self.online, order)?;
        }
        events.set_control_flow(match screen.draw(stage) {
            true => ControlFlow::Wait,
            false => ControlFlow::WaitUntil(now + HIDDEN_RETRY),
        });
        Ok(())
    }

    fn act(&mut self, events: &ActiveEventLoop, action: Option<login_ui::Action>) {
        match action {
            Some(login_ui::Action::Order(order)) => {
                if let Err(e) = send(&self.online, order) {
                    self.failure = Some(e);
                    events.exit();
                }
            }
            Some(login_ui::Action::Quit) => {
                println!("Selesai: keluar lewat tombol Exit");
                events.exit();
            }
            None => {}
        }
    }
}

fn send(online: &Online, order: Order) -> Result<()> {
    let gone = |_| Error::other("thread jaringan berhenti");
    online.orders.send(order).map_err(gone)
}

impl ApplicationHandler for Viewer {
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
            if let Err(e) = self.frame(events) {
                self.failure = Some(e);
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
                let action = stage.mouse(self.held, x, y, width / height);
                self.act(events, action);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                let at = [position.x, position.y].map(|n| (n / f64::from(screen.scale())) as i32);
                stage.mouse_move(at[0], at[1]);
            }
            WindowEvent::CursorLeft { .. } => stage.mouse_move(-1, -1),
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(by) => by.y as f32,
                };
                // One row at a time, as in the client.
                if up != 0.0 {
                    stage.desktop().wheel(-up.signum() as isize);
                }
            }
            WindowEvent::ModifiersChanged(keys) => self.modifiers = keys.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                let action = stage.key(&event, self.modifiers);
                self.act(events, action);
            }
            _ => {}
        }
    }
}

/// `game`: the folder of the original, with `data` and `server.lst`. `own`: this client's settings file.
pub fn run(game: &Path, own: PathBuf) -> Result<()> {
    let mut viewer = Viewer {
        wardrobe: Wardrobe::open(&game.join("data"))?,
        settings: Some(Settings::open(game, own)),
        game: game.to_owned(),
        online: online::start(),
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
        let own = std::env::temp_dir().join(format!("eco-viewer-{}", std::process::id()));
        let settings = Settings::open(Path::new("/nowhere"), own.clone());
        let mut stage =
            Stage::load(&mut wardrobe, Path::new("../.."), settings, &renderer).unwrap();
        stage.resize(WIDTH as i32, HEIGHT as i32);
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
            (0..seconds * 60).for_each(|_| assert!(stage.update(1.0 / 60.0, false).is_none()));
        };
        let click = |stage: &mut Stage, x: i32, y: i32| {
            stage.mouse_move(x, y);
            let part = |n: i32, all: u32| n as f32 / all as f32;
            for down in [true, false] {
                let action = stage.mouse(down, part(x, WIDTH), part(y, HEIGHT), 4.0 / 3.0);
                if let Some(login_ui::Action::Order(order)) = action {
                    return Some(order);
                }
            }
            None
        };
        // Logos, login, worlds, a refusal, and then the characters.
        wait(&mut stage, 1);
        let logos = picture(&mut stage);
        wait(&mut stage, 4);
        assert!(stage.logos.is_none());
        stage.desktop().typed("tester");
        click(&mut stage, 460, 680);
        stage.desktop().typed("rahasia");
        let login = picture(&mut stage);
        assert!(matches!(
            click(&mut stage, 468, 709),
            Some(Order::Login { .. })
        ));
        let world = |name: &str| login::ServerEntry {
            name: name.into(),
            addresses: vec![],
        };
        let worlds = vec![world("Lumeris"), world("Emil")];
        let mut tell =
            |stage: &mut Stage, event| stage.event(event, &mut wardrobe, &renderer).unwrap();
        tell(&mut stage, Event::Worlds(worlds));
        picture(&mut stage);
        tell(&mut stage, Event::Failed(online::Failure::Refused(-3)));
        picture(&mut stage);
        // White at the sides, and the two screens differ.
        assert_eq!(logos[..4], [255; 4]);
        assert_ne!(logos, login);
        tell(&mut stage, Event::LoggedIn { local: true });
        tell(&mut stage, Event::Characters(characters.to_vec()));
        wait(&mut stage, 2);
        stage.enter(&mut wardrobe, &renderer).unwrap();
        let slot = |stage: &Stage| stage.select.as_ref().unwrap().ui.slot();
        let black = picture(&mut stage);
        wait(&mut stage, 2);
        let before = picture(&mut stage);
        click(&mut stage, 875, 300);
        assert_eq!(slot(&stage), 2);
        wait(&mut stage, 3);
        let after = picture(&mut stage);
        // Delete, a key, and then the answer that it was wrong.
        click(&mut stage, 240, 730);
        stage.desktop().typed("1234");
        wait(&mut stage, 1);
        let asking = picture(&mut stage);
        stage
            .event(Event::Deleted(-100), &mut wardrobe, &renderer)
            .unwrap();
        picture(&mut stage);
        std::fs::remove_file(own).unwrap();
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
