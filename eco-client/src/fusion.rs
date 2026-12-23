//! An item that comes of several others: the question whether to change or to fuse, and the window that gathers them.
//!
//! From eco.exe: the question `0x74caf0`, `0x74d2f0` and `0x74d540`, the window `0x74c9b0`, `0x74ce40` and `0x74d5d0`, items that go in
//! `0x74cba0` and `0x74d8c0`, and out `0x74d9b0`, when it is full `0x74e130`, its button `0x74d470`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::item_change::Changes;
use crate::stock::{Deed, Shelf, as_new};
use crate::ui::{
    Art, At, CANCEL, Command, Control, Desktop, Font, Kind, List, OK, Painter, Sheet, Slot, Sprite,
    Window, text,
};
use eco_protocol::item::{self, BROKEN, EXCHANGEABLE, Item, TRANSFORMED, WORN};

/// The client gives this one the number of the list of the changes.
const CHOICE: u16 = 0x200A;
const WINDOW: u16 = 0x2012;
pub const WINDOWS: [u16; 2] = [CHOICE, WINDOW];
const ROWS: u16 = 0x2009;
/// And one more for each item.
const PLACE: u16 = 0x2020;
/// How many items a change can take.
const MOST: usize = 5;
const GREY: u32 = 0xFFC0_C0C0;

/// Change or fuse.
pub fn ask(desktop: &mut Desktop, texts: &Texts) {
    let word = |n| texts.get(&format!("GAME_TRANSLIST_SELECT_{n}")).to_owned();
    let list = List {
        plain: true,
        ..List::new((0..3).map(word).collect(), usize::MAX)
    };
    let (w, h) = desktop.size;
    let ok = Control::button(OK, [280, 76, 56, 16], Sheet::Buttons, (0, 0));
    desktop.open(Window {
        id: CHOICE,
        at: ((w - 340) / 2, (h - 100) / 2),
        size: (340, 100),
        plain: true,
        title: Some(texts.get("GAME_ITEMTRANS_SELSECT").to_owned()),
        controls: vec![
            Control {
                id: ROWS,
                rect: [4, 20, 336, 68],
                kind: Kind::List(list),
            },
            ok.when(false),
        ],
        ..Default::default()
    });
}

/// The row that was chosen, once the button is pressed.
pub fn chosen((window, control): Command, desktop: &mut Desktop) -> Option<usize> {
    let row = match &desktop.window(CHOICE)?.control(ROWS)?.kind {
        Kind::List(list) => list.selected,
        _ => return None,
    };
    if (window, control) != (CHOICE, OK) || row > 2 {
        return None;
    }
    desktop.close(CHOICE);
    Some(row)
}

/// What is asked for, and the item of the bag that is there.
struct Part {
    kind: u32,
    item: Option<u32>,
}

#[derive(Default)]
pub struct Fusion {
    change: u32,
    product: u32,
    /// The item that it began with, which is sent first.
    first: u32,
    parts: Vec<Part>,
}

impl Fusion {
    pub fn open(
        (change, product): (u32, u32),
        first: &Item,
        changes: &Changes,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> Self {
        let sources = changes.sources(change).iter().take(MOST);
        let mut parts: Vec<_> = sources.map(|&kind| Part { kind, item: None }).collect();
        if let Some(part) = parts.iter_mut().find(|p| p.kind == first.kind) {
            part.item = Some(first.id);
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: WINDOW,
            at: ((w - 285) / 2, (h - 127) / 2),
            size: (285, 127),
            plain: true,
            title: Some(texts.get("GAME_ITEMTRANS_TITTLE").to_owned()),
            ..Default::default()
        });
        Self {
            change,
            product,
            first: first.id,
            parts,
        }
    }

    /// All items, if none is missing.
    fn full(&self) -> Option<Vec<u32>> {
        let all: Option<Vec<_>> = self.parts.iter().map(|p| p.item).collect();
        let mut all = all.filter(|all| !all.is_empty())?;
        // The others stay in order.
        all.sort_by_key(|id| *id != self.first);
        Some(all)
    }

    fn put(&mut self, item: &Item, texts: &Texts) -> Option<Deed> {
        if item.flags & (TRANSFORMED | EXCHANGEABLE) != 0 {
            let line = texts.get("GAME_ITEMTRANS_ERROR_MATERIAL");
            return Some(Deed::Line(line.to_owned()));
        }
        let mut parts = self.parts.iter_mut();
        let part = parts.find(|p| p.item.is_none() && p.kind == item.kind);
        if let Some(part) = part {
            part.item = Some(item.id);
        }
        None
    }

