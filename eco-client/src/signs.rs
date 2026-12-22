//! The row of icons for the states that the character is in: poisoned, blessed, slower and so on.
//!
//! From eco.exe: the window `0x650ea0` and `0x6523a0`, its order `0x652470`, pictures `0x6688f0` and `0xc9ab30`, the ones in two parts
//! `0x66b040`, names `0x4fc668`. The packets tell nothing of how long a state lasts, and neither does the client.

use crate::info::Texts;
use crate::ui::{Art, Control, Desktop, Kind, Sheet, Slot, Sprite, Window};

pub const WINDOW: u16 = 0x3A4;

/// Word, bit, number of the sheet, left and top.
#[rustfmt::skip]
const SIGNS: &[(usize, u32, u8, i32, i32)] = &[
    (0, 0, 20, 0, 0), (0, 1, 20, 24, 0), (0, 2, 20, 48, 0), (0, 3, 20, 72, 0), (0, 4, 20, 96, 0), (0, 5, 20, 120, 0),
    (0, 6, 20, 144, 0), (0, 7, 20, 168, 0), (0, 8, 20, 192, 0), (0, 11, 20, 0, 24), (0, 12, 20, 24, 24),
    (0, 13, 20, 48, 24), (0, 14, 20, 72, 24), (0, 15, 20, 96, 24), (0, 16, 20, 120, 24), (0, 17, 20, 144, 24),
    (0, 18, 20, 168, 24), (0, 19, 20, 192, 24), (0, 20, 10, 192, 229), (0, 23, 30, 24, 118), (1, 4, 20, 0, 48),
    (1, 6, 20, 144, 48), (1, 8, 20, 168, 72), (1, 9, 20, 96, 72), (1, 13, 20, 48, 48), (1, 14, 20, 24, 48),
    (1, 16, 20, 192, 72), (1, 17, 20, 96, 48), (1, 20, 20, 72, 120), (1, 21, 20, 0, 120), (1, 22, 20, 24, 120),
    (1, 23, 20, 48, 120), (1, 24, 20, 96, 120), (1, 29, 20, 120, 48), (3, 0, 20, 96, 152), (3, 1, 20, 120, 152),
    (3, 2, 20, 144, 152), (3, 3, 20, 0, 160), (3, 4, 20, 0, 152), (3, 5, 20, 0, 152), (3, 6, 20, 192, 152),
    (3, 7, 20, 192, 152), (3, 8, 20, 48, 152), (3, 9, 20, 48, 152), (3, 10, 20, 216, 152), (3, 11, 20, 216, 152),
    (3, 12, 20, 24, 152), (3, 13, 20, 24, 152), (3, 14, 20, 24, 152), (3, 15, 20, 168, 152), (3, 16, 20, 168, 152),
    (3, 17, 20, 24, 160), (3, 20, 20, 48, 160), (3, 21, 20, 96, 160), (3, 22, 20, 72, 160), (3, 23, 20, 72, 152),
    (3, 24, 20, 72, 152), (3, 25, 20, 0, 144), (3, 26, 20, 24, 144), (3, 27, 20, 48, 144), (3, 28, 20, 72, 144),
    (3, 29, 20, 96, 144), (3, 30, 20, 120, 144), (5, 0, 20, 168, 48), (5, 1, 20, 192, 48), (5, 4, 20, 120, 72),
    (5, 5, 20, 144, 72), (5, 6, 20, 216, 0), (5, 7, 20, 216, 48), (5, 8, 20, 180, 188), (5, 9, 20, 204, 188),
    (5, 10, 20, 216, 24), (5, 11, 20, 216, 72), (5, 12, 20, 228, 188), (5, 13, 20, 180, 212), (5, 14, 20, 216, 96),
    (5, 15, 20, 216, 120), (5, 23, 20, 204, 212), (5, 24, 20, 228, 212), (5, 25, 21, 0, 0), (5, 26, 21, 24, 0),
    (5, 28, 21, 120, 0), (5, 29, 21, 96, 0), (5, 30, 21, 72, 0), (5, 31, 21, 48, 0), (6, 0, 21, 144, 0),
    (6, 1, 21, 168, 0), (6, 2, 21, 168, 0), (6, 4, 21, 192, 0), (6, 5, 21, 216, 0), (6, 8, 21, 0, 24),
    (6, 9, 21, 24, 24), (6, 10, 21, 48, 24), (6, 11, 21, 72, 24), (6, 12, 21, 96, 24), (6, 14, 20, 24, 120),
    (6, 15, 20, 0, 120), (6, 16, 20, 48, 120), (6, 17, 20, 216, 120), (6, 18, 21, 120, 24), (6, 19, 21, 144, 24),
    (6, 20, 21, 168, 24), (6, 21, 21, 192, 24), (6, 22, 21, 216, 24), (6, 23, 21, 0, 48), (6, 24, 21, 24, 48),
    (6, 25, 21, 48, 48), (6, 26, 21, 72, 48), (6, 27, 21, 96, 48), (6, 28, 21, 120, 48), (6, 29, 21, 144, 48),
    (6, 30, 21, 168, 48), (6, 31, 21, 192, 48), (7, 0, 21, 216, 48), (7, 1, 21, 0, 72), (7, 2, 21, 24, 72),
    (7, 6, 21, 48, 72), (7, 7, 21, 0, 96), (7, 8, 21, 24, 96), (7, 9, 21, 48, 96), (7, 10, 21, 0, 120),
    (7, 11, 21, 24, 120), (7, 12, 21, 48, 120), (7, 13, 6, 232, 0), (7, 14, 6, 232, 24), (7, 15, 6, 232, 48),
    (7, 16, 6, 232, 72), (7, 17, 6, 232, 96), (7, 18, 29, 156, 110), (7, 19, 29, 132, 86), (7, 20, 29, 132, 110),
    (7, 21, 29, 108, 110), (7, 22, 29, 180, 86), (7, 23, 29, 156, 86), (7, 24, 29, 108, 86), (7, 25, 6, 232, 0),
    (7, 26, 29, 180, 110), (7, 27, 29, 60, 86), (7, 28, 29, 84, 110), (7, 29, 29, 228, 86), (7, 30, 29, 204, 86),
    (7, 31, 29, 204, 110), (8, 0, 29, 84, 86), (8, 1, 6, 232, 0), (8, 2, 29, 60, 110), (8, 5, 29, 228, 110),
    (8, 6, 29, 232, 134), (8, 7, 4, 232, 216), (8, 9, 29, 232, 158), (8, 10, 29, 232, 206), (8, 11, 22, 192, 176),
    (8, 12, 29, 232, 182), (8, 13, 29, 232, 230), (8, 14, 22, 192, 152), (8, 16, 6, 232, 120), (8, 18, 29, 208, 230),
    (8, 19, 6, 232, 0), (8, 22, 21, 0, 24), (8, 23, 30, 0, 118), (8, 24, 6, 232, 144), (8, 25, 21, 48, 220),
    (8, 26, 48, 224, 0), (8, 27, 30, 0, 118), (8, 28, 20, 216, 96), (8, 29, 6, 232, 192), (8, 30, 6, 232, 168),
    (8, 31, 30, 0, 118), (9, 0, 30, 72, 118), (9, 1, 20, 204, 212), (9, 2, 30, 96, 118), (9, 3, 30, 113, 142),
    (9, 4, 34, 96, 102), (9, 5, 34, 120, 102), (9, 7, 34, 120, 78), (9, 8, 34, 170, 126), (9, 9, 34, 96, 78),
    (9, 10, 35, 168, 221), (9, 11, 33, 140, 189), (9, 12, 38, 169, 131), (9, 13, 38, 145, 131), (9, 14, 35, 192, 232),
    (9, 15, 35, 216, 232), (9, 16, 40, 232, 208), (9, 17, 28, 72, 172), (9, 22, 40, 232, 232), (9, 24, 37, 223, 0),
    (9, 28, 51, 0, 228), (9, 29, 51, 24, 228), (9, 30, 51, 164, 105), (9, 31, 51, 153, 129), (10, 0, 51, 177, 129),
    (10, 1, 52, 232, 0), (10, 2, 21, 120, 24), (10, 3, 4, 207, 191), (10, 4, 4, 207, 216), (10, 9, 51, 177, 153),
    (10, 10, 51, 153, 153), (10, 11, 51, 201, 153), (10, 12, 51, 72, 228), (10, 13, 51, 48, 228),
    (10, 14, 51, 225, 129), (10, 15, 51, 96, 228), (10, 16, 51, 201, 129), (10, 17, 51, 225, 153),
];

