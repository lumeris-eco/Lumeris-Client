//! The game window and what it shows in turn: the makers' logos, the login screen, the character select screen.
//!
//! From eco.exe: the window `0x552010`, slowing down `0x608cb0`, logos `0x75da20`, `0x75d8b0` and `0x75d730`, login pictures `0x75df60`, white behind both `0x54de00`.

use crate::actor::Loader;
use crate::character::{Cast, Wardrobe, need};
use crate::clipboard::{self, Edit};
use crate::corner::{Button, Corner, Hit};
use crate::create::{self, CreateScreen};
use crate::create_ui::{self, CreateUi, Lists, Shown};
use crate::field::{self, Field};
use crate::info::Texts;
use crate::loading::Loading;
use crate::login_ui::{self, LoginUi};
use crate::look::Tables;
use crate::menu::Rows;
use crate::net::invalid;
use crate::online::{self, Dressed, Event, Failure, Online, Order};
use crate::options::{MUSIC_VOLUME, Options, SOUND_VOLUME, VOICE_VOLUME};
use crate::options_ui::{self, Modes, OptionsUi, Outcome};
use crate::pointer::{self, Pointer};
use crate::select::{self, SelectScreen};
use crate::select_ui::{Action, Pose, SelectUi};
use crate::settings::{self, Settings};
use crate::sound::{self, Owner, Sound};
use crate::ui::{self, Command, Desktop, Fade, Painter, Tip};
use eco_assets::archive::Archive;
use eco_assets::tex::{Texture, parse_texture};
use eco_protocol::login;
use eco_protocol::map::{Me, News};
use eco_protocol::world::World;
use eco_render::ui::TextureId;
use eco_render::{COLOR_FORMAT, DEPTH_FORMAT, Renderer, Shadows};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::slice::from_mut;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{
    ElementState, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey};
use winit::monitor::MonitorHandle;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Window, WindowId};

/// Adapter, device and queue; `surface` must be able to show what they draw.
pub fn gpu(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
    wardrobe: &mut Wardrobe,
) -> Result<(wgpu::Adapter, Renderer)> {
    let (ramp, spot) = (wardrobe.ramp()?, wardrobe.spot()?);
    let options = wgpu::RequestAdapterOptions {
        compatible_surface: surface,
        ..Default::default()
    };
    pollster::block_on(async {
        let adapter = instance
            .request_adapter(&options)
            .await
            .map_err(Error::other)?;
        // Only for two samples in a pixel, which not everything can.
        let extra = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features() & extra,
                ..Default::default()
            })
            .await
            .map_err(Error::other)?;
        Ok((adapter, Renderer::new(device, queue, &ramp, &spot)))
    })
}

/// Samples in a pixel for `AntiAlias`: nothing in between if the wanted number does not work (`0x550aa0`).
fn samples(adapter: &wgpu::Adapter, anti_alias: i32) -> u32 {
    let works = |count: u32| {
        let formats = [COLOR_FORMAT, DEPTH_FORMAT];
        formats.iter().all(|&format| {
            let flags = adapter.get_texture_format_features(format).flags;
            flags.sample_count_supported(count)
        })
    };
    // Four are always there, two only with the feature that tells so.
    let two = adapter
        .features()
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    match anti_alias {
        1 if two && works(2) => 2,
        2 if works(4) => 4,
        _ => 1,
    }
}

/// Sizes for a window and for the full screen, and that of the screen itself, in the interface's pixels.
fn modes(monitor: Option<MonitorHandle>) -> (Modes, (u32, u32)) {
    let Some(monitor) = monitor else {
        return (Modes::default(), (u32::MAX, u32::MAX));
    };
    let size = monitor.size().to_logical::<u32>(monitor.scale_factor());
    let screen = (size.width, size.height);
    let sizes = monitor.video_modes().map(|m| m.size());
    let modes = Modes::new(sizes.map(|s| (s.width, s.height)), screen);
    (modes, screen)
}

/// Covers the whole screen with the window, or puts it back.
fn cover(window: &Window, on: bool) {
    // The usual way leaves the menu bar over the box in the corner when the mouse goes there.
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.set_borderless_game(true);
        window.set_simple_fullscreen(on);
    }
    #[cfg(not(target_os = "macos"))]
    window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
}

struct Screen {
    window: Arc<Window>,
    adapter: wgpu::Adapter,
    /// Size of the picture on the full screen; the system stretches it.
    full: Option<(u32, u32)>,
    /// Size that the window should get once it is back from the full screen.
    wanted: Option<(u32, u32)>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

impl Screen {
    fn open(
        events: &ActiveEventLoop,
        options: &mut Options,
        wardrobe: &mut Wardrobe,
    ) -> Result<Self> {
        let monitor = events
            .primary_monitor()
            .or_else(|| events.available_monitors().next());
        let (modes, screen) = modes(monitor);
        modes.check(options, screen);
        let (width, height) = options.window;
        // The client cuts off the frame that Windows gives it, and brings its own box to drag and close it.
        let attributes = Window::default_attributes()
            .with_title("ECO")
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(LogicalSize::new(width, height));
        let window = Arc::new(events.create_window(attributes).map_err(Error::other)?);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(window.clone())
            .map_err(Error::other)?;
        let (adapter, renderer) = gpu(&instance, Some(&surface), wardrobe)?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| Error::other("layar tidak didukung"))?;
        config.format = COLOR_FORMAT;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&renderer.device, &config);
        let mut screen = Self {
            window,
            adapter,
            full: None,
            wanted: None,
            surface,
            config,
            renderer,
        };
        screen.center(options.window);
        screen.set(options);
        Ok(screen)
    }

    fn center(&self, (width, height): (u32, u32)) {
        if let Some(monitor) = self.window.current_monitor() {
            let own = LogicalSize::new(width, height).to_physical::<i32>(monitor.scale_factor());
            let (at, all) = (monitor.position(), monitor.size());
            // The box in the corner must not end up under the menu bar.
            // Guess: its height with a notch, as winit does not tell.
            let bar = if cfg!(target_os = "macos") { 38.0 } else { 0.0 };
            let bar = (bar * monitor.scale_factor()) as i32;
            let x = at.x + ((all.width as i32 - own.width) / 2).max(0);
            let y = at.y + bar + ((all.height as i32 - bar - own.height) / 2).max(0);
            self.window.set_outer_position(PhysicalPosition::new(x, y));
        }
    }

    /// Follows the settings for the screen itself.
    fn set(&mut self, options: &Options) {
        self.renderer
            .set_samples(samples(&self.adapter, options.anti_alias()));
        let was_full = self.full.is_some();
        self.full = options.full_screen().then_some(options.full);
        if self.full.is_some() {
            if !was_full {
                cover(&self.window, true);
            }
            self.configure();
            return;
        }
        if was_full {
            cover(&self.window, false);
            self.wanted = Some(options.window);
        }
        let (width, height) = options.window;
        let now = self.window.inner_size();
        let now = now.to_logical::<u32>(self.window.scale_factor());
        if was_full || (now.width, now.height) != options.window {
            // The size may come at once or with an event.
            let _ = self
                .window
                .request_inner_size(LogicalSize::new(width, height));
            self.center(options.window);
        }
        self.configure();
    }

    /// Fits the picture to the window.
    fn configure(&mut self) {
        let size = self.window.inner_size();
        let (width, height) = self.full.unwrap_or((size.width, size.height));
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.renderer.device, &self.config);
        }
    }

    /// The window has another size.
    fn resized(&mut self) {
        if self.window.fullscreen().is_none()
            && let Some((width, height)) = self.wanted.take()
        {
            // It comes back from the full screen as it was before, not as it was asked for meanwhile.
            let _ = self
                .window
                .request_inner_size(LogicalSize::new(width, height));
            self.center((width, height));
        }
        self.configure();
    }

    /// Pixel of the picture under a place in the window.
    fn pixel(&self, at: PhysicalPosition<f64>) -> (f64, f64) {
        let size = self.window.inner_size();
        let part =
            |at: f64, own: u32, picture: u32| at / f64::from(own.max(1)) * f64::from(picture);
        (
            part(at.x, size.width, self.config.width),
            part(at.y, size.height, self.config.height),
        )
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
/// How far a touchpad moves for one notch of a wheel. A guess: the original has no touchpads.
const PIXELS_PER_NOTCH: f32 = 40.0;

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
    /// In front of it while a new character is made.
    create: Option<Create>,
}

