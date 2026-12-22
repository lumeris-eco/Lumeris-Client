//! The box at the bottom that a script can talk in instead of the usual window.
//!
//! From eco.exe: `0x55fa90`, its text `0x55f7b0`, buttons `0x560d00`, clicks `0x560250` and `0x5609f0`.

use crate::event::{BACK, ON, Row, TALK};
use crate::text::{BROWN, Text};
use crate::ui::{Art, Control, Font, Sheet, Sprite, Window};

const SIZE: (i32, i32) = (900, 276);
/// Where the small picture stands: its left, and its lower end above that of the box.
pub const FACE: (i32, i32) = (34, 62);

/// `letters`: how many of the page show. `ends`: whether there is a page before it, and whether it is the last.
pub fn window(page: &[Row], letters: usize, name: &str, ends: (bool, bool), font: &Text) -> Window {
    let (w, h) = SIZE;
    let label =
        |at, text: String, color| Art::Text(Font::Usual, at, text, color, color == 0xFFFF_FFFF);
    let back = Sprite(Sheet::Box, [0, 0, w, h]);
    let mut art = vec![
        Art::Sprite(back, (0, 0)),
        label((90, 46), name.into(), BROWN),
    ];
    let mut left = letters;
    for (row, y) in page.iter().zip((98..).step_by(19)) {
        let mut x = 150;
        for (color, run) in row {
            let shown: String = run.chars().take(left).collect();
            left -= shown.chars().count();
            let width = font.width(&shown);
            art.push(label((x, y), shown, *color));
            x += width;
        }
    }
    let (back, last) = ends;
    let button = |id, x, sheet, from| Control::button(id, [w - x, h - 39, 73, 21], sheet, from);
    let mut controls = Vec::new();
    if back {
        let button = button(BACK, 203, Sheet::Back, (361, 243));
        controls.push(button.looks([0, 10, 1, 11, 12]));
    }
    controls.push(match last {
        true => button(ON, 128, Sheet::Samples, (73, 204)).looks([0, 1, 10, 11, 11]),
        false => button(ON, 128, Sheet::Samples, (0, 168)).looks([0, 1, 2, 3, 3]),
    });
    if !last {
        let more = Sprite(Sheet::Part28, [112, 34, 14, 29]);
        art.push(Art::Sprite(more, (w - 120, h - 50)));
    }
    let mut window = Window {
        id: TALK,
        size: SIZE,
        bare: true,
        whole: true,
        above: true,
        locked: true,
        art,
        controls,
        ..Default::default()
    };
    window.focus_on(ON);
    window
}

pub fn place(window: Window, (width, height): (i32, i32)) -> Window {
    let at = ((width - SIZE.0) / 2, height - 286);
    Window { at, ..window }
}
