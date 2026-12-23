//! The window of somebody who takes items for others, for example to dye them.
//!
//! From eco.exe: opening `0x73c490`, places `0x73c670`, which items `0x73d4d0` and `0x73d310`, the lists `0x73d600`, what is
//! chosen `0x73d200` and `0x73dd20`, the texts `0x73de70`, sending `0x73d1c0`, the answer `0x73dab0`.

use crate::look::EVENT;
use crate::rows::icon;
use crate::stock::{Deed, Shelf, as_new, cross, name};
use crate::synthesis::FRAME;
use crate::text::BROWN;
use crate::ui::{
    Art, At, CANCEL, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite, Window, text,
};
use eco_protocol::craft::{EXCHANGE_CLOSED, exchange};
use eco_protocol::item::{BROKEN, EXCHANGEABLE, IDENTIFIED, Item, TRANSFORMED, WORN};

pub const WINDOW: u16 = 0x28EB;
/// Own items, and what the chosen one can become.
const ROWS: [u16; 2] = [0x28EC, 0x28F1];
const BARS: [u16; 2] = [0x61, 0x62];
const VIEW: usize = 5;
/// Behind the item that is chosen.
const CHOSEN: Sprite = Sprite(Sheet::Frames, [176, 0, 36, 36]);

#[derive(Default)]
pub struct Exchange {
    choice: u32,
    item: Option<u32>,
    to: Option<u32>,
}

fn taken<'a>(choice: u32, shelf: &'a Shelf) -> impl Iterator<Item = &'a Item> {
    shelf.bag.items.iter().filter(move |item| {
        let row = shelf.tables.items.get(&item.kind);
        item.place < WORN
            && item.flags & IDENTIFIED != 0
            && !shelf.bag.locks(item, BROKEN | EXCHANGEABLE | TRANSFORMED)
            && row.is_some_and(|r| r.column(EVENT) == 0)
            && !shelf.tables.making.exchanged(choice, item.kind).is_empty()
    })
}

impl Exchange {
    /// Opens the window, or reads the bags again if it is there. Nothing if the tables do not know the choice: then the
    /// server has to hear that it is over.
    pub fn open(&mut self, choice: u32, desktop: &mut Desktop, shelf: &Shelf) -> Option<Deed> {
        *self = Self {
            choice,
            ..Default::default()
        };
        let Some(words) = shelf.tables.making.exchange(choice).map(|e| e.words) else {
            return Some(Deed::Send(EXCHANGE_CLOSED.to_vec()));
        };
        if desktop.window(WINDOW).is_some() {
            desktop.show(WINDOW);
            return None;
        }
        let (w, h) = desktop.size;
        let title = shelf.texts.get(&format!("GAME_ITEMEXCHANGE_TITLE_{words}"));
        desktop.open(Window {
            id: WINDOW,
            at: ((w - 556) / 2, (h - 255) / 2),
            size: (556, 255),
            title: Some(title.to_owned()),
            ..Default::default()
        });
        None
    }

    pub fn done(&mut self) {
        (self.item, self.to) = (None, None);
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let open = desktop.take(WINDOW);
        open.map(|_| Deed::Send(EXCHANGE_CLOSED.to_vec()))
    }

    /// What is under a place of one of the lists: which list, and the number of the item or its kind.
    pub fn at(&self, control: u16, desktop: &mut Desktop, shelf: &Shelf) -> Option<(usize, u32)> {
        let list = usize::from(control >= ROWS[1]);
        let first = desktop.window(WINDOW)?.scrolled(BARS[list]);
        let n = first + usize::from(control.checked_sub(ROWS[list])?);
        let id = match list {
            0 => taken(self.choice, shelf).nth(n)?.id,
            _ => *self.targets(shelf).get(n)?,
        };
        Some((list, id))
    }

    fn targets(&self, shelf: &Shelf) -> Vec<u32> {
        let item = self.item.and_then(|id| shelf.bag.get(id));
        item.map_or_else(Vec::new, |i| {
            shelf.tables.making.exchanged(self.choice, i.kind)
        })
    }

