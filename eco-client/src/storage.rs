//! The warehouse.
//!
//! From eco.exe: opening `0x811320`, `0x80eb80` and `0x80f050`, the window `0x80eeb0`, `0x80fda0`, `0x810930` and `0x810dd0`, commands
//! `0x810660`, taking out `0x811160` and `0x810aa0`, putting in `0x811220`, `0x80fbf0`, `0x811820` and `0x811a80`, results `0x80f0d0`,
//! pages `0x810b90`, gold `0x8119c0`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::look::{EVENT, STACKABLE, Tables};
use crate::stock::{Deed, ITEMS, Purpose, Shelf};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Input, Kind, Painter, Sheet, Slot, Sprite, Window, caption,
    commas,
};
use eco_protocol::goods::{self, Goods};
use eco_protocol::item::{EXCHANGEABLE, Item, TRANSFORMED};

pub const STORAGE: u16 = 0x212;
const NAMES: u16 = 0x25B;
const TYPES: u16 = 0x25C;
const DEPOSIT: u16 = 0x263;
const WITHDRAW: u16 = 0x264;
const AMOUNT: u16 = 0x267;
const SCROLL: u16 = 0x268;
const PAGE: u16 = 0x270;
const SLOT: u16 = 0x300;

/// `0xccf898`
const PLACES: [u32; 4] = [0, 100, 110, 111];
const COLUMNS: usize = 10;
/// Of one kind in a row.
const MOST: u32 = 9999;
/// Between two pages, and between two uses of the gold.
const REST_SECONDS: f32 = 1.0;

struct Store {
    place: u32,
    limit: usize,
    /// From this place on nothing can be used.
    most: usize,
    pages: u32,
    bank: u64,
    items: Vec<Item>,
    /// All items have come.
    whole: bool,
    /// The server has not answered yet.
    busy: bool,
    /// What was asked for: the item that gets fewer or more, if it is here already, and how many.
    asked: (Option<u32>, u32),
    sorted: bool,
    rest: f32,
}

#[derive(Default)]
pub struct Storage(Option<Store>);

impl Store {
    fn has_room(&self) -> bool {
        self.items.len() < self.limit.min(self.most)
    }

    /// The packet, or the name of the text that says why not.
    fn put_in(&mut self, item: &Item, n: u32, tables: &Tables) -> Result<Vec<u8>, &'static str> {
        let row = tables.items.get(&item.kind);
        let stacks = row.is_some_and(|r| r.column(STACKABLE) != 0);
        let same = |i: &&Item| stacks && i.kind == item.kind && u32::from(i.count) < MOST;
        let room = self.items.iter().find(same);
        let onto = room.map(|i| i.id);
        let room = room.map_or(0, |i| MOST - u32::from(i.count));
        let n = match self.has_room() {
            true => n,
            false if room == 0 => return Err("GAME_WARE_CANT_KEEP_OVER"),
            false => n.min(room),
        };
        if row.is_some_and(|r| r.column(EVENT) != 0) {
            return Err("GAME_SMSG_WAREHOUSE_ERR6");
        }
        (self.busy, self.asked) = (true, (onto, n));
        Ok(goods::put_in(item.id, n as u16))
    }

    /// TODO: what does not fit in a full row is seen when the page is opened again, the server sends no row for it.
    fn moved(&mut self, taken: bool) {
        let (id, n) = self.asked;
        let row = self.items.iter().position(|i| Some(i.id) == id);
        let Some(at) = row else { return };
        let now = u32::from(self.items[at].count);
        self.items[at].count = match taken {
            true => now.saturating_sub(n),
            false => (now + n).min(MOST),
        } as u16;
        if self.items[at].count == 0 {
            self.items.remove(at);
        }
    }

    /// One flag for both orders. The first of the two sorts turns equal ones round.
    fn sort(&mut self, by_type: bool, tables: &Tables) {
        let name = |i: &Item| -> Vec<u16> {
            let row = tables.items.get(&i.kind);
            row.map_or_else(Vec::new, |r| r.name.encode_utf16().collect())
        };
        let class = |i: &Item| tables.items.get(&i.kind).map_or(0, |r| r.class);
        let items = &mut self.items;
        match (by_type, self.sorted) {
            (false, false) => {
                items.reverse();
                items.sort_by_key(|i| std::cmp::Reverse(name(i)));
            }
            (false, true) => items.sort_by_key(name),
            (true, false) => {
                items.sort_by_key(name);
                items.reverse();
                items.sort_by_key(class);
            }
            (true, true) => {
                items.sort_by_key(name);
                items.sort_by_key(|i| std::cmp::Reverse(class(i)));
            }
        }
        self.sorted = !self.sorted;
    }
}

