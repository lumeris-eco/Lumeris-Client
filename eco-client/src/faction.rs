//! The power of the factions, and what they bring: "Faction Power".
//!
//! From eco.exe: the window `0x770440` and `0x770790`, its numbers `0x7730d0` and `0x770380`, what is drawn `0x772460`, tips `0x772e20`.

use crate::info::Texts;
use crate::journey::frame;
use crate::stock::cross;
use crate::text::BROWN;
use crate::ui::{Art, CLOSE, Command, Control, Desktop, Font, Kind, Painter, Sheet, Sprite};
use eco_protocol::war::{ASK_POWER, Power};

pub const WINDOW: u16 = 0x28B9;
const FOLDS: [u16; 2] = [0x28BA, 0x28BB];
const WIDTH: i32 = 392;
const HEIGHT: i32 = 252;
const IN_EFFECT: u32 = 0xFFFF_0033;
const BONUS: u32 = 0xFF00_99FF;
/// Where the sign of a faction is on [`Sheet::Sort`]; the first is none. Then those of the worlds on [`Sheet::Choices`].
const SIGNS: [i32; 5] = [157, 29, 61, 125, 93];
const WORLDS: [i32; 4] = [32, 0, 64, 96];
const NAMES: [&str; 4] = ["EAST", "WEST", "SOUTH", "NORTH"];

#[derive(Default)]
pub struct Factions {
    power: Power,
    /// Of 10000.
    shares: [i64; 4],
    /// What is unfolded: the faction and the world of the week.
    open: [bool; 2],
    fresh: bool,
}

/// `before`: the faction in the numbers before these, which gets what is left over.
fn shares(power: &[u32], before: u8) -> [i64; 4] {
    let get = |i: usize| i64::from(power.get(i).copied().unwrap_or(0));
    let sum: i64 = (0..4).map(get).sum();
    if sum == 0 {
        return [0; 4];
    }
    let mut shares: [i64; 4] = std::array::from_fn(|i| get(i) * 10_000 / sum);
    let left = 10_000 - shares.iter().sum::<i64>();
    if let Some(share) = usize::from(before)
        .checked_sub(1)
        .and_then(|i| shares.get_mut(i))
    {
        *share += left;
    }
    shares
}

/// Numbers of the lowest bits, at most four.
fn bits(mask: u32) -> impl Iterator<Item = u32> {
    // The original has them as signed numbers and stops below 1.
    let mask = if mask as i32 > 0 { mask } else { 0 };
    (0..31).filter(move |i| mask >> i & 1 != 0).take(4)
}

impl Factions {
    pub fn hear(&mut self, mut power: Power) {
        power.worlds = power.worlds.map(|w| w % 5);
        self.shares = shares(&power.power, self.power.faction);
        self.power = power;
        self.fresh = true;
    }

    /// The row of the menu (`0x770400`). It opens with the answer.
    pub fn toggle(&mut self, desktop: &mut Desktop) -> Option<Vec<u8>> {
        match desktop.take(WINDOW) {
            Some(_) => None,
            None => Some(ASK_POWER.to_vec()),
        }
    }

