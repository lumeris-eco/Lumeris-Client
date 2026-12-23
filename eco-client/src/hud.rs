//! What is always open in a map: the character's own values, the chat and the map in the corner.
//!
//! From eco.exe: opening them `0x88f2b0`, values `0x76a800`, `0x76b6e0` and `0x76da60`, chat `0x75f2c0`, `0x75f5d0`, `0x7600d0`,
//! `0x75ee30` and `0x882860`, the line to write in `0x755530`, `0x755ad0`, `0x755ea0` and `0x7560a0`, small map `0x787390`, `0x78d080` and
//! `0x78d4d0`, a place on it that flashes `0x790480`, `0x78fc90` and `0x78ae60`.

use crate::actor::Loader;
use crate::create_ui::Lists;
use crate::depths::{self, Near};
use crate::effect::shake;
use crate::gallery::{Picture as File, Shown};
use crate::info::Texts;
use crate::text::Text;
use crate::ui::{
    self, Art, CLOSE, Command, Control, Desktop, Font, Input, Kind, LOCK, OK, Painter, SIZE, Sheet,
    Slot, Sprite, Window, brown_digit, digits,
};
use crate::values::Own;
use eco_assets::tex::Texture;
use eco_protocol::map::{Audience, say};
use eco_render::ui::TextureId;
use std::collections::VecDeque;
use std::rc::Rc;
use winit::keyboard::NamedKey;

const VALUES: u16 = 0x76;
const LOG: u16 = 0x77;
/// The button beside the line that opens the emotions.
pub const EMOTION: u16 = 0x73;
pub const JOBS: u16 = 0xD7B;
pub const LINE: u16 = 0x20;
pub const MINI_MAP: u16 = 0xBE;
/// The picture of the map.
pub const GROUND: u16 = 0x100;

/// Those that only the small map has: who is here, and the map of the world.
pub const NAVIGATION: u16 = 5;
pub const WORLD: u16 = 9;

const FILTER: u16 = 0x79;
const SCROLL: u16 = 0x78;
pub const MODE: u16 = 0x21;
const EDIT: u16 = 0x29;

const WHITE: u32 = 0xFFFF_FFFF;
const PING_SECONDS: f32 = 5.0;
const LETTERS: usize = 62;
/// In the room of a small game.
const GAME_LETTERS: usize = 32;
const LINES: usize = 1000;
const REMEMBERED: usize = 20;

/// Who says a line. Numbers above zero are actors.
pub const SYSTEM: i32 = 0;
pub const PARTY: i32 = -3;
pub const RING: i32 = -5;
pub const ANNOUNCEMENT: i32 = -8;

/// `0xcd1498` and what follows.
fn color(id: i32) -> u32 {
    match id {
        0 | -1 | -9 | -14 => 0xFFFF_FB60,
        -2 => 0xFFFF_FF99,
        PARTY => 0xFF4F_D1FF,
        -4 => 0xFFFF_AEF5,
        RING => 0xFF2F_D246,
        -6 => 0xFFF7_852D,
        ANNOUNCEMENT => 0xFFFF_659B,
        -10 => 0xFF96_FF00,
        -11 => 0xFF00_00FF,
        -12 => 0xFFFF_0000,
        -13 => 0xFFFF_D186,
        _ => WHITE,
    }
}

/// Which of the buttons below the chat a line belongs to; without one it always shows.
fn channel(id: i32) -> Option<u32> {
    Some(match id {
        1.. | -8 | -12 | -15 => 0,
        -3 => 1,
        -5 => 2,
        -6 => 3,
        -7 => 4,
        -4 => 5,
        0 | -1 | -2 | -9 | -14 => 6,
        -10 => 7,
        -13 => 8,
        _ => return None,
    })
}

type Place = (i32, i32);

/// Channel, sheet, and where its button is when it shows and when it does not.
const FILTERS: [(u32, Sheet, Place, Place); 7] = [
    (0, Sheet::Screenshot, (0, 97), (0, 80)),
    (1, Sheet::Screenshot, (45, 97), (45, 80)),
    (2, Sheet::Screenshot, (90, 97), (90, 80)),
    (5, Sheet::Screenshot, (0, 148), (0, 131)),
    (7, Sheet::Chat, (72, 216), (72, 233)),
    (8, Sheet::Private, (376, 280), (376, 263)),
    (6, Sheet::Screenshot, (45, 148), (45, 131)),
];

/// The modes of the line with the looks of their buttons: normal, and what the chosen one has (`0x756a30`).
const MODES: [(Sheet, Place, i32); 8] = [
    (Sheet::Chat, (0, 180), 3),
    (Sheet::Chat, (18, 180), 3),
    (Sheet::Chat, (36, 180), 3),
    (Sheet::Chat, (54, 180), 3),
    (Sheet::Chat, (234, 0), 3),
    (Sheet::Chat, (216, 72), 3),
    (Sheet::Chat, (234, 72), 4),
    (Sheet::Private, (408, 191), 3),
];
pub const ROOM: usize = 4;
const GAME: usize = 5;
pub const JOB: usize = 6;

/// Of the names of the job chats (`0x755d10`).
const JOB_COLORS: [u32; 6] = [
    0xFFFF_FF00,
    0xFFFF_9933,
    0xFFEE_82EE,
    0xFF63_FF63,
    0xFF7F_AFFF,
    0xFF00_FFFF,
];

/// What is kept of the chat in `eco.ini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chat {
    /// Bits of the channels that show.
    pub channels: u32,
    pub mode: usize,
    /// Which of the job chats.
    pub job: usize,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            channels: 511,
            mode: 0,
            job: 0,
        }
    }
}

struct Line {
    id: i32,
    name: String,
    text: String,
}

/// A line as it is broken for the window.
struct Row {
    color: u32,
    name: String,
    text: String,
    /// The text stands behind the names.
    aside: bool,
}

