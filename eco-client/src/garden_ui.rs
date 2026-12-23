//! Windows of flying gardens: what an airship is made of, the storage, and the list of furniture with its icon.
//!
//! From eco.exe: the parts `0x6dfb00` and `0x6e0b60`, the storage `0x6dceb0`, `0x6dd830`, `0x6de7f0` and `0x6e09b0`, putting in `0x6dd370`,
//! taking out `0x6dfcc0`, answers `0x6e0320`, the list `0x6f1bf0`, `0x6f1d30`, `0x6f2710` and `0x6f2b10`, its icon `0x6f1b20`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::journey::spot;
use crate::look::{EVENT, STACKABLE};
use crate::stall::{grid_slot, scroll};
use crate::stock::{Deed, ITEMS, Purpose, Shelf, as_new, cross};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, Control, Desktop, Font, LOCK, OK, Painter, Sheet, Slot, Sprite, Window,
    caption, text,
};
use eco_protocol::garden::{self as wire, Piece};
use eco_protocol::item::{Carried, EXCHANGEABLE, Item, TRANSFORMED, WORN};
use std::collections::BTreeMap;

pub const CRAFT: u16 = 0xC1C;
pub const STORE: u16 = 0xC21;
pub const LIST: u16 = 0x2C24;
/// Not a number of the client.
pub const ICON: u16 = 0x2C25;
pub const WINDOWS: [u16; 4] = [CRAFT, STORE, LIST, ICON];

const SLOT: u16 = 0x100;
const SCROLL: u16 = 0xC23;
const ROW: u16 = 0x200;
const COLUMNS: usize = 5;
const ROWS: usize = 6;
/// More are not moved at once.
const MOST: u16 = 999;
const GREY: u32 = 0xFF5F_5F5F;

/// The parts of an airship: the item, and the bits of 0x1C34 of which one is enough.
const PARTS: [(u32, u32); 6] = [
    (10_027_300, 1),
    (10_028_900, 1 << 9),
    (10_027_900, 1 << 1),
    (10_027_600, 1 << 10),
    (10_028_000, 0xFC),
    (10_028_200, 1 << 8),
];
/// All six sails, once the bit of the sixth is there.
const SAILS: (u32, u32) = (10_028_100, 1 << 7);

struct Store {
    limit: u32,
    items: Vec<Item>,
    /// What was put onto a stack: Lumeris does not say that it got larger.
    onto: Option<(u32, u16)>,
}

#[derive(Default)]
pub struct Windows {
    parts: u32,
    store: Option<Store>,
}

fn parts(bits: u32) -> [(u32, bool); 6] {
    PARTS.map(|(item, any)| match any {
        0xFC if bits & SAILS.1 != 0 => (SAILS.0, true),
        any => (item, bits & any != 0),
    })
}

/// The icon of the list, on every map of a garden.
pub fn show_icon(desktop: &mut Desktop) {
    desktop.close(ICON);
    desktop.open(Window {
        id: ICON,
        at: (396, 75),
        size: (32, 32),
        bare: true,
        art: vec![Art::Sprite(Sprite(Sheet::Sort, [108, 189, 32, 32]), (0, 0))],
        // The original wants two clicks.
        controls: vec![spot(OK, [0, 0, 32, 32], String::new())],
        ..Default::default()
    });
}

/// The piece in this row of the list.
pub fn listed(pieces: &BTreeMap<u32, Piece>, desktop: &mut Desktop) -> Option<u32> {
    let row = match desktop.under()? {
        (LIST, Some(control)) => control.checked_sub(ROW)?,
        _ => return None,
    };
    let first = desktop.window(LIST)?.scrolled(SCROLL);
    let mut named = pieces.values().filter(|p| !p.name.is_empty());
    named.nth(first + usize::from(row)).map(|p| p.actor)
}

impl Windows {
    pub fn show_parts(&mut self, bits: u32, desktop: &mut Desktop, title: &str) {
        self.parts = bits;
        desktop.close(CRAFT);
        desktop.open(Window {
            id: CRAFT,
            at: (120, 100),
            size: (210, 365),
            title: Some(title.to_owned()),
            ..Default::default()
        });
    }

    pub fn open_store(&mut self, limit: u32, desktop: &mut Desktop, title: &str) {
        self.store = Some(Store {
            limit,
            items: Vec::new(),
            onto: None,
        });
        desktop.close(STORE);
        desktop.open(Window {
            id: STORE,
            at: (120, 100),
            size: (215, 120),
            limits: Some([215, 215, 120, 345]),
            title: Some(title.to_owned()),
            ..Default::default()
        });
    }

