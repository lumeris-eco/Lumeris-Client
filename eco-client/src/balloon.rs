//! What is said over heads and at the top of the screen, and the signs of players and their shops.
//!
//! From eco.exe: adding `0x883c40`, placing `0x885f00`, drawing `0x6cb080`, at the top `0x6caa00` and `0x6cb200`, signs `0x86ab40`,
//! `0x868fe0`, `0x869680` and `0x8df570`, the frame `0x9967d0`, the mouse on a sign `0x8cfe30`.

use crate::hud::wrap;
use crate::ui::{Painter, Sheet, Sprite, inside};
use eco_render::ui::Rect;
use std::collections::BTreeMap;

const WHITE: u32 = 0xFFFF_FFFF;
/// Of what a member of the party says to the party.
pub const PARTY: u32 = 0xFF4F_D1FF;
const BANNER: u32 = 0xFFFF_659B;
pub const SHOP: u32 = 0xFFFF_EE60;
const TINT: u32 = 0x80FF_FFFF;

const SECONDS: f32 = 3.0;
const FLIP_SECONDS: f32 = 5.0;
const WIDTH: i32 = 252;
/// Side of each piece of a frame.
const PIECE: i32 = 16;
const SPEECH: (i32, i32) = (48, 100);
const SIGN: (i32, i32) = (96, 100);
const GUEST: (i32, i32) = (144, 100);

struct Balloon {
    text: String,
    color: u32,
    /// Where its lines are broken.
    width: i32,
    seconds: f32,
}

#[derive(Default)]
struct Sign {
    text: String,
    button: u8,
    title: String,
    /// Shows its text and not the title of the shop, and for how long already.
    first: bool,
    since: f32,
    /// Where the mouse finds it, while its text shows.
    place: Option<Rect>,
}

/// How the settings want it: speech, seconds for each letter, signs and shops (0 all, 1 under the mouse, 2 none).
#[derive(Clone, Copy, Default)]
pub struct Shown {
    pub speech: bool,
    pub letter: f32,
    pub signs: i32,
    pub shops: i32,
    /// A whisper opens its window by itself, and so do the HP of the party.
    pub whispers: bool,
    pub party: bool,
}

/// Someone in the map: where the name is, and where a sign is.
pub struct Head {
    pub actor: u32,
    /// How far from the camera.
    pub away: f32,
    pub name: Option<(i32, i32)>,
    pub sign: Option<(i32, i32)>,
    /// The place it sits in, for which its balloon looks different.
    pub seat: Option<u8>,
}

#[derive(Default)]
pub struct Balloons {
    speech: BTreeMap<u32, Balloon>,
    signs: BTreeMap<u32, Sign>,
    /// The one of the system, and the one below it.
    banners: [Option<Balloon>; 2],
}

fn broken(text: &str) -> String {
    let text = text.replace("$R", "\n").replace("$r", "\n");
    // The client has no room for more, and then shows nothing in it (`0x9ed46f`).
    if text.chars().count() > 127 {
        String::new()
    } else {
        text
    }
}

/// `tail`: its sprite; the lowest 16 rows of the place are left free then.
fn frame(
    p: &mut Painter,
    [left, top, right, bottom]: Rect,
    (u, v): (i32, i32),
    tail: Option<(i32, i32)>,
) {
    let bottom = bottom - if tail.is_some() { PIECE } else { 0 };
    let columns = [left, left + PIECE, right - PIECE, right];
    let rows = [top, top + PIECE, bottom - PIECE, bottom];
    let sprite = |(u, v)| Sprite(Sheet::Frames, [u, v, PIECE, PIECE]);
    for row in 0..3 {
        for column in 0..3 {
            let part = sprite((u + PIECE * column as i32, v + PIECE * row as i32));
            let (y, end) = (rows[row], rows[row + 1]);
            let (x0, x1) = (columns[column], columns[column + 1]);
            if let Some(tail) = tail.filter(|_| (column, row) == (1, 2)) {
                let x = x0 - 8 + (x1 - x0) / 2;
                p.stretch(part, [x0, y, x, end], TINT);
                p.stretch(sprite(tail), [x, y, x + PIECE, end], TINT);
                p.stretch(part, [x + PIECE, y, x1, end], TINT);
            } else {
                p.stretch(part, [x0, y, x1, end], TINT);
            }
        }
    }
}

/// Lines in the middle of a place that is `around` larger on each side.
fn write(p: &mut Painter, lines: &[String], [left, top, right, _]: Rect, around: i32, color: u32) {
    let step = p.text.line();
    for (line, y) in lines.iter().zip((top + around..).step_by(step as usize)) {
        let x = left + (right - left - p.text.width(line)) / 2;
        p.text.draw(&mut p.ui, (x, y), line, color, true);
    }
}

