//! Putting furniture down on a flying garden: the piece that follows the mouse, and its window.
//!
//! From eco.exe: the window `0x6dcfc0`, `0x6ddc50`, `0x6deae0` and `0x6dfe30`, its commands `0x6de3a0`, what is typed `0x6df4a0`, the mouse
//! `0x918b10` and `0x91b8a0`, on top of others `0x9136d0`, where it may stand `0x8a80b0` and `0x9190a0`.

use crate::airship::Side;
use crate::info::Texts;
use crate::solid::Solid;
use crate::text::{BROWN, Text};
use crate::ui::{Art, CANCEL, Control, Desktop, Font, Input, Kind, OK, Sheet, Sprite, Window};
use glam::Vec3;

pub const WINDOW: u16 = 3000;
/// The number of the piece that follows the mouse.
pub const GHOST: u32 = u32::MAX;
const RESET: u16 = 0xBBB;
/// Four for each axis.
const TURNS: u16 = 0xBBC;
const EXPAND: u16 = 0xBCC;
/// X, Y, Z, the height, and the steps in which the mouse moves it.
const FIELDS: u16 = 200;
const MOST: [i32; 5] = [359, 359, 359, 500, 100];
const STEP: usize = 4;
const HEIGHT: usize = 3;

const HELP: u32 = 0xFFFF_32FF;

/// What is put down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// Of the bag.
    Item(u32),
    /// It stands there already.
    Piece(u32),
}

/// What the mouse does with it, where it was, and whether it has moved since the button went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Moves((i32, i32), bool),
    Turns((i32, i32), bool),
}

pub struct Placing {
    pub what: What,
    /// The item it is made of.
    pub item: u32,
    /// Whether it may lean and hang above the ground.
    pub leans: bool,
    pub at: Vec3,
    /// What the fields say.
    pub values: [i32; 5],
    /// The fields have to be filled again.
    fresh: bool,
    pub hand: Option<Hand>,
    /// Whether what is below carries it.
    pub stands: bool,
}

/// How one piece stands on another that it touches, by column 13 of `furniture.csv`.
#[derive(Debug, PartialEq, Eq)]
pub enum Pile {
    Refused,
    OnTop,
    /// Everything but another carpet stands in a carpet.
    Within,
}

/// `below` carries `above` (`0x5373b0`).
pub fn pile(below: u32, above: u32) -> Pile {
    match below {
        0 | 2 => Pile::Refused,
        3 if above != 3 => Pile::Within,
        _ => Pile::OnTop,
    }
}

/// How high a piece has to stand that would be at `at` with these boxes, for all others: their boxes, and what they
/// carry. None if one of them carries nothing.
pub fn rest(own: &[Solid], at: Vec3, above: u32, others: &[(Vec<Solid>, u32)]) -> Option<f32> {
    let bottom = own.iter().map(Solid::bottom).fold(at.y, f32::min);
    let mut up = 0.0;
    // Each turn lifts it above one more.
    for _ in 0..=others.len() {
        let raised: Vec<_> = own.iter().map(|b| b.raised(up)).collect();
        let touched = others.iter().find_map(|(solids, carries)| {
            let mut below = solids.iter();
            let below = below.find(|b| raised.iter().any(|own| own.meets(b)))?;
            let how = pile(*carries, above);
            (how != Pile::Within).then_some((how, below.top()))
        });
        match touched {
            None => break,
            Some((Pile::OnTop, top)) => up = top + 1.0 - bottom,
            Some(_) => return None,
        }
    }
    Some(at.y + up)
}

/// Whether a box is on the deck or in the room, which is so many cells wide, and not in a wall.
pub fn inside(b: &Solid, side: Side, width: i32, walls: &[Solid]) -> bool {
    let (far, high) = match side {
        Side::Deck => (600.0, 1400.0),
        Side::Room => ((width - 2) as f32 * 50.0 + 50.0, 600.0),
    };
    let slanted = 600.0 * std::f32::consts::SQRT_2;
    let there = b.corners().all(|c| {
        let (x, z) = (c.x.abs(), c.z.abs());
        x <= far && z <= far && c.y <= high && (side == Side::Room || x + z <= slanted)
    });
    there && !walls.iter().any(|wall| wall.meets(b))
}

impl Placing {
    /// `height`: above the ground.
    pub fn new(
        what: What,
        item: u32,
        leans: bool,
        (at, turn, height): (Vec3, [i16; 3], f32),
    ) -> Self {
        let [x, y, z] = turn.map(|d| i32::from(d).rem_euclid(360));
        let height = (height as i32).clamp(0, MOST[HEIGHT]);
        let mut placing = Self {
            what,
            item,
            leans,
            at,
            values: [x, y, z, height, 1],
            fresh: true,
            hand: None,
            stands: true,
        };
        placing.settle();
        placing
    }