    pub fn stored(&mut self, item: Item) {
        let Some(store) = &mut self.store else { return };
        store.onto = None;
        let known = store.items.iter().position(|i| i.id == item.id);
        match known {
            Some(at) => store.items[at] = item,
            None if store.items.len() < 10_000 => store.items.push(item),
            None => {}
        }
    }

    /// Items in the storage get fewer with the packets of the bag. Only asked for those that are not in the bag.
    pub fn changed(&mut self, news: &Carried) {
        let Some(store) = &mut self.store else { return };
        match news {
            Carried::Remove(id) => store.items.retain(|i| i.id != *id),
            Carried::Count(id, count) => {
                let known = store.items.iter_mut().filter(|i| i.id == *id);
                known.for_each(|i| i.count = *count);
            }
            _ => {}
        }
    }

    /// The answer to a move: the text to show, and whether the window closes.
    pub fn moved(&mut self, result: i32) -> Option<(String, bool)> {
        let store = self.store.as_mut()?;
        let onto = store.onto.take();
        match result {
            0 => {
                let grown = onto.and_then(|(id, n)| {
                    let item = store.items.iter_mut().find(|i| i.id == id)?;
                    Some((item, n))
                });
                if let Some((item, n)) = grown {
                    item.count = item.count.saturating_add(n);
                }
                None
            }
            -4 => Some(("GAME_FLYGARDEN_WH_OVER".to_owned(), false)),
            -9..=-1 => Some((format!("GAME_SMSG_WAREHOUSE_ERR{}", -result), result > -4)),
            _ => None,
        }
    }

