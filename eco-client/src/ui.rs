//! Windows with buttons, labels and an input line, drawn with the client's own pictures. Everything is in pixels of
//! the interface, positions inside a window count from its corner.
//!
//! From eco.exe: frames `0x997020`, title `0x998e90`, buttons `0x9a9da0` and `0x9aa7a0`, input line `0x9a8e70` and
//! `0x9aa3c0`, list `0x9a9140` and `0x9aa9b0`, check box `0x9abc50`, tabs `0x9a9b10` and `0x9aad10`, slider `0x9a9770`, `0x9aac00` and
//! `0x9aaf40`, scroll bar `0x9a94d0`, `0x9aaa10` and `0x9aae50`, tips `0x9aa190` and `0x9a9c70`, message boxes `0x690bb0`, who gets the mouse and the keys `0x54d250` and `0x997db0`, dragging `0x999410`, fades `0x54e0e0`.

use crate::net::invalid;
use crate::places::Places;
use crate::sound;
use crate::text::{BROWN, DARK_BROWN, LINE, SMALL, TINY, Text};
use crate::wipe;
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

/// The cross in the title of a window.
pub const CLOSE: u16 = 0x14;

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
    Tabs,
    Tabs2,
    Presets,
    Screenshot,
    Icons,
    Choices,
    Samples,
    Leave,
    Chat,
    Private,
    Digits,
    Menu,
    Menu2,
    Talk,
    TalkButtons,
    Sort,
    Load,
    Places,
    Wear,
    Storage,
    Part06,
    Part20,
    Part22,
    Part28,
    Part29,
    Part30,
    Part37,
    Part38,
    Part40,
    Part48,
    Part51,
    Part52,
    Box,
    Back,
    MapButtons,
    Worlds,
}

const SHEETS: [&str; 44] = [
    "winparts_00",
    "winparts_01",
    "winparts_02",
    "winparts_10",
    "winparts_12",
    "winparts_13",
    "winparts_39",
    "tiny",
    "winparts_03",
    "winparts_34",
    "winparts_15",
    "winparts_05",
    "uitype_00",
    "winparts_35",
    "winparts_44",
    "winparts_04",
    "winparts_11",
    "winparts_47",
    "uitype_01",
    "uitype_02",
    "uitype_03",
    "npcgrp/winbg_talkwnd",
    "winparts_21",
    "winparts_33",
    "winparts_41",
    "winparts_32",
    "winparts_16",
    "winparts_45",
    "winparts_06",
    "winparts_20",
    "winparts_22",
    "winparts_28",
    "winparts_29",
    "winparts_30",
    "winparts_37",
    "winparts_38",
    "winparts_40",
    "winparts_48",
    "winparts_51",
    "winparts_52",
    "npcgrp/winbg_talkwnd_2",
    "winparts_42",
    "winparts_17",
    "winparts_31",
];

/// A part of a sheet: left, top, width, height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite(pub Sheet, pub [i32; 4]);

/// Which of the fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Tiny,
    Small,
    Usual,
}

/// What a window draws by itself, on its frame and below its controls. Places count from its corner.
pub enum Art {
    Sprite(Sprite, (i32, i32)),
    /// In another colour.
    Tint(Sprite, (i32, i32), u32),
    /// A dark field, like that of an input line.
    Dark(Rect),
    /// A light one, for something that cannot be typed.
    Light(Rect),
    /// Stretched to its place.
    Stretch(Sprite, Rect),
    Tile(Sprite, Rect),
    /// Turned clockwise by so many radians.
    Turned(Sprite, (i32, i32), f32),
    Fill(Rect, u32),
    /// The dark field that text is written in.
    Field(Rect),
    Picture(TextureId, Rect, Rect, u32),
    /// White, brown or other text, with a shadow or without.
    Text(Font, (i32, i32), String, u32, bool),
}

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

/// Around tips.
const TIP: Frame = Frame {
    at: (0, 100),
    cells: [16; 3],
};
/// Around the whole screen.
const BORDER: Frame = Frame {
    at: (0, 0),
    cells: [4; 3],
};

/// Parts of a scroll bar, from its top.
const SCROLL_ARROW: i32 = 15;

/// Length and top of the thumb in a scroll bar of this height, and how far it can move.
fn thumb(height: i32, rows: usize, view: usize, first: usize) -> (i32, i32, i32) {
    let track = height - 2 * SCROLL_ARROW;
    let length = (track * view as i32 / rows.max(view).max(1) as i32).max(9);
    let free = track - length;
    let hidden = rows.saturating_sub(view).max(1) as i32;
    (length, SCROLL_ARROW + free * first as i32 / hidden, free)
}

/// How far the thumb of a slider is from its left end; it can go 100 pixels.
fn knob(value: i32, max: i32) -> i32 {
    100 * (value - 1) / (max - 1).max(1)
}

/// A number from the right end, without zeros in front. Digits are six pixels apart (`0x7a2290`).
pub fn digits(
    art: &mut Vec<Art>,
    value: u64,
    places: i32,
    (x, y): (i32, i32),
    digit: fn(i32) -> Sprite,
) {
    let mut rest = value;
    for i in 0..places {
        let at = (x + (places - i) * 6, y);
        art.push(Art::Sprite(digit((rest % 10) as i32), at));
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
}

/// A number with a comma after every three digits (`0x685be0`).
pub fn commas(n: u64) -> String {
    grouped(&n.to_string().chars().collect::<Vec<_>>())
}

/// 10 is a slash.
pub fn brown_digit(n: i32) -> Sprite {
    Sprite(Sheet::Labels, [6 * n, 0, 6, 12])
}

pub fn red_digit(n: i32) -> Sprite {
    Sprite(Sheet::Labels, [84 + 6 * n, 0, 6, 12])
}

pub fn blue_digit(n: i32) -> Sprite {
    Sprite(Sheet::Labels, [168 + 6 * n, 0, 6, 12])
}

/// White with a dark outline.
pub fn white_digit(n: i32) -> Sprite {
    Sprite(Sheet::Digits, [120 + 6 * n, 108, 6, 12])
}

pub enum Kind {
    /// Stretched to its place.
    Picture(Sprite),
    /// Small and straight on the window, and the tip that explains it.
    Name(String, String),
    /// One line in the middle of its place, straight on the window.
    Caption(String),
    /// A small one, from the left.
    Note(String),
    /// A small text in the middle of its field, and how far it is moved to the right.
    Value(String, i32),
    /// The selected look is below the other.
    Tab {
        sprite: Sprite,
        selected: bool,
    },
    /// From 1.
    Slider {
        value: i32,
        max: i32,
    },
    Scroll {
        rows: usize,
        view: usize,
        first: usize,
    },
    /// One line in the middle of its field.
    Label {
        text: String,
        color: u32,
    },
    /// A message, with its lines from the top left.
    Message(String),
    /// One of a list to choose from, lit under the mouse. `more`: it opens another list.
    Row {
        icon: Option<Sprite>,
        text: String,
        more: bool,
    },
    /// The sprite is the normal look. `looks`: how many heights below it are normal, hover, focus, pressed and disabled.
    /// Each 10 is a width to the right.
    Button {
        sprite: Sprite,
        enabled: bool,
        looks: [i32; 5],
        /// The looks are side by side instead.
        across: bool,
    },
    Input(Input),
    /// Whether it is ticked.
    Check(bool),
    List(List),
    Slot(Slot),
    /// Nothing to see, only the tip for this place.
    Tip(String),
}

/// A place for an item, which can be dragged to another one (`0x6899f0`, `0x720900`).
#[derive(Default)]
pub struct Slot {
    pub frame: Option<Sprite>,
    /// The item that can be taken.
    pub item: Option<u32>,
    /// Its picture, and how that is coloured.
    pub picture: Option<(TextureId, (i32, i32), u32)>,
    pub count: u16,
    /// Of a skill, at the same place as the number of items.
    pub level: u8,
    pub tip: String,
    /// A click on it does something at once, like a button. What it holds can still be taken.
    pub button: bool,
}

/// An item that was let go of: where it was, and the window and the control it is on now, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drop {
    pub item: u32,
    pub from: u16,
    pub to: Option<(u16, Option<u16>)>,
}