/// The elements in the order of their bits, on [`Sheet::Part20`].
const ELEMENTS: [(i32, i32); 7] = [
    (144, 96),
    (0, 96),
    (24, 96),
    (48, 96),
    (72, 96),
    (120, 96),
    (96, 96),
];

fn sheet(number: u8) -> Sheet {
    match number {
        4 => Sheet::Leave,
        6 => Sheet::Part06,
        10 => Sheet::Frames,
        21 => Sheet::TalkButtons,
        22 => Sheet::Part22,
        28 => Sheet::Part28,
        29 => Sheet::Part29,
        30 => Sheet::Part30,
        33 => Sheet::Sort,
        34 => Sheet::Tabs2,
        35 => Sheet::Choices,
        37 => Sheet::Part37,
        38 => Sheet::Part38,
        40 => Sheet::Part40,
        48 => Sheet::Part48,
        51 => Sheet::Part51,
        52 => Sheet::Part52,
        _ => Sheet::Part20,
    }
}

/// Number of the text `GAME_STATE_n`.
fn name(word: usize, bit: u32) -> u32 {
    let from = |first: u32, text: u32| text + bit - first;
    match (word, bit) {
        (0, 22) => 20,
        (5, 6) => 278,
        (0..=4, _) | (5, ..=20) => 32 * word as u32 + bit,
        (5, 23..) => from(23, 181),
        (6, 0..=2) => from(0, 190),
        (6, 4) => 193,
        (6, 5) => 279,
        (6, 8..=12) => from(8, 194),
        (6, 14..) => from(14, 199),
        (7, _) => from(0, 217),
        (8, 0..=28) => from(0, 249),
        (8, _) => from(29, 280),
        (9, 0..=5) => from(0, 283),
        (9, 7..) => from(7, 289),
        (10, 0..=17) => from(0, 314),
        // These have no text.
        _ => 62,
    }
}