impl Storage {
    pub fn hear(&mut self, news: Goods, desktop: &mut Desktop, texts: &Texts) -> Vec<Deed> {
        if let Goods::Store {
            place,
            limit,
            most,
            pages,
            bank,
        } = news
        {
            self.0 = Some(Store {
                place,
                limit: limit as usize,
                most: most as usize,
                pages,
                bank,
                items: Vec::new(),
                whole: false,
                busy: true,
                asked: (None, 0),
                sorted: self.0.as_ref().is_some_and(|s| s.sorted),
                rest: self.0.as_ref().map_or(0.0, |s| s.rest),
            });
            return Vec::new();
        }
        let Some(store) = &mut self.0 else {
            return Vec::new();
        };
        match news {
            Goods::Stored(item) if store.items.len() < 10_000 => store.items.push(*item),
            Goods::AllStored => {
                (store.whole, store.busy) = (true, false);
                if desktop.window(STORAGE).is_none() {
                    desktop.open(Window {
                        id: STORAGE,
                        at: (150, 64),
                        size: (400, 345),
                        limits: Some([400, 400, 165, 489]),
                        title: Some(texts.get("GAME_WARE_TITLE").to_owned()),
                        ..Default::default()
                    });
                }
            }
            Goods::TakenOut(result) | Goods::PutIn(result) => {
                store.busy = false;
                let error = match result {
                    0 => {
                        store.moved(matches!(news, Goods::TakenOut(_)));
                        return Vec::new();
                    }
                    -10 => "GAME_WARE_CHARGEITEM_NO_MOVE".to_owned(),
                    -8..=-1 => format!("GAME_SMSG_WAREHOUSE_ERR{}", -result),
                    _ => "GAME_SMSG_WAREHOUSE_ERR99".to_owned(),
                };
                let mut deeds = vec![Deed::Line(texts.get(&error).to_owned())];
                if !matches!(result, -10 | -8..=-4) {
                    deeds.extend(self.close(desktop));
                }
                return deeds;
            }
            Goods::Bank(gold) => {
                store.bank = gold;
                if let Some(Kind::Input(input)) = amount(desktop) {
                    input.set("0");
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.0.take()?;
        desktop.close(STORAGE);
        Some(Deed::Send(goods::STORE_CLOSED.to_vec()))
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.0.as_ref()?.items.iter().find(|i| i.id == id)
    }

    pub fn update(&mut self, dt: f32) {
        if let Some(store) = &mut self.0 {
            store.rest = (store.rest - dt).max(0.0);
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let (Some(store), Some(window)) = (&mut self.0, desktop.window(STORAGE)) else {
            return;
        };
        let h = window.size.1;
        let view = ((h - 165) / 36 + 1).max(1) as usize;
        let places = store.limit.max(store.items.len());
        let rows = places.div_ceil(COLUMNS);
        let first = window.scrolled(SCROLL).min(rows.saturating_sub(view));
        let mut controls = Vec::new();
        for (i, place) in PLACES.into_iter().enumerate() {
            let x = 11 + 87 * i as i32;
            let v = 17 * i as i32;
            // Chosen in the middle of the picture, others left, those that cannot be used right.
            let u = if store.place == place { 84 } else { 0 };
            let tab = Control::button(PAGE + i as u16, [x, 24, 84, 17], Sheet::Storage, (u, v));
            let mut tab = tab.looks([0; 5]);
            if store.pages >> i & 1 == 0 {
                tab = Control::button(0, [x, 24, 84, 17], Sheet::Storage, (168, v))
                    .looks([0; 5])
                    .when(false);
            }
            controls.push(tab);
        }
        for n in 0..view * COLUMNS {
            let at = first * COLUMNS + n;
            let mut slot = match store.items.get(at) {
                Some(item) => shelf.slot(item, true),
                None => Slot {
                    tip: (shelf.texts.get("GAME_WARE_HELP"))
                        .replace("%d", &store.limit.to_string()),
                    ..Default::default()
                },
            };
            let usable = at < store.most;
            if !usable {
                slot.item = None;
            }
            let u = if usable { 104 } else { 140 };
            slot.frame = Some(Sprite(Sheet::Frames, [u, 0, 36, 36]));
            let x = 14 + 36 * (n % COLUMNS) as i32;
            let y = 51 + 36 * (n / COLUMNS) as i32;
            controls.push(Control {
                id: SLOT + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }
        controls.push(Control {
            id: SCROLL,
            rect: [375, 51, 391, 51 + 36 * view as i32],
            kind: Kind::Scroll { rows, view, first },
        });
        let sort = |id, x, u| Control::button(id, [x, h - 70, 67, 17], Sheet::Presets, (u, 68));
        let bank = |id, x, u| Control::button(id, [x, h - 30, 113, 21], Sheet::Storage, (u, 68));
        let rested = store.rest <= 0.0;
        let mut input = match window.control(AMOUNT).map(|c| &mut c.kind) {
            Some(Kind::Input(input)) => std::mem::take(input),
            _ => {
                let mut input = Input::plain(12, &painter.text);
                input.set("0");
                input
            }
        };
        input.digits = true;
        controls.extend([
            sort(NAMES, 13, 67),
            sort(TYPES, 83, 134),
            Control {
                id: AMOUNT,
                rect: [10, h - 28, 145, h - 12],
                kind: Kind::Input(input),
            },
            bank(DEPOSIT, 150, 0).when(rested),
            bank(WITHDRAW, 270, 113).when(rested),
            caption(CLOSE, 400, 0, false),
        ]);
        let small = &painter.small;
        let count = format!(" {:3}/ {:3}", store.items.len(), store.limit);
        let gold = format!("{} G", commas(store.bank));
        window.art = vec![
            Art::Sprite(Sprite(Sheet::Labels, [168, 180, 84, 12]), (200, h - 68)),
            Art::Light([280, h - 70, 352, h - 54]),
            Art::Text(Font::Small, (290, h - 68), count, BROWN, false),
            Art::Text(
                Font::Small,
                (5, h - 50),
                shelf.texts.get("GAME_WARE_BANK_TAG").to_owned(),
                DARK_BROWN,
                false,
            ),
            Art::Text(
                Font::Small,
                (200 - small.width(&gold), h - 50),
                gold,
                DARK_BROWN,
                false,
            ),
        ];
        let focus = window.focused_id();
        window.controls = controls;
        focus.into_iter().for_each(|id| window.focus_on(id));
    }

    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, text: &Text) -> Vec<Deed> {
        let Some(store) = self.0.as_ref().filter(|s| s.whole) else {
            return Vec::new();
        };
        let twice = desktop
            .twice
            .take_if(|(window, _)| matches!(*window, ITEMS | STORAGE));
        let drop = desktop.dropped.take_if(|d| {
            d.from == STORAGE
                || d.from == ITEMS && d.to.is_some_and(|(window, _)| window == STORAGE)
        });
        let find = |id: u32| store.items.iter().find(|i| i.id == id);
        let (whole, item, purpose) = match (twice, drop) {
            (Some((STORAGE, id)), _) => (true, find(id), Purpose::TakeOut),
            (Some((_, id)), _) => (true, shelf.bag.get(id), Purpose::Store),
            (None, Some(d)) if d.from == ITEMS => (false, shelf.bag.get(d.item), Purpose::Store),
            (None, Some(d)) if d.to.is_some_and(|(window, _)| window == ITEMS) => {
                (false, find(d.item), Purpose::TakeOut)
            }
            _ => return Vec::new(),
        };
        let Some(item) = item else { return Vec::new() };
        if purpose == Purpose::Store && shelf.bag.locks(item, TRANSFORMED | EXCHANGEABLE) {
            // For what a partner or a possession has in use (`0x811820`).
            let line = shelf.texts.get("GAME_SMSG_WAREHOUSE_ERR6");
            return vec![Deed::Line(line.to_owned())];
        }
        if purpose == Purpose::Store && item.rental {
            let line = shelf.texts.get("GAME_WARE_CHARGEITEM_NO_MOVE");
            return vec![Deed::Line(line.to_owned())];
        }
        if !whole && item.count > 1 {
            let many = (item.id, item.kind, item.count, purpose);
            let (tables, texts) = (shelf.tables, shelf.texts);
            shelf.stock.ask_how_many(many, desktop, tables, texts, text);
            return Vec::new();
        }
        let (id, n) = (item.id, item.count.into());
        let deed = self.carry(purpose, id, n, shelf.bag, shelf.tables, shelf.texts);
        deed.into_iter().collect()
    }

    /// Takes so many out, or puts them in.
    pub fn carry(
        &mut self,
        purpose: Purpose,
        id: u32,
        n: u32,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
    ) -> Option<Deed> {
        let store = self.0.as_mut().filter(|s| !s.busy)?;
        if purpose == Purpose::TakeOut {
            store.items.iter().find(|i| i.id == id)?;
            (store.busy, store.asked) = (true, (Some(id), n));
            return Some(Deed::Send(goods::take_out(id, n as u16)));
        }
        Some(match store.put_in(bag.get(id)?, n, tables) {
            Ok(packet) => Deed::Send(packet),
            Err(text) => Deed::Line(texts.get(text).to_owned()),
        })
    }

    pub fn command(
        &mut self,
        control: u16,
        desktop: &mut Desktop,
        tables: &Tables,
    ) -> Option<Deed> {
        let store = self.0.as_mut()?;
        match control {
            CLOSE => return self.close(desktop),
            NAMES | TYPES => store.sort(control == TYPES, tables),
            DEPOSIT | WITHDRAW => {
                let Some(Kind::Input(input)) = amount(desktop) else {
                    return None;
                };
                let gold = input.text().parse().ok().filter(|&n: &u64| n > 0)?;
                store.rest = REST_SECONDS;
                return Some(Deed::Send(match control {
                    DEPOSIT => goods::deposit(gold),
                    _ => goods::withdraw(gold),
                }));
            }
            _ => {
                let place = *PLACES.get(usize::from(control.checked_sub(PAGE)?))?;
                if store.busy || store.rest > 0.0 || store.place == place {
                    return None;
                }
                store.items.clear();
                (store.place, store.busy, store.rest) = (place, true, REST_SECONDS);
                return Some(Deed::Send(goods::turn_to(place)));
            }
        }
        None
    }
}

fn amount(desktop: &mut Desktop) -> Option<&mut Kind> {
    let control = desktop.window(STORAGE)?.control(AMOUNT)?;
    Some(&mut control.kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn some(id: u32, kind: u32, count: u16) -> Item {
        Item {
            id,
            kind,
            count,
            ..Default::default()
        }
    }

    #[test]
    fn items_go_in_and_out() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (mut desktop, mut bag) = (Desktop::default(), Bag::default());
        const POTION: u32 = 10_000_103;
        bag.items = vec![some(1, POTION, 5)];
        let mut storage = Storage::default();
        let mut hear = |s: &mut Storage, news| s.hear(news, &mut desktop, &texts);
        let head = Goods::Store {
            place: 0,
            limit: 1,
            most: 1,
            pages: 1,
            bank: 0,
        };
        hear(&mut storage, head);
        hear(
            &mut storage,
            Goods::Stored(Box::new(some(9, POTION, 9_998))),
        );
        hear(&mut storage, Goods::AllStored);
        let carry = |s: &mut Storage, purpose, id, n| match s
            .carry(purpose, id, n, &bag, &tables, &texts)
        {
            Some(Deed::Send(packet)) => packet,
            _ => Vec::new(),
        };
        // Only one more fits, and nothing else happens before the answer.
        assert_eq!(
            carry(&mut storage, Purpose::Store, 1, 5),
            goods::put_in(1, 1)
        );
        assert!(carry(&mut storage, Purpose::TakeOut, 9, 1).is_empty());
        hear(&mut storage, Goods::PutIn(0));
        assert_eq!(storage.item(9).unwrap().count, 9_999);
        assert!(carry(&mut storage, Purpose::Store, 1, 5).is_empty());
        assert_eq!(
            carry(&mut storage, Purpose::TakeOut, 9, 9_999),
            goods::take_out(9, 9_999)
        );
        hear(&mut storage, Goods::TakenOut(0));
        assert!(storage.item(9).is_none());
        // Something is wrong, so it closes.
        assert_eq!(hear(&mut storage, Goods::TakenOut(-1)).len(), 2);
        assert!(storage.0.is_none());
    }

    #[test]
    fn equal_ones_turn_round() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let mut storage = Storage::default();
        let head = Goods::Store {
            place: 0,
            limit: 9,
            most: 9,
            pages: 1,
            bank: 0,
        };
        let texts = Texts::open(Path::new("../../data")).unwrap();
        storage.hear(head, &mut Desktop::default(), &texts);
        let store = storage.0.as_mut().unwrap();
        store.items = vec![some(1, 10_000_103, 1), some(2, 10_000_103, 1)];
        store.sort(false, &tables);
        assert_eq!(store.items[0].id, 2);
        store.sort(false, &tables);
        assert_eq!(store.items[0].id, 2);
    }
}
