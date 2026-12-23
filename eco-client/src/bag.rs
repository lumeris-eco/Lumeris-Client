//! What the character carries and wears, and what the player reads about changes to it. The windows are elsewhere.
//!
//! From eco.exe: the lists `0x8c8fb0`, `0x8c9910` and `0x8c9a10`, putting on `0x8c6dd0` and `0x859b10`, moving `0x85a1a0`,
//! gold `0x85e240`, the answers to dropping `0x847bc0`, picking up `0x8654e0` and using `0x85b3f0`, the order `0x8c4520`,
//! `0x8c45d0` and `0x8c47e0`.

use crate::look::Tables;
use eco_protocol::item::{BODY, Carried, EXCHANGEABLE, Item, TRANSFORMED, WORN};

/// No place at all.
const NOWHERE: u8 = 0xFF;
/// The places of the parts of a DEM are so much higher, see [`crate::machine::apart`].
pub const PARTS: u8 = 200;

/// What a window wants of the bag.
pub enum Change {
    /// So many more of an item on the table of a trade, or fewer.
    Offer(u32, u16),
    TakeBack(u32, u16),
    NothingOffered,
    Sort,
    /// An item goes to the place of another, or to the end.
    Reorder(u32, Option<u32>),
    /// These items are like this now.
    Items(Vec<Item>),
}

#[derive(Default)]
pub struct Bag {
    /// In the order they are shown in, whatever their place.
    pub items: Vec<Item>,
    pub gold: u64,
    /// In tenths: volume and weight.
    pub load: [u32; 2],
    pub most: [u32; 2],
    /// How far the own attack reaches.
    pub range: u32,
    /// The next sort by type starts with the last one.
    backwards: bool,
    /// How often the player has changed the order.
    pub sorted: u32,
    /// Since the last whole second.
    second: f32,
    /// What is on the table in a trade, and how many of it, in the order of the numbers (`0x7fc2e0`).
    pub offered: Vec<(u32, u16)>,
    /// The items of the own partners that possess the player, by place, 0 for none.
    pub possessing: [u32; 4],
}

/// Name of a text and the number that goes in it.
pub type Line = (String, Option<u64>);

fn line(name: &str, code: i32) -> Vec<Line> {
    vec![(format!("{name}{code}"), None)]
}