/// The first letters of `text` that fit in `width`, one at least, and so on.
pub fn wrap(text: &str, width: i32, font: &Text) -> Vec<String> {
    let mut rows = vec![String::new()];
    let mut left = width;
    for c in text.chars() {
        let advance = font.advance(c);
        let row = rows.last_mut().expect("starts with one");
        if c == '\n' || advance > left && !row.is_empty() {
            rows.push(String::new());
            left = width;
        }
        if c != '\n' {
            left -= advance;
            rows.last_mut().expect("starts with one").push(c);
        }
    }
    rows
}

/// A picture on the small map, and what the mouse reads there.
pub struct Mark {
    pub sprite: Sprite,
    pub cell: (i32, i32),
    pub tip: String,
}

/// The map that the small one shows.
#[derive(Default)]
struct Picture {
    name: String,
    /// Not on the graphics card yet.
    fresh: Option<Texture>,
    size: Option<(i32, i32)>,
    id: Option<TextureId>,
}

/// What the windows need to know when they are drawn.
pub struct Now {
    pub cell: (i32, i32),
    pub degrees: i32,
    pub control: bool,
    pub alt: bool,
    /// Size of the letters in the chat, and how solid the small map is.
    pub log_font: i32,
    pub map_alpha: i32,
    /// The map of the world knows this one.
    pub world: bool,
}

pub struct Hud {
    texts: Rc<Texts>,
    lists: Rc<Lists>,
    pub in_party: bool,
    opened: bool,
    lines: VecDeque<Line>,
    rows: Vec<Row>,
    /// Width and font that the rows are for; none when a line is new.
    broken: Option<(i32, i32)>,
    pub chat: Chat,
    /// A line that is not simply said: with a slash, or whispered. And in which mode.
    pub special: Option<(usize, String)>,
    /// The newest first.
    said: VecDeque<String>,
    recalled: Option<usize>,
    repeats: u32,
    picture: Picture,
    large: bool,
    /// Below and above the arrow of the player.
    pub marks: [Vec<Mark>; 2],
    /// A cell that flashes, and for how long already.
    ping: Option<((i32, i32), f32)>,
    /// The same for the places of goals, all since the same time.
    lights: (Vec<(i32, i32)>, f32),
    ripple: Shown,
    /// The pieces of a dungeon and which way is up, instead of a picture.
    pub dungeon: Option<(Vec<Near>, i32)>,
}

pub fn bar_digit(n: i32) -> Sprite {
    let u = [182, 121, 128, 135, 141, 148, 155, 162, 169, 176][n as usize];
    let w = if n == 3 || n == 9 { 6 } else { 7 };
    Sprite(Sheet::Digits, [u, 34, w, 11])
}

/// How much of a bar is full, in thousandths.
fn share(part: u64, all: u64) -> u32 {
    match all {
        0 => 0,
        _ => (part as f64 / all as f64 * 1000.0) as u32,
    }
}

/// `flat`: as the bar at the bottom, without the levels (`0x76d3d0`).
fn art(own: &Own, flat: bool) -> Vec<Art> {
    let label = |x, y, u, w| Art::Sprite(Sprite(Sheet::Digits, [u, 47, w, 10]), (x, y));
    let points = [(181, 16), (199, 18), (220, 15), (239, 15)];
    // Of the bars for HP, MP, SP and EP.
    let place = |i: usize| match (flat, i as i32) {
        (true, i) => (26 + 112 * i, 4, 90),
        (false, i) => (31, 70 + 17 * i, 207),
    };
    let mut art = Vec::new();
    for (i, (u, w)) in points.into_iter().enumerate() {
        let (x, y, _) = place(i);
        art.push(match flat {
            true => label(x - 20, y, u, w),
            false => label(5, y, u, w),
        });
    }
    if !flat {
        // The text starts 4 pixels inside its place (`0x9a9860`).
        let name = Art::Text(Font::Small, (9, 10), own.name.clone(), WHITE, true);
        art.extend([
            label(5, 36, 111, 17),
            match own.cost_limit {
                Some(_) => label(122, 36, 89, 18),
                None => label(122, 36, 158, 20),
            },
            label(5, 53, 132, 22),
            label(122, 53, 132, 22),
            name,
        ]);
        let job = own.job_level();
        for (x, level) in [(5, own.levels.level), (122, job)] {
            digits(&mut art, level.into(), 3, (x + 40, 35), brown_digit);
        }
    }
    let shares = [31, 148].into_iter().zip(own.shares);
    let shares = shares.filter(|_| !flat);
    let part = |u, v, w, h| Sprite(Sheet::Frames, [u, v, w, h]);
    let mut bar = |x: i32, y: i32, w: i32, (u, v), fill, share: u32| {
        art.push(Art::Sprite(part(u, v, 6, 15), (x - 2, y - 2)));
        let middle = [x + 4, y - 2, x + w - 8, y + 13];
        art.push(Art::Stretch(part(u + 6, v, 6, 15), middle));
        art.push(Art::Sprite(part(u + 12, v, 6, 15), (x + w - 8, y - 2)));
        let (u, v) = fill;
        let full = (share.min(1000) as f32 * 0.001 * (w - 4) as f32) as i32;
        if full > 0 {
            art.push(Art::Stretch(part(u, v, 6, 11), [x, y, x + full, y + 11]));
        }
    };
    for (x, share) in shares.clone() {
        bar(x, 53, 90, (198, 57), (207, 36), share);
    }
    let looks = [
        ((180, 57), (201, 36)),
        ((234, 57), (219, 36)),
        ((216, 57), (213, 36)),
        ((231, 208), (248, 4)),
    ];
    for (i, (back, fill)) in looks.into_iter().enumerate() {
        let share = share(own.points[i], own.most[i]);
        let (x, y, w) = place(i);
        bar(x, y, w, back, fill, share);
    }
    for (x, share) in shares {
        let end = x + 90;
        digits(&mut art, (share / 10).into(), 2, (end - 44, 53), bar_digit);
        let sign = |u, v, w, h| Sprite(Sheet::Digits, [u, v, w, h]);
        art.push(Art::Sprite(sign(189, 39, 3, 6), (end - 24, 58)));
        digits(&mut art, (share % 10).into(), 1, (end - 24, 53), bar_digit);
        art.push(Art::Sprite(sign(191, 33, 9, 11), (end - 12, 53)));
    }
    for (i, (part, all)) in own.points.into_iter().zip(own.most).enumerate() {
        let (x, y, w) = place(i);
        let end = x + w;
        digits(&mut art, part, 5, (end - 90, y), bar_digit);
        let slash = Sprite(Sheet::Digits, [111, 33, 7, 11]);
        art.push(Art::Sprite(slash, (end - 48, y)));
        digits(&mut art, all, 5, (end - 42, y), bar_digit);
    }
    art
}