    fn settle(&mut self) {
        if !self.leans {
            (self.values[0], self.values[2], self.values[HEIGHT]) = (0, 0, 0);
        }
    }

    pub fn turn(&self) -> [i16; 3] {
        [0, 1, 2].map(|i| self.values[i] as i16)
    }

    pub fn height(&self) -> f32 {
        self.values[HEIGHT] as f32
    }

    /// To where the mouse is on the ground, in steps that count from the middle of the map.
    pub fn move_to(&mut self, there: Vec3) {
        let step = self.values[STEP].max(1);
        let whole = |v: f32| (v as i32 / step * step) as f32;
        (self.at.x, self.at.z) = (whole(there.x), whole(there.z));
    }

    /// The right button is down and the mouse has moved. A degree for each point.
    pub fn turn_by(&mut self, by: i32, control: bool, shift: bool) {
        let axis = match () {
            _ if control => 0,
            _ if shift => 2,
            _ => 1,
        };
        self.values[axis] = (self.values[axis] + by).rem_euclid(360);
        self.settle();
        self.fresh = true;
    }

    /// Its window, at the mouse.
    pub fn open(&self, desktop: &mut Desktop, texts: &Texts) {
        let (x, y) = desktop.cursor;
        desktop.open(Window {
            id: WINDOW,
            at: ((x - 200).max(0), (y - 52).max(0)),
            size: (400, 105),
            title: Some(texts.get("GAME_FURNITURESETWND").to_owned()),
            ..Default::default()
        });
    }

    /// What was typed since the last frame.
    pub fn read(&mut self, desktop: &mut Desktop) {
        let Some(window) = desktop.window(WINDOW).filter(|_| !self.fresh) else {
            return;
        };
        for (i, most) in MOST.into_iter().enumerate() {
            if let Some(Kind::Input(input)) = window.control(FIELDS + i as u16).map(|c| &c.kind) {
                let typed = input.text().parse().unwrap_or(0);
                self.values[i] = typed.min(most);
                self.fresh |= typed > most;
            }
        }
        self.settle();
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let large = window.size.1 > 105;
        let fresh = std::mem::take(&mut self.fresh);
        let mut controls = Vec::new();
        let mut field = |i: usize, [x, y]: [i32; 2], digits: usize| {
            let id = FIELDS + i as u16;
            let (mut input, new) = match window.control(id).map(|c| &mut c.kind) {
                Some(Kind::Input(input)) => (std::mem::take(input), false),
                _ => (Input::plain(digits, text), true),
            };
            if fresh || new {
                input.set(&self.values[i].to_string());
            }
            input.digits = true;
            Control {
                id,
                rect: [x, y, x + 30, y + 14],
                kind: Kind::Input(input),
            }
        };
        if large {
            for i in (0..4).filter(|&i| self.leans || i == 1) {
                controls.push(field(i, [56 + 60 * i as i32, 155], 3 + i / 3));
            }
            controls.push(field(STEP, [300, 185], 3));
        }
        let row = |axis: u16, y: i32, on: bool| {
            (0..4).map(move |n: u16| {
                let from = match (on, i32::from(n)) {
                    (true, n) => (144 + 21 * n, 51),
                    (false, n) => (189 + 21 * (n % 2), 192 + 22 * (n / 2)),
                };
                let rect = [40 + 28 * i32::from(n), y, 21, 22];
                Control::button(TURNS + 4 * axis + n, rect, Sheet::Part06, from)
                    .looks([0, 1, 3, 2, 0])
                    .when(on)
            })
        };
        let y = match large {
            true => {
                for (axis, y) in (0..).zip([40, 69, 98]) {
                    controls.extend(row(axis, y, self.leans || axis == 1));
                }
                216
            }
            false => {
                controls.extend(row(1, 40, true));
                84
            }
        };
        let from = if large { 88 } else { 48 };
        controls.extend([
            Control::button(RESET, [8, y, 56, 16], Sheet::Wear, (0, 131))
                .looks([0, 1, 3, 2, 4])
                .across(),
            Control::button(OK, [271, y, 56, 16], Sheet::Buttons, (0, 0)),
            Control::button(CANCEL, [337, y, 56, 16], Sheet::Buttons, (56, 0)),
            Control::button(EXPAND, [388, 63, 10, 10], Sheet::Buttons, (from, 240)).across(),
        ]);
        let mut art = Vec::new();
        let mut word = |at, key: &str, color| {
            let word = texts.get(&format!("GAME_FURNITURESETWND_{key}")).to_owned();
            art.push(Art::Text(Font::Small, at, word, color, false));
        };
        word((6, 20), "DECIDE", BROWN);
        word((208, 36), "HELP1", HELP);
        if large {
            for (at, key) in [
                ((208, 53), "HELP2"),
                ((188, 70), "HELP3"),
                ((176, 88), "HELP4"),
            ] {
                word(at, key, HELP);
            }
            for (i, key) in (0..).zip(["ROTX", "ROTY", "ROTZ", "HEIGHT"]) {
                word((32 + 60 * i, 160), key, BROWN);
                if let Some(y) = [42, 70, 99].get(i as usize) {
                    word((12, *y), key, BROWN);
                }
            }
            word((216, 190), "POSSNAP", BROWN);
            let place = [self.at.x, self.at.y, self.at.z];
            let place = place.iter().fold(
                texts.get("GAME_FURNITURESETWND_NOWPOS").to_owned(),
                |text, n| text.replacen("%4d", &format!("{:4}", *n as i32), 1),
            );
            art.push(Art::Text(Font::Small, (23, 190), place, BROWN, false));
        } else {
            word((208, 53), "HELP3", HELP);
            word((12, 42), "ROTY", BROWN);
        }
        let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        let across = |y| Art::Stretch(line, [1, y, 399, y + 16]);
        art.push(across(if large { 150 } else { 80 }));
        if large {
            art.push(across(212));
        }
        window.art = art;
        let focus = window.focused_id();
        window.controls = controls;
        focus.into_iter().for_each(|id| window.focus_on(id));
    }