    /// All but the icon.
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        desktop.close(CRAFT);
        desktop.close(LIST);
        self.close_store(desktop)
    }

    pub fn close_store(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.store.take()?;
        desktop.close(STORE);
        Some(Deed::Send(wire::STORE_CLOSED.to_vec()))
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.store.as_ref()?.items.iter().find(|i| i.id == id)
    }

    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, text: &Text) -> Vec<Deed> {
        if self.store.is_none() {
            return Vec::new();
        }
        let twice = desktop.twice.take_if(|(window, _)| *window == STORE);
        let drop = desktop.dropped.take_if(|d| {
            let to = d.to.map(|(window, _)| window);
            d.from == STORE || d.from == ITEMS && to == Some(STORE)
        });
        let (id, into) = match (twice, drop) {
            (Some((_, id)), _) => (id, false),
            (_, Some(d)) if d.from == ITEMS => (d.item, true),
            (_, Some(d)) if d.to.is_some_and(|(window, _)| window == ITEMS) => (d.item, false),
            _ => return Vec::new(),
        };
        let item = if into {
            shelf.bag.get(id)
        } else {
            self.item(id)
        };
        let Some(item) = item else { return Vec::new() };
        let line = |key: &str| vec![Deed::Line(shelf.texts.get(key).to_owned())];
        if into {
            let row = shelf.tables.items.get(&item.kind);
            let bound = row.is_some_and(|r| r.column(EVENT) != 0);
            let locked = shelf.bag.locks(item, TRANSFORMED | EXCHANGEABLE);
            if !bound && item.rental {
                return line("GAME_WARE_CHARGEITEM_NO_MOVE");
            }
            if bound || locked || item.place >= WORN {
                return line("GAME_SMSG_WAREHOUSE_ERR6");
            }
        }
        if item.flags & 4 == 0 && item.count > 1 {
            let purpose = Purpose::Shop(STORE, into);
            let many = (item.id, item.kind, item.count, purpose);
            let (tables, texts) = (shelf.tables, shelf.texts);
            shelf.stock.ask_how_many(many, desktop, tables, texts, text);
            return Vec::new();
        }
        let item = item.clone();
        let stacks = self.stacks(&item, shelf.tables);
        self.carry(into, &item, 1, stacks, (shelf.bag, shelf.texts))
            .into_iter()
            .collect()
    }

    /// The item in the storage that more of this kind go to.
    pub fn stacks(&self, item: &Item, tables: &crate::look::Tables) -> Option<u32> {
        let row = tables.items.get(&item.kind)?;
        let store = self.store.as_ref().filter(|_| row.column(STACKABLE) != 0)?;
        let same = store.items.iter().find(|i| i.kind == item.kind);
        same.map(|i| i.id)
    }

    pub fn carry(
        &mut self,
        into: bool,
        item: &Item,
        n: u16,
        onto: Option<u32>,
        (bag, texts): (&Bag, &Texts),
    ) -> Option<Deed> {
        let store = self.store.as_mut()?;
        if n > MOST || n > item.count {
            return None;
        }
        if !into && bag.shown().len() >= 100 {
            let line = texts.get("GAME_SMSG_WAREHOUSE_ERR7");
            return Some(Deed::Line(line.to_owned()));
        }
        store.onto = onto.filter(|_| into).map(|id| (id, n));
        Some(Deed::Send(match into {
            true => wire::put_in(item.id, n.into()),
            false => wire::take_out(item.id, n.into()),
        }))
    }

    pub fn command(
        &mut self,
        (window, _): (u16, u16),
        desktop: &mut Desktop,
        title: &str,
    ) -> Option<Deed> {
        match window {
            STORE => return self.close_store(desktop),
            ICON if desktop.window(LIST).is_none() => desktop.open(Window {
                id: LIST,
                at: (100, 100),
                size: (302, 293),
                title: Some(title.to_owned()),
                ..Default::default()
            }),
            ICON => desktop.close(LIST),
            _ => desktop.close(window),
        }
        None
    }

    pub fn prepare(
        &self,
        pieces: &BTreeMap<u32, Piece>,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        if let Some(window) = desktop.window(CRAFT) {
            self.craft(window, shelf, painter);
        }
        if let Some((window, store)) = desktop.window(STORE).zip(self.store.as_ref()) {
            store.prepare(window, shelf, painter);
        }
        let lit = match desktop.under() {
            Some((LIST, control)) => control,
            _ => None,
        };
        let active = desktop.active() == Some(LIST);
        if let Some(window) = desktop.window(LIST) {
            list(pieces, window, (lit, active), shelf, painter);
        }
    }

    fn craft(&self, window: &mut Window, shelf: &mut Shelf, painter: &Painter) {
        let (mut art, mut controls) = (Vec::new(), Vec::new());
        let parts = parts(self.parts);
        for (i, (item, there)) in (0..).zip(parts) {
            let y = 28 + 50 * i + if i == 5 { 7 } else { 0 };
            let slot = match there {
                true => Slot {
                    item: None,
                    ..shelf.slot(&as_new(item, shelf.tables), true)
                },
                false => Slot::default(),
            };
            controls.push(grid_slot(SLOT + i as u16, (162, y), slot));
            let name = shelf.tables.items.get(&item).map_or("", |r| &r.name);
            let color = if there { BROWN } else { GREY };
            let place = [12, 36 + 50 * i, 139, 36];
            art.push(text(painter, place, Font::Small, name, color, At::Left));
        }
        let whole = parts.iter().all(|(_, there)| *there) && self.parts & SAILS.1 != 0;
        controls.extend([
            Control::button(OK, [32, 342, 56, 16], Sheet::Buttons, (0, 0)).when(whole),
            Control::button(CANCEL, [120, 342, 56, 16], Sheet::Buttons, (56, 0)),
        ]);
        (window.art, window.controls) = (art, controls);
    }
}

impl Store {
    fn prepare(&self, window: &mut Window, shelf: &mut Shelf, painter: &Painter) {
        let (w, h) = window.size;
        let view = ((h - 55) / 36).clamp(1, 8) as usize;
        let rows = (self.limit.min(10_000) as usize)
            .max(self.items.len())
            .div_ceil(COLUMNS);
        let first = window.scrolled(SCROLL).min(rows.saturating_sub(view));
        let mut controls = vec![cross(w)];
        for n in 0..view * COLUMNS {
            let item = self.items.get(first * COLUMNS + n);
            let slot = item.map_or_else(Slot::default, |i| shelf.slot(i, true));
            let at = (
                10 + 36 * (n % COLUMNS) as i32,
                40 + 36 * (n / COLUMNS) as i32,
            );
            controls.push(grid_slot(SLOT + n as u16, at, slot));
        }
        let bar = [w - 21, 40, w - 5, h - 15];
        controls.push(scroll(SCROLL, bar, rows, view, first));
        let title = shelf.texts.get("GAME_FLYGARDEN_WH_TEXT");
        let count = format!("{:3}/{:3}", self.items.len(), self.limit);
        window.art = vec![
            text(
                painter,
                [11, 21, 59, 12],
                Font::Small,
                title,
                BROWN,
                At::Left,
            ),
            Art::Text(Font::Small, (120, 26), count, BROWN, false),
        ];
        window.controls = controls;
    }
}