/// The character creation screen.
struct Create {
    scene: CreateScreen,
    ui: CreateUi,
    /// Which way the wheel went since the last frame: one step in each, as in the client.
    wheel: f32,
    /// Where the mouse was when the figure was last turned with it.
    drag: Option<i32>,
    /// How it will look once the figures are loaded.
    wanted: Option<(Shown, Receiver<Result<Cast>>)>,
}

/// The windows that can be used now.
fn front<'a>(
    field: &'a mut Option<Field>,
    select: &'a mut Option<Select>,
    login: &'a mut Desktop,
) -> &'a mut Desktop {
    if let Some(field) = field {
        return &mut field.desktop;
    }
    match select {
        Some(Select {
            create: Some(create),
            ..
        }) => &mut create.ui.desktop,
        Some(select) => &mut select.ui.desktop,
        None => login,
    }
}

/// What the program has to do after a click or a key.
enum Act {
    Order(Order),
    Minimise,
    /// The mouse takes the window along.
    Drag,
    /// The settings for the screen itself have changed.
    Screen,
    Quit,
}

/// Everything on the screen.
struct Stage {
    corner: Corner,
    options: OptionsUi,
    tip: Tip,
    /// How many pictures the painter has for good.
    pictures: usize,
    painter: Painter,
    texts: Rc<Texts>,
    lists: Rc<Lists>,
    rows: Rc<Rows>,
    art: Vec<(TextureId, (i32, i32))>,
    strip: TextureId,
    sound: Sound,
    /// Seconds left for the logos; None once the login screen has taken over.
    logos: Option<f32>,
    login: LoginUi,
    /// In front of the login screen while it is there.
    select: Option<Select>,
    /// The map, instead of the characters.
    field: Option<Field>,
    /// What loads maps and those in them, while no map uses it.
    loader: Option<Loader>,
    tables: Rc<Tables>,
    /// For the map server.
    orders: Vec<Order>,
    shift: bool,
    loading: Loading,
    /// The loading screen is in front of everything but the box in the corner.
    is_loading: bool,
    /// Set when a new character is wanted: its slot.
    creating: Option<usize>,
    /// Set when the loading screen has to come.
    to_load: bool,
    /// Set once the account is in: whether the world runs on this computer.
    local: Option<bool>,
    /// The characters, until the screen is dark and their figures are loaded.
    arrived: Option<Vec<Dressed>>,
    casting: Option<Receiver<Result<Cast>>>,
    /// What the map server says before it says who the player is, such as all items.
    early: Vec<News>,
    /// Seconds of the server at login, and when that was.
    clock: Option<(u32, Instant)>,
    /// The picture of the mouse pointer and its size.
    drawn_pointer: Option<(TextureId, (i32, i32))>,
    /// The field that something is being pasted into.
    pasted: Option<(Command, Receiver<String>)>,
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
        let lists = Rc::new(Lists::open(&data)?);
        let rows = Rc::new(Rows::open(&data)?);
        let mut archive = Archive::open(&data.join("sprite/background/bg"))?;
        let mut art = Vec::new();
        for name in ART {
            let bytes = need(from_mut(&mut archive), name.as_bytes())?;
            let texture = parse_texture(&bytes).ok_or_else(|| invalid(format!("{name}: rusak")))?;
            let size = (texture.width as i32, texture.height as i32);
            art.push((painter.ui.add(&texture), size));
        }
        let count = texts.get("GAME_LOADING_BG_NUM");
        let loading = Loading::open(&data, count, &mut painter)?;
        // Like the client, an empty list says enough.
        let servers = settings::servers(game).unwrap_or_else(|e| {
            eprintln!("server.lst: {e}");
            Vec::new()
        });
        let sound = Sound::load(&data, settings.options.music());
        let mut login = LoginUi::new(texts.clone(), settings, servers, &painter.text);
        // `0x923357`
        login.fade.show_in(0.3);
        Ok(Self {
            corner: Corner::default(),
            options: OptionsUi::new(texts.clone()),
            tip: Tip::default(),
            drawn_pointer: None,
            pasted: None,
            strip: painter.ui.add(&wardrobe.strip()?),
            pictures: painter.ui.count(),
            painter,
            texts,
            lists,
            rows,
            art,
            sound,
            logos: Some(LOGOS_SECONDS),
            login,
            select: None,
            field: None,
            loader: Some(Loader::start(data)),
            tables: wardrobe.tables.clone(),
            orders: Vec::new(),
            shift: false,
            loading,
            is_loading: false,
            creating: None,
            to_load: false,
            local: None,
            arrived: None,
            casting: None,
            early: Vec::new(),
            clock: None,
        })
    }

    fn resize(&mut self, width: i32, height: i32) {
        // Windows stay where they were dragged if the screen only looks different.
        if self.login.desktop.size == (width, height) {
            return;
        }
        self.login.resize(width, height);
        if let Some(field) = &mut self.field {
            field.desktop.resize((width, height));
        }
        self.prepare_loading();
        if let Some(select) = &mut self.select {
            select.ui.resize(width, height);
            if let Some(create) = &mut select.create {
                create.ui.resize(width, height);
            }
        }
    }

    fn prepare_loading(&mut self) {
        let loader = self.field.as_ref().map(Field::loader);
        if let Some(loader) = loader.or(self.loader.as_ref()) {
            self.loading.prepare(self.login.desktop.size, loader);
        }
    }

    fn desktop(&mut self) -> &mut Desktop {
        front(&mut self.field, &mut self.select, &mut self.login.desktop)
    }

    fn create(&mut self) -> Option<&mut Create> {
        self.select.as_mut()?.create.as_mut()
    }

    /// The right button turns the figure of a new character as long as it is held, wherever the mouse is.
    fn right_button(&mut self, down: bool) {
        self.tip.hide();
        let x = self.login.desktop.cursor.0;
        if let Some(field) = self.field.as_mut().filter(|_| !self.is_loading) {
            field.right_button(down);
        }
        if let Some(create) = self.create() {
            create.drag = down.then_some(x);
        }
    }

    fn wheel(&mut self, up: f32) {
        self.desktop().wheel(-up.signum() as isize);
        self.follow();
        if let Some(field) = self.field.as_mut().filter(|_| !self.is_loading) {
            field.wheel(up);
        }
        if let Some(create) = self.create() {
            create.wheel = up;
        }
    }

    /// Also for the screen behind, which may come back while the mouse rests.
    fn mouse_move(&mut self, x: i32, y: i32) {
        self.login.desktop.mouse_move(x, y);
        if let Some(field) = &mut self.field {
            field.mouse_move(x, y);
        }
        if let Some(select) = &mut self.select {
            select.ui.desktop.mouse_move(x, y);
        }
        if let Some(create) = self.create() {
            create.ui.desktop.mouse_move(x, y);
            // That is where the mouse is said to be when it has left the window.
            if (x, y) != (-1, -1)
                && let Some(from) = &mut create.drag
            {
                let turn = (*from - x) as f32 * 0.5;
                *from = x;
                create.scene.turn(create.ui.figure(), turn.to_radians());
            }
        }
    }

    /// Something from the servers.
    fn event(&mut self, event: Event) {
        match event {
            Event::Worlds(worlds) => self.login.worlds(worlds),
            Event::Map(News::Me(me)) if self.field.is_none() => self.enter_field(*me),
            Event::Map(News::World(World::Clock(seconds))) => {
                self.clock = Some((seconds, Instant::now()));
                if let Some(field) = &mut self.field {
                    field.clock = self.clock;
                }
            }
            Event::Map(news) => {
                if let Some(field) = &mut self.field {
                    let actions = field.news(news, &self.tables);
                    self.obey(actions);
                } else {
                    self.early.push(news);
                }
            }
            Event::LoggedIn { local } => {
                self.local = Some(local);
                // Those of an earlier login may have come late.
                (self.arrived, self.casting) = (None, None);
                self.early.clear();
                // From a map it is dark already.
                if self.field.is_none() {
                    self.login.logged_in();
                }
            }
            // Otherwise nobody has asked for them.
            Event::Characters(characters) if self.select.is_some() || self.local.is_some() => {
                (self.arrived, self.casting) = (Some(characters), None);
            }
            Event::Characters(_) => {}
            Event::Created(code) => {
                if let Some(create) = self.select.as_mut().and_then(|s| s.create.as_mut()) {
                    create.ui.result(code, &self.painter.text);
                }
            }
            Event::Deleted(code) => {
                if let Some(select) = &mut self.select {
                    select.ui.delete_result(code, &self.painter.text);
                }
            }
            Event::Failed(failure) => {
                (self.local, self.arrived, self.casting) = (None, None, None);
                self.early.clear();
                self.creating = None;
                let mut fade = self.leave_field();
                (self.to_load, self.is_loading) = (false, false);
                if let Some(select) = self.leave_select() {
                    fade = Some(select.create.map_or(select.ui.fade, |c| c.ui.fade));
                }
                self.login.failed(failure, fade, &self.painter.text);
                self.prepare_loading();
            }
        }
    }

    /// The map instead of the characters. The screen is dark.
    fn enter_field(&mut self, me: Me) {
        let Some(loader) = self.loader.take() else {
            return;
        };
        let size = self.login.desktop.size;
        let window = self.desktop().take(options_ui::WINDOW);
        let mut field = Field::new(
            me,
            self.texts.clone(),
            self.lists.clone(),
            self.rows.clone(),
            loader,
            &self.tables,
            size,
        );
        let slot = self.select.as_ref().map_or(0, |s| s.ui.slot());
        let settings = &self.login.settings;
        let set = settings.macros.get(slot).map_or("", String::as_str);
        let old = settings.old_bar(slot).map(|text| crate::bar::read(&text));
        let old = old.unwrap_or_default();
        field.open_macros(settings.macro_folder(), slot, set, old, &self.tables);
        field.keep_memos(settings.memo_folder());
        let icons = settings.icons.get(slot).copied().unwrap_or((-1, false));
        field.wars.icons.open(settings.icon_folder(), slot, icons);
        field.details.side.closed = settings.no_partner;
        field.pets.talks.keep_in(settings.talks());
        field.hud.chat = settings.options.chat;
        field.bar.restore(settings.bar);
        field.remember(self.login.settings.places.clone());
        field.clock = self.clock;
        // They wait there until the map is loaded.
        for news in self.early.drain(..) {
            field.news(news, &self.tables);
        }
        field.desktop.cursor = self.login.desktop.cursor;
        if let Some(window) = window {
            field.desktop.put_behind(window);
        }
        // It is dark, and stays so until the map is shown.
        if let Some(select) = &mut self.select {
            field.fade = std::mem::take(&mut select.ui.fade);
        }
        (self.select, self.field) = (None, Some(field));
        (self.arrived, self.casting) = (None, None);
        self.to_load = true;
    }

    /// Gives how dark it was. The settings stay open.
    fn leave_field(&mut self) -> Option<Fade> {
        self.keep_places();
        let mut field = self.field.take()?;
        if let Some(window) = field.desktop.take(options_ui::WINDOW) {
            self.login.desktop.put_behind(window);
        }
        let mut fade = std::mem::take(&mut field.fade);
        if self.to_load || self.is_loading {
            fade.start(true);
        }
        self.loader = Some(field.into_loader());
        // The next field adds its own again, and so do the letters.
        let Painter {
            ui,
            text,
            small,
            tiny,
            ..
        } = &mut self.painter;
        ui.truncate(self.pictures);
        // It was one of them, and is made again.
        self.drawn_pointer = None;
        [text, small, tiny].into_iter().for_each(|t| t.forget());
        self.sound.silence();
        self.sound.play_music(sound::LOGIN_MUSIC);
        Some(fade)
    }

    /// Writes down where the windows of the map are.
    fn keep_places(&mut self) {
        let Some(field) = &mut self.field else { return };
        self.login.settings.places = field.desktop.keep();
        self.login.settings.no_partner = field.details.side.closed;
        if let Some(set) = self.login.settings.macros.get_mut(field.macros.slot) {
            field.macros.name().clone_into(set);
        }
        if let Some(icons) = self.login.settings.icons.get_mut(field.wars.icons.slot) {
            *icons = field.wars.icons.kept;
        }
        self.login.settings.options.chat = field.hud.chat;
        self.login.settings.bar = field.bar.kept();
        self.login.settings.save();
    }

    fn obey(&mut self, actions: impl IntoIterator<Item = field::Action>) {
        for action in actions {
            match action {
                field::Action::Send(packet) => self.orders.push(Order::Map(packet)),
                field::Action::Load => {
                    self.to_load = true;
                    self.sound.silence();
                }
                field::Action::Login(packet) => self.orders.push(Order::Send(packet)),
                field::Action::Music(id) => self.sound.play_music(id),
                field::Action::Leave => self.orders.push(Order::LeaveMap),
                field::Action::Sound(id) => self.sound.play(id),
                field::Action::Heard(id, level) => {
                    if self.login.settings.options.sound() && level.own > 0.0 {
                        self.sound.voice(id, Owner::Nobody, level, false);
                    }
                }
                field::Action::Script(script) => {
                    let on = self.login.settings.options.sound();
                    self.sound.obey(&script, on);
                }
                field::Action::Voice(voice) => self.sound.speak(voice, false),
                field::Action::Options => {
                    let desktop = front(&mut self.field, &mut self.select, &mut self.login.desktop);
                    let options = &self.login.settings.options;
                    self.options.toggle(desktop, options);
                }
            }
        }
    }

    /// The login screen again. The settings stay open.
    fn leave_select(&mut self) -> Option<Select> {
        self.select.as_ref()?;
        let window = self.desktop().take(options_ui::WINDOW);
        let select = self.select.take()?;
        if let Some(window) = window {
            self.login.desktop.put_behind(window);
        }
        self.sound.play_music(sound::LOGIN_MUSIC);
        Some(select)
    }

    /// The character select screen again, with the settings and a message if they are open.
    fn leave_create(&mut self) -> Option<&mut SelectUi> {
        let select = self.select.as_mut()?;
        let mut create = select.create.take()?;
        for id in [options_ui::WINDOW, ui::MESSAGE] {
            if let Some(window) = create.ui.desktop.take(id) {
                select.ui.desktop.open(window);
            }
        }
        // The client has one fade for all screens (`0x54d970`).
        select.ui.fade = std::mem::take(&mut create.ui.fade);
        Some(&mut select.ui)
    }

    fn enter_create(&mut self, slot: usize) {
        let Some(select) = &mut self.select else {
            return;
        };
        let size = self.login.desktop.size;
        let (texts, lists) = (self.texts.clone(), self.lists.clone());
        let mut ui = CreateUi::new(texts, lists, slot, size, &self.painter.text);
        ui.desktop.cursor = self.login.desktop.cursor;
        if let Some(window) = select.ui.desktop.take(options_ui::WINDOW) {
            ui.desktop.put_behind(window);
        }
        select.create = Some(Create {
            scene: CreateScreen::new(),
            ui,
            wheel: 0.0,
            drag: None,
            wanted: None,
        });
    }

    /// The figures of a new character change once the new ones are loaded.
    fn dress_create(&mut self, renderer: &Renderer) -> Result<()> {
        let create = self.select.as_mut().and_then(|s| s.create.as_mut());
        let (Some(create), Some(loader)) = (create, &self.loader) else {
            return Ok(());
        };
        if let Some(mut shown) = create.ui.changed() {
            // What was not shown yet still counts.
            shown.fresh |= create.wanted.take().is_some_and(|(before, _)| before.fresh);
            let room = create.scene.empty().then_some(create::ROOM);
            let looks = shown.looks.iter().cloned().map(Some).collect();
            create.wanted = Some((shown, loader.screen(room, looks)));
        }
        if let Some((shown, cast)) = &create.wanted
            && let Ok(cast) = cast.try_recv()
        {
            let (fresh, chosen) = (shown.fresh, create.ui.figure());
            create.scene.show(cast?, fresh, chosen, renderer);
            create.wanted = None;
        }
        Ok(())
    }

    /// The next screen, once the last one is dark and what it needs is there.
    fn enter(&mut self, renderer: &Renderer) -> Result<()> {
        if std::mem::take(&mut self.to_load) {
            let figure = self.login.settings.options.loading_model();
            self.loading.start(figure, &mut self.painter, renderer);
            self.is_loading = true;
        }
        if let Some(field) = self.field.as_mut().filter(|_| self.arrived.is_none()) {
            let mut actions = Vec::new();
            let received = field.receive(&self.tables, renderer, &mut actions);
            self.obey(actions);
            if let Err(e) = received {
                eprintln!("Map tidak bisa dibuka: {e}");
                self.orders = vec![Order::Leave];
                self.event(Event::Failed(Failure::NoMapServer));
                return Ok(());
            }
        }
        if let Some(slot) = self.creating.take() {
            self.enter_create(slot);
        }
        self.dress_create(renderer)?;
        let first = self.select.is_none();
        if first && (self.local.is_none() || self.field.is_none() && self.login.fade.running()) {
            return Ok(());
        }
        let loader = self.field.as_ref().map(Field::loader);
        let (Some(characters), Some(loader)) = (&self.arrived, loader.or(self.loader.as_ref()))
        else {
            return Ok(());
        };
        let casting = self.casting.get_or_insert_with(|| {
            loader.screen(Some(select::ROOM), SelectScreen::slots(characters))
        });
        let Ok(cast) = casting.try_recv() else {
            return Ok(());
        };
        let (cast, characters) = (cast?, self.arrived.take().unwrap_or_default());
        self.casting = None;
        if let Some(select) = &mut self.select {
            select.scene = SelectScreen::new(cast, select.ui.slot(), renderer)?;
            select.ui.refresh(&names(&characters));
            return Ok(());
        }
        let can_delete = self.local.take() == Some(true);
        self.leave_field();
        let mut ui = SelectUi::new(self.texts.clone(), &names(&characters), can_delete);
        let (width, height) = self.login.desktop.size;
        ui.resize(width, height);
        ui.fade.white = self.login.fade.white;
        ui.desktop.cursor = self.login.desktop.cursor;
        if let Some(window) = self.login.desktop.take(options_ui::WINDOW) {
            ui.desktop.put_behind(window);
        }
        let scene = SelectScreen::new(cast, ui.slot(), renderer)?;
        self.select = Some(Select {
            scene,
            ui,
            create: None,
        });
        self.login.close();
        self.sound.play_music(sound::SELECT_MUSIC);
        Ok(())
    }

    /// A sound that starts now goes on if they are switched off.
    fn play(&mut self, id: u32) {
        if self.login.settings.options.sound() {
            self.sound.play(id);
        }
    }

    /// The sound of a click or a key comes before what it does.
    fn play_click(&mut self) {
        if let Some(id) = self.desktop().sound.take() {
            self.play(id);
        }
    }

    fn update(&mut self, dt: f32, held: bool) -> Option<Order> {
        self.update_tip(dt);
        self.end_paste();
        let order = self.update_screen(dt, held);
        self.follow();
        // Moving a slider is heard at once, and undone without OK.
        let open = self.desktop().window(options_ui::WINDOW).is_some();
        let options = &self.login.settings.options;
        let volume = |place| match open {
            true => self.options.shown(place),
            false => options.get(place),
        };
        let (effects, music) = (volume(SOUND_VOLUME), volume(MUSIC_VOLUME));
        // Without voices they still go on, and can be heard once they are switched on (`0x62f2b0`).
        let voice = if options.voice() {
            volume(VOICE_VOLUME)
        } else {
            0
        };
        self.sound
            .update(dt, effects, options.music(), music, voice);
        let field = self.field.as_ref().filter(|_| options.sound());
        self.sound
            .hold(field.map_or(&[], |f| f.shows.effects.tones()));
        order
    }

    fn edit(&mut self, edit: Edit) {
        let desktop = self.desktop();
        let text = match edit {
            Edit::Paste => {
                self.pasted = desktop.typing().map(|field| (field, clipboard::paste()));
                return;
            }
            Edit::Copy => desktop.input().and_then(|input| input.selected()),
            Edit::Cut => desktop.input().and_then(|input| input.cut()),
        };
        desktop.follow();
        if let Some(text) = text {
            clipboard::copy(text);
        }
    }

    /// The clipboard has answered. By then something else may be typed in.
    fn end_paste(&mut self) {
        let Some((field, text)) = &self.pasted else {
            return;
        };
        let (field, text) = (*field, text.try_recv());
        if text == Err(TryRecvError::Empty) {
            return;
        }
        self.pasted = None;
        let lists = self.lists.clone();
        let desktop = self.desktop();
        if let (Ok(text), true) = (text, desktop.typing() == Some(field)) {
            desktop.paste(&text, |text| lists.forbids(text));
        }
    }

    fn update_tip(&mut self, dt: f32) {
        let on = self.login.settings.options.tips();
        let width = self.login.desktop.size.0;
        let desktop = front(&mut self.field, &mut self.select, &mut self.login.desktop);
        let cursor = desktop.cursor;
        let text = match self.corner.tip(width, cursor) {
            Some(_) if desktop.covered() => None,
            Some(key) => Some(self.texts.get(key)),
            None if self.is_loading => None,
            None => desktop.tip(),
        };
        self.tip.update(dt, text, cursor, on);
    }

    /// The settings window takes over what was done to it.
    fn follow(&mut self) {
        let desktop = front(&mut self.field, &mut self.select, &mut self.login.desktop);
        self.options.follow(desktop);
    }

    fn update_screen(&mut self, dt: f32, held: bool) -> Option<Order> {
        if self.is_loading {
            let field = self.field.as_ref();
            self.loading.white = field.is_some_and(|f| f.fade.way == 2);
            let ready = field.is_some_and(Field::ready);
            if self.loading.update(dt, ready) {
                self.is_loading = false;
                // `0x911850`
                self.corner.hiding = false;
                self.field.iter_mut().for_each(Field::show);
                self.prepare_loading();
            }
            return None;
        }
        if let Some(field) = &mut self.field {
            let ranges = self.login.settings.options.ranges();
            let (actions, sounds) = field.update(dt, &self.tables, ranges, &self.painter.text);
            self.obey(actions);
            sounds.into_iter().for_each(|id| self.play(id));
            if let Some(field) = &mut self.field {
                let on = self.login.settings.options.sound();
                field.sound(dt, &mut self.sound, on);
            }
            return None;
        }
        if self.create().is_some() {
            return self.update_create(dt);
        }
        if let Some(Select { scene, ui, .. }) = &mut self.select {
            let (pose, slot) = (ui.pose(), ui.slot());
            let sounds = scene.update(dt, slot, pose);
            if self.login.settings.options.sound() {
                sounds.into_iter().for_each(|id| self.sound.play(id));
            }
            let confirmed = pose == Pose::Confirm && scene.confirmed(slot);
            return match ui.update(dt, confirmed, held)? {
                Action::Delete(slot, key) => {
                    Some(Order::Send(login::delete_character(slot as u8, &key)))
                }
                Action::Create(slot) => {
                    self.creating = Some(slot);
                    None
                }
                Action::Play(slot) => Some(Order::Play(slot as u8)),
                Action::Leave => {
                    let select = self.leave_select();
                    self.login.back(&self.painter.text);
                    if let Some(select) = select
                        && select.ui.fade.covers()
                    {
                        self.login.fade = select.ui.fade;
                        self.login.fade.start(false);
                    }
                    Some(Order::Leave)
                }
            };
        }
        let Some(left) = &mut self.logos else {
            self.login.update(dt);
            return None;
        };
        self.login.desktop.update(dt);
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
            self.login.appear();
            self.sound.play_music(sound::LOGIN_MUSIC);
        }
        None
    }

    fn update_create(&mut self, dt: f32) -> Option<Order> {
        let on = self.login.settings.options.sound();
        let create = self.select.as_mut()?.create.as_mut()?;
        let Create {
            scene, ui, wheel, ..
        } = create;
        // It stays dark until the room is there.
        let dt = if scene.empty() { 0.0 } else { dt };
        // `0x6621d0`: two radians in a second.
        scene.turn(ui.figure(), ui.turning() * 2.0 * dt);
        if *wheel != 0.0 {
            scene.zoom(std::mem::take(wheel));
        }
        let sounds = scene.update(dt);
        sounds
            .into_iter()
            .filter(|_| on)
            .for_each(|id| self.sound.play(id));
        match ui.update(dt)? {
            create_ui::Action::Create(packet) => return Some(Order::Send(packet)),
            create_ui::Action::Play(slot) => {
                self.leave_create()?.select(slot);
                return Some(Order::Play(slot as u8));
            }
            create_ui::Action::Back => self.leave_create()?.uncreated(),
        }
        None
    }

    fn command(&mut self, command: Command) -> Option<Act> {
        if command.0 == options_ui::WINDOW {
            let desktop = front(&mut self.field, &mut self.select, &mut self.login.desktop);
            let settings = &mut self.login.settings;
            let outcome = self
                .options
                .command(command.1, desktop, &mut settings.options);
            if outcome != Outcome::Nothing {
                settings.save();
            }
            return (outcome == Outcome::Screen).then_some(Act::Screen);
        }
        if let Some(field) = &mut self.field {
            let actions = field.command(command, &self.tables, &self.painter.text);
            self.obey(actions);
            return None;
        }
        if let Some(select) = &mut self.select {
            match &mut select.create {
                Some(create) => create.ui.command(command, &self.painter.text),
                None => select.ui.command(command, &self.painter.text),
            }
            return None;
        }
        Some(match self.login.command(command)? {
            login_ui::Action::Order(order) => Act::Order(order),
            login_ui::Action::Quit => Act::Quit,
        })
    }

    /// Row and kind of the mouse pointer.
    fn pointer(&self) -> (usize, Option<usize>) {
        match &self.field {
            Some(field) if !self.is_loading => field.pointer(&self.tables),
            _ => (0, Some(pointer::PLAIN)),
        }
    }

    /// The mouse button went down or up where the cursor is; `x` and `y` are that place from 0 to 1.
    fn mouse(&mut self, down: bool, x: f32, y: f32, aspect: f32) -> Option<Act> {
        let width = self.login.desktop.size.0;
        let cursor = self.desktop().cursor;
        if !down {
            if self.corner.holds() {
                let button = self.corner.mouse_up(width, cursor)?;
                return self.corner_button(button);
            }
            let command = self.desktop().mouse_up();
            if let Some(field) = &mut self.field {
                field.release();
            }
            if self.is_loading {
                self.desktop().sound = None;
                return None;
            }
            self.play_click();
            self.follow();
            return self.command(command?);
        }
        self.tip.hide();
        if self.is_loading {
            // The box only moves the window then, wherever it is held (`0x5536b0`).
            let hit = self.corner.mouse_down(width, cursor);
            self.corner.release();
            return matches!(hit, Some(Hit::Box | Hit::Button)).then_some(Act::Drag);
        }
        match self.corner.mouse_down(width, cursor) {
            Some(Hit::Button) => return None,
            Some(Hit::Box) => return Some(Act::Drag),
            Some(Hit::Screenshot) => {
                self.play(sound::CLICK);
                self.corner.hiding = !self.corner.hiding;
                let hiding = self.corner.hiding;
                self.desktop().shelve(hiding);
                return None;
            }
            None => {}
        }
        self.desktop().shift = self.shift;
        let taken = self.desktop().mouse_down();
        self.follow();
        if taken {
            return None;
        }
        if let Some(field) = &mut self.field {
            field.press(self.shift);
            return None;
        }
        if let Some(Create {
            scene, ui, wanted, ..
        }) = self.create()
        {
            if ui.can_pick()
                && wanted.is_none()
                && let Some(race) = scene.pick(x, y, aspect)
                && race != ui.figure()
            {
                ui.choose(race);
                scene.choose(race);
            }
            return None;
        }
        if let Some(Select { scene, ui, .. }) = &mut self.select
            && ui.can_pick()
            && let Some(slot) = scene.pick(x, y, aspect)
        {
            ui.select(slot);
        }
        None
    }

    fn corner_button(&mut self, button: Button) -> Option<Act> {
        self.play(sound::CLICK);
        match button {
            Button::Minimise => Some(Act::Minimise),
            Button::Close => {
                self.login.settings.save();
                if let Some(field) = &mut self.field {
                    field.ask_to_leave();
                    return None;
                }
                Some(Act::Quit)
            }
            Button::Settings => {
                let desktop = front(&mut self.field, &mut self.select, &mut self.login.desktop);
                self.options.toggle(desktop, &self.login.settings.options);
                None
            }
        }
    }

    fn key(&mut self, event: &KeyEvent, held: ModifiersState) -> Option<Act> {
        if self.is_loading {
            // Whoever lets go of an arrow meanwhile does not walk on.
            if let (Some(field), Key::Named(key), ElementState::Released) =
                (&mut self.field, &event.logical_key, event.state)
            {
                field.key(*key, false);
            }
            return None;
        }
        if event.state.is_pressed()
            && let key = event.key_without_modifiers()
            && let Some(edit) = clipboard::edit(&key, held, self.login.settings.options.edits())
        {
            self.edit(edit);
            return None;
        }
        self.desktop().control = held.control_key();
        if let Some(field) = &mut self.field
            && event.state.is_pressed()
            && !event.repeat
            && !held.super_key()
        {
            // Alt makes other letters on some computers.
            let key = event.key_without_modifiers();
            let (control, alt) = (held.control_key(), held.alt_key());
            let text = &self.painter.text;
            if let Some(actions) = field.short_key(&key, control, alt, &self.tables, text) {
                self.obey(actions);
                return None;
            }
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
                let letters = event.text.as_deref().unwrap_or("");
                if let Some(field) = &mut self.field
                    && letters.contains(|c: char| !c.is_control())
                {
                    if event.location == KeyLocation::Numpad
                        && letters.contains(|c: char| c.is_ascii_digit())
                    {
                        field.pad();
                    }
                    field.begin_line(letters);
                }
                self.desktop().typed(event.text.as_deref().unwrap_or(""));
                None
            }
            _ => None,
        };
        self.play_click();
        let escape = event.logical_key == NamedKey::Escape && event.state.is_pressed();
        if escape && !event.repeat && !held.control_key() && !held.alt_key() {
            // `0x5536b0`.
            match &mut self.field {
                Some(field) => field.escape(),
                None => self.desktop().leave(),
            }
        }
        if let (Some(field), Key::Named(key)) = (&mut self.field, &event.logical_key) {
            field.key(*key, event.state.is_pressed());
        }
        self.command(command?)
    }

    /// `scale`: how many pixels of the target one of the interface takes.
    fn draw(&mut self, renderer: &Renderer, target: &wgpu::Texture, scale: u32) {
        let (width, height) = self.login.desktop.size;
        let painter = &mut self.painter;
        painter.alphas = self.login.settings.options.alphas();
        if self.is_loading {
            self.loading.draw(painter, renderer, (width, height));
        } else if let Some(field) = &mut self.field {
            let ranges = self.login.settings.options.ranges();
            field.draw_scene(renderer, target, ranges, &self.tables);
            field.draw_doll(renderer, painter);
            let options = &self.login.settings.options;
            field.draw(painter, options, &self.tables, self.corner.hiding);
        } else if let Some(Select { scene, ui, create }) = &mut self.select {
            let (desktop, fade) = match create {
                Some(create) => {
                    create.scene.draw(renderer, target);
                    (&create.ui.desktop, &create.ui.fade)
                }
                None => {
                    scene.draw(renderer, target);
                    (&ui.desktop, &ui.fade)
                }
            };
            for x in (0..width).step_by(128) {
                for y in [0, height - 64] {
                    let to = [x, y, x + 128, y + 64];
                    painter.ui.picture(self.strip, to, [0, 0, 128, 64], WHITE);
                }
            }
            desktop.draw(painter, fade);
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
            self.login.desktop.draw(painter, &self.login.fade);
        }
        self.tip.draw(painter, (width, height));
        self.corner
            .draw(painter, (width, height), self.login.desktop.cursor);
        // The system's own is hidden then (`0x8bc840`).
        let (x, y) = self.login.desktop.cursor;
        if let Some((id, (w, h))) = self.drawn_pointer
            && self.login.settings.options.named("SoftWareCursor") == 0
            && x >= 0
        {
            painter
                .ui
                .picture(id, [x, y, x + w, y + h], [0, 0, w, h], WHITE);
        }
        painter.ui.draw(target, scale);
    }

    /// Keeps the picture of the mouse pointer for when the client draws it itself.
    fn show_pointer(&mut self, picture: &Texture) {
        let ui = &mut self.painter.ui;
        let size = (picture.width as i32, picture.height as i32);
        let id = match self.drawn_pointer {
            Some((id, _)) => {
                ui.replace(id, picture);
                id
            }
            None => ui.add(picture),
        };
        self.drawn_pointer = Some((id, size));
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
    /// Frames since then, for how many there are in a second.
    counted: (u32, Instant),
    screen: Option<(Screen, Stage)>,
    cursor: PhysicalPosition<f64>,
    held: bool,
    /// What a touchpad has moved since the last whole notch.
    scrolled: f32,
    pointer: Pointer,
    modifiers: ModifiersState,
    failure: Option<Error>,
}

