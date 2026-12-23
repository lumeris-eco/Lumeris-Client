//! The small window that tells the own partner what to do.
//!
//! From eco.exe: `CSimpleAISettingWnd` `0x7d9500`, `0x7d8860` and `0x7d89a0`, what it draws `0x7d9150`, its buttons `0x7d8ec0`.

use crate::hud::wrap;
use crate::info::Texts;
use crate::partners::Own;
use crate::stock::{self, Deed};
use crate::text::BROWN;
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Kind, MORE, Painter, Sheet, Sprite, Window, caption,
};
use eco_protocol::partner;

pub const EASY: u16 = 0x2774;
const DETAILS: u16 = 0x2775;
const MODE: u16 = 0x2776;
/// The custom window; not the number that the client gives it.
const CUSTOM: u16 = MORE;
const SCROLL: u16 = 0x2780;

/// With the details, and without.
const HEIGHTS: [i32; 2] = [79, 344];
const WIDTH: i32 = 271;
const LINES: usize = 3;
/// Until another mode can be chosen if the server does not answer. The client waits for ever.
const WAIT_SECONDS: f32 = 3.0;
/// Where the pictures of a mode are: usual, and chosen or under the mouse.
const PICTURES: [[(i32, i32); 2]; 5] = [
    [(0, 142), (38, 142)],
    [(0, 180), (38, 180)],
    [(0, 218), (38, 218)],
    [(76, 218), (114, 218)],
    [(76, 142), (76, 180)],
];

#[derive(Default)]
pub struct EasyAi {
    details: bool,
    waiting: f32,
}

impl EasyAi {
    pub fn open(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.window(EASY).is_some() {
            return;
        }
        *self = Self::default();
        let size = (WIDTH, HEIGHTS[0]);
        desktop.open(Window {
            id: EASY,
            plain: true,
            icon: true,
            badge: Some((160, 0)),
            at: ((desktop.size.0 - size.0) / 2, (desktop.size.1 - size.1) / 2),
            size,
            title: Some(texts.get("GAME_SIMPLEAISETTINGWND_TITTLE").to_owned()),
            ..Default::default()
        });
    }

    pub fn answered(&mut self) {
        self.waiting = 0.0;
    }

    pub fn update(&mut self, dt: f32) {
        self.waiting = (self.waiting - dt).max(0.0);
    }

    pub fn command(
        &mut self,
        control: u16,
        own: &Own,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> Option<Deed> {
        match control {
            CLOSE => desktop.close(EASY),
            CUSTOM => return Some(Deed::Send(partner::open_custom(own.basic.slot))),
            DETAILS => {
                self.details = !self.details;
                desktop.window(EASY)?.size.1 = HEIGHTS[usize::from(self.details)];
            }
            MODE.. => {
                if self.waiting > 0.0 {
                    let line = texts.get("GAME_SIMPLEAISETTINGWND_AISET_ERR");
                    return Some(Deed::Line(line.to_owned()));
                }
                let mode = (control - MODE) as u8;
                if mode < 5 && mode != own.basic.mode {
                    self.waiting = WAIT_SECONDS;
                    return Some(Deed::Send(partner::set_mode(own.basic.slot, mode)));
                }
            }
            _ => {}
        }
        None
    }

    pub fn prepare(&self, own: &Own, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let Some(window) = desktop.window(EASY) else {
            return;
        };
        let get = |name: String| texts.get(&format!("GAME_SIMPLEAISETTINGWND_{name}"));
        let across = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        let mut art = vec![Art::Stretch(across, [1, 60, WIDTH - 1, 76])];
        let mut controls = vec![stock::cross(WIDTH), caption(CUSTOM, WIDTH, 1, false)];
        for (i, [usual, lit]) in PICTURES.into_iter().enumerate() {
            let n = i as u16;
            let rect = [6 + 55 * i as i32, 19, 38, 38];
            let can = i < 4 || own.basic.second;
            let from = match own.basic.mode == n as u8 {
                true => lit,
                false => usual,
            };
            let looks = match i {
                _ if from == lit => [0; 5],
                // Its other two pictures are elsewhere than those of the others.
                4 => [0, 1, 0, 1, 11],
                _ => [0, 10, 0, 10, 0],
            };
            let button = Control::button(MODE + n, rect, Sheet::Part30, from);
            let [x, y, w, h] = rect;
            controls.push(button.looks(looks).when(can));
            controls.push(Control {
                id: 0,
                rect: [x, y, x + w, y + h],
                kind: Kind::Tip(get(format!("BALOON{i}")).to_owned()),
            });
        }
        let u = if self.details { 88 } else { 48 };
        let more = Control::button(DETAILS, [258, 66, 10, 10], Sheet::Buttons, (u, 240));
        controls.push(more.across().looks([0, 1, 3, 2, 0]));
        for i in 0..if self.details { 4 } else { 0 } {
            let (y, id) = (75 + 66 * i, SCROLL + i as u16);
            let title = get(format!("TYPE{i}")).to_owned();
            art.push(Art::Text(Font::Small, (12, y + 2), title, BROWN, false));
            let about = get(format!("DETAIL{i}")).replace("$r", "\n");
            let lines = wrap(&about, 221, &painter.small);
            let rows = lines.len();
            let first = window.scrolled(id).min(rows.saturating_sub(LINES));
            for (n, line) in lines.into_iter().skip(first).take(LINES).enumerate() {
                let at = (17, y + 20 + 12 * n as i32);
                art.push(Art::Text(Font::Small, at, line, u32::MAX, false));
            }
            controls.push(Control {
                id,
                rect: [245, y + 18, 261, y + 62],
                kind: Kind::Scroll {
                    rows,
                    view: LINES,
                    first,
                },
            });
        }
        window.art = art;
        window.refill(controls);
    }
}