/// A button in the title of the small map. While that is small they are lower and closer together than elsewhere.
fn caption(id: u16, width: i32, place: i32, large: bool) -> Control {
    if large {
        let from = match id {
            NAVIGATION => (136, 124),
            WORLD => (0, 160),
            _ => return ui::caption(id, width, place, false),
        };
        let at = [width - 28 - 25 * place, -13, 24, 24];
        return Control::button(id, at, Sheet::Title, from).looks([0, 1, 0, 2, 0]);
    }
    let at = [width - 18 - 15 * place, -5, 14, 14];
    if id == NAVIGATION {
        return Control::button(id, at, Sheet::Part28, (0, 34)).looks([0, 1, 0, 2, 0]);
    }
    let u = match id {
        CLOSE => 124,
        SIZE => 96,
        _ => 180,
    };
    Control::button(id, at, Sheet::Arrows, (u, 160)).looks([0, 1, 0, 3, 0])
}

/// The main window as it is usually, or the flat bar at the bottom of the screen (`0x76d720`, `0x76d9a0`).
fn shape(window: &mut Window, flat: bool, height: i32) {
    if flat {
        window.at = (0, height - 21);
    }
    if window.bare == flat && !window.controls.is_empty() {
        return;
    }
    (window.bare, window.whole) = (flat, flat);
    window.title = (!flat).then(String::new);
    window.size = if flat { (476, 21) } else { (249, 146) };
    window.controls = match flat {
        true => vec![
            Control::button(SIZE, [455, 3, 14, 14], Sheet::Arrows, (166, 160))
                .looks([0, 1, 0, 3, 0]),
        ],
        false => vec![
            Control::button(LOCK, [192, 4, 24, 24], Sheet::Title, (232, 28)).looks([0, 1, 0, 3, 0]),
            Control::button(SIZE, [219, 4, 24, 24], Sheet::Title, (208, 124))
                .looks([0, 1, 0, 3, 0]),
        ],
    };
}

/// The part of a map that the small one shows from, and where the arrow is on it.
fn around(at: i32, side: i32, all: i32, large: bool) -> (i32, i32) {
    let from = (at - side / 2).clamp(0, (all - side).max(0));
    let arrow = match at {
        _ if large || all <= 128 => at + 1,
        63.. if at < all - 64 => 64,
        _ if at >= all - 64 => at + 1 + 127 - all,
        _ => at + 1,
    };
    (from, arrow)
}

/// Effect 1804: six rings in 50 frames, each of which grows and fades in 25 and begins five after the last.
fn rings((id, (w, h)): (TextureId, (i32, i32)), (x, y): (i32, i32), time: f32) -> Vec<Art> {
    let ring = |n: i32| {
        let part = (time % (50.0 / 30.0) - n as f32 * 5.0 / 30.0) / (25.0 / 30.0);
        (0.0..1.0).contains(&part).then(|| {
            let half = |all: i32| (all as f32 / 2.0 * (0.05 + 0.95 * part)) as i32;
            let to = [x - half(w), y - half(h), x + half(w), y + half(h)];
            let alpha = shake(1.0 - part, 0.5).max(0.0);
            let color = ((alpha * 255.0) as u32) << 24 | 0xFF_FFFF;
            Art::Glow(id, to, [0, 0, w, h], color)
        })
    };
    (0..6).filter_map(ring).collect()
}

impl Hud {
    pub fn new(texts: Rc<Texts>, lists: Rc<Lists>) -> Self {
        Self {
            texts,
            lists,
            in_party: false,
            opened: false,
            lines: VecDeque::new(),
            rows: Vec::new(),
            broken: None,
            chat: Chat::default(),
            special: None,
            said: VecDeque::new(),
            recalled: None,
            repeats: 0,
            picture: Picture::default(),
            large: false,
            marks: [Vec::new(), Vec::new()],
            ping: None,
            lights: Default::default(),
            ripple: Shown::default(),
            dungeon: None,
        }
    }

    /// Shows where a cell is on the small map.
    pub fn ping(&mut self, cell: (i32, i32), loader: &Loader) {
        self.ping = Some((cell, 0.0));
        self.want_ripple(loader);
    }

    /// The places of goals, and for how long they have been lit (`0x78ffa0`).
    pub fn light(&mut self, cells: &[(i32, i32)], since: f32, loader: &Loader) {
        // Farther away nothing can be, and sums with it stay small.
        let near = |v: i32| v.min(i16::MAX.into());
        let cells = cells.iter().map(|&(x, y)| (near(x), near(y)));
        self.lights = (cells.collect(), since);
        if !self.lights.0.is_empty() {
            self.want_ripple(loader);
        }
    }

    fn want_ripple(&mut self, loader: &Loader) {
        if self.ripple.wanted.is_none() {
            let file = File::Effect("1804.spr".to_owned());
            self.ripple.ask(Some(file), loader);
        }
    }