impl Screen {
    /// The client has no scaling. Where the system wants everything twice as large, the interface follows, in whole
    /// steps so that its pixels stay sharp.
    fn scale(&self) -> u32 {
        match self.full {
            Some(_) => 1,
            None => self.window.scale_factor().round().max(1.0) as u32,
        }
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
        let mut settings = settings;
        let screen = Screen::open(events, &mut settings.options, &mut self.wardrobe)?;
        let mut stage = Stage::load(&mut self.wardrobe, &self.game, settings, &screen.renderer)?;
        screen.fit(&mut stage);
        stage.sound.start();
        stage.options.modes = modes(screen.window.current_monitor()).0;
        self.last = Instant::now();
        Ok((screen, stage))
    }

    fn frame(&mut self, events: &ActiveEventLoop) -> Result<()> {
        let Some((screen, stage)) = &mut self.screen else {
            return Ok(());
        };
        let options = &stage.login.settings.options;
        screen.renderer.outlines = options.outlines();
        screen.renderer.mips = options.named("mipmap") == 0;
        let soft = options.named("SoftWareCursor") == 0;
        screen.window.set_cursor_visible(!soft);
        screen.renderer.shadows = match options.shadow() {
            0 => Shadows::None,
            1 => Shadows::Round,
            _ => Shadows::Shape,
        };
        let spare = options.frame_time() - self.last.elapsed().as_secs_f32();
        // Whole milliseconds, so that a screen that is as fast as the limit goes on at its own pace.
        std::thread::sleep(Duration::from_millis((spare.max(0.0) * 1000.0) as u64));
        self.counted.0 += 1;
        let seconds = self.counted.1.elapsed().as_secs_f32();
        if seconds >= 0.3 {
            stage.corner.fps = self.counted.0 as f32 / seconds;
            self.counted = (0, Instant::now());
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.25);
        for event in self.online.events.try_iter() {
            stage.event(event);
        }
        stage.enter(&screen.renderer)?;
        // Loading does not count: the first frame after it would skip what is about to start.
        self.last = Instant::now();
        let order = stage.update(dt, self.held);
        let (row, kind) = stage.pointer();
        let other = self.pointer.update(dt, row, kind);
        if let Some(picture) = self.pointer.picture()
            && (other.is_some() || stage.drawn_pointer.is_none())
        {
            stage.show_pointer(picture);
        }
        if let Some(picture) = other {
            screen
                .window
                .set_cursor(events.create_custom_cursor(picture));
        }
        if let Some(order) = order {
            send(&self.online, order)?;
        }
        for order in stage.orders.drain(..) {
            send(&self.online, order)?;
        }
        events.set_control_flow(match screen.draw(stage) {
            true => ControlFlow::Wait,
            false => ControlFlow::WaitUntil(now + HIDDEN_RETRY),
        });
        Ok(())
    }