    pub fn command(&mut self, (_, control): Command, desktop: &mut Desktop) {
        if control == CLOSE {
            desktop.close(WINDOW);
        }
        if let Some(i) = FOLDS.iter().position(|&id| id == control) {
            self.open[i] = !self.open[i];
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let word = |key: &str| texts.get(&format!("GAME_MILITARYGAGEWND_{key}")).to_owned();
        if std::mem::take(&mut self.fresh) && desktop.window(WINDOW).is_none() {
            self.open = [false; 2];
            let window = frame(desktop, WINDOW, (WIDTH, HEIGHT), &word("TITLE"), None);
            desktop.open(window);
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let p = &self.power;
        let mut art = Vec::new();
        let mut controls = vec![cross(WIDTH)];
        let line = |at, text: String, color| Art::Text(Font::Small, at, text, color, false);
        let tip = |rect, text| {
            let kind = Kind::Tip(text);
            Control { id: 0, rect, kind }
        };
        let part = |sheet, rect, at| Art::Sprite(Sprite(sheet, rect), at);
        let lines = |art: &mut Vec<Art>, key: &str, mask: u32, (x, y): (i32, i32), color| {
            for (n, bit) in (0..).zip(bits(mask)) {
                art.push(line((x, y + 18 * n), word(&format!("{key}_{bit}")), color));
            }
        };

        // The gauge.
        art.push(part(Sheet::Sort, [0, 11, 20, 18], (8, 28)));
        art.push(part(Sheet::Part28, [126, 34, 5, 20], (36, 27)));
        let middle = Sprite(Sheet::Part28, [131, 34, 5, 20]);
        art.push(Art::Stretch(middle, [41, 27, 373, 47]));
        art.push(part(Sheet::Part28, [251, 54, 5, 20], (373, 27)));
        let sum: i64 = self.shares.iter().sum();
        let mut x = 38;
        let looks = [(248, 4, 0), (213, 36, 28), (201, 36, 56), (207, 36, 84)];
        for ((u, v, letter), share) in looks.into_iter().zip(self.shares) {
            // Four quarters while nobody has any.
            let share = if sum < 1 {
                0.25
            } else {
                share as f32 / sum as f32
            };
            let right = x + 34 + (share * (340 - 136) as f32) as i32;
            let color = Sprite(Sheet::Frames, [u, v, 6, 11]);
            art.push(Art::Stretch(color, [x, 29, right, 46]));
            art.push(part(Sheet::Sort, [letter, 0, 23, 11], (x + 4, 32)));
            x = right;
        }

        art.push(line((5, 58), word("BONUSTAG_0"), BROWN));
        art.push(line((5, 79), word("ARMYBONUSTAG"), BROWN));
        lines(&mut art, "ARMYBONUS", p.next[0], (83, 79), BROWN);
        art.push(line((5, 137), word("EXERCISESBONUSTAG"), BROWN));
        lines(&mut art, "EXERCISESBONUS", p.next[1], (83, 137), BROWN);
        art.push(line((5, 214), word("POINT_TAG"), BROWN));
        let points = word("POINT_TEXT").replacen("%d", &p.points.min(p.most).to_string(), 1);
        let points = points.replacen("%d", &p.most.to_string(), 1);
        let x = 381 - painter.small.width(&points);
        art.push(line((x, 214), points, BROWN));
        for (i, id) in FOLDS.into_iter().enumerate() {
            let at = [370, 227 + 11 * i as i32, 10, 10];
            let from = if self.open[i] { 88 } else { 48 };
            let button = Control::button(id, at, Sheet::Buttons, (from, 240));
            controls.push(button.across().looks([0, 1, 0, 2, 0]));
        }

        let rule = |y| Art::Stretch(Sprite(Sheet::Frames, [16, 84, 16, 16]), [1, y, 391, y + 16]);
        let head = |y, key: &str| Art::Text(Font::Usual, (10, y), word(key), BROWN, false);
        let sign = |y| [131, y, 260, y + 32];
        let mut a = 0;
        if self.open[0] {
            art.extend([rule(HEIGHT), head(262, "EXCELLENTTAG")]);
            let faction = usize::from(p.faction);
            if let Some(&v) = SIGNS.get(faction) {
                art.push(part(Sheet::Sort, [0, v, 129, 32], (131, 280)));
            }
            a = match p.now[1] {
                _ if faction == 0 => 64,
                0 => 138,
                _ => 213,
            };
            if faction > 0 {
                if let Some(name) = NAMES.get(faction - 1) {
                    let name = texts.get(&format!("GAME_SMSG_KNIGHTWAR_{name}_GRP"));
                    controls.push(tip(sign(280), name.to_owned()));
                }
                controls.push(tip([5, 312, 387, 312 + a - 64], word("HELP_BONUS")));
                art.push(line((5, 312), word("BONUSTAG_1"), IN_EFFECT));
                let blocks = [
                    ("ARMYBONUS", p.now[0], 333),
                    ("EXERCISESBONUS", p.now[1], 391),
                ];
                for (key, mask, y) in blocks.into_iter().filter(|b| b.1 as i32 > 0) {
                    art.push(line((5, y), word(&format!("{key}TAG")), BROWN));
                    lines(&mut art, key, mask, (83, y), BONUS);
                }
            }
        }
        let mut height = HEIGHT + a;
        if self.open[1] {
            let up = if p.worlds[0] < 1 { 48 } else { 0 };
            height += 231 - up;
            let bonuses = |art: &mut Vec<Art>, list: &[u16], y: i32, color| {
                let some = list.iter().enumerate().filter(|(_, n)| **n > 0);
                for (n, (i, &value)) in (0..).zip(some) {
                    let value = format!("{:.1}", f64::from(value) * 0.01);
                    let text = word(&format!("WORLDBONUS_{i}")).replacen("%.1f", &value, 1);
                    art.push(line((149, y + 18 * n), text, color));
                }
            };
            art.extend([rule(HEIGHT + a), head(262 + a, "WORLDTAG_1")]);
            art.push(head(420 - up + a, "WORLDTAG_0"));
            if p.worlds[0] >= 1 {
                art.push(line((5, 312 + a), word("BONUSTAG_1"), IN_EFFECT));
                art.push(line((5, 333 + a), word("WORLDBONUSTAG_0"), BROWN));
                bonuses(&mut art, &p.bonus[0], 333 + a, BONUS);
            }
            art.push(line((5, 373 - up + a), word("WORLDBONUSTAG_1"), BROWN));
            bonuses(&mut art, &p.bonus[1], 373 - up + a, BROWN);
            if p.worlds[1] == -1 {
                art.push(line((10, 438 + a), word("WORLDBONUS_NEXT_NONE"), BROWN));
            }
            for (world, y) in p.worlds.into_iter().zip([280 + a, 438 - up + a]) {
                if world == 0 {
                    art.push(part(Sheet::Sort, [0, SIGNS[0], 129, 32], (131, y)));
                }
                let index = usize::try_from(world - 1).ok();
                if let Some(&v) = index.and_then(|i| WORLDS.get(i)) {
                    art.push(part(Sheet::Choices, [127, v, 129, 32], (131, y)));
                    let name = format!("GAME_WORLDGAGEWND_WORLDNAME_{}", v / 32);
                    controls.push(tip(sign(y), texts.get(&name).to_owned()));
                }
            }
        }
        (window.size.1, window.art) = (height, art);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_is_shared() {
        assert_eq!(shares(&[1, 1, 1, 0], 0), [3333, 3333, 3333, 0]);
        // What is left over.
        assert_eq!(shares(&[1, 1, 1, 0], 2), [3333, 3334, 3333, 0]);
        assert_eq!(shares(&[0; 4], 1), [0; 4]);
        assert_eq!(shares(&[], 9), [0; 4]);
        assert_eq!(bits(0b110_1011).collect::<Vec<_>>(), [0, 1, 3, 5]);
        assert_eq!(bits(1 << 31).count(), 0);
    }
}
