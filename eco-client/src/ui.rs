//! Windows with buttons, labels and an input line, drawn with the client's own pictures. Everything is in pixels of
//! the interface, positions inside a window count from its corner.
//!
//! From eco.exe: frames `0x997020`, title `0x998e90`, buttons `0x9a9da0` and `0x9aa7a0`, input line `0x9a8e70` and
//! `0x9aa3c0`, who gets the mouse and the keys `0x54d250` and `0x997db0`, dragging `0x999410`, fades `0x54e0e0`.

use crate::net::invalid;
use crate::text::{BROWN, LINE, Text};
use eco_assets::tex::{Texture, parse_png};
use eco_render::Renderer;
use eco_render::ui::{Rect, TextureId, Ui};
use std::io::Result;
use std::path::Path;
use winit::keyboard::NamedKey;

const WHITE: u32 = 0xFFFF_FFFF;
/// How far the title stands out above its window.
const TITLE_ABOVE: i32 = 17;
const TITLE_HEIGHT: i32 = 33;
/// A button that Esc presses while it has the focus.
pub const CANCEL: u16 = 2;
/// Also what Enter in an input line stands for.
pub const OK: u16 = 1;

/// Picture files the sprites are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Buttons,
    Arrows,
    Frames,
    Labels,
    Labels2,
    Title,
    Mascot,
}

const SHEETS: [&str; 7] = [
    "winparts_00",
    "winparts_01",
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
}

/// One line of hidden text. Selecting and the clipboard are not here.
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
}

impl Input {
    pub fn new(max: usize, text: &Text) -> Self {
        Self {
            max,
            star: text.advance('*'),
            ..Default::default()
        }
    }

    fn typed(&mut self, c: char) {
        if !c.is_control() && self.text.len() < self.max {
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
        let fit = (width / self.star.max(1)) as usize;
        self.first = self.first.clamp(self.caret.saturating_sub(fit), self.caret);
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
            Kind::Input(_) => true,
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

    fn rect(&self) -> Rect {
        let ((x, y), (w, h)) = (self.at, self.size);
        [x, y, x + w, y + h]
    }

    fn place(&self, r: Rect) -> Rect {
        let (x, y) = self.at;
        [r[0] + x, r[1] + y, r[2] + x, r[3] + y]
    }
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
    cursor: (i32, i32),
    capture: Option<Capture>,
    /// The button held down with a key.
    key: Option<(u16, usize)>,
}

impl Desktop {
    pub fn open(&mut self, window: Window) {
        self.close(window.id);
        self.active = Some(window.id);
        self.windows.push(window);
    }

    pub fn close(&mut self, id: u16) {
        self.windows.retain(|w| w.id != id);
        self.release(id);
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
        if matches!(self.capture, Some(Capture::Drag(w, _) | Capture::Press(w, _)) if w == id) {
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
        let windows = self.windows.iter().rev().filter(|w| !w.hidden);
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
                let letters = (x - left + input.star / 2).max(0) / input.star.max(1);
                input.caret = (input.first + letters as usize).min(input.text.len());
                input.phase = 0.5;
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

    /// No button is under the mouse once it is outside.
    pub fn mouse_leave(&mut self) {
        self.cursor = (-1, -1);
    }

    /// A button counts when it is released with the mouse still on it.
    pub fn mouse_up(&mut self) -> Option<Command> {
        let Some(Capture::Press(id, i)) = self.capture.take() else {
            return None;
        };
        let (window, control) = self.hit()?;
        let button = &window.controls[control.filter(|&c| window.id == id && c == i)?];
        matches!(button.kind, Kind::Button { .. }).then_some((id, button.id))
    }

    fn focused(&mut self) -> Option<&mut Window> {
        let id = self.active?;
        let window = self.window(id).filter(|w| !w.hidden)?;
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
            Kind::Input(_) if key == NamedKey::Enter => return Some((id, OK)),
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
        if !matches!(key, NamedKey::Enter | NamedKey::Escape) {
            return None;
        }
        let (id, i) = self.key.take()?;
        let window = self.focused().filter(|w| w.id == id && w.focus == i)?;
        Some((id, window.controls[i].id))
    }

    pub fn typed(&mut self, text: &str) {
        let Some(window) = self.focused() else {
            return;
        };
        let control = &mut window.controls[window.focus];
        let width = control.rect[2] - control.rect[0] - 8;
        if let Kind::Input(input) = &mut control.kind {
            text.chars().for_each(|c| input.typed(c));
            input.follow(width);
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
        let shade = (fade.alpha * 255.0) as u32;
        if fade.alpha > 0.001 {
            let (width, height) = self.size;
            painter.ui.fill([0, 0, width, height], shade << 24);
        }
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
                        _ if !enabled => 4,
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
                    let fit = ((right - left - 8) / input.star.max(1)) as usize;
                    let stars = "*".repeat((input.text.len() - input.first).min(fit));
                    p.text.draw(&mut p.ui, (x, y), &stars, WHITE, true);
                    let focused = self.active == Some(w.id) && w.focus == i;
                    if focused && input.phase >= 0.5 {
                        let caret = (input.caret - input.first) as i32 * input.star;
                        let x = x + caret - (p.text.advance('|') >> 1);
                        p.text.draw(&mut p.ui, (x, y), "|", WHITE, false);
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

/// The black that covers everything between two screens.
#[derive(Default)]
pub struct Fade {
    /// 1 is all black. Stays as it is after the end.
    alpha: f32,
    running: bool,
    from: f32,
    to: f32,
    time: f32,
}

impl Fade {
    const SECONDS: f32 = 1.0;

    /// Towards black, or away from it. A new fade starts at the beginning, one that takes over another where that is
    /// (`0x54d970`).
    pub fn start(&mut self, to_black: bool) {
        self.to = if to_black { 1.0 } else { 0.0 };
        self.from = if self.running {
            self.alpha
        } else {
            1.0 - self.to
        };
        self.time = 0.0;
        self.running = true;
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn update(&mut self, dt: f32) {
        if self.running {
            self.running = self.time <= Self::SECONDS;
            self.time = self.time.min(Self::SECONDS);
            self.alpha = self.from + (self.to - self.from) * self.time / Self::SECONDS;
            self.time += dt;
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
