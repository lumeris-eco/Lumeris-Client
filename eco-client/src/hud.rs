//! What is always open in a map: the character's own values, the chat and the map in the corner.
//!
//! From eco.exe: opening them `0x88f2b0`, values `0x76a800`, `0x76b6e0` and `0x76da60`, chat `0x75f2c0`, `0x75f5d0`, `0x7600d0`,
//! `0x75ee30` and `0x882860`, the line to write in `0x755530`, `0x755ad0`, `0x755ea0` and `0x7560a0`, small map `0x787390`, `0x78d080` and
//! `0x78d4d0`.

use crate::create_ui::Lists;
use crate::info::Texts;
use crate::text::Text;
use crate::ui::{
    self, Art, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Slot,
    Sprite, Window, brown_digit, digits,
};
use eco_assets::tex::Texture;
use eco_protocol::map::{Audience, Levels, say};
use eco_render::ui::TextureId;
use std::collections::VecDeque;
use std::rc::Rc;
use winit::keyboard::NamedKey;

const VALUES: u16 = 0x76;
const LOG: u16 = 0x77;
pub const LINE: u16 = 0x20;
const MINI_MAP: u16 = 0xBE;

/// Caption buttons that all windows share.
const LOCK: u16 = 0x15;
const SIZE: u16 = 4;

const FILTER: u16 = 0x79;
const SCROLL: u16 = 0x78;
const MODE: u16 = 0x21;
const EDIT: u16 = 0x29;

const WHITE: u32 = 0xFFFF_FFFF;
const LETTERS: usize = 62;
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

/// What the window shows of the own character.
#[derive(Default)]
pub struct Own {
    pub name: String,
    pub levels: Levels,
    pub job: u32,
    pub joint: u32,
    /// HP, MP, SP and EP, and how much there can be.
    pub points: [u64; 4],
    pub most: [u64; 4],
    /// Experience in the level and in that of the job, in thousandths.
    pub shares: [u32; 2],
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
}

pub struct Hud {
    texts: Rc<Texts>,
    lists: Rc<Lists>,
    pub own: Own,
    opened: bool,
    lines: VecDeque<Line>,
    rows: Vec<Row>,
    /// Width and font that the rows are for; none when a line is new.
    broken: Option<(i32, i32)>,
    /// Bits of the channels that show.
    channels: u32,
    pub mode: usize,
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
}