/// What to draw for a state, one over the other, from the corner of its place. Nothing if it has no picture.
fn pictures(word: usize, bit: u32) -> Vec<Art> {
    let small = |u, v| Sprite(Sheet::Part20, [u, v, 24, 24]);
    match (word, bit) {
        // Of weapons, and of what protects from them.
        (2, 0..=6 | 14..=20) => {
            let (u, v) = ELEMENTS[bit as usize % 14];
            let ground = if bit < 7 { 48 } else { 72 };
            vec![
                Art::Sprite(small(ground, 72), (0, 0)),
                Art::Sprite(small(u, v), (0, 0)),
            ]
        }
        // More of something is in the lower half with an arrow over it, less of the same in the upper one.
        (3 | 4, _) => {
            let of = SIGNS.iter().find(|s| (s.0, s.1) == (3, bit));
            let (y, arrow) = if word == 3 { (14, 0) } else { (2, 24) };
            of.map_or(Vec::new(), |&(_, _, _, u, v)| {
                let word = Sprite(Sheet::Part20, [u, v, 24, 8]);
                vec![
                    Art::Sprite(word, (0, y)),
                    Art::Sprite(small(arrow, 72), (0, 0)),
                ]
            })
        }
        _ => {
            let of = SIGNS.iter().find(|s| (s.0, s.1) == (word, bit));
            let of = of.map(|&(_, _, n, u, v)| Sprite(sheet(n), [u, v, 24, 24]));
            of.map(|s| Art::Sprite(s, (0, 0))).into_iter().collect()
        }
    }
}