    pub fn loaded(&mut self, which: &File, picture: &mut Option<Texture>) {
        if self.ripple.wanted.as_ref() == Some(which) {
            self.ripple.fresh = picture.take();
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.ping = self.ping.map(|(cell, time)| (cell, time + dt));
        self.ping.take_if(|(_, time)| *time >= PING_SECONDS);
    }

    /// Another map; without a picture there is no small one.
    pub fn enter(&mut self, name: String, picture: Option<Texture>) {
        self.ping = None;
        self.picture = Picture {
            name,
            size: picture.as_ref().map(|t| (t.width as i32, t.height as i32)),
            fresh: picture,
            id: self.picture.id,
        };
    }

    /// Adds a line to the chat. Without a name for the own words of the client.
    pub fn log(&mut self, id: i32, name: &str, text: &str) {
        let mut name: String = name.chars().take(32).collect();
        if name.chars().count() > 22 {
            name = name.chars().take(21).chain(['…']).collect();
        }
        let text = text.replace("$R", "").replace('\n', "");
        let text = text.chars().take(519).collect();
        self.lines.push_back(Line { id, name, text });
        if self.lines.len() > LINES {
            self.lines.pop_front();
        }
        self.broken = None;
    }

    /// Whether a text has a word that must not be said.
    pub fn forbids(&self, text: &str) -> bool {
        self.lists.forbids(text)
    }

    fn open(&mut self, desktop: &mut Desktop, text: &Text) {
        let (width, height) = desktop.size;
        let mut values = Window {
            id: VALUES,
            at: (5, 5),
            inset: true,
            ..Default::default()
        };
        shape(&mut values, false, height);

        let mut log = Window {
            id: LOG,
            at: (5, height - 192),
            size: (500, 160),
            title: Some(self.texts.get("GAME_LOG_TITLE").to_owned()),
            limits: Some([378, 800, 94, 554]),
            inset: true,
            brown: true,
            ..Default::default()
        };
        log.controls.push(Control {
            id: SCROLL,
            rect: [0; 4],
            kind: Kind::Scroll {
                rows: 0,
                view: 1,
                first: 0,
            },
        });
        for (channel, sheet, _, off) in FILTERS {
            let id = FILTER + channel as u16;
            log.controls
                .push(Control::button(id, [0, 0, 45, 17], sheet, off).looks([0; 5]));
        }
        log.controls.push(ui::caption(LOCK, 500, 0, true));

        let mut line = Window {
            id: LINE,
            at: (5, height - 25),
            size: (550, 20),
            bare: true,
            whole: true,
            handle: Some([0, 0, 550, 20]),
            no_tabs: true,
            ..Default::default()
        };
        let mut input = Input::plain(LETTERS, text);
        (input.ascii, input.bare) = (false, true);
        line.controls.push(Control {
            id: EDIT,
            rect: [181, 0, 529, 20],
            kind: Kind::Input(input),
        });
        for (mode, (sheet, from, _)) in (0..).zip(MODES) {
            let at = [18 + 20 * i32::from(mode), 1, 18, 18];
            line.controls
                .push(Control::button(MODE + mode, at, sheet, from));
        }
        let emotion = Control::button(EMOTION, [528, 1, 18, 18], Sheet::Chat, (216, 0));
        line.controls.push(emotion.looks([0, 1, 0, 2, 0]));

        let map = Window {
            id: MINI_MAP,
            at: (width - 10 - 138, 86),
            size: (138, 149),
            title: Some(String::new()),
            ..Default::default()
        };
        for window in [map, values, log, line] {
            desktop.put_behind(window);
        }
    }

    /// Brings the windows up to date just before they are drawn.
    pub fn prepare(&mut self, own: &Own, desktop: &mut Desktop, painter: &mut Painter, now: &Now) {
        if !std::mem::replace(&mut self.opened, true) {
            self.open(desktop, &painter.text);
        }
        let (flat, height) = (desktop.places.folds.main.is_some(), desktop.size.1);
        if let Some(window) = desktop.window(VALUES) {
            shape(window, flat, height);
            window.art = art(own, flat);
        }
        if let Some(window) = desktop.window(LOG) {
            self.prepare_log(window, painter, now);
        }
        let mode = self.mode_now(now.control, now.alt);
        let active = desktop.active() == Some(LINE);
        if let Some(window) = desktop.window(LINE) {
            self.prepare_line(window, painter, mode, active);
        }
        if let Some(picture) = self.picture.fresh.take() {
            match self.picture.id {
                Some(id) => painter.ui.replace(id, &picture),
                None => self.picture.id = Some(painter.ui.add_smooth(&picture)),
            }
        }
        if let Some(window) = desktop.window(MINI_MAP) {
            self.prepare_map(window, painter, now);
        }
    }

    fn prepare_line(&self, window: &mut Window, painter: &Painter, mode: usize, active: bool) {
        // The option for windows without the keys does not reach this one: it draws itself (`0x755ad0`).
        let tint = if active { WHITE } else { 0xC0C0_C0C0 };
        let part = |u, v, w| Sprite(Sheet::Frames, [u, v, w, 20]);
        window.art = [
            (part(0, 175, 20), 0, 20),
            (part(20, 175, 78), 20, 98),
            (part(20, 175, 78), 98, 176),
            (part(20, 175, 2), 176, 178),
            (part(98, 175, 2), 178, 180),
            (part(100, 175, 12), 180, 537),
            (part(113, 175, 13), 537, 550),
            (part(205, 208, 26), 524, 550),
        ]
        .map(|(sprite, left, right)| Art::Faded(sprite, [left, 0, right, 20], tint))
        .into();
        for (i, (.., chosen)) in MODES.into_iter().enumerate() {
            let control = window.control(MODE + i as u16);
            if let Some(Kind::Button { looks, .. }) = control.map(|c| &mut c.kind) {
                let normal = if i == mode { chosen } else { 0 };
                *looks = [normal, 1, normal, 2, normal];
            }
        }
        // The job chat has its name and a button for the others before the text.
        let job = mode == JOB;
        window.controls.retain(|c| c.id != JOBS || job);
        if job {
            if window.control(JOBS).is_none() {
                let button = Control::button(JOBS, [202, 1, 18, 19], Sheet::World01, (0, 112));
                window.controls.push(button.across().looks([0, 1, 2, 3, 4]));
            }
            let key = format!("GAME_JOBCHAT_POPUPMENU_{}", self.chat.job);
            let name = self.texts.get(&key).to_owned();
            let at = (
                180 + (22 - painter.small.width(&name)) / 2,
                1 + (18 - painter.small.line()) / 2,
            );
            let color = JOB_COLORS[self.chat.job];
            window
                .art
                .push(Art::Text(Font::Small, at, name, color, false));
        }
        if let Some(edit) = window.control(EDIT) {
            edit.rect[0] = if job { 219 } else { 181 };
            if let Kind::Input(input) = &mut edit.kind {
                input.limit(if self.chat.mode == GAME {
                    GAME_LETTERS
                } else {
                    LETTERS
                });
            }
        }
    }

    fn prepare_log(&mut self, window: &mut Window, painter: &Painter, now: &Now) {
        let font = match now.log_font {
            2 => Font::Tiny,
            1 => Font::Usual,
            _ => Font::Small,
        };
        let letters = painter.font(font);
        let ((w, h), step) = (window.size, letters.line());
        let names = 14 * step;
        let view = ((h - 46) / step).max(1) as usize;
        let fresh = self.broken != Some((w, now.log_font));
        if fresh {
            self.broken = Some((w, now.log_font));
            self.rows.clear();
            for line in &self.lines {
                if channel(line.id).is_some_and(|c| self.chat.channels >> c & 1 == 0) {
                    continue;
                }
                let aside =
                    !line.name.is_empty() || !matches!(line.id, 0 | -1 | -2 | -8 | -12 | -14);
                let room = w - 28 - if aside { names } else { 0 };
                let color = color(line.id);
                let texts = wrap(&line.text, room.max(step), letters);
                for (i, text) in texts.into_iter().enumerate() {
                    self.rows.push(Row {
                        color,
                        name: if i == 0 {
                            line.name.clone()
                        } else {
                            String::new()
                        },
                        text,
                        aside,
                    });
                }
            }
        }
        let mut start = 0;
        for control in &mut window.controls {
            match (&mut control.kind, control.id) {
                (
                    Kind::Scroll {
                        rows,
                        view: v,
                        first,
                    },
                    _,
                ) => {
                    let at_end = *first + *v >= *rows;
                    let last = self.rows.len().saturating_sub(view);
                    *first = if at_end { last } else { (*first).min(last) };
                    (*rows, *v) = (self.rows.len(), view);
                    start = *first;
                    control.rect = [w - 20, 24, w - 4, h - 22];
                }
                (_, LOCK) => control.rect = [w - 19, 1, w - 5, 15],
                (Kind::Button { sprite, looks, .. }, id) => {
                    let order = FILTERS
                        .iter()
                        .position(|(channel, ..)| FILTER + *channel as u16 == id);
                    let Some(order) = order else { continue };
                    let (channel, sheet, on, off) = FILTERS[order];
                    let shows = self.chat.channels >> channel & 1 == 1;
                    let (u, v) = if shows { on } else { off };
                    *sprite = Sprite(sheet, [u, v, 45, 17]);
                    // Held down it has the look of one that shows.
                    looks[3] = (on.1 - v) / 17;
                    let x = 9 + 48 * order as i32;
                    control.rect = [x, h - 19, x + 45, h - 2];
                }
                _ => {}
            }
        }
        window.art.clear();
        let rows = self.rows.iter().skip(start).take(view);
        for (row, y) in rows.zip((24..).step_by(step as usize)) {
            let mut write = |x, text: &str| {
                // Of all these colours only red has no shadow (`0x88f490`).
                let shadow = row.color != 0xFFFF_0000;
                let art = Art::Text(font, (x, y), text.to_owned(), row.color, shadow);
                window.art.push(art);
            };
            if row.aside {
                write(8, letters.cut(&row.name, 13 * step));
                write(8 + 13 * step, self.texts.get("GAME_JOBCHAT_LOG_TOK"));
                write(8 + names, &row.text);
            } else {
                write(8, &row.text);
            }
        }
    }

    fn prepare_map(&mut self, window: &mut Window, painter: &mut Painter, now: &Now) {
        let Some((w, h)) = self.map_size() else {
            window.disabled = true;
            window.shelved = true;
            return;
        };
        window.disabled = false;
        let large = self.large && (w > 128 || h > 128);
        let side = if large { 256 } else { 128 };
        let (width, height) = (side + 10, side + 21);
        // It grows to the left.
        window.at.0 += window.size.0 - width;
        window.size = (width, height);
        window.controls.clear();
        window.controls.push(caption(CLOSE, width, 0, large));
        let sizes = w > 128 || h > 128;
        if sizes {
            window.controls.push(caption(SIZE, width, 1, large));
        }
        // The last one is on the left (`0x78c3d0`).
        let world = large && now.world;
        let rest = [(world, WORLD), (true, LOCK), (true, NAVIGATION)];
        let rest = rest.into_iter().filter(|(has, _)| *has);
        for (place, (_, id)) in (1 + i32::from(sizes)..).zip(rest) {
            let button = caption(id, width, place, large);
            window.controls.push(button);
        }

        let solid = match now.map_alpha {
            1..=255 => now.map_alpha as u32,
            _ => 255,
        };
        let alpha = 0x80 + solid / 2;
        let (from_x, x) = around(now.cell.0, side, w, large);
        let (from_y, y) = around(now.cell.1, side, h, large);
        let (w, h) = (w.min(side), h.min(side));
        let (left, top) = (5 + (side - w) / 2, 16 + (side - h) / 2);
        let title = painter.tiny.cut(&self.picture.name, width - 36).to_owned();
        // Over the buttons, which it runs under a little (`0x78d4d0`).
        window.over = vec![Art::Text(Font::Tiny, (8, -5), title, WHITE, true)];
        if let Some((near, north)) = &self.dungeon {
            let turn = ((now.degrees - north) as f32).to_radians();
            let (art, tips) = depths::small(near, side, turn);
            window.controls.extend(tips);
            window.art = vec![Art::Fill([5, 16, width - 5, height - 5], 0xFF00_0000)];
            window.art.extend(art);
            return;
        }
        let Some(id) = self.picture.id else { return };
        let ripple = self.ripple.get(painter);
        let (cells, since) = &self.lights;
        let lights = cells.iter().map(|&cell| (cell, *since));
        let ripples = self.ping.into_iter().chain(lights);
        let ripples = ripples.flat_map(|((cx, cy), time)| {
            let seen = large
                || (from_x..=from_x + side).contains(&cx) && (from_y..=from_y + side).contains(&cy);
            let picture = ripple.filter(|_| seen);
            let at = (left + x + cx - now.cell.0, top - 1 + y + cy - now.cell.1);
            picture.map_or(Vec::new(), |picture| rings(picture, at, time))
        });
        let ripples: Vec<Art> = ripples.collect();
        // `0x78a8a0`: as far from the arrow as from the player, and never over the edge.
        let mut tips = Vec::new();
        let mut place = |mark: &Mark| {
            let Sprite(_, [_, _, mark_w, mark_h]) = mark.sprite;
            let (cx, cy) = mark.cell;
            let seen = large
                || (from_x..from_x + side).contains(&cx) && (from_y..from_y + side).contains(&cy);
            if !seen {
                return None;
            }
            let along = |at: i32, half: i32| at.min(side - half).max(half);
            let x = 5
                + (side - w) / 2
                + along(x.saturating_add(cx).saturating_sub(now.cell.0), mark_w / 2)
                - mark_w / 2;
            let y = 16
                + (side - h) / 2
                + along(y.saturating_add(cy).saturating_sub(now.cell.1), mark_h / 2)
                - mark_h / 2;
            if !mark.tip.is_empty() {
                tips.push(Control {
                    id: GROUND,
                    rect: [x - 4, y - 4, x + mark_w + 4, y + mark_h + 4],
                    kind: Kind::Slot(Slot {
                        tip: mark.tip.clone(),
                        button: true,
                        ..Default::default()
                    }),
                });
            }
            Some(Art::Sprite(mark.sprite, (x, y)))
        };
        let below: Vec<Art> = self.marks[0].iter().filter_map(&mut place).collect();
        let above: Vec<Art> = self.marks[1].iter().filter_map(&mut place).collect();
        window.controls.append(&mut tips);
        // Below everything else, and nothing to see. No button, as only the mouse uses it (`0x78dc70`).
        let ground = Kind::Slot(Slot {
            button: true,
            ..Default::default()
        });
        let ground = Control {
            id: GROUND,
            rect: [5, 16, width - 5, height - 5],
            kind: ground,
        };
        // The mouse goes through a window that is locked.
        if !window.locked {
            window.controls.insert(0, ground);
        }
        window.art = vec![
            Art::Fill([5, 16, width - 5, height - 5], ui::plain(alpha << 24)),
            Art::Picture(
                id,
                [left, top, left + w, top + h],
                [from_x, from_y, from_x + w, from_y + h],
                alpha << 24 | 0xFF_FFFF,
            ),
            Art::Turned(
                Sprite(Sheet::Frames, [0, 149, 26, 26]),
                (left - 13 + x, top - 13 + y),
                (now.degrees as f32).to_radians(),
            ),
        ];
        let arrow = window.art.len() - 1;
        window.art.splice(arrow..arrow, below);
        window.art.extend(above);
        window.art.extend(ripples);
    }

    /// The cell of the map under the mouse, for a player in cell `own` (`0x78dc70`).
    pub fn under_mouse(&self, desktop: &mut Desktop, own: (i32, i32)) -> Option<(i32, i32)> {
        let ((w, h), (x, y)) = (self.picture.size?, desktop.cursor);
        let (left, top) = desktop.window(MINI_MAP)?.at;
        let large = self.large && (w > 128 || h > 128);
        let side = if large { 256 } else { 128 };
        let along = |at: i32, own: i32, all: i32| {
            at - (side - all.min(side)) / 2 + around(own, side, all, large).0
        };
        Some((along(x - left - 5, own.0, w), along(y - top - 16, own.1, h)))
    }

    fn mode_now(&self, control: bool, alt: bool) -> usize {
        let held = match (control, alt) {
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => ROOM,
            _ => return self.chat.mode,
        };
        // Held while it is chosen anyway: say it aloud.
        if held == self.chat.mode { 0 } else { held }
    }

    /// A letter while no field has the keys starts a line (`0x5536b0`).
    pub fn begin(&self, desktop: &mut Desktop) {
        if let Some(window) = desktop.window(LINE)
            && !window.shelved
        {
            window.focus_on(EDIT);
            desktop.show(LINE);
        }
    }

    /// Whether there is a picture of this map.
    pub fn has_map(&self) -> bool {
        self.picture.size.is_some() || self.dungeon.is_some()
    }

    /// Of the picture, once it is there. A dungeon has one that can always grow.
    pub fn map_size(&self) -> Option<(i32, i32)> {
        match self.dungeon {
            Some(_) => Some((256, 256)),
            None => self.picture.size.filter(|_| self.picture.id.is_some()),
        }
    }

    /// False if it was asked for and there is none (`0x78d190`).
    pub fn toggle_map(&self, desktop: &mut Desktop) -> bool {
        let Some(window) = desktop.window(MINI_MAP) else {
            return true;
        };
        window.hidden = !window.hidden;
        window.hidden || self.has_map()
    }

    /// Open and large, for places that are to be seen on it (`0x603450`). False like [`Self::toggle_map`].
    pub fn enlarge_map(&mut self, desktop: &mut Desktop) -> bool {
        self.large = true;
        let hidden = desktop.window(MINI_MAP).is_some_and(|w| w.hidden);
        !hidden || self.toggle_map(desktop)
    }

    /// Closed, small, large, and closed again (`0x786c00`).
    pub fn next_map(&mut self, desktop: &mut Desktop) {
        let hidden = desktop.window(MINI_MAP).is_none_or(|w| w.hidden);
        if hidden || self.large {
            self.toggle_map(desktop);
            self.large = false;
        } else {
            self.large = true;
        }
    }

    /// Up and down bring back what was said before.
    pub fn recall(&mut self, key: NamedKey, desktop: &mut Desktop) {
        let next = match (key, self.recalled) {
            (NamedKey::ArrowUp, None) => 0,
            (NamedKey::ArrowUp, Some(n)) => n + 1,
            (NamedKey::ArrowDown, Some(n)) if n > 0 => n - 1,
            // The oldest one (`0x755ea0`).
            (NamedKey::ArrowDown, None) if !self.said.is_empty() => self.said.len() - 1,
            _ => return,
        };
        if let Some(text) = self.said.get(next)
            && let Some(input) = edit(desktop)
        {
            input.set(text);
            self.recalled = Some(next);
        }
    }

    /// A control of one of these windows was used. Gives what to tell the map server.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        (held, alt): (bool, bool),
    ) -> Option<Vec<u8>> {
        match (window, control) {
            (LINE, OK) => return self.say(desktop, self.mode_now(held, alt)),
            (LINE, mode) if (MODE..MODE + MODES.len() as u16).contains(&mode) => {
                self.chat.mode = usize::from(mode - MODE);
                self.begin(desktop);
            }
            (VALUES, SIZE) => {
                let height = desktop.size.1;
                let before = desktop.places.folds.main;
                let window = desktop.window(VALUES)?;
                let at = std::mem::replace(&mut window.at, before.unwrap_or_default());
                // The bar stays where it is.
                window.locked = before.is_none();
                shape(window, before.is_none(), height);
                desktop.places.folds.main = before.is_none().then_some(at);
                if before.is_none() {
                    desktop.lift(VALUES);
                }
                desktop.leave();
            }
            (LOG, _) => {
                let bit = 1 << (control - FILTER);
                if self.chat.channels != bit {
                    self.chat.channels ^= bit;
                }
                self.broken = None;
            }
            (MINI_MAP, SIZE) => self.large = !self.large,
            (MINI_MAP, CLOSE) => {
                desktop.hide(MINI_MAP);
                desktop.leave();
            }
            _ => {}
        }
        None
    }