    /// To be called before the bag: while this window is open, two clicks on an item there bring it here.
    pub fn mouse(&mut self, desktop: &mut Desktop, bag: &Bag, texts: &Texts) -> Option<Deed> {
        desktop.window(WINDOW)?;
        // What is gone from the bag is gone from here.
        for part in &mut self.parts {
            part.item = part.item.filter(|id| bag.get(*id).is_some());
        }
        let twice = desktop.twice.take_if(|(id, _)| *id == WINDOW);
        if let Some((_, item)) = twice {
            let mut parts = self.parts.iter_mut();
            if let Some(part) = parts.find(|p| p.item == Some(item)) {
                part.item = None;
            }
            return None;
        }
        // An item that lies in the window goes nowhere else.
        desktop.dropped.take_if(|d| d.from == WINDOW);
        let twice = desktop.twice.take_if(|(id, _)| *id == crate::stock::ITEMS);
        let into = |d: &mut crate::ui::Drop| {
            d.from == crate::stock::ITEMS && d.to.is_some_and(|(id, _)| id == WINDOW)
        };
        let dropped = desktop.dropped.take_if(into).map(|d| d.item);
        let item = twice.map(|t| t.1).or(dropped)?;
        self.put(bag.get(item).filter(|i| i.place < WORN)?, texts)
    }

    /// The packet, if the button was the one that begins.
    pub fn command(&self, (window, control): Command, desktop: &mut Desktop) -> Option<Vec<u8>> {
        if window != WINDOW || !matches!(control, OK | CANCEL) {
            return None;
        }
        let items = self.full().filter(|_| control == OK);
        // The client waits for an answer that Lumeris does not send, and would stay open.
        desktop.close(WINDOW);
        Some(item::change(self.change, &items?))
    }

    pub fn prepare(&self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        if let Some(window) = desktop.window(CHOICE) {
            let chosen = window.control(ROWS).is_some_and(|c| match &c.kind {
                Kind::List(list) => list.selected < list.rows.len(),
                _ => false,
            });
            window.enable(OK, chosen);
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let word = shelf.texts.get("GAME_ITEMTRANS_FAONT_MATERIAL");
        let place = [5, 20, 96, 12];
        // Which of the frames these are is a guess.
        window.art = vec![
            Art::Light([7, 36, 213, 78]),
            Art::Light([225, 36, 267, 78]),
            text(painter, place, Font::Small, word, GREY, At::Left),
        ];
        let full = self.full().is_some();
        let mut icon = |id, x, kind: Option<u32>, item: Option<u32>, there: bool| {
            let mut slot = Slot::default();
            if let Some(kind) = kind {
                let mut shown = as_new(kind, shelf.tables);
                // One that is missing is as pale as a broken one.
                shown.flags |= if there { 0 } else { BROKEN };
                slot = shelf.slot(&shown, true);
            }
            slot.item = item;
            slot.frame = Some(Sprite(Sheet::Frames, [104, 0, 36, 36]));
            Control {
                id,
                rect: [x, 39, x + 36, 75],
                kind: Kind::Slot(slot),
            }
        };
        let mut controls = Vec::new();
        for (n, x) in (0..MOST).zip((10..).step_by(41)) {
            let part = self.parts.get(n);
            let item = part.and_then(|p| p.item);
            let id = PLACE + n as u16;
            controls.push(icon(id, x, part.map(|p| p.kind), item, item.is_some()));
        }
        controls.push(icon(0, 228, Some(self.product), None, full));
        let button = |id, x, u| Control::button(id, [x, 99, 56, 16], Sheet::Buttons, (u, 0));
        controls.push(button(OK, 68, 0).when(full));
        controls.push(button(CANCEL, 155, 56));
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::stock::ITEMS;
    use crate::ui::Drop;
    use eco_protocol::item::BODY;
    use std::path::Path;

    #[test]
    fn items_come_together() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let changes = &tables.more.changes;
        let (first, second) = (10_126_100, 10_126_200);
        assert_eq!(changes.sources(55), [first, second]);
        let mut bag = Bag::default();
        for (id, kind) in [(7, second), (8, first), (9, second)] {
            let place = BODY;
            let item = as_new(kind, &tables);
            bag.items.push(Item { id, place, ..item });
        }
        bag.items[2].flags |= TRANSFORMED;
        let mut desktop = Desktop::default();
        let (from, to) = (&bag.items[0], (55, 10_126_300));
        let mut fusion = Fusion::open(to, from, changes, &mut desktop, &texts);
        assert_eq!(fusion.full(), None);
        // One that is changed already is refused, one that is not asked for only ignored.
        desktop.twice = Some((ITEMS, 9));
        assert!(fusion.mouse(&mut desktop, &bag, &texts).is_some());
        desktop.dropped = Some(Drop {
            item: 8,
            from: ITEMS,
            to: Some((WINDOW, None)),
        });
        assert!(fusion.mouse(&mut desktop, &bag, &texts).is_none());
        assert!(desktop.dropped.is_none());
        // The one that it began with is first, though the table has it second.
        assert_eq!(fusion.full(), Some(vec![7, 8]));
        desktop.twice = Some((WINDOW, 7));
        fusion.mouse(&mut desktop, &bag, &texts);
        assert_eq!(fusion.full(), None);
        desktop.twice = Some((ITEMS, 7));
        fusion.mouse(&mut desktop, &bag, &texts);
        let packet = fusion.command((WINDOW, OK), &mut desktop);
        assert_eq!(packet, Some(item::change(55, &[7, 8])));
        assert!(desktop.window(WINDOW).is_none());
    }
}