    /// Gives whether it is put down there, or not at all.
    pub fn command(&mut self, control: u16, desktop: &mut Desktop) -> Option<bool> {
        let window = desktop.window(WINDOW)?;
        match control {
            // Enter in a field only ends the typing.
            OK if window
                .focused_id()
                .is_some_and(|id| (FIELDS..RESET).contains(&id)) =>
            {
                window.focus_on(OK);
            }
            OK => return Some(true),
            CANCEL => return Some(false),
            RESET => (self.values, self.fresh) = ([0, 0, 0, 0, self.values[STEP]], true),
            EXPAND => window.size.1 = if window.size.1 > 105 { 105 } else { 237 },
            _ => {
                let n = control.checked_sub(TURNS).filter(|n| *n < 12)?;
                self.values[usize::from(n / 4)] = 90 * i32::from(n % 4);
                (self.fresh, _) = (true, self.settle());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::mrb::HitBox;
    use glam::Mat4;

    fn cube(at: Vec3) -> Solid {
        let b = HitBox {
            center: [0.0, 50.0, 0.0],
            size: [100.0; 3],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        Solid::new(&b, Mat4::from_translation(at))
    }

    #[test]
    fn pieces_stand_on_others() {
        let at = Vec3::new(30.0, 0.0, 0.0);
        let own = [cube(at)];
        let table = (vec![cube(Vec3::ZERO)], 1);
        // Two on top of each other, then a wardrobe that carries nothing.
        let higher = (vec![cube(Vec3::Y * 101.0)], 1);
        let all = [table, higher];
        assert_eq!(rest(&own, at, 1, &all), Some(202.0));
        assert_eq!(rest(&own, at, 1, &[]), Some(0.0));
        assert_eq!(rest(&own, at, 1, &[(vec![cube(Vec3::ZERO)], 0)]), None);
        let carpet = [(vec![cube(Vec3::ZERO)], 3)];
        assert_eq!(rest(&own, at, 1, &carpet), Some(0.0));
        assert_eq!(rest(&own, at, 3, &carpet), Some(101.0));
    }

    #[test]
    fn it_stays_on_board() {
        let on_deck = |x, z| inside(&cube(Vec3::new(x, 0.0, z)), Side::Deck, 0, &[]);
        assert!(on_deck(540.0, 0.0) && !on_deck(560.0, 0.0));
        // The corners of the deck are cut off.
        assert!(!on_deck(500.0, 500.0));
        let room = |x, walls: &[Solid]| inside(&cube(Vec3::X * x), Side::Room, 12, walls);
        assert!(room(490.0, &[]) && !room(510.0, &[]));
        assert!(!room(0.0, &[cube(Vec3::X * 90.0)]));
    }

    #[test]
    fn it_turns_and_moves_in_steps() {
        let place = (Vec3::ZERO, [0, 350, 0], 30.0);
        let mut placing = Placing::new(What::Item(1), 2, false, place);
        assert_eq!((placing.turn(), placing.height()), ([0, 350, 0], 0.0));
        placing.turn_by(15, false, false);
        placing.turn_by(15, true, false);
        assert_eq!(placing.turn(), [0, 5, 0]);
        placing.values[STEP] = 50;
        placing.move_to(Vec3::new(-120.0, 7.0, 99.0));
        assert_eq!(placing.at, Vec3::new(-100.0, 0.0, 50.0));
    }
}
