//! What is seen over the heads in a fight: how much a blow took, words like `Miss`, and bars for HP and casting.
//!
//! From eco.exe: which numbers and words `0x8c0a50` and `0x8c1780`, where digits stand `0x99f8c0` and `0x97af90`, bars
//! `0x8dec20` and `0x8e00b0`, casting `0x8dea10`. How numbers and words grow and move is from `effect.spp`.

use crate::fight;
use crate::ui::{Painter, Sheet, Sprite};
use eco_assets::tex::Texture;
use eco_protocol::fight::Hit;
use eco_render::ui::TextureId;
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// Seconds between the numbers for HP, MP and SP of one blow.
const GAP: f32 = 0.8;
/// Effects run at this many frames per second.
const FRAMES: f32 = 30.0;
const HEIGHT: f32 = 75.0;

/// Sprites of `effect/effect`: digits from 0, for loss and gain of HP, MP and SP.
const LOST: [u32; 3] = [8300, 8600, 8700];
const LOST_BY_ME: u32 = 8500;
const GAINED: [u32; 3] = [8400, 8800, 8900];
/// On others, and on the player.
const MISS: [u32; 2] = [8510, 8310];
const CRITICAL: [u32; 2] = [8311, 8511];
const AVOID: u32 = 8312;
const GUARD: u32 = 8313;

/// All that can be needed.
pub fn pictures() -> impl Iterator<Item = u32> {
    let words = [8310, 8311, 8312, 8313, 8510, 8511].into_iter();
    let sets = LOST.into_iter().chain([LOST_BY_ME]).chain(GAINED);
    sets.flat_map(|set| set..set + 10).chain(words)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    Number { set: u32, value: u32 },
    Word(u32),
}

struct Shown {
    target: u32,
    what: What,
    /// Seconds, less than nothing until it starts.
    age: f32,
    /// Of the feet at the hit; the rest follows whoever is hit.
    ground: f32,
}

/// Height over the feet, size and how solid, after so many frames. None when it is over.
fn look(what: What, frame: f32) -> Option<(f32, f32, f32)> {
    let ramp = |from: f32, to: f32| ((frame - from) / (to - from)).clamp(0.0, 1.0);
    let blink = |up, down| ramp(0.0, up).min(1.0 - ramp(up, down));
    let (length, height, size, alpha) = match what {
        What::Word(id) if CRITICAL.contains(&id) => {
            (12.0, HEIGHT, 1.0 + ramp(0.0, 12.0), blink(3.0, 12.0))
        }
        What::Word(AVOID) => (12.0, HEIGHT, 2.0 - ramp(0.0, 12.0), blink(3.0, 12.0)),
        What::Word(GUARD) => (15.0, HEIGHT, 1.5, blink(6.0, 15.0)),
        _ => (
            30.0,
            HEIGHT + 50.0 * ramp(5.0, 30.0),
            2.0 - ramp(0.0, 5.0),
            ramp(0.0, 5.0).min(1.0 - ramp(20.0, 30.0)),
        ),
    };
    (frame < length).then_some((height, size, alpha))
}

/// `Guard!` shakes to the sides.
fn shake(what: What, frame: f32) -> f32 {
    let steps = [2.0, -1.0, 3.0, -2.0, 1.0, -3.0, 2.0];
    match what {
        What::Word(GUARD) if frame >= 1.0 && frame as usize % 2 == 1 => {
            steps.get(frame as usize / 2).copied().unwrap_or(0.0)
        }
        _ => 0.0,
    }
}

#[derive(Default)]
pub struct Numbers {
    shown: Vec<Shown>,
    fresh: Vec<(u32, Texture)>,
    pictures: HashMap<u32, (TextureId, (i32, i32))>,
}

impl Numbers {
    pub fn loaded(&mut self, pictures: Vec<(u32, Texture)>) {
        self.fresh = pictures;
    }

