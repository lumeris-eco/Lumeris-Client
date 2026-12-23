//! Rows with an icon and a name to choose from, as in the windows for recipes, card slots and cards.
//!
//! From eco.exe: the list `0x684570` and its rows `0x6871b0`, an icon with a name `0x688d60` and `0x6893b0`.

use crate::synthesis::FRAME;
use crate::ui::{Art, At, Control, Font, Kind, Painter, Slot, text};

pub const STEP: i32 = 40;
/// Behind the row that is chosen, of the active window and of others.
const CHOSEN: [u32; 2] = [0xB065_9CE1, 0xE0CB_C9CA];

/// Of a name that is not there or of no use.
pub const MISSING: u32 = 0xFF50_5050;

pub struct Line {
    /// What a click on it gives.
    pub id: u32,
    /// Picture and tip.
    pub slot: Slot,
    pub name: String,
    pub color: u32,
    /// It does not go with what is chosen.
    pub dim: bool,
}

/// The picture of an item in its frame, without the item itself, so that it stays where it is.
pub fn icon(slot: &mut Slot, (x, y): (i32, i32), art: &mut Vec<Art>) {
    art.push(Art::Sprite(FRAME, (x, y)));
    let Some((picture, (w, h), tint)) = slot.picture.take() else {
        return;
    };
    let (x, y) = (x + 18 - w / 2, y + 18 - h / 2);
    let place = [x, y, x + w, y + h];
    let mut put = |picture, tint| art.push(Art::Picture(picture, place, [0, 0, w, h], tint));
    put(picture, tint);
    for mark in slot.marks.drain(..) {
        put(mark, u32::MAX);
    }
}

pub struct List {
    /// Corner and size.
    pub at: [i32; 4],
    pub rows: usize,
    pub first: usize,
    /// How far the icon is from the left edge.
    pub shift: i32,
    /// The bar, and its left edge.
    pub bar: (u16, i32),
    pub active: bool,
}

impl List {
    pub fn view(&self) -> usize {
        (self.at[3] / STEP) as usize
    }

    /// The rows in view, and the bar to the right of them.
    pub fn fill(
        &self,
        (art, controls): (&mut Vec<Art>, &mut Vec<Control>),
        painter: &Painter,
        chosen: impl Fn(usize) -> bool,
        mut line: impl FnMut(usize) -> Line,
    ) {
        let [x, y, w, h] = self.at;
        let first = self.first.min(self.rows.saturating_sub(self.view()));
        for (n, row) in (first..self.rows).take(self.view()).enumerate() {
            let y = y + STEP * n as i32;
            let mut line = line(row);
            if chosen(row) {
                let color = CHOSEN[usize::from(self.active)];
                art.push(Art::Fill([x, y - 1, x + w, y + STEP - 1], color));
            }
            let left = x + self.shift;
            icon(&mut line.slot, (left, y), art);
            if line.dim {
                art.push(Art::Fill([left, y, left + 36, y + 36], 0x8000_0000));
                line.color = MISSING;
            }
            let place = [left + 41, y, x + w - left - 41, STEP];
            let small = painter.font(Font::Small);
            let name = small.shorten(&line.name, place[2]);
            art.push(text(
                painter,
                place,
                Font::Small,
                name,
                line.color,
                At::Middle,
            ));
            controls.push(Control {
                id: 0,
                rect: [x, y, x + w, y + STEP],
                kind: Kind::Slot(Slot {
                    item: Some(line.id),
                    count: 0,
                    ..line.slot
                }),
            });
        }
        controls.push(Control {
            id: self.bar.0,
            rect: [self.bar.1, y, self.bar.1 + 16, y + h],
            kind: Kind::Scroll {
                rows: self.rows,
                view: self.view(),
                first,
            },
        });
    }
}