    pub fn command(&mut self, control: u16, desktop: &mut Desktop, shelf: &Shelf) -> Option<Deed> {
        match control {
            OK => {
                // The window stays: the answer makes room for the next item.
                let (item, to) = self.item.zip(self.to)?;
                Some(Deed::Send(exchange(self.choice, item, to)))
            }
            0x28EC..0x28F6 => {
                match self.at(control, desktop, shelf)? {
                    (0, id) => (self.item, self.to) = (Some(id), None),
                    (_, kind) => self.to = Some(kind),
                }
                None
            }
            _ => self.close(desktop),
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let words = shelf.tables.making.exchange(self.choice);
        let words = words.map_or(0, |e| e.words);
        // It may be gone.
        let item = self.item.and_then(|id| shelf.bag.get(id)).cloned();
        if item.is_none() {
            self.done();
        }
        let own: Vec<Item> = taken(self.choice, shelf).cloned().collect();
        let to = self.targets(shelf);
        let to: Vec<Item> = to.into_iter().map(|k| as_new(k, shelf.tables)).collect();
        let line = Sprite(Sheet::Frames, [32, 84, 16, 16]);
        let mut art = Vec::from([115, 225].map(|x| Art::Stretch(line, [x, 16, x + 16, 254])));
        let ready = self.item.is_some() && self.to.is_some();
        let button = |id, x, u| Control::button(id, [x, 216, 56, 16], Sheet::Buttons, (u, 0));
        let mut controls = vec![
            button(OK, 286, 0).when(ready),
            button(CANCEL, 421, 56),
            cross(556),
        ];
        let say = |what: &str| {
            let text = shelf
                .texts
                .get(&format!("GAME_ITEMEXCHANGE_{what}_{words}"));
            text.to_owned()
        };
        let put = |at, font, line: String| text(painter, at, font, line, BROWN, At::Left);
        for (n, (items, head)) in [(own, "BEFORE"), (to, "AFTER")].into_iter().enumerate() {
            let right = 115 * n as i32;
            art.push(put(
                [5 + 112 * n as i32, 25, 108, 12],
                Font::Small,
                say(head),
            ));
            let first = window
                .scrolled(BARS[n])
                .min(items.len().saturating_sub(VIEW));
            for r in 0..VIEW {
                let (x, y) = (24 + right, 41 + 40 * r as i32);
                let item = items.get(first + r);
                let mut slot = item.map_or_else(Slot::default, |i| shelf.slot(i, true));
                let chosen = item.is_some_and(|i| match n {
                    0 => Some(i.id) == self.item,
                    _ => Some(i.kind) == self.to,
                });
                slot.frame = Some(if chosen { CHOSEN } else { FRAME });
                (slot.button, slot.item) = (item.is_some(), None);
                controls.push(Control {
                    id: ROWS[n] + r as u16,
                    rect: [x, y, x + 36, y + 36],
                    kind: Kind::Slot(slot),
                });
            }
            controls.push(Control {
                id: BARS[n],
                rect: [70 + right, 41, 86 + right, 237],
                kind: Kind::Scroll {
                    rows: items.len(),
                    view: VIEW,
                    first,
                },
            });
        }
        let after = self.to.map(|kind| as_new(kind, shelf.tables));
        for (item, y, words) in [(item, 0, "KIND"), (after, 80, "CONFIRM")] {
            let mut slot = item
                .as_ref()
                .map_or_else(Slot::default, |i| shelf.slot(i, false));
            icon(&mut slot, (236, 41 + y), &mut art);
            if let Some(item) = item {
                let name = name(&item, shelf.tables, shelf.texts);
                art.push(put([286, 51 + y, 252, 14], Font::Usual, name));
            }
            let y = if y == 0 { 90 } else { 172 };
            art.push(put([276, y, 252, 12], Font::Small, say(words)));
        }
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bag::Bag;
    use crate::info::Texts;
    use crate::look::Tables;
    use std::path::Path;

    #[test]
    fn an_item_goes_for_another_and_back() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let loader = crate::actor::Loader::start(data.to_owned());
        let making = &tables.making;
        // What can be dyed can be dyed back.
        let mut kinds = tables
            .items
            .keys()
            .filter(|k| making.exchanged(1, **k).len() > 1);
        let kind = *kinds.find(|k| tables.items[k].column(EVENT) == 0).unwrap();
        let to = making.exchanged(1, kind);
        assert!(!to.contains(&kind));
        assert!(making.exchanged(1, to[0]).contains(&kind));
        assert!(making.exchanged(1, 10_000_102).is_empty());

        let mut bag = Bag::default();
        for (id, flags) in [(4, IDENTIFIED | BROKEN), (5, 0), (6, IDENTIFIED)] {
            bag.items.push(Item {
                id,
                flags,
                place: 2,
                ..as_new(kind, &tables)
            });
        }
        let shelf = Shelf {
            bag: &bag,
            stock: &mut Default::default(),
            tables: &tables,
            texts: &texts,
            loader: &loader,
            wearer: Default::default(),
        };
        let (mut window, mut desktop) = (Exchange::default(), Desktop::default());
        let closed = Some(EXCHANGE_CLOSED.to_vec());
        let packet = |deed: Option<Deed>| match deed? {
            Deed::Send(packet) => Some(packet),
            _ => None,
        };
        assert_eq!(packet(window.open(77, &mut desktop, &shelf)), closed);
        assert!(window.open(1, &mut desktop, &shelf).is_none());
        let mut press = |control| packet(window.command(control, &mut desktop, &shelf));
        assert!(press(OK).is_none());
        // Only the last one is good for it.
        assert!(press(ROWS[0]).is_none() && press(ROWS[1]).is_none());
        assert_eq!(press(OK), Some(exchange(1, 6, to[0])));
        assert_eq!(press(CANCEL), closed);
    }
}