fn bar_digit(n: i32) -> Sprite {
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

impl Own {
    fn art(&self) -> Vec<Art> {
        let label = |x, y, u, w| Art::Sprite(Sprite(Sheet::Digits, [u, 47, w, 10]), (x, y));
        let mut art = vec![
            label(5, 36, 111, 17),
            label(122, 36, 158, 20),
            label(5, 53, 132, 22),
            label(122, 53, 132, 22),
            label(5, 70, 181, 16),
            label(5, 87, 199, 18),
            label(5, 104, 220, 15),
            label(5, 121, 239, 15),
            Art::Text(Font::Small, (5, 6), self.name.clone(), WHITE, true),
        ];
        let job = self.levels.job(self.job, self.joint);
        for (x, level) in [(5, self.levels.level), (122, job)] {
            digits(&mut art, level.into(), 3, (x + 40, 35), brown_digit);
        }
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
        for (x, share) in [31, 148].into_iter().zip(self.shares) {
            bar(x, 53, 90, (198, 57), (207, 36), share);
        }
        let looks = [
            ((180, 57), (201, 36)),
            ((234, 57), (219, 36)),
            ((216, 57), (213, 36)),
            ((231, 208), (248, 4)),
        ];
        for (i, (back, fill)) in looks.into_iter().enumerate() {
            let share = share(self.points[i], self.most[i]);
            bar(31, 70 + 17 * i as i32, 207, back, fill, share);
        }
        for (x, share) in [31, 148].into_iter().zip(self.shares) {
            let end = x + 90;
            digits(&mut art, (share / 10).into(), 2, (end - 44, 53), bar_digit);
            let sign = |u, v, w, h| Sprite(Sheet::Digits, [u, v, w, h]);
            art.push(Art::Sprite(sign(189, 39, 3, 6), (end - 24, 58)));
            digits(&mut art, (share % 10).into(), 1, (end - 24, 53), bar_digit);
            art.push(Art::Sprite(sign(191, 33, 9, 11), (end - 12, 53)));
        }
        for (i, (part, all)) in self.points.into_iter().zip(self.most).enumerate() {
            let y = 70 + 17 * i as i32;
            digits(&mut art, part, 5, (31 + 207 - 90, y), bar_digit);
            let slash = Sprite(Sheet::Digits, [111, 33, 7, 11]);
            art.push(Art::Sprite(slash, (31 + 207 - 48, y)));
            digits(&mut art, all, 5, (31 + 207 - 42, y), bar_digit);
        }
        art
    }
}

/// A button in the title: small or large, and where its looks start in the large sheet. Normal, under the mouse, pressed.
fn caption(id: u16, right: i32, place: i32, large: bool, locked: bool) -> Control {
    if !large {
        let at = [right - 18 - 15 * place, -5, 14, 14];
        // Those of the locked one are below each other elsewhere.
        if id == LOCK && locked {
            return Control::button(id, at, Sheet::Arrows, (240, 24)).looks([0, 1, 0, 3, 0]);
        }
        let u = match id {
            CLOSE => 124,
            SIZE => 96,
            _ => 180,
        };
        return Control::button(id, at, Sheet::Arrows, (u, 160)).looks([0, 1, 0, 3, 0]);
    }
    let at = [right - 28 - 25 * place, -13, 24, 24];
    lock_button(id, at, locked)
}

fn lock_button(id: u16, at: [i32; 4], locked: bool) -> Control {
    let from = match id {
        CLOSE => (208, 28),
        LOCK if locked => (184, 124),
        LOCK => (232, 28),
        _ => (208, 124),
    };
    Control::button(id, at, Sheet::Title, from).looks([0, 1, 0, 3, 0])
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

impl Hud {
    pub fn new(name: String, texts: Rc<Texts>, lists: Rc<Lists>) -> Self {
        Self {
            texts,
            lists,
            own: Own {
                name,
                ..Default::default()
            },
            opened: false,
            lines: VecDeque::new(),
            rows: Vec::new(),
            broken: None,
            channels: 511,
            mode: 0,
            special: None,
            said: VecDeque::new(),
            recalled: None,
            repeats: 0,
            picture: Picture::default(),
            large: false,
            marks: [Vec::new(), Vec::new()],
        }
    }

    /// Another map; without a picture there is no small one.
    pub fn enter(&mut self, name: String, picture: Option<Texture>) {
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
            size: (249, 146),
            title: Some(String::new()),
            inset: true,
            ..Default::default()
        };
        // TODO: the button that makes a flat bar of this window is not here, add it with that bar (`0x76a920`).
        values
            .controls
            .push(lock_button(LOCK, [192, 4, 24, 24], false));

        let mut log = Window {
            id: LOG,
            at: (5, height - 192),
            size: (500, 160),
            title: Some(self.texts.get("GAME_LOG_TITLE").to_owned()),
            limits: Some([378, 800, 94, 554]),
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
        log.controls.push(caption(LOCK, 500, 0, true, false));

        let mut line = Window {
            id: LINE,
            at: (5, height - 25),
            size: (550, 20),
            bare: true,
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
        // TODO: the rooms have no button yet, add it with those windows.
        for mode in 0..4 {
            let at = [18 + 20 * mode, 1, 18, 18];
            let id = MODE + mode as u16;
            line.controls
                .push(Control::button(id, at, Sheet::Chat, (18 * mode, 180)));
        }
        let part = |u, v, w| Sprite(Sheet::Frames, [u, v, w, 20]);
        line.art = vec![
            Art::Sprite(part(0, 175, 20), (0, 0)),
            Art::Tile(part(20, 175, 78), [20, 0, 178, 20]),
            Art::Sprite(part(98, 175, 2), (178, 0)),
            Art::Stretch(part(100, 175, 12), [180, 0, 537, 20]),
            Art::Sprite(part(113, 175, 13), (537, 0)),
            Art::Sprite(part(205, 208, 26), (524, 0)),
        ];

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
    pub fn prepare(&mut self, desktop: &mut Desktop, painter: &mut Painter, now: &Now) {
        if !std::mem::replace(&mut self.opened, true) {
            self.open(desktop, &painter.text);
        }
        if let Some(window) = desktop.window(VALUES) {
            window.art = self.own.art();
            let look = locked(window.locked);
            if let Some(Kind::Button { sprite, .. }) = window.control(LOCK).map(|c| &mut c.kind) {
                *sprite = look;
            }
        }
        if let Some(window) = desktop.window(LOG) {
            self.prepare_log(window, painter, now);
        }
        let mode = self.mode_now(now.control, now.alt);
        if let Some(window) = desktop.window(LINE) {
            for i in 0..4 {
                if let Some(control) = window.control(MODE + i) {
                    let looks = match usize::from(i) == mode {
                        true => [3; 5],
                        false => [0, 1, 0, 2, 0],
                    };
                    if let Kind::Button { looks: l, .. } = &mut control.kind {
                        *l = looks;
                    }
                }
            }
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

    fn prepare_log(&mut self, window: &mut Window, painter: &Painter, now: &Now) {
        let font = match now.log_font {
            2 => Font::Tiny,
            1 => Font::Usual,
            _ => Font::Small,
        };
        let letters = painter.font(font);
        let ((w, h), step) = (window.size, letters.line());
        let names = 14 * step;
        let view = ((h - 17 - 46) / step).max(1) as usize;
        let fresh = self.broken != Some((w, now.log_font));
        if fresh {
            self.broken = Some((w, now.log_font));
            self.rows.clear();
            for line in &self.lines {
                if channel(line.id).is_some_and(|c| self.channels >> c & 1 == 0) {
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
                (Kind::Button { sprite, .. }, LOCK) => {
                    *sprite = locked(window.locked);
                    control.rect = [w - 28, -13, w - 4, 11];
                }
                (Kind::Button { sprite, .. }, id) => {
                    let order = FILTERS
                        .iter()
                        .position(|(channel, ..)| FILTER + *channel as u16 == id);
                    let Some(order) = order else { continue };
                    let (channel, sheet, on, off) = FILTERS[order];
                    let shows = self.channels >> channel & 1 == 1;
                    let (u, v) = if shows { on } else { off };
                    *sprite = Sprite(sheet, [u, v, 45, 17]);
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
                let art = Art::Text(font, (x, y), text.to_owned(), row.color, true);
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

    fn prepare_map(&self, window: &mut Window, painter: &Painter, now: &Now) {
        let picture = self.picture.size.zip(self.picture.id);
        let Some(((w, h), id)) = picture else {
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
        window.controls.push(caption(CLOSE, width, 0, large, false));
        let sizes = w > 128 || h > 128;
        if sizes {
            window.controls.push(caption(SIZE, width, 1, large, false));
        }
        let place = 1 + i32::from(sizes);
        window
            .controls
            .push(caption(LOCK, width, place, large, window.locked));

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
                    id: 0,
                    rect: [x - 4, y - 4, x + mark_w + 4, y + mark_h + 4],
                    kind: Kind::Slot(Slot {
                        tip: mark.tip.clone(),
                        ..Default::default()
                    }),
                });
            }
            Some(Art::Sprite(mark.sprite, (x, y)))
        };
        let below: Vec<Art> = self.marks[0].iter().filter_map(&mut place).collect();
        let above: Vec<Art> = self.marks[1].iter().filter_map(&mut place).collect();
        window.controls.append(&mut tips);
        window.art = vec![
            Art::Fill([5, 16, width - 5, height - 5], alpha << 24),
            Art::Text(Font::Tiny, (8, -5), title, WHITE, true),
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
    }

    fn mode_now(&self, control: bool, alt: bool) -> usize {
        let held = match (control, alt) {
            (true, false) => 1,
            (false, true) => 2,
            _ => return self.mode,
        };
        // Held while it is chosen anyway: say it aloud.
        if held == self.mode { 0 } else { held }
    }

    /// A letter while no window has the keys starts a line (`0x5536b0`).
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
        self.picture.size.is_some()
    }

    pub fn toggle_map(&self, desktop: &mut Desktop) {
        if let Some(window) = desktop.window(MINI_MAP) {
            window.hidden = !window.hidden;
        }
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
            (LINE, mode) => {
                self.mode = usize::from(mode - MODE);
                self.begin(desktop);
            }
            (_, LOCK) => {
                let window = desktop.window(window)?;
                window.locked = !window.locked;
                let is_locked = window.locked;
                if let Some(Kind::Button { sprite, .. }) = window.control(LOCK).map(|c| &mut c.kind)
                {
                    *sprite = locked(is_locked);
                }
            }
            (LOG, _) => {
                let bit = 1 << (control - FILTER);
                if self.channels != bit {
                    self.channels ^= bit;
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
        if self.forbids(&text) {
            return None;
        }
        if text.starts_with('/') || mode == 3 {
            self.special = Some((mode, text));
            return None;
        }
        say(
            [Audience::Near, Audience::Party, Audience::Ring][mode],
            &text,
        )
    }
}

fn locked(on: bool) -> Sprite {
    let (u, v) = if on { (184, 124) } else { (232, 28) };
    Sprite(Sheet::Title, [u, v, 24, 24])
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
        let mut hud = Hud::new("Aragon".into(), texts, lists);
        hud.open(&mut desktop, &text);
        (hud, desktop, text)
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
    fn one_channel_always_shows() {
        let (mut hud, mut desktop, _) = hud();
        for channel in [0, 1, 2, 5, 6, 7, 8, 3, 4] {
            hud.command((LOG, FILTER + channel), &mut desktop, (false, false));
        }
        assert_eq!(hud.channels, 1 << 4);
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