/// Word and bit of the states that have an icon.
pub fn seen(words: &[u32]) -> impl Iterator<Item = (usize, u32)> {
    let bits = |(word, &bits): (usize, &u32)| {
        let set = (0..32).filter(move |bit| bits >> bit & 1 != 0);
        set.map(move |bit| (word, bit))
    };
    let states = words.iter().enumerate().flat_map(bits);
    states.filter(|&(word, bit)| !pictures(word, bit).is_empty())
}

/// The icon of a state with its name.
pub fn icon(
    (word, bit): (usize, u32),
    id: u16,
    (x, y): (i32, i32),
    texts: &Texts,
) -> (Vec<Art>, Control) {
    let art = pictures(word, bit).into_iter().map(|art| match art {
        Art::Sprite(sprite, (dx, dy)) => Art::Sprite(sprite, (x + dx, y + dy)),
        other => other,
    });
    let tip = texts.get(&format!("GAME_STATE_{}", name(word, bit)));
    let control = Control {
        id,
        rect: [x, y, x + 24, y + 24],
        kind: Kind::Slot(Slot {
            tip: tip.to_owned(),
            ..Default::default()
        }),
    };
    (art.collect(), control)
}

/// Shows the window as long as there is something in it.
/// TODO: always in the order of the words, add the settings for these icons with their window.
pub fn prepare(words: &[u32; 12], desktop: &mut Desktop, texts: &Texts) {
    let mut art = vec![Art::Stretch(
        Sprite(Sheet::Frames, [32, 84, 16, 16]),
        [0, 0, 16, 34],
    )];
    let mut controls = Vec::new();
    for state in seen(&words[..11]) {
        let n = controls.len();
        let (pictures, control) = icon(state, n as u16, (18 + 24 * n as i32, 5), texts);
        art.extend(pictures);
        controls.push(control);
    }
    if controls.is_empty() {
        desktop.close(WINDOW);
        return;
    }
    if desktop.window(WINDOW).is_none() {
        desktop.put_behind(Window {
            id: WINDOW,
            // Under the shortcut bar. The client has it at (200, 8), over other windows, but there it can be dragged away.
            at: (260, 59),
            bare: true,
            ..Default::default()
        });
    }
    if let Some(window) = desktop.window(WINDOW) {
        window.size = (22 + 24 * controls.len() as i32, 34);
        (window.art, window.controls) = (art, controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_have_icons_and_names() {
        let texts = Texts::open(std::path::Path::new("../../data")).unwrap();
        let mut desktop = Desktop::default();
        let mut words = [0; 12];
        prepare(&words, &mut desktop, &texts);
        assert!(desktop.window(WINDOW).is_none());
        (words[0], words[2], words[4], words[11]) = (1 | 8 | 1 << 9, 1 << 15, 1, 1);
        prepare(&words, &mut desktop, &texts);
        let window = desktop.window(WINDOW).unwrap();
        let tips = window.controls.iter().map(|c| match &c.kind {
            Kind::Slot(slot) => slot.tip.as_str(),
            _ => "",
        });
        let tips: Vec<_> = tips.collect();
        // The dead have no icon for that.
        assert_eq!((tips.len(), tips[0], tips[1]), (4, "Poison", "Sleep"));
        assert_eq!((window.size, window.art.len()), ((118, 34), 7));
        assert_eq!((name(5, 23), name(9, 31), name(10, 17)), (181, 313, 331));
    }
}