    fn say(&mut self, desktop: &mut Desktop, mode: usize) -> Option<Vec<u8>> {
        let text = edit(desktop)?.text();
        self.recalled = None;
        if text.is_empty() {
            desktop.leave();
            return None;
        }
        edit(desktop)?.set("");
        let same = self.said.front() == Some(&text) && !text.starts_with('/');
        self.repeats = if same { self.repeats + 1 } else { 0 };
        if self.repeats > 3 {
            let text = self.texts.get("GAME_CANT_REPEAT_SAME_STR").to_owned();
            self.log(SYSTEM, "", &text);
            return None;
        }
        self.said.retain(|t| *t != text);
        self.said.push_front(text.clone());
        self.said.truncate(REMEMBERED);
        desktop.leave();
        if !text.starts_with('/')
            && let Some(key) = self.no_room(mode)
        {
            let text = self.texts.get(key).to_owned();
            self.log(SYSTEM, "", &text);
            return None;
        }
        if self.forbids(&text) {
            return None;
        }
        if text.starts_with('/') || matches!(mode, 3 | JOB) {
            self.special = Some((mode, text));
            return None;
        }
        say(
            [Audience::Near, Audience::Party, Audience::Ring][mode],
            &text,
        )
    }

    /// What is said in a party or a room that one is not in (`0x7560a0`). This client knows no rooms yet, so for those it is
    /// always the case.
    fn no_room(&self, mode: usize) -> Option<&'static str> {
        match mode {
            1 if !self.in_party => Some("GAME_PARTY_NO_ASSIGN"),
            ROOM => Some("GAME_CHATROOM_NOT_IN"),
            GAME => Some("GAME_MINIGAME_CHATROOM_NOT_IN"),
            7 => Some("GAME_LOG_PPROOM_NOT_IN"),
            _ => None,
        }
    }
}