fn list(
    pieces: &BTreeMap<u32, Piece>,
    window: &mut Window,
    (lit, active): (Option<u16>, bool),
    shelf: &mut Shelf,
    painter: &Painter,
) {
    let named: Vec<_> = pieces.values().filter(|p| !p.name.is_empty()).collect();
    let first = window.scrolled(SCROLL);
    let first = first.min(named.len().saturating_sub(ROWS));
    let bar = scroll(SCROLL, [280, 25, 296, 258], named.len(), ROWS, first);
    let mut controls = vec![cross(302), caption(LOCK, 302, 1, false), bar];
    let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
    let mut art = vec![Art::Stretch(line, [1, 265, 301, 281])];
    for (i, piece) in (0..).zip(named.iter().skip(first).take(ROWS)) {
        let y = 40 * i;
        let id = ROW + i as u16;
        if lit == Some(id) {
            let color = if active { 0xC000_00FF } else { 0x8000_00FF };
            art.push(Art::Fill([7, 20 + y, 279, 60 + y], color));
        }
        let frame = Sprite(Sheet::Frames, [104, 0, 36, 36]);
        art.push(Art::Sprite(frame, (10, 22 + y)));
        let picture = (shelf.stock).picture(piece.item, shelf.tables, shelf.loader);
        if let Some((picture, (w, h))) = picture {
            let (x, top) = (10 + (36 - w) / 2, 22 + y + (36 - h) / 2);
            let place = [x, top, x + w, top + h];
            art.push(Art::Picture(picture, place, [0, 0, w, h], u32::MAX));
        }
        let name = match painter.small.cut(&piece.name, 222) {
            all if all == piece.name => piece.name.clone(),
            _ => format!("{}...", painter.small.cut(&piece.name, 210)),
        };
        let place = [45, 30 + y, 230, 30];
        art.push(text(painter, place, Font::Small, name, BROWN, At::Left));
        controls.push(spot(id, [7, 20 + y, 279, 60 + y], piece.name.clone()));
    }
    let mut say = |y, words: String, at| {
        art.push(text(
            painter,
            [if y == 125 { 20 } else { 10 }, y, 260, 16],
            Font::Small,
            words,
            BROWN,
            at,
        ));
    };
    if named.is_empty() {
        let none = shelf.texts.get("GAME_FURNITURELIST_NONE");
        say(125, none.to_owned(), At::Middle);
    }
    let count = shelf.texts.get("GAME_FURNITURELIST_NUM");
    let count = count.replace("%d", &named.len().to_string());
    say(268, count, At::Left);
    (window.art, window.controls) = (art, controls);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::BODY;

    fn some(id: u32, count: u16) -> Item {
        Item {
            id,
            count,
            ..Default::default()
        }
    }

    #[test]
    fn parts_that_are_there() {
        let there = parts(1 | 1 << 3 | 1 << 10).map(|(_, there)| there);
        assert_eq!(there, [true, false, false, true, true, false]);
        assert_eq!(parts(1 << 7)[4], (10_028_100, true));
    }

    #[test]
    fn the_storage_follows_both_servers() {
        let (mut windows, mut desktop) = (Windows::default(), Desktop::default());
        let texts = Texts::open(std::path::Path::new("../../data")).unwrap();
        let bag = Bag::default();
        windows.open_store(100, &mut desktop, "");
        windows.stored(some(5, 3));
        // Onto a stack, which nobody tells.
        let packet = windows.carry(true, &some(1, 9), 2, Some(5), (&bag, &texts));
        assert!(matches!(packet, Some(Deed::Send(p)) if p == wire::put_in(1, 2)));
        assert_eq!(windows.moved(0), None);
        assert_eq!(windows.item(5).unwrap().count, 5);
        // Out again, which the packets of the bag tell.
        assert!(
            windows
                .carry(false, &some(5, 5), 6, None, (&bag, &texts))
                .is_none()
        );
        let mut full = Bag::default();
        let body = |id| Item {
            place: BODY,
            ..some(id, 1)
        };
        full.items.extend((0..100).map(body));
        let refused = windows.carry(false, &some(5, 5), 1, None, (&full, &texts));
        assert!(matches!(refused, Some(Deed::Line(line)) if !line.is_empty()));
        windows.changed(&Carried::Count(5, 1));
        assert_eq!(windows.moved(0), None);
        assert_eq!(windows.item(5).unwrap().count, 1);
        assert!(!windows.moved(-4).unwrap().1);
        assert_eq!(
            windows.moved(-3),
            Some(("GAME_SMSG_WAREHOUSE_ERR3".to_owned(), true))
        );
        assert!(windows.close(&mut desktop).is_some() && windows.close(&mut desktop).is_none());
    }
}