/// Rows of text of which one is selected. The client's scroll bar never shows: its range is set while the list is
/// still empty.
#[derive(Default)]
pub struct List {
    pub rows: Vec<String>,
    pub selected: usize,
    /// The first row in view.
    pub first: usize,
    /// Brown on the window itself, without a frame.
    pub plain: bool,
    /// Of the rows, if they are not all white.
    pub colors: Vec<u32>,
}

impl List {
    pub fn new(rows: Vec<String>, selected: usize) -> Self {
        Self {
            rows,
            selected,
            ..Default::default()
        }
    }

    fn scroll(&mut self, rows: isize, height: i32) {
        let last = self.rows.len().saturating_sub((height / ROW) as usize);
        self.first = self.first.saturating_add_signed(rows).min(last);
    }

    fn key(&mut self, key: NamedKey, height: i32) {
        match key {
            NamedKey::ArrowUp
            | NamedKey::ArrowLeft
            | NamedKey::ArrowDown
            | NamedKey::ArrowRight
                if self.selected >= self.rows.len() =>
            {
                self.selected = 0;
            }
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
        let seen = (self.first..self.first + view).contains(&self.selected);
        if !seen && self.selected < self.rows.len() {
            let near_end = self.selected + view > self.rows.len();
            let above = if near_end { view - 1 } else { 0 };
            self.first = self.selected.saturating_sub(above);
        }
    }
}

/// With a comma before every three digits from the end.
fn grouped(digits: &[char]) -> String {
    let mut text = String::new();
    for (i, &c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    text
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
    /// Widths of the ASCII letters where the text itself shows.
    /// TODO: any other counts as a full-width one; measure them once more than those can be typed.
    plain: Vec<i32>,
    /// Takes only ASCII letters (`0x9a5960`).
    pub ascii: bool,
    /// Takes only digits.
    pub digits: bool,
    /// An amount: shows commas, which are not in the text (`0x688490`).
    pub money: bool,
    /// Without a frame of its own.
    pub bare: bool,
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
        match self.plain.get(c as usize) {
            Some(&width) => width,
            None if self.plain.is_empty() => self.star,
            None => LINE,
        }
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
        let allowed = (c.is_ascii() || !self.ascii) && (c.is_ascii_digit() || !self.digits);
        let allowed = allowed && !(self.money && c == '0' && self.caret == 0);
        if !c.is_control() && allowed && self.text.len() < self.max {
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
                looks: [0, 1, 2, 3, 4],
                across: false,
            },
        }
    }

    /// Moves a scroll bar by this many rows.
    pub fn scroll(&mut self, by: isize) {
        if let Kind::Scroll { rows, view, first } = &mut self.kind {
            *first = first
                .saturating_add_signed(by)
                .min(rows.saturating_sub(*view));
        }
    }

    /// A button that may be of no use now.
    pub fn when(mut self, on: bool) -> Self {
        if let Kind::Button { enabled, .. } = &mut self.kind {
            *enabled = on;
        }
        self
    }

    /// For a button whose sheet has them in another order.
    pub fn looks(mut self, order: [i32; 5]) -> Self {
        if let Kind::Button { looks, .. } = &mut self.kind {
            *looks = order;
        }
        self
    }

    /// For a button whose looks are side by side in the sheet.
    pub fn across(mut self) -> Self {
        if let Kind::Button { across, .. } = &mut self.kind {
            *across = true;
        }
        self
    }

    /// Whether it can be clicked.
    fn active(&self) -> bool {
        match self.kind {
            Kind::Button { enabled, .. } => enabled,
            Kind::Tab { .. } | Kind::Scroll { .. } | Kind::Row { .. } | Kind::Slot(_) => true,
            _ => self.stops(),
        }
    }