/// Lines no wider than `most`, and the size of all.
fn measure(p: &Painter, text: &str, most: i32) -> (Vec<String>, (i32, i32)) {
    let lines = wrap(text, most, &p.text);
    let width = lines.iter().map(|l| p.text.width(l)).max().unwrap_or(0);
    let height = lines.len() as i32 * p.text.line();
    (lines, (width.max(18), height))
}

impl Balloons {
    /// `letter`: seconds for each letter. A new line takes the place of the last one.
    pub fn say(&mut self, actor: u32, text: &str, color: u32, letter: f32) {
        if !text.is_empty() {
            let balloon = Balloon {
                text: broken(text),
                color,
                width: WIDTH,
                seconds: SECONDS + letter * text.chars().count() as f32,
            };
            self.speech.insert(actor, balloon);
        }
    }

    /// The system says something as actor 0, -14 or -9; that of -9 is below the other.
    pub fn announce(&mut self, actor: i32, text: &str, letter: f32) {
        if !text.is_empty() {
            let second = actor == -9;
            let seconds = if second { 4.5 } else { 10.0 };
            self.banners[usize::from(second)] = Some(Balloon {
                text: broken(&text.replace("\\n", "\n")),
                color: BANNER,
                width: if actor == -14 { 432 } else { WIDTH },
                seconds: seconds + letter * text.chars().count() as f32,
            });
        }
    }

    pub fn sign(&mut self, actor: u32, text: String) {
        let sign = self.signs.entry(actor).or_default();
        (sign.first, sign.since, sign.text) = (!text.is_empty(), 0.0, text);
    }

    /// Without a button there is no shop.
    pub fn shop(&mut self, actor: u32, button: u8, title: String) {
        let sign = self.signs.entry(actor).or_default();
        sign.first = button == 0;
        (sign.button, sign.title) = (button, title);
    }

    pub fn has_sign(&self, actor: u32) -> bool {
        self.signs.get(&actor).is_some_and(|s| !s.text.is_empty())
    }

    /// The title of an open shop (`0x91c540`).
    pub fn shop_of(&self, actor: u32) -> Option<&str> {
        let sign = self.signs.get(&actor)?;
        (sign.button == 1).then_some(&sign.title)
    }

    pub fn forget(&mut self, actor: u32) {
        self.speech.remove(&actor);
        self.signs.remove(&actor);
    }

    /// Another map. What the own character has written stays.
    pub fn leave(&mut self, own: u32) {
        self.speech.clear();
        self.signs.retain(|&actor, _| actor == own);
    }

    pub fn update(&mut self, dt: f32) {
        self.speech.retain(|_, b| {
            b.seconds -= dt;
            b.seconds >= 0.0
        });
        for banner in &mut self.banners {
            banner.iter_mut().for_each(|b| b.seconds -= dt);
            banner.take_if(|b| b.seconds < 0.0);
        }
        self.signs.values_mut().for_each(|s| s.since += dt);
    }

    /// Whose sign is under the mouse. The title of a shop does not count, and neither does the `own` sign.
    pub fn under(&self, cursor: (i32, i32), own: u32) -> Option<u32> {
        let mut signs = self.signs.iter().filter(|(actor, _)| **actor != own);
        let found =
            signs.find(|(_, s)| s.first && s.place.is_some_and(|place| inside(place, cursor)))?;
        Some(*found.0)
    }

    /// Those that are far away first. `lit`: who is under the mouse.
    pub fn draw(&mut self, p: &mut Painter, heads: &[Head], shown: Shown, lit: Option<u32>) {
        for sign in self.signs.values_mut() {
            sign.place = None;
        }
        for head in heads {
            let speaks = shown.speech && self.speech.contains_key(&head.actor);
            let sign = self.signs.get_mut(&head.actor);
            if let Some((sign, at)) = sign.zip(head.sign).filter(|_| !speaks) {
                sign.draw(p, at, shown, lit == Some(head.actor));
            }
        }
        for head in heads.iter().filter(|_| shown.speech) {
            let balloon = self.speech.get(&head.actor);
            let Some((balloon, at)) = balloon.zip(head.name) else {
                continue;
            };
            let (skin, tail) = match head.seat {
                Some(0 | 3) => (GUEST, (208, 100)),
                Some(_) => (GUEST, (208, 116)),
                None => (SPEECH, (192, 116)),
            };
            let look = (balloon.width, balloon.color);
            speech(p, at, &balloon.text, look, skin, tail);
        }
    }

