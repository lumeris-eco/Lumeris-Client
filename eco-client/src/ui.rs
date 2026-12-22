//! Windows with buttons, labels and an input line, drawn with the client's own pictures. Everything is in pixels of
//! the interface, positions inside a window count from its corner.
//!
//! From eco.exe: frames `0x997020`, title `0x998e90`, buttons `0x9a9da0` and `0x9aa7a0`, input line `0x9a8e70` and
//! `0x9aa3c0`, list `0x9a9140` and `0x9aa9b0`, check box `0x9abc50`, message boxes `0x690bb0`, who gets the mouse and the keys `0x54d250` and `0x997db0`, dragging `0x999410`, fades `0x54e0e0`.

use crate::net::invalid;
use crate::text::{BROWN, LINE, Text};
use eco_assets::tex::{Texture, parse_png};
use eco_render::Renderer;
use eco_render::ui::{Rect, TextureId, Ui};
use std::io::Result;
use std::path::Path;
use std::time::{Duration, Instant};
use winit::keyboard::NamedKey;

const WHITE: u32 = 0xFFFF_FFFF;
/// How far the title stands out above its window.
const TITLE_ABOVE: i32 = 17;
const TITLE_HEIGHT: i32 = 33;
/// A button that Esc presses while it has the focus.
pub const CANCEL: u16 = 2;
/// Also what Enter in an input line stands for.
pub const OK: u16 = 1;

/// Id of every message box.
pub const MESSAGE: u16 = 1;
/// A row of a list.
const ROW: i32 = LINE + 2;
/// Windows' own default for two clicks that belong together.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// Picture files the sprites are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Buttons,
    Arrows,
    Buttons2,
    Frames,
    Labels,
    Labels2,
    Title,
    Mascot,
}

const SHEETS: [&str; 8] = [
    "winparts_00",
    "winparts_01",
    "winparts_02",
    "winparts_10",
    "winparts_12",
    "winparts_13",
    "winparts_39",
    "tiny",
];

/// A part of a sheet: left, top, width, height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite(pub Sheet, pub [i32; 4]);

/// Nine pieces in [`Sheet::Frames`]: where they start, and the widths of the columns, which are also the heights of
/// the rows.
struct Frame {
    at: (i32, i32),
    cells: [i32; 3],
}

const WINDOW: Frame = Frame {
    at: (0, 36),
    cells: [12, 24, 12],
};
const FIELD: Frame = Frame {
    at: (96, 36),
    cells: [16; 3],
};
const INPUT: Frame = Frame {
    at: (48, 36),
    cells: [16; 3],
};

pub enum Kind {
    Picture(Sprite),
    /// One line in the middle of its field.
    Label {
        text: String,
        color: u32,
    },
    /// A message, with its lines from the top left.
    Message(String),
    /// The sprite is the normal look; hover, focus, pressed and disabled follow below it.
    Button {
        sprite: Sprite,
        enabled: bool,
    },
    Input(Input),
    /// Whether it is ticked.
    Check(bool),
    List(List),
}

/// Rows of text of which one is selected. The client's scroll bar never shows: its range is set while the list is
/// still empty.
#[derive(Default)]
pub struct List {
    pub rows: Vec<String>,
    pub selected: usize,
    /// The first row in view.
    first: usize,
}

impl List {
    pub fn new(rows: Vec<String>, selected: usize) -> Self {
        Self {
            rows,
            selected,
            first: 0,
        }
    }

    fn scroll(&mut self, rows: isize, height: i32) {
        let last = self.rows.len().saturating_sub((height / ROW) as usize);
        self.first = self.first.saturating_add_signed(rows).min(last);
    }

    fn key(&mut self, key: NamedKey, height: i32) {
        match key {
            NamedKey::ArrowUp | NamedKey::ArrowLeft => {
                self.selected = self.selected.saturating_sub(1);
            }
            NamedKey::ArrowDown | NamedKey::ArrowRight if self.selected + 1 < self.rows.len() => {
                self.selected += 1;
            }
            _ => return,
        }
        self.reveal(height);
    }

    /// Brings the selected row into view: at the top, or at the bottom near the end (`0x9abda0`).
    fn reveal(&mut self, height: i32) {
        let view = (height / ROW) as usize;
        if !(self.first..self.first + view).contains(&self.selected) {
            let near_end = self.selected + view > self.rows.len();
            let above = if near_end { view - 1 } else { 0 };
            self.first = self.selected.saturating_sub(above);
        }
    }
}