    /// Whether it can have the focus.
    fn stops(&self) -> bool {
        match self.kind {
            Kind::Button { enabled, .. } => enabled && self.id != CLOSE,
            Kind::Tab { selected, .. } => selected,
            Kind::Input(_) | Kind::Check(_) | Kind::List(_) | Kind::Slider { .. } => true,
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
    /// A gear in the title, and a cross that closes the window.
    pub icon: bool,
    /// Where another picture than the gear is in its sheet.
    pub badge: Option<(i32, i32)>,
    /// The mascot in the corner.
    pub mascot: bool,
    /// As solid as the active window, also when it is not.
    pub solid: bool,
    /// Out of sight because the player wants to see the scene. It still counts otherwise.
    pub shelved: bool,
    /// Above the fade, and nothing else can be used while it is active.
    pub modal: bool,
    pub hidden: bool,
    /// Without a frame. Between its controls the mouse gets through, unless it is `whole`.
    pub bare: bool,
    pub whole: bool,
    /// Shows above the fade.
    pub above: bool,
    /// The strip of the title is inside, at the top.
    pub inset: bool,
    /// Cannot be moved or resized.
    pub locked: bool,
    /// Least and greatest width, and height, if the corner at the bottom right can be pulled.
    pub limits: Option<[i32; 4]>,
    pub art: Vec<Art>,
    /// The same on top of its controls.
    pub over: Vec<Art>,
    /// Shows, but takes neither clicks nor keys.
    pub disabled: bool,
    /// The Tab key does nothing.
    pub no_tabs: bool,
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

    /// Where a title starts.
    fn top(&self) -> i32 {
        let above = self.title.is_some() && !self.inset;
        self.at.1 - if above { TITLE_ABOVE } else { 0 }
    }

    /// The corner that resizes it.
    fn grip(&self) -> Option<Rect> {
        let (w, h) = self.size;
        self.limits.map(|_| self.place([w - 16, h - 16, w, h]))
    }

    pub fn focus_on(&mut self, id: u16) {
        self.focus = self.controls.iter().position(|c| c.id == id).unwrap_or(0);
    }

    /// The control that gets the keys.
    pub fn focused_id(&self) -> Option<u16> {
        self.controls.get(self.focus).map(|c| c.id)
    }

    /// The first row in view of a scroll bar.
    pub fn scrolled(&mut self, id: u16) -> usize {
        match self.control(id).map(|c| &c.kind) {
            Some(Kind::Scroll { first, .. }) => *first,
            _ => 0,
        }
    }

    /// Other controls. What is being typed stays, and so does who gets the keys.
    pub fn refill(&mut self, controls: Vec<Control>) {
        let focus = self.focused_id();
        let mut old = std::mem::replace(&mut self.controls, controls);
        if let Some(id) = focus {
            self.focus_on(id);
        }
        let typed = old.iter_mut().find(|c| Some(c.id) == focus);
        if let Some(Control {
            kind: Kind::Input(typed),
            ..
        }) = typed
            && let Some(Control {
                kind: Kind::Input(input),
                ..
            }) = self.controls.get_mut(self.focus)
        {
            *input = std::mem::take(typed);
        }
    }

    /// What a click or a key on a control comes to.
    fn used(&mut self, i: usize) -> Option<Command> {
        match &mut self.controls[i].kind {
            Kind::Check(on) => *on = !*on,
            Kind::Button { .. } | Kind::Row { .. } => {}
            Kind::Slot(slot) if slot.button => {}
            _ => return None,
        }
        Some((self.id, self.controls[i].id))
    }

    /// Brings a window that is out of sight back to the edge (`0x999a40`).
    fn pull_back(&mut self, (width, height): (i32, i32)) {
        let [left, top, right, bottom] = self.rect();
        let (w, h) = self.size;
        if right - 8 <= 0 || left + 8 >= width || bottom - 8 <= 0 || top + 8 >= height {
            let back = |from: i32, to: i32, size: i32, all: i32| match (from < 0, to > all) {
                (true, _) => 0,
                (_, true) => all - size,
                _ => from,
            };
            self.at = (back(left, right, w, width), back(top, bottom, h, height));
        }
    }

    /// The mouse goes down on a control.
    fn press(&mut self, i: usize, (x, y): (i32, i32)) -> Capture {
        let id = self.id;
        let [left, top, _, bottom] = self.place(self.controls[i].rect);
        if let Kind::Tab { .. } = self.controls[i].kind {
            for (n, control) in self.controls.iter_mut().enumerate() {
                if let Kind::Tab { selected, .. } = &mut control.kind {
                    *selected = n == i;
                }
            }
        }
        let control = &mut self.controls[i];
        let capture = match &mut control.kind {
            Kind::Slider { value, max } => {
                let x0 = left + knob(*value, *max);
                // Beside the thumb a slider only gets the focus.
                let on = inside([x0 - 5, top - 2, x0 + 17, bottom + 2], (x, y));
                if on {
                    Capture::Slide(id, i, x - x0)
                } else {
                    Capture::Press(id, i)
                }
            }
            Kind::Scroll { rows, view, first } => {
                let (length, thumb, _) = thumb(bottom - top, *rows, *view, *first);
                let part = y - top;
                let page = *view as isize - 1;
                let mut press = |by| {
                    control.scroll(by);
                    Capture::Press(id, i)
                };
                match () {
                    _ if part < SCROLL_ARROW => {
                        press(-1);
                        Capture::Arrow(id, i, -1)
                    }
                    _ if part >= bottom - top - SCROLL_ARROW => {
                        press(1);
                        Capture::Arrow(id, i, 1)
                    }
                    _ if part < thumb => press(-page),
                    _ if part >= thumb + length => press(page),
                    _ => Capture::Thumb(id, i, part - thumb),
                }
            }
            _ => Capture::Press(id, i),
        };
        if self.controls[i].stops() {
            self.focus = i;
        }
        capture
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

/// The same with a second button, which has the keys at first.
pub fn question(id: u16, message: &str, text: &Text, size: (i32, i32)) -> Window {
    let mut window = message_box(message, text, size);
    let widest = window.size.0.max(162);
    window.at.0 = (size.0 - widest) / 2;
    (window.id, window.size.0) = (id, widest);
    let (left, top) = ((widest - 128) / 2, window.size.1 - 26);
    window.controls[1].rect = [left, top, left + 56, top + 16];
    let cancel = [left + 72, top, 56, 16];
    window
        .controls
        .push(Control::button(CANCEL, cancel, Sheet::Buttons, (56, 0)));
    window.focus_on(CANCEL);
    window
}

pub fn inside([left, top, right, bottom]: Rect, (x, y): (i32, i32)) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

/// What holds on to the mouse until its button is released.
#[derive(Clone, Copy, PartialEq)]
enum Capture {
    /// Window id and where in it the mouse took it.
    Drag(u16, (i32, i32)),
    /// The same for its corner: what the mouse lacks to the size.
    Size(u16, (i32, i32)),
    /// Window id and index of the control.
    Press(u16, usize),
    /// The same, for the second click on a list.
    Double(u16, usize),
    /// The thumb of a slider or of a scroll bar, and where on it the mouse took it.
    Slide(u16, usize, i32),
    Thumb(u16, usize, i32),
    /// An arrow of a scroll bar, and which way it goes.
    Arrow(u16, usize, isize),
    /// An item out of its place.
    Carry(u16, usize, u32),
}

impl Capture {
    fn window(self) -> u16 {
        match self {
            Self::Drag(id, _)
            | Self::Size(id, _)
            | Self::Press(id, _)
            | Self::Double(id, _)
            | Self::Slide(id, ..)
            | Self::Thumb(id, ..)
            | Self::Arrow(id, ..)
            | Self::Carry(id, ..) => id,
        }
    }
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
    /// A sound that the last click or key makes.
    pub sound: Option<u32>,
    /// The window that was pressed beside its controls while it was the active one.
    pub body: Option<u16>,
    /// The button that went down on a window is still down.
    pub down: bool,
    /// The button held down with a key.
    key: Option<(u16, usize)>,
    /// An item that was just let go of, and one that was clicked twice, with its window.
    pub dropped: Option<Drop>,
    pub twice: Option<(u16, u32)>,
    /// The last click on a list or an item: when, where, and on which.
    clicked: Option<(Instant, (i32, i32), u16)>,
    /// How long an arrow of a scroll bar has been held.
    held: f32,
    /// Where windows were when they closed.
    pub places: Places,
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
        self.places.apply(&mut window);
        window.pull_back(self.size);
        // Nothing takes the keys from a message box (`0x999db0`) or goes in front of it (`0x99a660`).
        if self.modal() && !window.modal {
            let boxes = self.windows.iter().position(|w| w.modal && !w.hidden);
            self.windows.insert(boxes.unwrap_or(0), window);
            return;
        }
        self.active = Some(window.id);
        self.windows.push(window);
    }

    /// The screen has another size.
    pub fn resize(&mut self, size: (i32, i32)) {
        self.size = size;
        for window in &mut self.windows {
            window.pull_back(size);
        }
    }

    /// Takes the keys from the windows, but not from a message box.
    pub fn leave(&mut self) {
        if !self.modal() {
            self.active = None;
        }
    }

    /// Puts a window from another screen behind those of this one.
    pub fn put_behind(&mut self, mut window: Window) {
        self.places.apply(&mut window);
        window.pull_back(self.size);
        self.windows.insert(0, window);
    }

    /// Takes all windows out of sight, or shows them again. A message box still wants its answer meanwhile.
    pub fn shelve(&mut self, away: bool) {
        for window in &mut self.windows {
            window.shelved = away;
        }
        if away {
            self.leave();
        }
    }

    /// The tip for what is under the mouse.
    pub fn tip(&self) -> Option<&str> {
        let (window, control) = self.hit()?;
        if let Some(Kind::Slot(slot)) = control.map(|i| &window.controls[i].kind) {
            return Some(&slot.tip);
        }
        let mut tips = window.controls.iter().filter_map(|c| match &c.kind {
            // It ends before the text does.
            Kind::Name(_, tip) => Some(([c.rect[0], c.rect[1], c.rect[2] - 50, c.rect[3]], tip)),
            Kind::Tip(tip) => Some((c.rect, tip)),
            _ => None,
        });
        let found = tips.find(|(r, _)| inside(window.place(*r), self.cursor));
        found.map(|(_, tip)| tip.as_str())
    }

    /// The item that is being dragged, with its window.
    pub fn carried(&self) -> Option<(u16, u32)> {
        match self.capture? {
            Capture::Carry(id, _, item) => Some((id, item)),
            _ => None,
        }
    }

    /// The window under the mouse, and the control.
    pub fn under(&self) -> Option<(u16, Option<u16>)> {
        let (window, control) = self.hit()?;
        Some((window.id, control.map(|i| window.controls[i].id)))
    }

    /// Whether something of a window follows the mouse (`0x99a9a0`).
    pub fn dragging(&self) -> bool {
        self.capture.is_some()
    }

    /// Whether the mouse is over a window.
    pub fn covered(&self) -> bool {
        self.hit().is_some()
    }

    pub fn close(&mut self, id: u16) {
        self.take(id);
    }

    /// Where all windows are, and which are open.
    pub fn keep(&mut self) -> Places {
        for window in &self.windows {
            self.places.note(window, true);
        }
        self.places.clone()
    }

    pub fn take(&mut self, id: u16) -> Option<Window> {
        let i = self.windows.iter().position(|w| w.id == id)?;
        let window = self.windows.remove(i);
        self.places.note(&window, false);
        self.release(id);
        Some(window)
    }

    pub fn active(&self) -> Option<u16> {
        self.active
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
        let active = self.active == Some(id);
        self.release(id);
        // Only here the next window takes over (`0x998780`).
        if active {
            let seen = |w: &&Window| !w.hidden && !w.shelved && !w.disabled;
            self.active = self.windows.iter().rev().find(seen).map(|w| w.id);
        }
    }

    /// Gives the keys to a window in sight if none has them.
    pub fn wake(&mut self, id: u16) {
        let seen = |w: &&mut Window| !w.hidden && !w.shelved;
        if self.idle() && self.window(id).as_ref().is_some_and(seen) {
            self.show(id);
        }
    }

    /// Shows a window without taking the keys from a message box.
    pub fn show(&mut self, id: u16) {
        if let Some(w) = self.window(id) {
            (w.hidden, w.shelved) = (false, false);
        }
        if !self.modal() {
            self.activate(id);
        }
    }

    /// Forgets what a window that goes away had to do with the mouse and the keys (`0x999220`).
    fn release(&mut self, id: u16) {
        if self.active == Some(id) {
            self.active = None;
        }
        self.capture = self.capture.filter(|c| c.window() != id);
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

    /// The control of a window under the cursor.
    fn on(&self, w: &Window) -> Option<usize> {
        let on = |c: &Control| c.active() && inside(w.place(c.rect), self.cursor);
        w.controls.iter().rposition(on)
    }

    /// The window under the cursor, and the control in it.
    fn hit(&self) -> Option<(&Window, Option<usize>)> {
        let windows = self
            .windows
            .iter()
            .rev()
            .filter(|w| !w.hidden && !w.shelved && !w.disabled);
        let mut hits = windows.filter(|w| {
            let area = [w.rect()[0], w.top(), w.rect()[2], w.rect()[3]];
            inside(area, self.cursor) && (!w.bare || w.whole || self.on(w).is_some())
        });
        let w = hits.next()?;
        Some((w, self.on(w)))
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
        let was_active = self.active == Some(id);
        self.body = (was_active && control.is_none()).then_some(id);
        self.down = true;
        self.activate(id);
        if let Some(i) = control {
            let window = self.windows.last_mut().expect("just activated");
            self.capture = Some(window.press(i, (x, y)));
            self.held = 0.0;
            let left = window.place(window.controls[i].rect)[0] + 4;
            if let Kind::Input(input) = &mut window.controls[i].kind {
                input.caret = input.gap(x - left);
                input.phase = 0.5;
            }
            if let Kind::Slot(Slot { item, button, .. }) = window.controls[i].kind
                && (item.is_some() || !button)
            {
                self.capture = item.map(|item| Capture::Carry(id, i, item));
                if button {
                    return true;
                }
                let near = |(x0, y0): (i32, i32)| (x - x0).abs() <= 2 && (y - y0).abs() <= 2;
                let again = self.clicked.take().is_some_and(|(when, place, window)| {
                    window == id && near(place) && when.elapsed() < DOUBLE_CLICK
                });
                match item.filter(|_| again) {
                    Some(item) => (self.capture, self.twice) = (None, Some((id, item))),
                    None => self.clicked = Some((Instant::now(), (x, y), id)),
                }
                return true;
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
        } else if let Some(window) = self.windows.last().filter(|w| !w.locked) {
            let (w, h) = window.size;
            if window.grip().is_some_and(|grip| inside(grip, (x, y))) {
                self.capture = Some(Capture::Size(id, (at.0 + w - x, at.1 + h - y)));
            } else if window.title.is_some() && y < at.1 + 16 {
                self.capture = Some(Capture::Drag(id, (at.0 - x, at.1 - y)));
            }
        }
        true
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.cursor = (x, y);
        let (width, height) = self.size;
        let (id, (dx, dy)) = match self.capture {
            Some(Capture::Drag(id, at)) => (id, at),
            Some(Capture::Size(id, (dx, dy))) => {
                if let Some(window) = self.window(id)
                    && let Some([least, most, low, high]) = window.limits
                {
                    let (left, top) = window.at;
                    let width = (x + dx - left).clamp(least, most);
                    window.size = (width, (y + dy - top).clamp(low, high));
                }
                return;
            }
            Some(Capture::Slide(id, i, by) | Capture::Thumb(id, i, by)) => {
                return self.pull(id, i, by);
            }
            _ => return,
        };
        // Keeps the title of a window reachable.
        let y = if x >= width - 100 { y.max(24) } else { y };
        let x = x.min(width - 4).max(4);
        let y = y.min(height - 4).max(4);
        let Some(window) = self.window(id) else {
            return;
        };
        window.at = (x + dx, y + dy);
        window.pull_back((width, height));
    }

    /// The mouse moves the thumb that it took `by` pixels from its corner.
    fn pull(&mut self, id: u16, i: usize, by: i32) {
        let (x, y) = self.cursor;
        let Some(window) = self.window(id) else {
            return;
        };
        let Some(rect) = window.controls.get(i).map(|c| window.place(c.rect)) else {
            return;
        };
        let [left, top, _, bottom] = rect;
        match &mut window.controls[i].kind {
            Kind::Slider { value, max } => {
                let at = (x - by - left).clamp(0, 100) as f32;
                *value = ((*max - 1) as f32 / 100.0 * at + 1.5) as i32;
            }
            Kind::Scroll { rows, view, first } => {
                let hidden = rows.saturating_sub(*view).max(1) as i32;
                let (_, _, free) = thumb(bottom - top, *rows, *view, *first);
                let at = (y - by - top - SCROLL_ARROW).clamp(0, free);
                *first = ((free / (2 * hidden) + at) * hidden / free.max(1)).min(hidden) as usize;
            }
            _ => {}
        }
    }

    /// What a click or a key on a control comes to, and its sound: `0x9a5080`, and `0x9998c0` for the cross.
    fn use_control(&mut self, id: u16, i: usize) -> Option<Command> {
        let command = self.window(id)?.used(i)?;
        self.sound = Some(match command.1 {
            CLOSE => sound::CLOSE,
            _ => sound::CLICK,
        });
        Some(command)
    }

    /// The button that is held down, with the mouse or a key.
    pub fn pressed(&self) -> Option<Command> {
        let mouse = match self.capture {
            Some(Capture::Press(id, i)) => Some((id, i)),
            _ => None,
        };
        let (id, i) = mouse.or(self.key)?;
        let window = self.windows.iter().find(|w| w.id == id)?;
        Some((id, window.controls.get(i)?.id))
    }

    /// A button counts when it is released with the mouse still on it.
    pub fn mouse_up(&mut self) -> Option<Command> {
        self.down = false;
        let (id, i) = match self.capture.take()? {
            // Two clicks on a list are the same as Enter.
            Capture::Double(id, _) => {
                let window = self.window(id)?;
                return (!window.hidden && !window.disabled).then_some((id, OK));
            }
            Capture::Press(id, i) => (id, i),
            Capture::Carry(from, i, item) => {
                let to = self.hit();
                if !to.is_some_and(|(w, control)| w.id == from && control == Some(i)) {
                    let to = to.map(|(w, control)| (w.id, control.map(|n| w.controls[n].id)));
                    self.dropped = Some(Drop { item, from, to });
                    return None;
                }
                (from, i)
            }
            _ => return None,
        };
        let (window, control) = self.hit()?;
        control.filter(|&c| window.id == id && c == i)?;
        self.use_control(id, i)
    }

    /// The wheel moves a list only while it has the keys, and selects nothing. A scroll bar moves with the mouse beside it.
    pub fn wheel(&mut self, rows: isize) {
        let (x, y) = self.cursor;
        let active = self.active;
        let windows = self.windows.iter_mut();
        let mut windows = windows.filter(|w| Some(w.id) == active && !w.hidden && !w.shelved);
        if let Some(window) = windows.next() {
            let [left, _, right, _] = window.rect();
            let above = window.at.1;
            let mut controls = window.controls.iter_mut();
            if let Some(bar) = controls.find(|c| matches!(c.kind, Kind::Scroll { .. })) {
                if inside(
                    [left, above + bar.rect[1], right, above + bar.rect[3]],
                    (x, y),
                ) {
                    bar.scroll(rows);
                }
                return;
            }
        }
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
        let stops = window.controls.get(window.focus)?.stops();
        stops.then_some(window)
    }

    pub fn key_down(&mut self, key: NamedKey, shift: bool) -> Option<Command> {
        let window = self.focused()?;
        let (id, focus) = (window.id, window.focus);
        if key == NamedKey::Tab {
            if window.no_tabs {
                return None;
            }
            let count = window.controls.len();
            let step = if shift { count - 1 } else { 1 };
            let mut next = (1..=count).map(|n| (focus + n * step) % count);
            window.focus = next.find(|&i| window.controls[i].stops())?;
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
            Kind::Slider { value, max } => {
                *value = match key {
                    NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp => *value - 1,
                    NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown => *value + 1,
                    NamedKey::Home => 1,
                    NamedKey::End => *max,
                    _ => *value,
                }
                .clamp(1, *max);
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
        self.focused().filter(|w| w.id == id && w.focus == i)?;
        self.use_control(id, i)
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
        // A held arrow goes on once a second: the client counts whole ones (`0x9a9fb0`).
        if let Some(Capture::Arrow(id, i, by)) = self.capture {
            self.held += dt;
            let (cursor, again) = (self.cursor, self.held >= 1.0);
            if again
                && let Some(window) = self.window(id)
                && let Some(rect) = window.controls.get(i).map(|c| window.place(c.rect))
            {
                let [left, top, right, bottom] = rect;
                let arrow = match by {
                    ..0 => [left, top, right, top + SCROLL_ARROW],
                    _ => [left, bottom - SCROLL_ARROW, right, bottom],
                };
                if inside(arrow, cursor) {
                    window.controls[i].scroll(by);
                }
                self.held -= 1.0;
            }
        }
    }

    /// Everything, with the fade below the message boxes.
    pub fn draw(&self, painter: &mut Painter, fade: &Fade) {
        let shown = |modal| {
            let windows = self.windows.iter();
            windows.filter(move |w| (w.modal || w.above) == modal && !w.hidden && !w.shelved)
        };
        for w in shown(false) {
            self.draw_window(painter, w);
        }
        fade.draw(painter, self.size);
        for w in shown(true) {
            self.draw_window(painter, w);
        }
        if let Some(Capture::Carry(id, i, _)) = self.capture
            && let Some(w) = self.windows.iter().find(|w| w.id == id)
            && let Some(Kind::Slot(slot)) = w.controls.get(i).map(|c| &c.kind)
            && let Some((picture, (w, h), _)) = slot.picture
        {
            let (x, y) = (self.cursor.0 - w / 2, self.cursor.1 - h / 2);
            let to = [x, y, x + w, y + h];
            painter.ui.picture(picture, to, [0, 0, w, h], WHITE);
        }
    }

    fn draw_window(&self, p: &mut Painter, w: &Window) {
        let [left, top, right, bottom] = w.rect();
        // Colour and opacity alike (`0x998e90`).
        let solid = w.solid || self.active == Some(w.id);
        let tint = u32::from(p.alphas[usize::from(!solid)]) * 0x0101_0101;
        if !w.bare {
            p.frame(&WINDOW, w.rect(), tint);
        }
        if let Some([left, top, ..]) = w.grip() {
            p.sprite(Sprite(Sheet::Frames, [0, 84, 16, 16]), left, top);
        }
        if let Some(title) = &w.title {
            let room = if w.icon { 30 } else { 0 };
            p.title([left, right], w.top(), title, room);
        }
        if w.icon {
            let (u, v) = w.badge.unwrap_or((0, 200));
            let icon = Sprite(Sheet::Icons, [u, v, 40, 40]);
            p.sprite(icon, left - 5, top - 24);
        }
        if w.mascot {
            let mascot = Sprite(Sheet::Mascot, [0, 0, 128, 128]);
            p.stretch(mascot, [right - 128, bottom - 128, right, bottom], tint);
        }
        w.art.iter().for_each(|art| p.art(art, w.at));
        for c in &w.controls {
            if let Kind::Label { .. } | Kind::Value(..) = c.kind {
                p.frame(&FIELD, w.place(c.rect), tint);
            }
        }
        for (i, c) in w.controls.iter().enumerate() {
            let [left, top, right, bottom] = w.place(c.rect);
            match &c.kind {
                Kind::Picture(sprite) => p.stretch(*sprite, w.place(c.rect), WHITE),
                Kind::Name(text, _) => {
                    let text = p.small.cut(text, right - left);
                    let at = (left, top);
                    p.small.draw(&mut p.ui, at, text, DARK_BROWN, false);
                }
                Kind::Value(text, aside) => {
                    let text = p.small.cut(text, right - left);
                    let x = left + (right - left - p.small.width(text)) / 2 + aside;
                    let y = top + (bottom - top - SMALL) / 2 + 1;
                    p.small.draw(&mut p.ui, (x, y), text, BROWN, false);
                }
                Kind::Tab { sprite, selected } => {
                    let Sprite(sheet, [u, v, width, height]) = *sprite;
                    let v = v + i32::from(*selected) * height;
                    p.sprite(Sprite(sheet, [u, v, width, height]), left, top);
                }
                Kind::Slider { value, max } => {
                    let line = Sprite(Sheet::Frames, [108, 84, 6, 12]);
                    p.stretch(line, [left, top, right - 6, bottom], WHITE);
                    let held = matches!(self.capture, Some(Capture::Slide(id, n, _)) if (id, n) == (w.id, i));
                    let u = if held { 96 } else { 84 };
                    let x = left + knob(*value, *max);
                    p.sprite(Sprite(Sheet::Frames, [u, 84, 12, 12]), x, top);
                }
                Kind::Scroll { rows, view, first } => {
                    let part = |v, h| Sprite(Sheet::Frames, [144, v, 16, h]);
                    let (length, y, free) = thumb(bottom - top, *rows, *view, *first);
                    // The mouse has it between two rows until it lets go.
                    let y = match self.capture {
                        Some(Capture::Thumb(id, n, by)) if (id, n) == (w.id, i) => {
                            SCROLL_ARROW + (self.cursor.1 - by - top - SCROLL_ARROW).clamp(0, free)
                        }
                        _ => y,
                    };
                    let (y, end) = (top + y, top + y + length);
                    let track = [left, top + SCROLL_ARROW, right, bottom - SCROLL_ARROW];
                    p.stretch(Sprite(Sheet::Frames, [160, 72, 16, 9]), track, WHITE);
                    p.sprite(part(72, 3), left, y);
                    p.stretch(part(75, 3), [left, y + 3, right, end - 3], WHITE);
                    p.sprite(part(78, 3), left, end - 3);
                    for (by, u, y) in [(-1, 224, top), (1, 240, bottom - SCROLL_ARROW)] {
                        let held = self.capture == Some(Capture::Arrow(w.id, i, by));
                        let v = if held { 91 } else { 76 };
                        p.sprite(Sprite(Sheet::Buttons, [u, v, 16, SCROLL_ARROW]), left, y);
                    }
                }
                Kind::Label { text, color } => {
                    let line = p.text.shorten(text, right - left);
                    let x = left + (right - left - p.text.width(&line)) / 2;
                    let y = top + (bottom - top - LINE) / 2;
                    p.text.draw(&mut p.ui, (x, y), &line, *color, false);
                }
                Kind::Caption(text) => {
                    let x = left + (right - left - p.text.width(text)) / 2;
                    let y = top + (bottom - top - LINE) / 2;
                    p.text.draw(&mut p.ui, (x, y), text, BROWN, false);
                }
                Kind::Note(text) => {
                    p.small.draw(&mut p.ui, (left, top), text, BROWN, false);
                }
                Kind::Message(text) => {
                    p.text.draw(&mut p.ui, (left, top), text, BROWN, false);
                }
                Kind::Row { icon, text, more } => {
                    let row @ [left, top, right, _] = w.place(c.rect);
                    if self.under() == Some((w.id, Some(c.id))) {
                        p.ui.fill(row, 0xE0CB_C9CA);
                    }
                    let mut x = left + 4;
                    if let Some(icon) = icon {
                        p.sprite(*icon, x, top);
                        x += 30;
                    }
                    let y = top + (30 - p.text.line()) / 2;
                    p.text.draw(&mut p.ui, (x, y), text, BROWN, false);
                    if *more {
                        let mark = Sprite(Sheet::Arrows, [82, 160, 14, 14]);
                        p.stretch(mark, [right - 14, top + 10, right - 4, top + 20], WHITE);
                    }
                }
                Kind::Button {
                    sprite,
                    enabled,
                    looks,
                    across,
                } => {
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
                    let (u, v) = match across {
                        true => (u + looks[look] * width, v),
                        false => {
                            let (right, down) = (looks[look] / 10, looks[look] % 10);
                            (u + right * width, v + down * height)
                        }
                    };
                    p.sprite(Sprite(sheet, [u, v, width, height]), left, top);
                }
                Kind::Input(input) => {
                    if !input.bare {
                        p.frame(&INPUT, w.place(c.rect), WHITE);
                    }
                    let (x, y) = (left + 4, top + 3);
                    let shown = &input.text[input.first..][..input.fit(right - left - 8)];
                    let line = if input.money {
                        grouped(shown)
                    } else if input.plain.is_empty() {
                        "*".repeat(shown.len())
                    } else {
                        shown.iter().collect()
                    };
                    p.text.draw(&mut p.ui, (x, y), &line, WHITE, true);
                    let focused = self.active == Some(w.id) && w.focus == i && !w.disabled;
                    if focused && input.phase >= 0.5 {
                        let before = &input.text[input.first..input.caret];
                        let mut caret: i32 = before.iter().map(|&c| input.width(c)).sum();
                        if input.money {
                            let after = grouped(&input.text[input.caret..]).len();
                            caret = p.text.width(&line[..line.len() - after]);
                        }
                        let x = x + caret - (p.text.advance('|') >> 1);
                        p.text.draw(&mut p.ui, (x, y), "|", WHITE, false);
                    }
                }
                Kind::Check(on) => {
                    let focused = self.active == Some(w.id) && w.focus == i;
                    let look = i32::from(*on) + 2 * i32::from(focused);
                    p.sprite(Sprite(Sheet::Buttons, [12 * look, 240, 12, 12]), left, top);
                }
                Kind::Slot(slot) => {
                    if let Some(frame) = slot.frame {
                        p.sprite(frame, left, top);
                    }
                    if let Some((picture, (w, h), tint)) = slot.picture {
                        let (x, y) = ((left + right - w) / 2, (top + bottom - h) / 2);
                        let to = [x, y, x + w, y + h];
                        p.ui.picture(picture, to, [0, 0, w, h], tint);
                    }
                    if slot.count > 1 || slot.level > 0 {
                        let mut count = Vec::new();
                        digits(
                            &mut count,
                            slot.count.max(slot.level.into()).into(),
                            4,
                            (left, bottom - 12),
                            white_digit,
                        );
                        count.iter().for_each(|art| p.art(art, (0, 0)));
                    }
                }
                Kind::Tip(_) => {}
                Kind::List(list) => {
                    if !list.plain {
                        p.frame(&INPUT, [left - 4, top - 4, right + 4, bottom + 4], WHITE);
                    }
                    let color = if list.plain { BROWN } else { WHITE };
                    let view = ((bottom - top) / ROW) as usize;
                    let rows = list.rows.iter().enumerate().skip(list.first).take(view);
                    for ((n, row), y) in rows.zip((top..).step_by(ROW as usize)) {
                        if n == list.selected {
                            let focused = self.active == Some(w.id) && w.focus == i;
                            // `0x9a9140`, and `0x54b201` for the second.
                            let back = if focused { 0xE065_9CE1 } else { 0xB065_9CE1 };
                            p.ui.fill([left, y, right, y + ROW], back);
                        }
                        let row = p.text.cut(row, right - left - 2).to_owned();
                        let color = list.colors.get(n).copied().unwrap_or(color);
                        p.text
                            .draw(&mut p.ui, (left + 2, y + 1), &row, color, !list.plain);
                    }
                }
            }
        }
        w.over.iter().for_each(|art| p.art(art, w.at));
    }
}

/// Draws the pieces that windows are made of.
pub struct Painter {
    pub ui: Ui,
    pub text: Text,
    pub small: Text,
    pub tiny: Text,
    /// How solid the frame of the active window is, and that of the others.
    pub alphas: [u8; 2],
    sheets: Vec<TextureId>,
    wipe: TextureId,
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
            wipe: ui.add(&wipe::picture(0, 0.0)),
            ui,
            text: Text::open(LINE)?,
            small: Text::open(SMALL)?,
            tiny: Text::open(TINY)?,
            alphas: [255; 2],
            sheets,
        })
    }

    pub fn sprite(&mut self, sprite: Sprite, x: i32, y: i32) {
        let [_, _, w, h] = sprite.1;
        self.stretch(sprite, [x, y, x + w, y + h], WHITE);
    }

    pub fn stretch(&mut self, Sprite(sheet, [u, v, w, h]): Sprite, to: Rect, tint: u32) {
        let sheet = self.sheets[sheet as usize];
        self.ui.picture(sheet, to, [u, v, u + w, v + h], tint);
    }

    pub fn font(&self, font: Font) -> &Text {
        match font {
            Font::Tiny => &self.tiny,
            Font::Small => &self.small,
            Font::Usual => &self.text,
        }
    }

    fn art(&mut self, art: &Art, (dx, dy): (i32, i32)) {
        let at = |[l, t, r, b]: Rect| [l + dx, t + dy, r + dx, b + dy];
        match art {
            Art::Sprite(sprite, (x, y)) => self.sprite(*sprite, x + dx, y + dy),
            Art::Tint(sprite, (x, y), tint) => {
                let ([_, _, w, h], x, y) = (sprite.1, x + dx, y + dy);
                self.stretch(*sprite, [x, y, x + w, y + h], *tint);
            }
            Art::Dark(to) => self.frame(&INPUT, at(*to), WHITE),
            Art::Light(to) => self.frame(&FIELD, at(*to), WHITE),
            Art::Stretch(sprite, to) => self.stretch(*sprite, at(*to), WHITE),
            Art::Tile(sprite, to) => self.tile(*sprite, at(*to), WHITE),
            Art::Turned(Sprite(sheet, [u, v, w, h]), (x, y), turn) => {
                let (sheet, to) = (self.sheets[*sheet as usize], at([*x, *y, x + w, y + h]));
                self.ui
                    .turned(sheet, to, [*u, *v, u + w, v + h], WHITE, *turn);
            }
            Art::Fill(to, color) => self.ui.fill(at(*to), *color),
            Art::Field(to) => self.frame(&INPUT, at(*to), WHITE),
            Art::Picture(picture, to, from, tint) => {
                self.ui.picture(*picture, at(*to), *from, *tint);
            }
            Art::Text(font, (x, y), text, color, shadow) => {
                let Self {
                    ui,
                    text: usual,
                    small,
                    tiny,
                    ..
                } = self;
                let font = match font {
                    Font::Tiny => tiny,
                    Font::Small => small,
                    Font::Usual => usual,
                };
                font.draw(ui, (x + dx, y + dy), text, *color, *shadow);
            }
        }
    }

    pub fn border(&mut self, around: Rect) {
        self.frame(&BORDER, around, WHITE);
    }

    /// Repeats the sprite from the top left; the last ones are cut off.
    fn tile(
        &mut self,
        Sprite(sheet, [u, v, w, h]): Sprite,
        [left, top, right, bottom]: Rect,
        tint: u32,
    ) {
        let sheet = self.sheets[sheet as usize];
        for y in (top..bottom).step_by(h as usize) {
            for x in (left..right).step_by(w as usize) {
                let (w, h) = (w.min(right - x), h.min(bottom - y));
                let to = [x, y, x + w, y + h];
                self.ui.picture(sheet, to, [u, v, u + w, v + h], tint);
            }
        }
    }

    /// Corners as they are, sides repeated, and the middle stretched.
    fn frame(&mut self, frame: &Frame, [left, top, right, bottom]: Rect, tint: u32) {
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
                    self.tile(Sprite(Sheet::Frames, [u, v, w, h]), to, tint);
                } else if x0 < x1 && y0 < y1 {
                    self.stretch(Sprite(Sheet::Frames, [u, v, w, h]), to, tint);
                }
            }
        }
    }

    /// The box of a tip.
    pub fn bubble(&mut self, rect: Rect, tint: u32) {
        self.frame(&TIP, rect, tint);
    }

    /// `room` is what the text leaves free for an icon.
    fn title(&mut self, [left, right]: [i32; 2], top: i32, title: &str, room: i32) {
        let piece = |u, w| Sprite(Sheet::Title, [u, 0, w, TITLE_HEIGHT]);
        self.sprite(piece(0, 30), left, top);
        self.tile(
            piece(30, 6),
            [left + 30, top, right - 26, top + TITLE_HEIGHT],
            WHITE,
        );
        self.sprite(piece(36, 26), right - 26, top);
        let y = top + (TITLE_HEIGHT - LINE) / 2;
        self.text
            .draw(&mut self.ui, (left + 7 + room, y), title, WHITE, true);
    }
}

/// The text that explains what the mouse rests on.
#[derive(Default)]
pub struct Tip {
    text: String,
    /// Seconds that the mouse has been on it, or that it shows.
    time: f32,
    /// Where the mouse was when it came up.
    shown: Option<(i32, i32)>,
    /// It was there, and comes back only after the mouse has left.
    over: bool,
}

impl Tip {
    /// `text` is that of what is under the mouse. `on`: whether the player wants tips.
    pub fn update(&mut self, dt: f32, text: Option<&str>, cursor: (i32, i32), on: bool) {
        let text = text.unwrap_or("");
        if text != self.text {
            // Straight from one to the next there is no wait.
            let at_once = self.shown.take().is_some();
            self.time = if at_once { 0.3 } else { 0.0 };
            (self.text, self.over) = (text.to_owned(), false);
        } else {
            self.time += dt;
        }
        if self.text.is_empty() || self.over {
            return;
        }
        if self.shown.is_none() && self.time >= 0.3 && on {
            (self.shown, self.time) = (Some(cursor), 0.0);
        } else if self.shown.is_some() && self.time >= 5.0 {
            self.hide();
        }
    }