    /// Over the windows.
    pub fn draw_banners(&self, p: &mut Painter, width: i32) {
        let mut top = 20 - PIECE;
        for banner in self.banners.iter().flatten() {
            let (lines, (w, h)) = measure(p, &banner.text, banner.width);
            let left = (width - w) / 2 - PIECE;
            let place = [left, top, left + w + 2 * PIECE, top + h + 2 * PIECE];
            frame(p, place, SPEECH, None);
            write(p, &lines, place, PIECE, banner.color);
            top = place[3];
        }
    }
}

/// What somebody says who is in a window, over the point of the head (`0x5ce9c0`).
pub fn draw_speech(p: &mut Painter, at: (i32, i32), text: &str) {
    speech(p, at, &broken(text), (WIDTH, WHITE), SPEECH, (192, 116));
}

fn speech(
    p: &mut Painter,
    (x, y): (i32, i32),
    text: &str,
    (most, color): (i32, u32),
    skin: (i32, i32),
    tail: (i32, i32),
) {
    let (lines, (w, h)) = measure(p, text, most);
    let (left, top) = (x - w / 2 - PIECE, y - h - 2 * PIECE);
    let place = [left, top, left + w + 2 * PIECE, top + h + 3 * PIECE];
    frame(p, place, skin, Some(tail));
    write(p, &lines, place, PIECE, color);
}

/// What is written over a golem (`0x8dfe30`): a little to the right of its middle.
pub fn draw_title(p: &mut Painter, (x, y): (i32, i32), title: &str, color: u32) {
    let (lines, (w, h)) = measure(p, title, 210);
    let place = [x - w / 2, y - h - 16, x - w / 2 + w + 16, y];
    let [l, t, r, b] = place;
    frame(p, [l - 10, t - 16, r + 10, b + 16], SIGN, Some((192, 132)));
    write(p, &lines, place, 8, color);
}

impl Sign {
    fn draw(&mut self, p: &mut Painter, (x, y): (i32, i32), shown: Shown, lit: bool) {
        let shows = |option: i32| option == 0 || option == 1 && lit;
        let own = !self.text.is_empty() && shows(shown.signs);
        let shop = !self.title.is_empty() && self.button != 0;
        let (text, first) = match (own, shop && shows(shown.shops)) {
            (true, true) => {
                if self.since >= FLIP_SECONDS {
                    (self.first, self.since) = (!self.first, 0.0);
                }
                let text = if self.first { &self.text } else { &self.title };
                (text, self.first)
            }
            (true, false) => (&self.text, true),
            (false, true) => (&self.title, false),
            _ => return,
        };
        let (lines, (w, h)) = measure(p, text, 210);
        self.first = first;
        let (right, bottom) = (w + 8, h + 8);
        let (dx, dy) = (x - right / 2, y - (bottom + 16));
        let place = [dx - 8, dy - 8, dx + right, dy + bottom];
        let [l, t, r, b] = place;
        // The mouse is only told about signs while all of them show.
        self.place = (shown.signs == 0).then_some([l - 8, t - 10, r + 8, b - 10]);
        frame(p, [l - 10, t - 16, r + 10, b + 16], SIGN, Some((192, 132)));
        let color = if shop { SHOP } else { WHITE };
        write(p, &lines, place, 8, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_and_signs_come_and_go() {
        let mut b = Balloons::default();
        b.say(1, "one$Rtwo", WHITE, 0.3);
        assert_eq!(b.speech[&1].text, "one\ntwo");
        b.say(2, &"x".repeat(128), WHITE, 0.0);
        assert_eq!(b.speech[&2].text, "");
        b.update(3.1);
        assert_eq!(b.speech.keys().collect::<Vec<_>>(), [&1]);
        b.announce(0, "a", 0.0);
        b.announce(-9, "b", 0.0);
        b.update(5.0);
        assert!(b.banners[0].is_some() && b.banners[1].is_none());

        b.sign(5, "Hi".into());
        b.shop(5, 1, "Shop".into());
        assert!(b.has_sign(5) && !b.signs[&5].first);
        b.shop(5, 0, String::new());
        assert!(b.signs[&5].first);
        b.leave(4);
        assert!(!b.has_sign(5));
        b.announce(-14, "c", 0.0);
        assert_eq!(b.banners[0].as_ref().unwrap().width, 432);
        // The mouse finds the signs of others.
        b.sign(5, "Hi".into());
        b.signs.get_mut(&5).unwrap().place = Some([0, 0, 9, 9]);
        assert_eq!((b.under((3, 3), 4), b.under((3, 3), 5)), (Some(5), None));
    }
}