fn edit(desktop: &mut Desktop) -> Option<&mut ui::Input> {
    match &mut desktop.window(LINE)?.control(EDIT)?.kind {
        Kind::Input(input) => Some(input),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn hud() -> (Hud, Desktop, Text) {
        let data = Path::new("../../data");
        let texts = Rc::new(Texts::open(data).unwrap());
        let lists = Rc::new(Lists::open(data).unwrap());
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let text = Text::open(crate::text::LINE).unwrap();
        let mut hud = Hud::new(texts, lists);
        hud.open(&mut desktop, &text);
        (hud, desktop, text)
    }

    #[test]
    fn letters_start_a_line_beside_any_window() {
        let (hud, mut desktop, _) = hud();
        // Its title has been clicked.
        desktop.show(LOG);
        assert!(!desktop.idle() && !desktop.takes("o"));
        hud.begin(&mut desktop);
        desktop.typed("o");
        assert!(desktop.takes("n"));
        assert_eq!(edit(&mut desktop).unwrap().text(), "o");
    }

    #[test]
    fn a_place_flashes_for_a_while() {
        let (mut hud, ..) = hud();
        let shown = |time| rings((TextureId::default(), (128, 128)), (50, 40), time).len();
        let seen = [0.0, 0.1, 0.4, 0.6, 0.8, 1.5, 1.6, 1.7].map(shown);
        assert_eq!(seen, [1, 1, 3, 4, 5, 1, 1, 1]);
        hud.ping = Some(((3, 4), 0.0));
        hud.update(4.9);
        assert!(hud.ping.is_some());
        hud.update(0.2);
        assert!(hud.ping.is_none());
    }

    #[test]
    fn what_is_typed_is_said() {
        let (mut hud, mut desktop, _) = hud();
        let mut say = |hud: &mut Hud, text: &str, held| {
            assert!(desktop.idle());
            hud.begin(&mut desktop);
            desktop.typed(text);
            let command = desktop.key_down(NamedKey::Enter, false).unwrap();
            let packet = hud.command(command, &mut desktop, held);
            desktop.leave();
            packet
        };
        let near = say(&mut hud, "Hi", (false, false));
        assert_eq!(near.unwrap(), b"\x03\xE8\x03Hi\0");
        hud.in_party = true;
        let party = say(&mut hud, "Hi", (true, false));
        assert_eq!(party.unwrap()[..2], [0x04, 0x06]);
        assert!(say(&mut hud, "Hi", (false, false)).is_some());
        assert!(say(&mut hud, "Hi", (false, false)).is_some());
        // The fifth time in a row it is too much.
        assert!(say(&mut hud, "Hi", (false, false)).is_none());
        assert_eq!(hud.lines.len(), 1);
        assert!(say(&mut hud, "xRMTx", (false, false)).is_none());
        assert_eq!(say(&mut hud, "", (false, false)), None);
        assert_eq!(hud.said.len(), 2);
    }

    #[test]
    fn the_main_window_becomes_a_bar_and_comes_back() {
        let (mut hud, mut desktop, _) = hud();
        desktop.window(VALUES).unwrap().at = (30, 40);
        let mut press = |desktop: &mut Desktop| {
            hud.command((VALUES, SIZE), desktop, (false, false));
        };
        press(&mut desktop);
        let bar = desktop.window(VALUES).unwrap();
        assert_eq!((bar.at, bar.size), ((0, 747), (476, 21)));
        assert!(bar.locked && bar.control(LOCK).is_none());
        // The line to write in was where the bar is now.
        assert_eq!(desktop.window(LINE).unwrap().at, (5, 727));
        assert_eq!(desktop.places.folds.main, Some((30, 40)));
        press(&mut desktop);
        let window = desktop.window(VALUES).unwrap();
        assert_eq!((window.at, window.size), ((30, 40), (249, 146)));
        assert!(!window.locked && desktop.places.folds.main.is_none());
    }

    #[test]
    fn one_channel_always_shows() {
        let (mut hud, mut desktop, _) = hud();
        for channel in [0, 1, 2, 5, 6, 7, 8, 3, 4] {
            hud.command((LOG, FILTER + channel), &mut desktop, (false, false));
        }
        assert_eq!(hud.chat.channels, 1 << 4);
    }

    #[test]
    fn the_line_moves_from_beside_its_buttons() {
        let (_, mut desktop, _) = hud();
        let (x, y) = desktop.window(LINE).unwrap().at;
        // On a button nothing moves; on the piece before them it does.
        for (from, moved) in [(25, 0), (8, 30)] {
            desktop.mouse_move(x + from, y + 10);
            assert!(desktop.mouse_down());
            desktop.mouse_move(x + from + 30, y - 40);
            desktop.mouse_up();
            assert_eq!(desktop.window(LINE).unwrap().at.0, x + moved);
        }
    }

    #[test]
    fn rooms_answer_that_one_is_not_in_them() {
        let (mut hud, mut desktop, _) = hud();
        for (mode, both) in [
            (1, false),
            (ROOM, false),
            (GAME, false),
            (7, false),
            (0, true),
        ] {
            hud.command((LINE, MODE + mode as u16), &mut desktop, (false, false));
            // The fifth time the same would be refused for that.
            desktop.typed(if mode == 1 { "Ho" } else { "Hi" });
            assert!(
                hud.command((LINE, OK), &mut desktop, (both, both))
                    .is_none()
            );
            assert!(hud.special.is_none());
        }
        let said: Vec<_> = hud.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(said[0], hud.texts.get("GAME_PARTY_NO_ASSIGN"));
        assert_eq!(said[1], hud.texts.get("GAME_CHATROOM_NOT_IN"));
        assert_eq!((said.len(), said[1]), (5, said[4]));
        // Down starts with the oldest line.
        hud.said = ["new".to_owned(), "old".to_owned()].into();
        hud.recall(NamedKey::ArrowDown, &mut desktop);
        assert_eq!(edit(&mut desktop).unwrap().text(), "old");
        hud.recall(NamedKey::ArrowDown, &mut desktop);
        assert_eq!(edit(&mut desktop).unwrap().text(), "new");
        edit(&mut desktop).unwrap().set("");
        // Nothing of the emotion button changes the mode, and it is not said either.
        assert!(
            hud.command((LINE, EMOTION), &mut desktop, (false, false))
                .is_none()
        );
        assert_eq!(hud.chat.mode, 0);
    }

    #[test]
    fn small_map_follows() {
        for (at, wanted) in [(128, (64, 64)), (10, (0, 11)), (250, (128, 122))] {
            assert_eq!(around(at, 128, 256, false), wanted);
        }
        assert_eq!(around(128, 256, 256, true), (0, 129));
    }

    #[test]
    fn long_lines_are_broken() {
        let (.., text) = hud();
        let width = text.width("Hello");
        assert_eq!(wrap("HelloHello", width, &text), ["Hello", "Hello"]);
        assert_eq!(wrap("ab", 1, &text), ["a", "b"]);
        assert_eq!(share(700, 1000), 700);
        assert_eq!(share(1, 0), 0);
    }
}