    /// Until the mouse goes elsewhere.
    pub fn hide(&mut self) {
        if self.shown.take().is_some() {
            self.over = true;
        }
    }

    pub fn draw(&self, p: &mut Painter, (width, height): (i32, i32)) {
        let Some((x, y)) = self.shown else {
            return;
        };
        let (w, h) = p.small.size(&self.text);
        let (w, h) = (w + 32, h + 32);
        let left = (x - 16).min(width - w).max(0);
        let top = (y + 24).min(height - h).max(0);
        // Twice, like the client: below the fade and above it.
        for _ in 0..2 {
            p.frame(&TIP, [left, top, left + w, top + h], 0xE0FF_FFFF);
        }
        for (line, y) in self
            .text
            .split('\n')
            .zip((top + 16..).step_by(SMALL as usize))
        {
            let x = left + (w - p.small.width(line)) / 2;
            p.small.draw(&mut p.ui, (x, y), line, WHITE, true);
        }
    }
}

/// What covers everything between two screens.
#[derive(Default)]
pub struct Fade {
    /// White instead of black, until the screen shows again (`0x54e14e`).
    pub white: bool,
    /// How it comes in: see [`wipe`].
    pub wipe: u8,
    /// See [`Script::Fade`](eco_protocol::script::Script::Fade).
    pub way: u8,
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
        (self.seconds, self.wipe) = (1.0, 0);
        self.to = if cover { 1.0 } else { 0.0 };
        self.from = if self.running {
            self.alpha
        } else {
            1.0 - self.to
        };
        self.time = 0.0;
        self.running = true;
    }