/// One line of text. Selecting and the clipboard are not here.
#[derive(Default)]
pub struct Input {
    pub text: Vec<char>,
    max: usize,
    caret: usize,
    /// The first letter in view.
    first: usize,
    /// Seconds; the caret shows in the second half of each.
    phase: f32,
    /// Width of the asterisk that stands for every letter.
    star: i32,
    /// Widths of the ASCII letters where the text itself shows. Such a line takes no others.
    plain: Vec<i32>,
    /// Takes only ASCII letters (`0x9a5960`).
    pub ascii: bool,
}

impl Input {
    pub fn new(max: usize, text: &Text) -> Self {
        Self {
            max,
            star: text.advance('*'),
            ..Default::default()
        }
    }

    /// A line that shows what is typed.
    pub fn plain(max: usize, text: &Text) -> Self {
        Self {
            plain: (0..128u8).map(|c| text.advance(c.into())).collect(),
            ascii: true,
            ..Self::new(max, text)
        }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn set(&mut self, text: &str) {
        self.text = text.chars().take(self.max).collect();
        self.caret = self.text.len();
        self.first = 0;
    }

    fn width(&self, c: char) -> i32 {
        self.plain.get(c as usize).copied().unwrap_or(self.star)
    }

    /// How many letters from the first in view fit in `width`.
    fn fit(&self, width: i32) -> usize {
        let ends = self.text[self.first..].iter().scan(0, |end, &c| {
            *end += self.width(c);
            Some(*end)
        });
        ends.take_while(|&end| end <= width).count()
    }

    /// The gap between letters that is nearest to `x`.
    fn gap(&self, x: i32) -> usize {
        let mut left = 0;
        let passed = self.text[self.first..].iter().take_while(|&&c| {
            let middle = left + self.width(c) / 2;
            left += self.width(c);
            middle <= x
        });
        self.first + passed.count()
    }

    fn typed(&mut self, c: char) {
        if !c.is_control() && (c.is_ascii() || !self.ascii) && self.text.len() < self.max {
            self.text.insert(self.caret, c);
            self.caret += 1;
        }
    }

    fn key(&mut self, key: NamedKey) {
        match key {
            NamedKey::ArrowLeft => self.caret = self.caret.saturating_sub(1),
            NamedKey::ArrowRight => self.caret = (self.caret + 1).min(self.text.len()),
            NamedKey::Home => self.caret = 0,
            NamedKey::End => self.caret = self.text.len(),
            NamedKey::Delete if self.caret < self.text.len() => {
                self.text.remove(self.caret);
            }
            NamedKey::Backspace if self.caret > 0 => {
                self.caret -= 1;
                self.text.remove(self.caret);
            }
            _ => {}
        }
    }

    /// Brings the caret into view after a change, and shows it at once.
    fn follow(&mut self, width: i32) {
        self.first = self.first.min(self.caret);
        while self.first + self.fit(width) < self.caret {
            self.first += 1;
        }
        self.phase = 0.5;
    }
}

pub struct Control {
    pub id: u16,
    pub rect: Rect,
    pub kind: Kind,
}

impl Control {
    pub fn button(id: u16, [x, y, w, h]: [i32; 4], sheet: Sheet, (u, v): (i32, i32)) -> Self {
        Self {
            id,
            rect: [x, y, x + w, y + h],
            kind: Kind::Button {
                sprite: Sprite(sheet, [u, v, w, h]),
                enabled: true,
            },
        }
    }