    /// A blow has hit somebody. `ground`: how high they stand.
    pub fn hit(&mut self, hit: &Hit, me: bool, ground: f32) {
        let mut add = |what, age| {
            self.shown.push(Shown {
                target: hit.target,
                what,
                age,
                ground,
            });
        };
        let flag = |bits: u32| hit.flags & bits != 0;
        let mine = usize::from(me);
        if flag(fight::MISS) {
            add(What::Word(MISS[mine]), 0.0);
        }
        if flag(fight::AVOID) {
            add(What::Word(AVOID), 0.0);
        }
        if flag(fight::GUARD) {
            add(What::Word(GUARD), 0.0);
        }
        if flag(fight::CRITICAL) && !flag(fight::HARMLESS) {
            add(What::Word(CRITICAL[mine]), 0.0);
        }
        let mut age = 0.0;
        for (i, bit) in [fight::HP, fight::MP, fight::SP].into_iter().enumerate() {
            if flag(bit) {
                let set = match flag(fight::HEALS[i]) {
                    true => GAINED[i],
                    false if i == 0 && me => LOST_BY_ME,
                    false => LOST[i],
                };
                let value = hit.points[i].unsigned_abs();
                add(What::Number { set, value }, age);
                age -= GAP;
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.shown.retain_mut(|shown| {
            shown.age += dt;
            shown.age < 0.0 || look(shown.what, shown.age * FRAMES).is_some()
        });
    }

    /// `at`: where somebody stands. `project`: from the map to the window. `right`: a step to the right in the picture.
    /// TODO: what stands in front of a number does not hide it, draw them in the scene once that is seen.
    pub fn draw(
        &mut self,
        painter: &mut Painter,
        at: impl Fn(u32) -> Option<Vec3>,
        project: impl Fn(Vec3) -> Option<Vec2>,
        right: Vec3,
    ) {
        for (id, picture) in self.fresh.drain(..) {
            let size = (picture.width as i32, picture.height as i32);
            self.pictures
                .insert(id, (painter.ui.add_smooth(&picture), size));
        }
        for shown in self.shown.iter().filter(|s| s.age >= 0.0) {
            let frame = shown.age * FRAMES;
            let (Some((height, size, alpha)), Some(at)) =
                (look(shown.what, frame), at(shown.target))
            else {
                continue;
            };
            let middle = Vec3::new(at.x, shown.ground + height, at.z);
            let Some((from, to)) = project(middle).zip(project(middle + right * 100.0)) else {
                continue;
            };
            let unit = from.distance(to) / 100.0;
            let color = ((alpha * 255.0) as u32) << 24 | 0x00FF_FFFF;
            let mut one = |id: u32, aside: f32| {
                let Some(&(picture, (w, h))) = self.pictures.get(&id) else {
                    return;
                };
                let half = Vec2::new(w as f32, h as f32) * size * unit / 2.0;
                let middle = from + Vec2::X * aside * unit;
                let (a, b) = ((middle - half).round(), (middle + half).round());
                let to = [a.x as i32, a.y as i32, b.x as i32, b.y as i32];
                painter.ui.picture(picture, to, [0, 0, w, h], color);
            };
            match shown.what {
                What::Word(id) => one(id, shake(shown.what, frame)),
                What::Number { set, value } => {
                    let digits = value.to_string();
                    let start = 8.0 - digits.len() as f32 * 8.0;
                    for (k, digit) in digits.bytes().enumerate() {
                        let digit = u32::from(digit - b'0');
                        one(set + digit, start + k as f32 * 16.0);
                    }
                }
            }
        }
    }
}

/// A bar of 64 pixels; `share` of it is full. `kind`: HP, MP, SP or EP.
pub fn bar(painter: &mut Painter, (x, y): (i32, i32), kind: usize, share: f32) {
    let fill = [48, 66, 60, 78].get(kind).copied().unwrap_or(48);
    draw_bar(painter, (x, y), [fill, 96], share);
    let to = [x, y, x + 64, y + 8];
    painter.stretch(Sprite(Sheet::Part38, [0, 176, 64, 8]), to, 0xFFFF_FFFF);
}

/// How far somebody is with casting.
pub fn cast_bar(painter: &mut Painter, at: (i32, i32), share: f32) {
    draw_bar(painter, at, [72, 96], share);
}

/// Fills a shape with straight sides, line by line.
pub fn area(painter: &mut Painter, corners: &[Vec2], color: u32) {
    let ys = corners.iter().map(|c| c.y);
    let top = ys.clone().fold(f32::MAX, f32::min).max(0.0) as i32;
    let bottom = ys.fold(f32::MIN, f32::max).min(4096.0) as i32;
    for y in top..bottom {
        let line = y as f32 + 0.5;
        let sides = corners.iter().zip(corners.iter().cycle().skip(1));
        let crossed = sides.filter(|(a, b)| (a.y <= line) != (b.y <= line));
        let xs = crossed.map(|(a, b)| a.x + (line - a.y) * (b.x - a.x) / (b.y - a.y));
        let (left, right) = xs.fold((f32::MAX, f32::MIN), |(l, r), x| (l.min(x), r.max(x)));
        if left < right {
            painter
                .ui
                .fill([left as i32, y, right as i32, y + 1], color);
        }
    }
}

fn draw_bar(painter: &mut Painter, (x, y): (i32, i32), [u, v]: [i32; 2], share: f32) {
    let back = Sprite(Sheet::Part20, [0, 168, 64, 8]);
    painter.stretch(back, [x, y, x + 64, y + 8], 0x80FF_FFFF);
    let full = (64.0 * share.clamp(0.0, 1.0)) as i32;
    let fill = [x, y + 2, x + full, y + 6];
    painter.stretch(Sprite(Sheet::Frames, [u, v, 6, 4]), fill, 0xFFFF_FFFF);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_one_after_the_other() {
        let mut numbers = Numbers::default();
        let hit = |flags| Hit {
            target: 7,
            points: [125, 3, -4],
            flags,
        };
        numbers.hit(&hit(0x2107), false, 0.0);
        let what: Vec<_> = numbers.shown.iter().map(|s| (s.what, s.age)).collect();
        let number = |set, value| What::Number { set, value };
        assert_eq!(what[0], (What::Word(8311), 0.0));
        assert_eq!(what[1], (number(8300, 125), 0.0));
        assert_eq!(what[2], (number(8600, 3), -0.8));
        assert_eq!(what[3], (number(8700, 4), -1.6));
        numbers.update(1.0);
        assert_eq!(numbers.shown.len(), 2);
        numbers.update(2.0);
        assert!(numbers.shown.is_empty());

        numbers.hit(&hit(0x11), true, 0.0);
        numbers.hit(&hit(1), true, 0.0);
        numbers.hit(&hit(0x200), true, 0.0);
        let what: Vec<_> = numbers.shown.iter().map(|s| s.what).collect();
        let expected = [number(8400, 125), number(8500, 125), What::Word(8310)];
        assert_eq!(what, expected);
    }

    #[test]
    fn they_grow_rise_and_fade() {
        let number = What::Number { set: 0, value: 1 };
        assert_eq!(look(number, 0.0), Some((75.0, 2.0, 0.0)));
        assert_eq!(look(number, 5.0), Some((75.0, 1.0, 1.0)));
        assert_eq!(look(number, 17.5), Some((100.0, 1.0, 1.0)));
        assert_eq!(look(number, 30.0), None);
        assert_eq!(look(What::Word(AVOID), 6.0).map(|l| l.1), Some(1.5));
        assert_eq!(
            [1.0, 2.0, 5.0].map(|f| shake(What::Word(GUARD), f)),
            [2.0, 0.0, 3.0]
        );
    }

    #[test]
    fn every_picture_is_there() {
        let path = std::path::Path::new("../../data/effect/effect");
        let mut archive = eco_assets::archive::Archive::open(path).unwrap();
        for id in pictures() {
            let bytes = archive.read(format!("{id}.spr")).unwrap();
            let sprite = bytes.and_then(|b| eco_assets::spr::parse_sprite(&b));
            assert!(sprite.is_some_and(|s| s.pictures.len() == 1), "{id}");
        }
    }
}