impl Bag {
    pub fn get(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Nothing can be done with it: one of these flags, or its partner possesses the player (`0x53c5d0`).
    pub fn locks(&self, item: &Item, flags: u32) -> bool {
        item.flags & flags != 0 || item.id > 0 && self.possessing.contains(&item.id)
    }

    /// Whether an own partner is in this place of the player.
    pub fn sits(&self, place: u8) -> bool {
        let slot = self.possessing.get(usize::from(place));
        slot.is_some_and(|s| *s != 0)
    }

    pub fn apply(&mut self, change: Change, tables: &Tables) {
        match change {
            Change::Offer(id, n) => self.offer(id, n),
            Change::TakeBack(id, n) => self.take_back(id, n),
            Change::NothingOffered => self.offered.clear(),
            Change::Sort => self.sort(|kind| tables.items.get(&kind).map_or(0, |r| r.class.into())),
            Change::Reorder(id, target) => self.reorder(id, target),
            Change::Items(items) => {
                for item in items {
                    self.change(item.id, |known| *known = item);
                }
            }
        }
    }

    fn change(&mut self, id: u32, change: impl FnOnce(&mut Item)) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            change(item);
        }
    }

    pub fn worn(&self, place: u8) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.place == place && place >= WORN)
    }

    /// Those in the bag as its window shows them (`0x8c7080`): the ones that cannot be touched come last.
    pub fn shown(&self) -> Vec<&Item> {
        let mut body: Vec<_> = self.items.iter().filter(|i| i.place == BODY).collect();
        body.sort_by_key(|i| match i.flags {
            f if f & EXCHANGEABLE != 0 => 2,
            f if f & TRANSFORMED != 0 => 1,
            _ => 0,
        });
        body
    }

    /// How many of this item are offered in a trade.
    pub fn offered(&self, id: u32) -> u16 {
        self.offered.iter().find(|o| o.0 == id).map_or(0, |o| o.1)
    }

    /// Puts so many more on the table, up to what there is.
    fn offer(&mut self, id: u32, count: u16) {
        let Some(all) = self.get(id).map(|i| i.count) else {
            return;
        };
        match self.offered.binary_search_by_key(&id, |o| o.0) {
            Ok(at) => self.offered[at].1 = self.offered[at].1.saturating_add(count).min(all),
            Err(at) if self.offered.len() < 100 => self.offered.insert(at, (id, count.min(all))),
            Err(_) => {}
        }
    }

    fn take_back(&mut self, id: u32, count: u16) {
        self.offered.retain_mut(|offer| {
            if offer.0 == id {
                offer.1 = offer.1.saturating_sub(count);
            }
            offer.1 > 0
        });
    }

    /// To the end of the list of its new place.
    fn put(&mut self, id: u32, place: u8) {
        let Some(at) = self.items.iter().position(|i| i.id == id) else {
            return;
        };
        if place == NOWHERE {
            return;
        }
        let mut item = self.items.remove(at);
        item.place = place;
        self.items.push(item);
    }

    /// By number, then by type: `types` gives the index of an item's type. The direction changes every time.
    fn sort(&mut self, types: impl Fn(u32) -> usize) {
        self.items.sort_by_key(|i| i.kind);
        if self.backwards {
            self.items.sort_by_key(|i| types(i.kind));
        } else {
            // The later one of equals comes first.
            self.items.reverse();
            self.items.sort_by_key(|i| std::cmp::Reverse(types(i.kind)));
        }
        self.backwards = !self.backwards;
        self.sorted += 1;
    }

    /// Gives an item of the bag the place of another, or the last one (`0x8cafa0`). The one that was there comes after
    /// it when it moves up, and before it when it moves down.
    fn reorder(&mut self, id: u32, target: Option<u32>) {
        let place = |id| {
            self.items
                .iter()
                .position(|i| i.id == id && i.place == BODY)
        };
        let to = target.map_or(Some(self.items.len()), place);
        if let (Some(at), Some(to)) = (place(id), to)
            && target != Some(id)
        {
            let item = self.items.remove(at);
            self.items.insert(to.min(self.items.len()), item);
            self.sorted += 1;
        }
    }

    /// The time that is left of rented items passes, in whole seconds.
    pub fn pass(&mut self, dt: f32) {
        self.second += dt;
        let seconds = self.second as i32;
        self.second %= 1.0;
        for item in self.items.iter_mut().filter(|i| i.running) {
            item.left = item.left.saturating_sub(seconds).max(0);
        }
    }

    pub fn hear(&mut self, news: Carried) -> Vec<Line> {
        match news {
            Carried::Add(item) => {
                if let Some(known) = self.items.iter_mut().find(|i| i.id == item.id) {
                    *known = *item;
                    return Vec::new();
                }
                if item.place >= WORN {
                    self.items.retain(|i| i.place != item.place);
                }
                self.items.push(*item);
            }
            Carried::Remove(id) => {
                self.items.retain(|i| i.id != id);
                self.offered.retain(|o| o.0 != id);
            }
            Carried::Count(id, count) => {
                self.change(id, |i| i.count = count);
                self.take_back(id, self.offered(id).saturating_sub(count));
            }
            Carried::Flags(id, flags) => self.change(id, |i| i.flags = flags),
            Carried::Name(id, name) => self.change(id, |i| i.name = name),
            Carried::Cards(id, cards, slots) => {
                self.change(id, |i| (i.cards, i.slots) = (cards, slots));
            }
            Carried::Partner(id, level, rebirth) => self.change(id, |i| {
                (i.partner_level, i.partner_rebirth) = (level, rebirth);
            }),
            // It is where the server says, also when that refuses.
            Carried::Moved {
                item,
                result,
                place,
            } => {
                self.put(item, place);
                if result != 0 {
                    return line("GAME_SMSG_ITEM_MOVEERR", -i32::from(result));
                }
            }
            Carried::PutOn {
                item,
                place,
                result,
                range,
            } => {
                if matches!(result, 0 | 2) {
                    self.put(item, place);
                }
                if result >= 0 {
                    self.range = range;
                }
                let code = -i32::from(result);
                if matches!(code, 2..=25 | 27 | 29..=32) {
                    return line("GAME_SMSG_ITEM_EQUIPERR", code);
                }
            }
            Carried::Gold(gold) => {
                let before = std::mem::replace(&mut self.gold, gold);
                return match gold.abs_diff(before) {
                    0 => Vec::new(),
                    n if gold > before => vec![("GAME_GET_MONEY".into(), Some(n))],
                    n => vec![("GAME_LOSE_MONEY".into(), Some(n))],
                };
            }
            Carried::Load { now, most } => (self.load, self.most) = (now, most),
            Carried::Dropped(id, result) => {
                let code = -i32::from(result);
                if code == 2 {
                    self.items.retain(|i| i.id != id);
                }
                return match code {
                    16 => ["16_0", "16_1"]
                        .map(|n| (format!("GAME_SMSG_ITEM_DROPERR{n}"), None))
                        .into(),
                    2..=11 | 15 | 17..=21 => line("GAME_SMSG_ITEM_DROPERR", code),
                    _ => Vec::new(),
                };
            }
            Carried::PickedUp(_, result @ (0 | -16..=-2)) => {
                return line("GAME_SMSG_ITEM_PICKUPERR", -i32::from(result));
            }
            Carried::PickedUp(..) => {}
            Carried::Used { result, .. } => {
                return match -i32::from(result) {
                    14 | 122 => Vec::new(),
                    code @ 1..=100 => line("GAME_SMSG_ITEM_USEERR", code),
                    code @ 101.. => line("GAME_SMSG_SKILL_USEERR", code - 100),
                    _ => Vec::new(),
                };
            }
            Carried::Ordered(0) | Carried::Changed { result: 0, .. } => {}
            Carried::Changed { back, result } => {
                let why = match (result, back) {
                    (-14, _) => "_EVENT",
                    (-2, false) => "_FLAG",
                    _ => "",
                };
                return vec![(format!("GAME_ITEMTRANS_ERROR{why}"), None)];
            }
            Carried::Ordered(code) => {
                return vec![(format!("GAME_SMSG_ITEM_CHG_ORDERID_R_RESULT{code}"), None)];
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, kind: u32, place: u8) -> Carried {
        Carried::Add(Box::new(Item {
            id,
            kind,
            place,
            count: 1,
            ..Default::default()
        }))
    }

    fn ids(bag: &Bag) -> Vec<u32> {
        bag.shown().iter().map(|i| i.id).collect()
    }

    #[test]
    fn items_come_move_and_go() {
        let mut bag = Bag::default();
        for id in 1..=3 {
            assert!(bag.hear(item(id, 10, BODY)).is_empty());
        }
        // Put on, and another one in the same place.
        let on = |item, result| Carried::PutOn {
            item,
            place: 14,
            result,
            range: 3,
        };
        assert!(bag.hear(on(1, 0)).is_empty());
        assert_eq!((ids(&bag), bag.range), (vec![2, 3], 3));
        assert_eq!(bag.worn(14).map(|i| i.id), Some(1));
        assert_eq!(bag.hear(on(2, -15))[0].0, "GAME_SMSG_ITEM_EQUIPERR15");
        assert!(bag.hear(on(2, -28)).is_empty());
        // Refused, and still moved to where the server says it is; it goes to the end.
        let back = Carried::Moved {
            item: 1,
            result: -5,
            place: BODY,
        };
        assert_eq!(bag.hear(back)[0].0, "GAME_SMSG_ITEM_MOVEERR5");
        assert_eq!(ids(&bag), [2, 3, 1]);
        // A known one is replaced where it is.
        bag.hear(item(3, 99, BODY));
        assert_eq!((ids(&bag), bag.items[1].kind), (vec![2, 3, 1], 99));
        bag.hear(Carried::Flags(2, TRANSFORMED));
        assert_eq!(ids(&bag), [3, 1, 2]);
        // Up: before the other one. Down: behind it. On an empty place: the last one.
        bag.hear(Carried::Flags(2, 0));
        bag.reorder(1, Some(2));
        assert_eq!(ids(&bag), [1, 2, 3]);
        bag.reorder(1, Some(3));
        assert_eq!(ids(&bag), [2, 3, 1]);
        bag.reorder(2, None);
        bag.reorder(3, Some(9));
        assert_eq!(ids(&bag), [3, 1, 2]);
        assert!(bag.hear(Carried::PickedUp(7, -1)).is_empty());
        assert_eq!(bag.hear(Carried::PickedUp(7, -2)).len(), 1);
        bag.hear(Carried::Remove(3));
        bag.reorder(1, Some(2));
        assert_eq!(ids(&bag), [2, 1]);
        // Not there any more, says the server.
        assert_eq!(bag.hear(Carried::Dropped(1, -2)).len(), 1);
        assert_eq!(bag.hear(Carried::Dropped(2, -16)).len(), 2);
        assert_eq!(ids(&bag), [2]);
    }

    #[test]
    fn gold_and_order() {
        let mut bag = Bag::default();
        let gold = |bag: &mut Bag, n| bag.hear(Carried::Gold(n)).pop();
        assert_eq!(
            gold(&mut bag, 50),
            Some(("GAME_GET_MONEY".into(), Some(50)))
        );
        assert_eq!(
            gold(&mut bag, 20),
            Some(("GAME_LOSE_MONEY".into(), Some(30)))
        );
        assert_eq!(gold(&mut bag, 20), None);
        for (id, kind) in [(1, 21), (2, 10), (3, 11), (4, 20)] {
            bag.hear(item(id, kind, BODY));
        }
        let types = |kind: u32| kind as usize / 10;
        bag.sort(types);
        assert_eq!(ids(&bag), [1, 4, 3, 2]);
        bag.sort(types);
        assert_eq!((ids(&bag), bag.sorted), (vec![2, 3, 4, 1], 2));
    }
}