    fn act(&mut self, events: &ActiveEventLoop, act: Option<Act>) {
        let Some((screen, stage)) = &mut self.screen else {
            return;
        };
        match act {
            Some(Act::Order(order)) => {
                if let Err(e) = send(&self.online, order) {
                    self.failure = Some(e);
                    events.exit();
                }
            }
            Some(Act::Minimise) => {
                // macOS does not minimise a window that covers the screen. It covers it again with the focus.
                if screen.full.is_some() {
                    cover(&screen.window, false);
                }
                screen.window.set_minimized(true);
            }
            Some(Act::Drag) if screen.full.is_none() => {
                // The system keeps the release of the button to itself.
                self.held = false;
                if let Err(e) = screen.window.drag_window() {
                    eprintln!("Window tidak bisa digeser: {e}");
                }
            }
            Some(Act::Screen) => {
                screen.set(&stage.login.settings.options);
                screen.fit(stage);
            }
            Some(Act::Quit) => {
                println!("Selesai: ditutup dari dalam game");
                events.exit();
            }
            Some(Act::Drag) | None => {}
        }
    }
}

fn send(online: &Online, order: Order) -> Result<()> {
    let gone = |_| Error::other("thread jaringan berhenti");
    online.orders.send(order).map_err(gone)
}

impl ApplicationHandler for Viewer {
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some((_, stage)) = &mut self.screen {
            stage.keep_places();
        }
        crate::files::settle();
    }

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
            WindowEvent::Focused(focused) => {
                stage.corner.inactive = !focused;
                if let Some(field) = stage.field.as_mut().filter(|_| !focused) {
                    field.lose_focus();
                }
                if focused && screen.full.is_some() {
                    cover(&screen.window, true);
                }
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                screen.resized();
                screen.fit(stage);
                screen.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => stage.right_button(state.is_pressed()),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Middle,
                ..
            } => stage.tip.hide(),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.held = state == ElementState::Pressed;
                let (width, height) = (screen.config.width as f32, screen.config.height as f32);
                let (x, y) = screen.pixel(self.cursor);
                let (x, y) = (x as f32 / width, y as f32 / height);
                let action = stage.mouse(self.held, x, y, width / height);
                self.act(events, action);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                let (x, y) = screen.pixel(position);
                let at = [x, y].map(|n| (n / f64::from(screen.scale())) as i32);
                stage.mouse_move(at[0], at[1]);
                stage.follow();
            }
            WindowEvent::CursorLeft { .. } => stage.mouse_move(-1, -1),
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, 0.0) => 0.0,
                    MouseScrollDelta::LineDelta(_, y) => y.signum() * y.abs().max(1.0).trunc(),
                    MouseScrollDelta::PixelDelta(by) => {
                        self.scrolled += by.y as f32 / PIXELS_PER_NOTCH;
                        let whole = self.scrolled.trunc();
                        self.scrolled -= whole;
                        whole
                    }
                };
                // One row at a time, as in the client.
                if up != 0.0 {
                    stage.wheel(up);
                }
            }
            WindowEvent::ModifiersChanged(keys) => {
                self.modifiers = keys.state();
                stage.shift = self.modifiers.shift_key();
                if let Some(field) = &mut stage.field {
                    field.modifiers(self.modifiers.control_key(), self.modifiers.alt_key());
                    field.shift(self.modifiers.shift_key());
                }
            }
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
        counted: (0, Instant::now()),
        screen: None,
        cursor: PhysicalPosition::default(),
        held: false,
        scrolled: 0.0,
        pointer: Pointer::open(&game.join("data"))?,
        modifiers: ModifiersState::empty(),
        failure: None,
    };
    let events = EventLoop::new().map_err(Error::other)?;
    events.run_app(&mut viewer).map_err(Error::other)?;
    viewer.failure.map_or(Ok(()), Err)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::look::tests::{DOMINION, EMIL, look};
    use eco_protocol::map;

    pub const WIDTH: u32 = 1024;
    pub const HEIGHT: u32 = 768;

    /// Draws into memory. Set `ECO_SNAPSHOT` to a file name to keep the pictures (raw BGRA, 1024x768 each).
    #[test]
    fn select_screen_is_drawn_and_characters_change_places() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let mut renderer = renderer(&mut wardrobe);
        let target = picture(&renderer);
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
                if let Some(Act::Order(order)) = action {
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
        let tell = |stage: &mut Stage, event| stage.event(event);
        tell(&mut stage, Event::Worlds(worlds));
        picture(&mut stage);
        tell(&mut stage, Event::Failed(online::Failure::Refused(-3)));
        picture(&mut stage);
        // White at the sides, inside the border, and the two screens differ.
        let inside = (WIDTH as usize * 300 + 10) * 4;
        assert_eq!(logos[inside..inside + 4], [255; 4]);
        assert_eq!(logos[..4], [24, 30, 47, 255]);
        assert_ne!(logos, login);
        // The settings stay open from one screen to the next.
        let gear = |stage: &mut Stage| click(stage, 980, 10);
        // Login, and the box of the refusal is still open: only buttons make a sound.
        assert_eq!(stage.sound.played, [sound::LOGIN_MUSIC, sound::CLICK]);
        gear(&mut stage);
        assert!(stage.desktop().window(options_ui::WINDOW).is_some());
        picture(&mut stage);
        tell(&mut stage, Event::LoggedIn { local: true });
        tell(&mut stage, Event::Characters(characters.to_vec()));
        wait(&mut stage, 2);
        enter(&mut stage, &renderer);
        let slot = |stage: &Stage| stage.select.as_ref().unwrap().ui.slot();
        let black = picture(&mut stage);
        wait(&mut stage, 2);
        let before = picture(&mut stage);
        assert_eq!(stage.sound.played.last(), Some(&sound::SELECT_MUSIC));
        stage.sound.played.clear();
        click(&mut stage, 875, 300);
        assert_eq!(slot(&stage), 2);
        wait(&mut stage, 3);
        let after = picture(&mut stage);
        assert!(stage.desktop().window(options_ui::WINDOW).is_some());
        // Controls, then hidden with the rest and back.
        click(&mut stage, 42 + 88, 64 + 50);
        stage.mouse_move(42 + 60, 64 + 95);
        wait(&mut stage, 1);
        picture(&mut stage);
        click(&mut stage, 900, 10);
        let scene = picture(&mut stage);
        click(&mut stage, 900, 10);
        gear(&mut stage);
        assert!(stage.desktop().window(options_ui::WINDOW).is_none());
        // Twice the button for the scene and once the gear; nothing for the character and the tab.
        assert_eq!(stage.sound.played, [sound::CLICK; 3]);
        // The cross has its own, and without sound effects there is none.
        gear(&mut stage);
        click(&mut stage, 42 + 444, 64 - 1);
        assert_eq!(stage.sound.played[3..], [sound::CLICK, sound::CLOSE]);
        stage.login.settings.options.rows[2][0] = 1;
        gear(&mut stage);
        gear(&mut stage);
        assert_eq!(stage.sound.played.len(), 5);
        stage.login.settings.options.rows[2][0] = 0;
        // Delete, a key, and then the answer that it was wrong.
        click(&mut stage, 240, 730);
        stage.desktop().typed("1234");
        wait(&mut stage, 1);
        let asking = picture(&mut stage);
        stage.event(Event::Deleted(-100));
        picture(&mut stage);
        // Wrong key: the message is closed. A new character in the second slot, first the races and then one figure.
        stage.select.as_mut().unwrap().ui.back();
        wait(&mut stage, 2);
        click(&mut stage, 512, 399);
        stage.select.as_mut().unwrap().ui.select(1);
        click(&mut stage, 180, 730);
        wait(&mut stage, 1);
        enter(&mut stage, &renderer);
        wait(&mut stage, 2);
        let races = picture(&mut stage);
        click(&mut stage, 750, 440);
        assert_eq!(stage.create().unwrap().ui.figure(), 2);
        stage.right_button(true);
        stage.mouse_move(590, 400);
        stage.right_button(false);
        wait(&mut stage, 1);
        let turned = picture(&mut stage);
        click(&mut stage, 200, 725);
        for _ in 0..2 {
            click(&mut stage, 266, 552);
        }
        enter(&mut stage, &renderer);
        (0..5).for_each(|_| {
            stage.wheel(-3.0);
            wait(&mut stage, 1);
        });
        let detail = picture(&mut stage);
        click(&mut stage, 102, 690);
        enter(&mut stage, &renderer);
        wait(&mut stage, 1);
        picture(&mut stage);
        click(&mut stage, 200, 725);
        click(&mut stage, 160, 524);
        stage.desktop().typed("Baru");
        let order = click(&mut stage, 80, 725).or_else(|| stage.update(0.1, false));
        assert!(matches!(order, Some(Order::Send(_))));
        stage.event(Event::Created(0));
        // It plays at once.
        let order = (0..120).find_map(|_| stage.update(1.0 / 60.0, false));
        assert!(matches!(order, Some(Order::Play(1))));
        assert!(stage.create().is_none() && slot(&stage) == 1);
        crate::files::settle();
        std::fs::remove_file(own).unwrap();
        // The other shadows, no rims, and smooth edges.
        renderer.set_samples(4);
        (renderer.shadows, renderer.outlines) = (Shadows::Round, false);
        // The bar for the frames per second: half, and then all of its slot.
        for (fps, end) in [(14.9, 14), (100.0, 28)] {
            stage.corner.fps = fps;
            stage.draw(&renderer, &target, 1);
            stage.draw(&renderer, &target, 1);
            let round = read_back(&renderer, &target);
            pictures.extend_from_slice(&round);
            let row = (WIDTH as usize * 8 + WIDTH as usize - 91) * 4;
            let pixel = |x: usize| &round[row + x * 4..row + x * 4 + 3];
            assert!((0..end).all(|x| pixel(x) == [0x01, 0xFF, 0x01]));
            // Right of the slot is the wood.
            assert_eq!(pixel(28), [0x52, 0x8A, 0xC9]);
        }
        if let Some(path) = std::env::var_os("ECO_SNAPSHOT") {
            std::fs::write(path, pictures).unwrap();
        }
        let dark = |p: &[u8]| p.chunks(4).filter(|c| c[..3] == [0; 3]).count();
        assert!(dark(&black) > 0);
        assert!(dark(&before) < before.len() / 4 / 20, "{}", dark(&before));
        let changed =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(changed(&before, &after) > 10_000 && changed(&after, &asking) > 10_000);
        assert!(changed(&after, &scene) > 50_000, "windows are hidden");
        assert!(changed(&races, &turned) > 5_000 && changed(&turned, &detail) > 100_000);
        // The name of the character that is in front, in brown on the window's yellow.
        let brown = |p: &[u8]| {
            let rows = p.chunks(WIDTH as usize * 4).skip(448).take(14);
            let field = rows.flat_map(|row| row[110 * 4..245 * 4].chunks(4));
            field.filter(|c| c[..3] == [0x1F, 0x41, 0x86]).count()
        };
        assert!(brown(&before) > 5 && brown(&after) > 5);
    }

    /// From the choice of a character through two maps and back to the characters.
    #[test]
    fn a_character_walks_through_maps() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let renderer = renderer(&mut wardrobe);
        let target = picture(&renderer);
        let own = std::env::temp_dir().join(format!("eco-field-{}", std::process::id()));
        let settings = Settings::open(Path::new("/nowhere"), own);
        let mut stage =
            Stage::load(&mut wardrobe, Path::new("../.."), settings, &renderer).unwrap();
        stage.resize(WIDTH as i32, HEIGHT as i32);
        let character = login::Character {
            name: "Aragon".into(),
            level: 60,
            map_id: 10_023_000,
            ..look(0, 1)
        };
        let spot = |x, y| map::Spot {
            cell: (x, y),
            direction: 4,
        };
        let me = Me {
            seat: None,
            range: 1,
            daily: true,
            special: true,
            actor: 1,
            person: 1,
            character: character.clone(),
            spot: spot(128, 140),
            speed: 410,
            outfit: map::Outfit {
                pictures: vec![60_156_400, 50_240_500, 50_240_600],
                ..Default::default()
            },
            camp: Default::default(),
        };
        // A map that fails while it loads: the next login has a new picture all the same.
        stage.enter_field(me.clone());
        stage.enter(&renderer).unwrap();
        assert!(stage.is_loading && !stage.loading.asked());
        stage.event(Event::Failed(Failure::NoMapServer));
        assert!(stage.loading.asked());
        let mut pictures = Vec::new();
        let mut picture = |stage: &mut Stage| {
            stage.draw(&renderer, &target, 1);
            stage.draw(&renderer, &target, 1);
            let picture = read_back(&renderer, &target);
            pictures.extend_from_slice(&picture);
            picture
        };
        // The server sends all items and the gold before the character.
        let gold = News::Carried(eco_protocol::item::Carried::Gold(1000));
        let early = Event::Map(gold);
        stage.event(early);
        // Gives what the servers are told.
        let run = |stage: &mut Stage, frames: usize| {
            let mut told = Vec::new();
            for _ in 0..frames {
                stage.enter(&renderer).unwrap();
                assert!(stage.update(1.0 / 60.0, false).is_none());
                told.append(&mut stage.orders);
            }
            told
        };
        let load = |stage: &mut Stage| {
            for _ in 0..5000 {
                let told = run(stage, 1);
                if !told.is_empty() {
                    return told;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("the map is not loaded");
        };
        let sent = |told: &[Order], packet: &[u8]| {
            let mut told = told.iter();
            told.any(|o| matches!(o, Order::Map(p) if p[..] == *packet))
        };
        let event = |stage: &mut Stage, news| {
            let actions = stage.field.as_mut().unwrap().news(news, &stage.tables);
            stage.obey(actions);
        };
        // Without anything loading: the scene only goes on.
        let pass = |stage: &mut Stage, frames: usize| {
            (0..frames).for_each(|_| assert!(stage.update(1.0 / 60.0, false).is_none()));
        };
        // Nothing to leave yet: the settings stay open.
        let settings = ui::Window {
            id: options_ui::WINDOW,
            ..Default::default()
        };
        stage.desktop().open(settings);
        assert!(stage.leave_select().is_none());
        assert!(stage.desktop().take(options_ui::WINDOW).is_some());
        stage.enter_field(me);
        assert!(sent(&load(&mut stage), &map::MAP_LOADED));
        assert!(!stage.is_loading);
        pass(&mut stage, 90);
        assert_eq!(stage.field.as_ref().unwrap().bag.gold, 1000);
        for (most, points) in [(true, [1000, 100, 100, 0]), (false, [700, 50, 100, 0])] {
            let points = News::Points {
                actor: 1,
                most,
                points,
            };
            event(&mut stage, points);
        }
        let said = |actor, text: &str| News::Say {
            actor,
            text: text.into(),
        };
        event(&mut stage, said(1, "Hello, is anybody here?"));
        event(&mut stage, said(0, "Welcome."));
        let town = picture(&mut stage);
        // Beside the character on the ground, and then it stands somewhere else.
        stage.mouse_move(700, 560);
        for down in [true, false] {
            assert!(stage.mouse(down, 0.7, 0.7, 4.0 / 3.0).is_none());
        }
        // The click also ends a fight.
        assert!(sent(&load(&mut stage), &[0x0F, 0xA5, 0]));
        let told = load(&mut stage);
        assert!(
            matches!(&told[0], Order::Map(p) if p[..2] == [0x11, 0xF8]),
            "a step"
        );
        pass(&mut stage, 60);
        let walked = picture(&mut stage);
        let changed =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(changed(&town, &walked) > 10_000);
        // Through a gate.
        event(
            &mut stage,
            News::ChangeMap {
                map: 10_015_000,
                spot: spot(100, 100),
            },
        );
        // The last steps may still be told.
        while !sent(&load(&mut stage), &map::MAP_LOADED) {}
        pass(&mut stage, 90);
        let forest = picture(&mut stage);
        assert!(changed(&town, &forest) > 300_000);
        // An item some cells away: the mouse shows it, and a click goes there and picks it up.
        let lying = "07D5 00000007 00989680 69 64 0001 0000000A 00000000 00 01 00 00000001 00";
        let lying: String = lying.split(' ').collect();
        let lying: Vec<u8> = (0..lying.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&lying[i..i + 2], 16).unwrap())
            .collect();
        for news in News::parse(0x07D5, &lying).unwrap() {
            event(&mut stage, news);
        }
        pass(&mut stage, 2);
        let mut places = (0..32).flat_map(|x| (0..24).map(move |y| (x * 32, y * 32)));
        let there = places.find(|&(x, y)| {
            stage.mouse_move(x, y);
            stage.pointer().1 == Some(pointer::ITEM)
        });
        let (x, y) = there.expect("the item is in sight");
        let (x, y) = (x as f32 / WIDTH as f32, y as f32 / HEIGHT as f32);
        assert!(stage.mouse(true, x, y, 4.0 / 3.0).is_none());
        pass(&mut stage, 1);
        assert!(stage.mouse(false, x, y, 4.0 / 3.0).is_none());
        let pick_up = [7, 0xE4, 0, 0, 0, 7];
        assert!(sent(&stage.orders, &[0x0F, 0xA5, 0]) && !sent(&stage.orders, &pick_up));
        pass(&mut stage, 240);
        assert!(sent(&stage.orders, &pick_up));
        stage.orders.clear();
        // Asks to leave, waits, and gets the characters again.
        stage.field.as_mut().unwrap().escape();
        picture(&mut stage);
        // Beside the question nothing can be clicked.
        stage.mouse_move(300, 600);
        assert!(stage.mouse(true, 0.3, 0.8, 4.0 / 3.0).is_none());
        pass(&mut stage, 30);
        assert!(stage.orders.is_empty());
        assert!(stage.mouse(false, 0.3, 0.8, 4.0 / 3.0).is_none());
        stage.mouse_move(512, 398);
        for down in [true, false] {
            assert!(stage.mouse(down, 0.5, 0.52, 4.0 / 3.0).is_none());
        }
        assert!(sent(&stage.orders, &map::LEAVE));
        assert!(sent(&stage.orders, &map::act(135, true)));
        stage.orders.clear();
        event(&mut stage, News::MayLeave(0));
        assert!(matches!(load(&mut stage)[..], [Order::LeaveMap]));
        for news in [
            Event::LoggedIn { local: true },
            Event::Characters(vec![(character, EMIL.to_vec())]),
        ] {
            stage.event(news);
        }
        enter(&mut stage, &renderer);
        assert!(stage.field.is_none() && stage.select.is_some() && stage.loader.is_some());
        if let Some(path) = std::env::var_os("ECO_SNAPSHOT") {
            std::fs::write(path, pictures).unwrap();
        }
    }

    /// Until all figures that are wanted are there.
    fn enter(stage: &mut Stage, renderer: &Renderer) {
        for _ in 0..5000 {
            stage.enter(renderer).unwrap();
            let dressed = stage.create().is_none_or(|c| c.wanted.is_none());
            if dressed && stage.arrived.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the figures are not loaded");
    }

    pub fn renderer(wardrobe: &mut Wardrobe) -> Renderer {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        gpu(&instance, None, wardrobe).unwrap().1
    }

    /// Something to draw into.
    pub fn picture(renderer: &Renderer) -> wgpu::Texture {
        renderer.device.create_texture(&wgpu::TextureDescriptor {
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
        })
    }

    pub fn read_back(r: &Renderer, texture: &wgpu::Texture) -> Vec<u8> {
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