    /// Whether the screen is covered in the end.
    pub fn hides(&self) -> bool {
        self.to > 0.0
    }

    pub fn show_in(&mut self, seconds: f32) {
        self.start(false);
        self.seconds = seconds;
    }

    pub fn cover_in(&mut self, seconds: f32) {
        self.start(true);
        self.seconds = seconds;
    }

    pub fn draw(&self, painter: &mut Painter, (width, height): (i32, i32)) {
        if self.covers() {
            let color = if self.white { 0xFF_FFFF } else { 0 };
            if self.wipe != 0 {
                let picture = wipe::picture(self.wipe, self.alpha);
                painter.ui.write(painter.wipe, 0, 0, &picture);
                let side = wipe::SIZE as i32;
                let (to, from) = ([0, 0, width, height], [0, 0, side, side]);
                return painter
                    .ui
                    .picture(painter.wipe, to, from, 0xFF00_0000 | color);
            }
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
    fn shelved_windows_let_the_mouse_through() {
        let mut d = desktop();
        d.shelve(true);
        assert!(d.idle());
        d.mouse_move(30, 722);
        assert!(!d.mouse_down());
        // One that comes meanwhile shows.
        d.open(Window {
            modal: true,
            title: None,
            ..window(9)
        });
        assert!(d.mouse_down());
        d.mouse_up();
        // Out of sight, a message box still has the keys and blocks the rest.
        d.shelve(true);
        assert!(!d.mouse_down());
        d.window(9).unwrap().focus_on(OK);
        d.key_down(NamedKey::Enter, false);
        assert_eq!(d.key_up(NamedKey::Enter), Some((9, OK)));
        d.close(9);
        d.shelve(false);
        assert!(d.mouse_down());
    }

    #[test]
    fn tips_wait_and_go() {
        let mut tip = Tip::default();
        let mut after = |dt, text| {
            tip.update(dt, text, (1, 2), true);
            tip.shown.is_some()
        };
        assert!(!after(0.0, Some("a")) && !after(0.2, Some("a")));
        assert!(after(0.2, Some("a")) && after(4.0, Some("a")));
        assert!(after(0.0, Some("b")));
        assert!(!after(5.1, Some("b")) && !after(1.0, Some("b")));
        assert!(!after(0.0, None) && !after(0.0, Some("b")) && after(0.3, Some("b")));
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
        // One that opens now goes behind it.
        d.open(window(8));
        assert!(d.modal());
        d.mouse_move(30, 722);
        assert!(!d.mouse_down());
        d.close(9);
        // Nothing has the keys until the next click.
        assert!(d.idle());
        assert!(d.mouse_down());
    }

    #[test]
    fn a_smaller_screen_pulls_windows_in() {
        let mut d = desktop();
        d.resize((1920, 1080));
        d.window(7).unwrap().at = (1400, 300);
        d.resize((1024, 768));
        let (at, size) = d.window(7).map(|w| (w.at, w.size)).unwrap();
        assert_eq!(at, (1024 - size.0, 300));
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
        // A bar that is gone while the mouse has it.
        d.window(8).unwrap().controls.push(Control {
            id: 7,
            rect: [100, 0, 116, 100],
            kind: Kind::Scroll {
                rows: 50,
                view: 5,
                first: 0,
            },
        });
        for y in [20, 95] {
            d.mouse_move(105, y);
            d.mouse_down();
            let bar = d.window(8).unwrap().controls.pop().unwrap();
            d.mouse_move(105, y + 1);
            d.update(1.5);
            d.mouse_up();
            d.window(8).unwrap().controls.push(bar);
        }
        d.window(8).unwrap().controls.pop();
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
    fn amounts_have_commas() {
        let shown = |text: &str| grouped(&text.chars().collect::<Vec<_>>());
        assert_eq!([shown(""), shown("123")], ["", "123"]);
        assert_eq!([shown("1234"), shown("1234567")], ["1,234", "1,234,567"]);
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