    /// Whether it can be clicked and have the focus.
    fn active(&self) -> bool {
        match self.kind {
            Kind::Button { enabled, .. } => enabled,
            Kind::Input(_) | Kind::Check(_) | Kind::List(_) => true,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct Window {
    pub id: u16,
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub title: Option<String>,
    /// The mascot in the corner.
    pub mascot: bool,
    /// Above the fade, and nothing else can be used while it is active.
    pub modal: bool,
    pub hidden: bool,
    /// Shows, but takes neither clicks nor keys.
    pub disabled: bool,
    pub controls: Vec<Control>,
    /// Index of the control that gets the keys.
    pub focus: usize,
}

impl Window {
    pub fn control(&mut self, id: u16) -> Option<&mut Control> {
        self.controls.iter_mut().find(|c| c.id == id)
    }

    pub fn enable(&mut self, id: u16, on: bool) {
        if let Some(Control {
            kind: Kind::Button { enabled, .. },
            ..
        }) = self.control(id)
        {
            *enabled = on;
        }
    }

    pub fn focus_on(&mut self, id: u16) {
        self.focus = self.controls.iter().position(|c| c.id == id).unwrap_or(0);
    }

    /// What a click or a key on a control comes to.
    fn used(&mut self, i: usize) -> Option<Command> {
        match &mut self.controls[i].kind {
            Kind::Check(on) => *on = !*on,
            Kind::Button { .. } => {}
            _ => return None,
        }
        Some((self.id, self.controls[i].id))
    }

    fn rect(&self) -> Rect {
        let ((x, y), (w, h)) = (self.at, self.size);
        [x, y, x + w, y + h]
    }

    fn place(&self, r: Rect) -> Rect {
        let (x, y) = self.at;
        [r[0] + x, r[1] + y, r[2] + x, r[3] + y]
    }
}

/// `0x68cf10` and `0x690bb0`.
pub fn message_box(message: &str, text: &Text, (width, height): (i32, i32)) -> Window {
    let (text_width, text_height) = text.size(message);
    let (w, h) = (text_width.max(58) + 32, text_height + 52);
    let button = [(w - 56) / 2, h - 26, 56, 16];
    let mut window = Window {
        id: MESSAGE,
        at: ((width - w) / 2, (height - h) / 2),
        size: (w, h),
        modal: true,
        controls: vec![
            Control {
                id: 0,
                rect: [16, 16, 16 + text_width, 16 + text_height],
                kind: Kind::Message(message.to_owned()),
            },
            Control::button(OK, button, Sheet::Buttons, (0, 0)),
        ],
        ..Default::default()
    };
    window.focus_on(OK);
    window
}

fn inside([left, top, right, bottom]: Rect, (x, y): (i32, i32)) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

/// What holds on to the mouse until its button is released.
#[derive(Clone, Copy, PartialEq)]
enum Capture {
    /// Window id and where in it the mouse took it.
    Drag(u16, (i32, i32)),
    /// Window id and index of the control.
    Press(u16, usize),
    /// The same, for the second click on a list.
    Double(u16, usize),
}

/// Id of the window and of the button in it that was used.
pub type Command = (u16, u16);

/// All windows, the front one last.
#[derive(Default)]
pub struct Desktop {
    windows: Vec<Window>,
    /// The window that gets the keys. None after a click on the scene.
    active: Option<u16>,
    pub size: (i32, i32),
    pub cursor: (i32, i32),
    capture: Option<Capture>,
    /// The button held down with a key.
    key: Option<(u16, usize)>,
    /// The last click on a list: when, where, and on which.
    clicked: Option<(Instant, (i32, i32), u16)>,
}

impl Desktop {
    pub fn open(&mut self, mut window: Window) {
        self.close(window.id);
        for control in &mut window.controls {
            let [left, top, right, bottom] = control.rect;
            match &mut control.kind {
                Kind::List(list) => list.reveal(bottom - top),
                Kind::Input(input) => input.follow(right - left - 8),
                _ => {}
            }
        }
        self.active = Some(window.id);
        self.windows.push(window);
    }

    pub fn close(&mut self, id: u16) {
        self.windows.retain(|w| w.id != id);
        self.release(id);
    }

    pub fn take(&mut self, id: u16) -> Option<Window> {
        let i = self.windows.iter().position(|w| w.id == id)?;
        let window = self.windows.remove(i);
        self.release(id);
        Some(window)
    }

    /// Whether no window gets the keys.
    pub fn idle(&self) -> bool {
        self.active.is_none()
    }

    pub fn window(&mut self, id: u16) -> Option<&mut Window> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    pub fn hide(&mut self, id: u16) {
        if let Some(w) = self.window(id) {
            w.hidden = true;
        }
        self.release(id);
    }

    /// Shows a window without taking the keys from a message box.
    pub fn show(&mut self, id: u16) {
        if let Some(w) = self.window(id) {
            w.hidden = false;
        }
        if !self.modal() {
            self.activate(id);
        }
    }

    /// Forgets what a window that goes away had to do with the mouse and the keys; the next one takes over.
    fn release(&mut self, id: u16) {
        if self.active == Some(id) {
            let next = self.windows.iter().rev().find(|w| !w.hidden);
            self.active = next.map(|w| w.id);
        }
        if matches!(self.capture, Some(Capture::Drag(w, _) | Capture::Press(w, _) | Capture::Double(w, _)) if w == id)
        {
            self.capture = None;
        }
        self.key = self.key.filter(|(w, _)| *w != id);
    }

    fn activate(&mut self, id: u16) {
        self.active = Some(id);
        if let Some(i) = self.windows.iter().position(|w| w.id == id) {
            let window = self.windows.remove(i);
            self.windows.push(window);
        }
    }

    fn modal(&self) -> bool {
        self.windows.last().is_some_and(|w| w.modal && !w.hidden)
    }

    /// The window under the cursor, and the control in it.
    fn hit(&self) -> Option<(&Window, Option<usize>)> {
        let windows = self
            .windows
            .iter()
            .rev()
            .filter(|w| !w.hidden && !w.disabled);
        let mut hits = windows.filter(|w| {
            let mut area = w.rect();
            if w.title.is_some() {
                area[1] -= TITLE_ABOVE;
            }
            inside(area, self.cursor)
        });
        let w = hits.next()?;
        let on = |c: &Control| c.active() && inside(w.place(c.rect), self.cursor);
        Some((w, w.controls.iter().rposition(on)))
    }

    /// False if the click is for the scene behind the windows.
    pub fn mouse_down(&mut self) -> bool {
        let modal = self.modal();
        let Some((window, control)) = self.hit() else {
            if !modal {
                self.active = None;
            }
            return false;
        };
        if modal && !window.modal {
            return false;
        }
        let (id, at) = (window.id, window.at);
        let (x, y) = self.cursor;
        self.activate(id);
        if let Some(i) = control {
            self.capture = Some(Capture::Press(id, i));
            let window = self.windows.last_mut().expect("just activated");
            window.focus = i;
            let left = window.place(window.controls[i].rect)[0] + 4;
            if let Kind::Input(input) = &mut window.controls[i].kind {
                input.caret = input.gap(x - left);
                input.phase = 0.5;
            }
            let top = window.place(window.controls[i].rect)[1];
            if let Kind::List(list) = &mut window.controls[i].kind {
                let row = list.first + ((y - top) / ROW) as usize;
                if row < list.rows.len() {
                    list.selected = row;
                }
                let near = |(x0, y0): (i32, i32)| (x - x0).abs() <= 2 && (y - y0).abs() <= 2;
                let again = self.clicked.take().is_some_and(|(when, place, window)| {
                    window == id && near(place) && when.elapsed() < DOUBLE_CLICK
                });
                if again {
                    self.capture = Some(Capture::Double(id, i));
                } else {
                    self.clicked = Some((Instant::now(), (x, y), id));
                }
            }
        } else if self.windows.last().is_some_and(|w| w.title.is_some()) && y < at.1 + 16 {
            self.capture = Some(Capture::Drag(id, (at.0 - x, at.1 - y)));
        }
        true
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.cursor = (x, y);
        let (width, height) = self.size;
        let Some(Capture::Drag(id, (dx, dy))) = self.capture else {
            return;
        };
        // Keeps the title of a window reachable.
        let y = if x >= width - 100 { y.max(24) } else { y };
        let x = x.min(width - 4).max(4);
        let y = y.min(height - 4).max(4);
        let Some(window) = self.window(id) else {
            return;
        };
        window.at = (x + dx, y + dy);
        let [left, top, right, bottom] = window.rect();
        let (w, h) = window.size;
        if right - 8 <= 0 || left + 8 >= width || bottom - 8 <= 0 || top + 8 >= height {
            let back = |from: i32, to: i32, size: i32, all: i32| match (from < 0, to > all) {
                (true, _) => 0,
                (_, true) => all - size,
                _ => from,
            };
            window.at = (back(left, right, w, width), back(top, bottom, h, height));
        }
    }

    /// A button counts when it is released with the mouse still on it.
    pub fn mouse_up(&mut self) -> Option<Command> {
        let (id, i) = match self.capture.take()? {
            // Two clicks on a list are the same as Enter.
            Capture::Double(id, _) => {
                let window = self.window(id)?;
                return (!window.hidden && !window.disabled).then_some((id, OK));
            }
            Capture::Press(id, i) => (id, i),
            Capture::Drag(..) => return None,
        };
        let (window, control) = self.hit()?;
        control.filter(|&c| window.id == id && c == i)?;
        self.window(id)?.used(i)
    }

    /// The wheel moves a list only while it has the keys, and selects nothing.
    pub fn wheel(&mut self, rows: isize) {
        if let Some(window) = self.focused() {
            let control = &mut window.controls[window.focus];
            if let Kind::List(list) = &mut control.kind {
                list.scroll(rows, control.rect[3] - control.rect[1]);
            }
        }
    }

    fn focused(&mut self) -> Option<&mut Window> {
        let id = self.active?;
        let window = self.window(id).filter(|w| !w.hidden && !w.disabled)?;
        let active = window.controls.get(window.focus)?.active();
        active.then_some(window)
    }

    pub fn key_down(&mut self, key: NamedKey, shift: bool) -> Option<Command> {
        let window = self.focused()?;
        let (id, focus) = (window.id, window.focus);
        if key == NamedKey::Tab {
            let count = window.controls.len();
            let step = if shift { count - 1 } else { 1 };
            let mut next = (1..=count).map(|n| (focus + n * step) % count);
            window.focus = next.find(|&i| window.controls[i].active())?;
            return None;
        }
        let control = &mut window.controls[focus];
        let width = control.rect[2] - control.rect[0] - 8;
        match &mut control.kind {
            Kind::Input(_) | Kind::List(_) if key == NamedKey::Enter => return Some((id, OK)),
            Kind::List(list) => list.key(key, control.rect[3] - control.rect[1]),
            Kind::Input(input) => {
                input.key(key);
                input.follow(width);
            }
            _ if key == NamedKey::Enter || key == NamedKey::Escape && control.id == CANCEL => {
                self.key = Some((id, focus));
            }
            _ => {}
        }
        None
    }

    /// A button held with a key counts when the key is released.
    pub fn key_up(&mut self, key: NamedKey) -> Option<Command> {
        let (id, i) = self.key?;
        let kind = &self.window(id)?.controls.get(i)?.kind;
        match key {
            NamedKey::Enter | NamedKey::Escape => {}
            NamedKey::Space if matches!(kind, Kind::Check(_)) => {}
            _ => return None,
        }
        self.key = None;
        self.focused()
            .filter(|w| w.id == id && w.focus == i)?
            .used(i)
    }

    pub fn typed(&mut self, text: &str) {
        let Some(window) = self.focused() else {
            return;
        };
        let held = (window.id, window.focus);
        let control = &mut window.controls[window.focus];
        let width = control.rect[2] - control.rect[0] - 8;
        if let Kind::Input(input) = &mut control.kind {
            text.chars().for_each(|c| input.typed(c));
            input.follow(width);
        }
        // Counts when the key is released, however long it is down (`0x9aa360`).
        if matches!(control.kind, Kind::Check(_)) && text == " " {
            self.key = Some(held);
        }
    }

    pub fn update(&mut self, dt: f32) {
        if let Some(window) = self.focused()
            && let Kind::Input(input) = &mut window.controls[window.focus].kind
        {
            input.phase += dt;
            if input.phase > 1.0 {
                input.phase = 0.0;
            }
        }
    }

    /// Everything, with the fade below the message boxes.
    pub fn draw(&self, painter: &mut Painter, fade: &Fade) {
        let shown = |modal| {
            let windows = self.windows.iter();
            windows.filter(move |w| w.modal == modal && !w.hidden)
        };
        for w in shown(false) {
            self.draw_window(painter, w);
        }
        fade.draw(painter, self.size);
        for w in shown(true) {
            self.draw_window(painter, w);
        }
    }

    fn draw_window(&self, p: &mut Painter, w: &Window) {
        let [left, top, right, bottom] = w.rect();
        p.frame(&WINDOW, w.rect());
        if let Some(title) = &w.title {
            p.title([left, right], top - TITLE_ABOVE, title);
        }
        if w.mascot {
            p.sprite(
                Sprite(Sheet::Mascot, [0, 0, 128, 128]),
                right - 128,
                bottom - 128,
            );
        }
        for c in &w.controls {
            if let Kind::Label { .. } = c.kind {
                p.frame(&FIELD, w.place(c.rect));
            }
        }
        for (i, c) in w.controls.iter().enumerate() {
            let [left, top, right, bottom] = w.place(c.rect);
            match &c.kind {
                Kind::Picture(sprite) => p.sprite(*sprite, left, top),
                Kind::Label { text, color } => {
                    let line = p.text.shorten(text, right - left);
                    let x = left + (right - left - p.text.width(&line)) / 2;
                    let y = top + (bottom - top - LINE) / 2;
                    p.text.draw(&mut p.ui, (x, y), &line, *color, false);
                }
                Kind::Message(text) => {
                    p.text.draw(&mut p.ui, (left, top), text, BROWN, false);
                }
                Kind::Button { sprite, enabled } => {
                    let held = self.capture == Some(Capture::Press(w.id, i))
                        || self.key == Some((w.id, i));
                    let look = match () {
                        _ if !enabled || w.disabled => 4,
                        _ if held => 3,
                        _ if inside(w.place(c.rect), self.cursor) => 1,
                        _ if w.focus == i => 2,
                        _ => 0,
                    };
                    let Sprite(sheet, [u, v, width, height]) = *sprite;
                    let looks = Sprite(sheet, [u, v + look * height, width, height]);
                    p.sprite(looks, left, top);
                }
                Kind::Input(input) => {
                    p.frame(&INPUT, w.place(c.rect));
                    let (x, y) = (left + 4, top + 3);
                    let shown = &input.text[input.first..][..input.fit(right - left - 8)];
                    let line = if input.plain.is_empty() {
                        "*".repeat(shown.len())
                    } else {
                        shown.iter().collect()
                    };
                    p.text.draw(&mut p.ui, (x, y), &line, WHITE, true);
                    let focused = self.active == Some(w.id) && w.focus == i && !w.disabled;
                    if focused && input.phase >= 0.5 {
                        let before = &input.text[input.first..input.caret];
                        let caret: i32 = before.iter().map(|&c| input.width(c)).sum();
                        let x = x + caret - (p.text.advance('|') >> 1);
                        p.text.draw(&mut p.ui, (x, y), "|", WHITE, false);
                    }
                }
                Kind::Check(on) => {
                    let focused = self.active == Some(w.id) && w.focus == i;
                    let look = i32::from(*on) + 2 * i32::from(focused);
                    p.sprite(Sprite(Sheet::Buttons, [12 * look, 240, 12, 12]), left, top);
                }
                Kind::List(list) => {
                    p.frame(&INPUT, [left - 4, top - 4, right + 4, bottom + 4]);
                    let view = ((bottom - top) / ROW) as usize;
                    let rows = list.rows.iter().enumerate().skip(list.first).take(view);
                    for ((n, row), y) in rows.zip((top..).step_by(ROW as usize)) {
                        if n == list.selected {
                            let focused = self.active == Some(w.id) && w.focus == i;
                            // `0x9a9140`, and `0x54b201` for the second.
                            let color = if focused { 0xE065_9CE1 } else { 0xB065_9CE1 };
                            p.ui.fill([left, y, right, y + ROW], color);
                        }
                        p.text.draw(&mut p.ui, (left + 2, y + 1), row, WHITE, true);
                    }
                }
            }
        }
    }
}

/// Draws the pieces that windows are made of.
pub struct Painter {
    pub ui: Ui,
    pub text: Text,
    sheets: Vec<TextureId>,
}

impl Painter {
    /// `data` is the game's data folder.
    pub fn open(renderer: &Renderer, data: &Path) -> Result<Self> {
        let mut ui = Ui::new(renderer);
        let mut sheets = Vec::new();
        for name in SHEETS {
            let path = data.join(format!("sprite/interface/ui/{name}.png"));
            let bytes = std::fs::read(&path)
                .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
            let sheet: Texture =
                parse_png(&bytes).ok_or_else(|| invalid(format!("{name}.png: rusak")))?;
            sheets.push(ui.add(&sheet));
        }
        Ok(Self {
            ui,
            text: Text::open()?,
            sheets,
        })
    }

    pub fn sprite(&mut self, sprite: Sprite, x: i32, y: i32) {
        let [_, _, w, h] = sprite.1;
        self.tile(sprite, [x, y, x + w, y + h]);
    }

    /// Repeats the sprite from the top left; the last ones are cut off.
    fn tile(&mut self, Sprite(sheet, [u, v, w, h]): Sprite, [left, top, right, bottom]: Rect) {
        let sheet = self.sheets[sheet as usize];
        for y in (top..bottom).step_by(h as usize) {
            for x in (left..right).step_by(w as usize) {
                let (w, h) = (w.min(right - x), h.min(bottom - y));
                let to = [x, y, x + w, y + h];
                self.ui.picture(sheet, to, [u, v, u + w, v + h], WHITE);
            }
        }
    }

    /// Corners as they are, sides repeated, and the middle stretched.
    fn frame(&mut self, frame: &Frame, [left, top, right, bottom]: Rect) {
        let [a, b, c] = frame.cells;
        let (u, v) = frame.at;
        let columns = [(u, a), (u + a, b), (u + a + b, c)];
        let rows = [(v, a), (v + a, b), (v + a + b, c)];
        let xs = [(left, left + a), (left + a, right - c), (right - c, right)];
        let ys = [(top, top + a), (top + a, bottom - c), (bottom - c, bottom)];
        for (j, ((v, h), (y0, y1))) in rows.into_iter().zip(ys).enumerate() {
            for (i, ((u, w), (x0, x1))) in columns.into_iter().zip(xs).enumerate() {
                let to = [x0, y0, x1, y1];
                if (i, j) != (1, 1) {
                    self.tile(Sprite(Sheet::Frames, [u, v, w, h]), to);
                } else if x0 < x1 && y0 < y1 {
                    let sheet = self.sheets[Sheet::Frames as usize];
                    self.ui.picture(sheet, to, [u, v, u + w, v + h], WHITE);
                }
            }
        }
    }

    fn title(&mut self, [left, right]: [i32; 2], top: i32, title: &str) {
        let piece = |u, w| Sprite(Sheet::Title, [u, 0, w, TITLE_HEIGHT]);
        self.sprite(piece(0, 30), left, top);
        self.tile(
            piece(30, 6),
            [left + 30, top, right - 26, top + TITLE_HEIGHT],
        );
        self.sprite(piece(36, 26), right - 26, top);
        let y = top + (TITLE_HEIGHT - LINE) / 2;
        self.text
            .draw(&mut self.ui, (left + 7, y), title, WHITE, true);
    }
}

/// What covers everything between two screens.
#[derive(Default)]
pub struct Fade {
    /// White instead of black, until the screen shows again (`0x54e14e`).
    pub white: bool,
    seconds: f32,
    /// 1 is all covered. Stays as it is after the end.
    alpha: f32,
    running: bool,
    from: f32,
    to: f32,
    time: f32,
}

impl Fade {
    /// Covers the screen, or shows it again. A new fade starts at the beginning, one that takes over another where that is
    /// (`0x54d970`).
    pub fn start(&mut self, cover: bool) {
        self.seconds = 1.0;
        self.to = if cover { 1.0 } else { 0.0 };
        self.from = if self.running {
            self.alpha
        } else {
            1.0 - self.to
        };
        self.time = 0.0;
        self.running = true;
    }

    pub fn show_in(&mut self, seconds: f32) {
        self.start(false);
        self.seconds = seconds;
    }

    pub fn draw(&self, painter: &mut Painter, (width, height): (i32, i32)) {
        if self.covers() {
            let color = if self.white { 0xFF_FFFF } else { 0 };
            let shade = (self.alpha * 255.0) as u32;
            painter.ui.fill([0, 0, width, height], shade << 24 | color);
        }
    }

    pub fn covers(&self) -> bool {
        self.alpha > 0.001
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn update(&mut self, dt: f32) {
        if self.running {
            self.running = self.time <= self.seconds;
            self.time = self.time.min(self.seconds);
            self.alpha = self.from + (self.to - self.from) * self.time / self.seconds;
            self.time += dt;
            self.white &= self.running || self.to > 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u16) -> Window {
        Window {
            id,
            at: (20, 416),
            size: (261, 332),
            title: Some(String::new()),
            controls: vec![
                Control::button(OK, [10, 306, 56, 16], Sheet::Buttons, (0, 160)),
                Control::button(CANCEL, [72, 306, 56, 16], Sheet::Buttons, (56, 0)),
            ],
            ..Default::default()
        }
    }

    fn desktop() -> Desktop {
        let mut d = Desktop {
            size: (1024, 768),
            ..Default::default()
        };
        d.open(window(7));
        d
    }

    #[test]
    fn buttons_count_on_release() {
        let mut d = desktop();
        d.mouse_move(30, 722);
        assert!(d.mouse_down());
        assert_eq!(d.mouse_up(), Some((7, OK)));
        d.mouse_down();
        d.mouse_move(100, 722);
        assert_eq!(d.mouse_up(), None);
        d.window(7).unwrap().enable(OK, false);
        d.mouse_move(30, 722);
        assert!(d.mouse_down());
        assert_eq!(d.mouse_up(), None);
    }

    #[test]
    fn keys_go_to_the_focus() {
        let mut d = desktop();
        assert_eq!(d.key_down(NamedKey::Escape, false), None);
        assert_eq!(d.key_up(NamedKey::Escape), None);
        d.key_down(NamedKey::Tab, false);
        d.key_down(NamedKey::Escape, false);
        assert_eq!(d.key_up(NamedKey::Escape), Some((7, CANCEL)));
        d.key_down(NamedKey::Tab, true);
        d.key_down(NamedKey::Enter, false);
        assert_eq!(d.key_up(NamedKey::Enter), Some((7, OK)));
        // After a click on the scene nobody listens.
        d.mouse_move(600, 300);
        assert!(!d.mouse_down());
        d.key_down(NamedKey::Enter, false);
        assert_eq!(d.key_up(NamedKey::Enter), None);
    }

    #[test]
    fn windows_stay_within_reach() {
        let mut d = desktop();
        d.mouse_move(100, 399);
        d.mouse_down();
        d.mouse_move(500, 2);
        assert_eq!(d.window(7).unwrap().at, (420, 21));
        d.mouse_move(100, 5000);
        assert_eq!(d.window(7).unwrap().at, (20, 436));
        assert_eq!(d.mouse_up(), None);
    }

    #[test]
    fn message_box_blocks_the_rest() {
        let mut d = desktop();
        d.open(Window {
            modal: true,
            title: None,
            at: (400, 300),
            ..window(9)
        });
        // Such clicks go to the scene, as in the client.
        d.mouse_move(30, 722);
        assert!(!d.mouse_down());
        assert_eq!(d.mouse_up(), None);
        d.mouse_move(5, 5);
        assert!(!d.mouse_down());
        d.key_down(NamedKey::Enter, false);
        assert_eq!(d.key_up(NamedKey::Enter), Some((9, OK)));
        d.close(9);
        d.key_down(NamedKey::Enter, false);
        assert_eq!(d.key_up(NamedKey::Enter), Some((7, OK)));
    }

    #[test]
    fn input_line_scrolls_and_edits() {
        let mut input = Input {
            max: 5,
            star: 10,
            ..Default::default()
        };
        for c in "1234\r567".chars() {
            input.typed(c);
            input.follow(30);
        }
        assert_eq!((input.text.len(), input.caret, input.first), (5, 5, 2));
        input.key(NamedKey::Home);
        input.follow(30);
        assert_eq!(input.first, 0);
        input.key(NamedKey::Delete);
        input.key(NamedKey::End);
        input.key(NamedKey::Backspace);
        assert_eq!(input.text, ['2', '3', '4']);
    }

    #[test]
    fn plain_text_scrolls_by_its_widths() {
        let mut widths = vec![10; 128];
        widths[usize::from(b'i')] = 2;
        let mut input = Input {
            max: 20,
            plain: widths,
            ascii: true,
            ..Default::default()
        };
        for c in "iiéiiab".chars() {
            input.typed(c);
            input.follow(20);
        }
        assert_eq!((input.text().as_str(), input.first), ("iiiiab", 4));
        input.key(NamedKey::Home);
        input.follow(20);
        assert_eq!((input.first, input.fit(20)), (0, 5));
        assert_eq!(
            (input.gap(-5), input.gap(3), input.gap(14), input.gap(99)),
            (0, 2, 5, 6)
        );
    }

    #[test]
    fn opened_lists_show_what_is_selected() {
        for (selected, first) in [(0, 0), (7, 0), (8, 1), (9, 2)] {
            let mut list = List::new(vec![String::new(); 10], selected);
            list.reveal(128);
            assert_eq!(list.first, first, "{selected}");
        }
        let mut list = List::new(vec![String::new(); 200], 150);
        list.reveal(128);
        assert_eq!(list.first, 150);
    }

    #[test]
    fn list_and_check_box() {
        let mut d = desktop();
        let rows = (0..10).map(|n| n.to_string()).collect();
        d.open(Window {
            title: None,
            at: (0, 0),
            size: (200, 200),
            controls: vec![
                Control {
                    id: 5,
                    rect: [0, 0, 100, 128],
                    kind: Kind::List(List::new(rows, 0)),
                },
                Control {
                    id: 6,
                    rect: [0, 150, 12, 162],
                    kind: Kind::Check(false),
                },
            ],
            ..window(8)
        });
        let list = |d: &mut Desktop| match &d.window(8).unwrap().controls[0].kind {
            Kind::List(l) => (l.selected, l.first),
            _ => panic!(),
        };
        d.mouse_move(20, 40);
        d.mouse_down();
        assert_eq!(d.mouse_up(), None);
        assert_eq!(list(&mut d), (2, 0));
        d.mouse_down();
        assert_eq!(d.mouse_up(), Some((8, OK)));
        (0..6).for_each(|_| assert_eq!(d.key_down(NamedKey::ArrowDown, false), None));
        assert_eq!(list(&mut d), (8, 1));
        d.wheel(-9);
        assert_eq!(list(&mut d), (8, 0));
        assert_eq!(d.key_down(NamedKey::Enter, false), Some((8, OK)));
        d.mouse_move(5, 155);
        d.mouse_down();
        assert_eq!(d.mouse_up(), Some((8, 6)));
        assert!(matches!(
            d.window(8).unwrap().controls[1].kind,
            Kind::Check(true)
        ));
        (0..3).for_each(|_| d.typed(" "));
        d.key_up(NamedKey::Space);
        assert!(matches!(
            d.window(8).unwrap().controls[1].kind,
            Kind::Check(false)
        ));
        // The second click is not worth anything once the window is off.
        d.mouse_move(20, 40);
        d.mouse_down();
        d.mouse_up();
        d.mouse_down();
        d.window(8).unwrap().disabled = true;
        assert_eq!(d.mouse_up(), None);
        d.mouse_move(5, 155);
        d.mouse_down();
        assert_eq!(d.mouse_up(), None);
        assert_eq!(d.key_down(NamedKey::Enter, false), None);
    }

    #[test]
    fn fade_takes_a_second() {
        let mut f = Fade::default();
        f.start(true);
        let mut seen = Vec::new();
        while f.running() {
            f.update(0.25);
            seen.push(f.alpha);
        }
        assert_eq!(seen, [0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);
        f.start(false);
        f.update(0.6);
        f.update(0.1);
        assert!((f.alpha - 0.4).abs() < 1e-6);
        // Takes over from where the other one is.
        f.start(true);
        f.update(0.0);
        assert!((f.alpha - 0.4).abs() < 1e-6);
    }
}
