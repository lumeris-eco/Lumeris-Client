//! What is on top of every screen: a line around it, and the box with the buttons that Windows would have in the title bar.
//!
//! From eco.exe: drawing `0x54b750`, places `0x54c740`, who is hit `0x54ce60` and `0x54cc20`, what the buttons do `0x54cf40`.
//! The client also loads lamps for the connections, but never draws them.

use crate::ui::{Painter, Sheet, Sprite, inside, plain};
use eco_render::ui::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Settings,
    Minimise,
    Close,
}

/// With the distance from the right edge, the place in the sheet, and the text of the tip.
const BUTTONS: [(Button, i32, i32, &str); 3] = [
    (Button::Settings, 50, 152, "GAME_DESKTOP_TIP_2"),
    (Button::Minimise, 34, 138, "GAME_DESKTOP_TIP_1"),
    (Button::Close, 18, 124, "GAME_DESKTOP_TIP_0"),
];

/// What the mouse button went down on.
#[derive(Debug, PartialEq, Eq)]
pub enum Hit {
    Button,
    /// The one that hides all windows and shows them again.
    Screenshot,
    /// The rest of the box moves the window of the whole game.
    Box,
}

#[derive(Default)]
pub struct Corner {
    held: Option<Button>,
    /// "Screenshot mode": the windows are hidden.
    pub hiding: bool,
    /// Another program has the keys.
    pub inactive: bool,
    /// Frames per second.
    pub fps: f32,
}

fn button(width: i32, right: i32) -> Rect {
    [width - right, 3, width - right + 14, 17]
}

fn screenshot(width: i32) -> Rect {
    [width - 135, 2, width - 96, 17]
}

fn under(width: i32, at: (i32, i32)) -> Option<Button> {
    let mut buttons = BUTTONS.iter();
    let button = buttons.find(|b| inside(button(width, b.1), at));
    button.map(|b| b.0)
}

impl Corner {
    pub fn mouse_down(&mut self, width: i32, at: (i32, i32)) -> Option<Hit> {
        if inside(screenshot(width), at) {
            return Some(Hit::Screenshot);
        }
        self.held = under(width, at);
        match self.held {
            Some(_) => Some(Hit::Button),
            None => inside([width - 92, 0, width, 20], at).then_some(Hit::Box),
        }
    }

    /// Lets go of the button without using it.
    pub fn release(&mut self) {
        self.held = None;
    }

    /// Whether a button is held down.
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }

    pub fn mouse_up(&mut self, width: i32, at: (i32, i32)) -> Option<Button> {
        self.held.take().filter(|b| under(width, at) == Some(*b))
    }

    /// Key of the text that explains what is under the mouse.
    pub fn tip(&self, width: i32, at: (i32, i32)) -> Option<&'static str> {
        if inside(screenshot(width), at) {
            return Some("GAME_DESKTOP_SSMODE_BTN");
        }
        let button = under(width, at);
        let button = button.and_then(|b| BUTTONS.iter().find(|other| other.0 == b));
        // The client has this one off by a few pixels.
        let rest = inside([width - 80, 0, width + 12, 20], at);
        button.map(|b| b.3).or(rest.then_some("GAME_DESKTOP_TIP_4"))
    }

    pub fn draw(&self, p: &mut Painter, (width, height): (i32, i32), cursor: (i32, i32)) {
        let tint = if self.inactive { 0xFFC0_C0C0 } else { !0 };
        let place = [width - 92, 0, width, 20];
        p.stretch(Sprite(Sheet::Frames, [12, 0, 92, 20]), place, tint);
        p.border([0, 0, width, height]);
        for (which, right, u, _) in BUTTONS {
            let [x, y, ..] = button(width, right);
            let v = match () {
                _ if self.held == Some(which) => 202,
                _ if under(width, cursor) == Some(which) => 174,
                _ => 160,
            };
            p.sprite(Sprite(Sheet::Arrows, [u, v, 14, 14]), x, y);
        }
        let [x, y, ..] = screenshot(width);
        let v = if self.hiding { 35 } else { 20 };
        p.sprite(Sprite(Sheet::Screenshot, [184, v, 39, 15]), x, y);
        let bar = (self.fps as i32).min(29) & !1;
        let left = width - 91;
        if bar > 0 {
            p.ui.fill([left, 6, left + bar, 12], plain(0xFF10_FF10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_where_the_client_has_them() {
        let mut c = Corner::default();
        assert_eq!(screenshot(1024), [889, 2, 928, 17]);
        assert_eq!(c.mouse_down(1024, (890, 5)), Some(Hit::Screenshot));
        assert_eq!(c.mouse_down(1024, (940, 10)), Some(Hit::Box));
        assert_eq!(c.mouse_down(1024, (900, 30)), None);
        for (x, which) in [
            (974, Button::Settings),
            (990, Button::Minimise),
            (1019, Button::Close),
        ] {
            assert_eq!(c.mouse_down(1024, (x, 3)), Some(Hit::Button));
            assert_eq!(c.mouse_up(1024, (x, 16)), Some(which));
        }
        c.mouse_down(1024, (974, 3));
        assert_eq!(c.mouse_up(1024, (990, 3)), None);
    }
}
