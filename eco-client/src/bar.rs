//! The shortcut bar: items, skills and emotions on F1 to F12.
//!
//! From eco.exe: the window `0x7d5e40`, `0x7d7490`, `0x7d78c0` and `0x7d6610` (`0x7d69d0` is another look, for windows without
//! +0x108), putting something on it `0x7d72e0` and `0x7d5810`, using it `0x7d8140`,
//! its pages and keys `0x91aa50`, `0x7d7660` and `0x7d7690`.

use crate::actor::Loader;
use crate::bag::Bag;
use crate::info::Texts;
use crate::look::Tables;
use crate::skills::{self, Icons, Learnt};
use crate::social_ui::EMOTIONS;
use crate::stock::{self, Stock};
use crate::ui::{Art, Command, Control, Desktop, Drop, Kind, Sheet, Slot, Sprite, Window};
use eco_assets::ssp::Skills;
use eco_protocol::item::{Item, TRANSFORMED, WORN};

pub const WINDOW: u16 = 0x1C2;

/// Of the buttons: the pages first, then the rows.
const PAGE: u16 = 1;
const ROW: u16 = 3;
/// The macros: the set before, the next one, and their window.
pub const PREVIOUS: u16 = 5;
pub const NEXT: u16 = 6;
pub const MACROS: u16 = 7;
const SLOT: u16 = 0x10;

const KEYS: usize = 12;
const WHITE: u32 = 0xFFFF_FFFF;
const HALF: u32 = 0x80FF_FFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// The kind of item.
    Item(u32),
    Skill(u16, u8),
    /// An emotion or a motion.
    Gesture(u32),
}

pub type Slots = [[Option<Entry>; KEYS]; 3];

#[derive(Default)]
pub struct Bar {
    pub slots: Slots,
    /// It has to be written.
    pub changed: bool,
    /// The page that was chosen, and the one that a held key shows instead.
    page: usize,
    held: usize,
    /// The other two rows are open.
    rows: [bool; 2],
    /// The key that was pressed, and the one that is down.
    pressed: Option<usize>,
    down: Option<usize>,
}

impl Bar {
    /// What was on it, and how, at the last start.
    pub fn restore(&mut self, [page, first, second]: [usize; 3]) {
        self.page = page % self.slots.len();
        self.rows = [first != 0, second != 0];
    }

    pub fn kept(&self) -> [usize; 3] {
        [self.page, self.rows[0].into(), self.rows[1].into()]
    }

    fn shown(&self) -> usize {
        if self.held != 0 { self.held } else { self.page }
    }

    pub fn hold(&mut self, control: bool, alt: bool) {
        self.held = if alt { 1 } else { 2 * usize::from(control) };
    }

    /// Goes to a page, or back from it to the first.
    pub fn turn(&mut self, page: usize) {
        self.page = if self.page == page { 0 } else { page };
    }

    /// F1 and so on, from 0. A key that stays down counts once.
    pub fn key(&mut self, n: usize, down: bool) {
        if down && self.down != Some(n) {
            (self.pressed, self.down) = (Some(n), Some(n));
        } else if !down && self.down == Some(n) {
            self.down = None;
        }
    }

    pub fn get(&self, slot: u32) -> Option<Entry> {
        let slot = slot as usize;
        *self.slots.get(slot / KEYS)?.get(slot % KEYS)?
    }

    /// What the item in a slot stands for, if the character has one.
    pub fn item<'a>(&self, slot: u32, bag: &'a Bag) -> Option<&'a Item> {
        let Some(Entry::Item(kind)) = self.get(slot) else {
            return None;
        };
        bag.items.iter().find(|i| i.kind == kind)
    }

    fn set(&mut self, slot: usize, entry: Option<Entry>) {
        let Some(page) = self.slots.get_mut(slot / KEYS) else {
            return;
        };
        if entry.is_some() {
            page.iter_mut()
                .filter(|e| **e == entry)
                .for_each(|e| *e = None);
        }
        page[slot % KEYS] = entry;
    }

    /// What was put on it and what is to be used.
    pub fn mouse(&mut self, bag: &Bag, desktop: &mut Desktop) -> Option<Entry> {
        let here = |to: Option<(u16, Option<u16>)>| match to {
            Some((WINDOW, control)) => control.and_then(|c| c.checked_sub(SLOT)).map(usize::from),
            _ => None,
        };
        if let Some(Drop { item, from, to }) = desktop.dropped {
            let entry = match from {
                WINDOW => self.get(item),
                _ => dropped(item, from, bag),
            };
            let to_bar = matches!(to, Some((WINDOW, _)));
            // What comes from other windows is theirs.
            if to_bar && matches!(from, stock::ITEMS | stock::EQUIPMENT)
                || matches!(from, WINDOW | skills::WINDOW | EMOTIONS)
            {
                desktop.dropped = None;
            }
            let target = here(to).filter(|_| entry.is_some());
            if from == WINDOW && (target.is_some() || to.is_none()) {
                let other = target.and_then(|t| self.get(t as u32));
                self.set(item as usize, other);
            }
            if let Some(target) = target {
                self.set(target, entry);
            }
            if target.is_some() || from == WINDOW {
                self.changed = true;
            }
        }
        let key = self.pressed.take().map(|n| self.shown() * KEYS + n);
        match desktop.twice {
            Some((WINDOW, slot)) => {
                desktop.twice = None;
                self.get(slot)
            }
            Some((skills::WINDOW, item)) => {
                desktop.twice = None;
                let (id, level) = skills::dropped(item);
                Some(Entry::Skill(id, level))
            }
            _ => self.get(key? as u32),
        }
    }

    #[expect(clippy::too_many_arguments)]
    pub fn prepare(
        &self,
        bag: &Bag,
        stock: &mut Stock,
        learnt: &Learnt,
        desktop: &mut Desktop,
        (skills, icons): (&Skills, &mut Icons),
        tables: &Tables,
        (texts, loader): (&Texts, &Loader),
        (set, gesture): (usize, &mut dyn FnMut(u32) -> Slot),
    ) {
        if desktop.window(WINDOW).is_none() {
            desktop.put_behind(Window {
                id: WINDOW,
                at: (260, 17),
                twice: true,
                no_tabs: true,
                ..Default::default()
            });
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let extra = (0..2).filter(|&n| self.rows[n]).map(|n| n + 1);
        let rows: Vec<usize> = [self.shown()].into_iter().chain(extra).collect();
        window.size = (525, 40 + 38 * (rows.len() as i32 - 1));
        // `0x756060`
        window.handle = Some([0, 0, window.size.0, window.size.1]);
        let (mut art, mut over, mut controls) = (Vec::new(), Vec::new(), Vec::new());
        let part = |x, y, w, h| Sprite(Sheet::Frames, [x, y, w, h]);
        let high = window.size.1;
        art.push(Art::Stretch(part(38, 195, 1, 1), [41, 1, 42, high - 1]));
        let shown = self.shown();
        let mark = |n: usize, y| {
            let u = if n == 1 { 157 } else { 126 };
            let v = if shown == n { 185 } else { 175 };
            Art::Sprite(part(u, v, 31, 10), (474, y))
        };
        art.extend([mark(1, 5), mark(2, 18)]);
        for (row, &page) in rows.iter().enumerate() {
            let top = 2 + 38 * row as i32;
            if row > 0 {
                let line = [41, top - 1, 524, top];
                art.push(Art::Stretch(part(38, 195, 8, 1), line));
                art.push(mark(page, top + if page == 1 { 3 } else { 16 }));
            }
            for (n, entry) in self.slots[page].iter().enumerate() {
                let (x, y) = (42 + 36 * n as i32, top);
                let rect = [x, y, x + 36, y + 36];
                art.push(Art::Stretch(part(47, 195, 24, 24), rect));
                over.push(Art::Sprite(
                    Sprite(Sheet::Labels, [84 + 11 * n as i32, 12, 11, 8]),
                    (x, y),
                ));
                let slot = (page * KEYS + n) as u32;
                let mut shown = match *entry {
                    Some(Entry::Gesture(id)) => gesture(id),
                    Some(Entry::Skill(id, level)) => {
                        let skill = skills.get(&(id, level.max(1)));
                        let tint = if learnt.knows(id) { WHITE } else { HALF };
                        skill.map_or_else(Slot::default, |s| Slot {
                            picture: icons.get(s, loader).map(|(id, size)| (id, size, tint)),
                            level,
                            tip: skills::tip(s, level, texts),
                            ..Default::default()
                        })
                    }
                    Some(Entry::Item(kind)) => {
                        let item = bag.items.iter().find(|i| i.kind == kind);
                        let tint = if item.is_some() { WHITE } else { HALF };
                        let icon = stock.picture(kind, tables, loader);
                        let name = tables.items.get(&kind).map_or("", |r| &r.name);
                        Slot {
                            picture: icon.map(|(id, size)| (id, size, tint)),
                            count: item.map_or(0, |i| i.count),
                            tip: item.map_or(name.to_owned(), |i| stock::name(i, tables, texts)),
                            ..Default::default()
                        }
                    }
                    None => Slot::default(),
                };
                shown.item = entry.map(|_| slot);
                controls.push(Control {
                    id: SLOT + slot as u16,
                    rect,
                    kind: Kind::Slot(shown),
                });
            }
        }
        for (n, y) in [(0, 5), (1, 18)] {
            let u = [194, 184][n];
            let page =
                Control::button(PAGE + n as u16, [500, y, 10, 10], Sheet::Screenshot, (u, 0));
            controls.push(page.looks([0, 0, 0, 1, 0]));
            let u = if self.rows[n] { 88 } else { 48 };
            let row = Control::button(ROW + n as u16, [512, y, 10, 10], Sheet::Buttons, (u, 240));
            // One look is below the other, though 10 pixels further each.
            controls.push(row.looks([0, 1, 3, 2, 0]).across());
        }
        for (id, at, u) in [
            (PREVIOUS, [11, 23], 54),
            (NEXT, [11, 3], 40),
            (MACROS, [27, 23], 152),
        ] {
            let button = Control::button(id, [at[0], at[1], 14, 14], Sheet::Arrows, (u, 160));
            controls.push(button.looks([0, 1, 0, 3, 0]));
        }
        art.extend(number(set as i32 + 1));
        (window.art, window.over, window.controls) = (art, over, controls);
    }

    pub fn command(&mut self, (_, control): Command) {
        match control {
            PAGE | 2 => self.turn(control.into()),
            ROW | 4 => {
                let row = &mut self.rows[usize::from(control - ROW)];
                *row = !*row;
            }
            _ => {}
        }
    }
}

/// The number of the set: the digits are 8 pixels apart, one alone is in the middle (`0x7a2150`).
fn number(n: i32) -> Vec<Art> {
    let digit = |n: i32, x| {
        let u = if n == 0 { 87 } else { 7 + 8 * n };
        Art::Sprite(Sprite(Sheet::Part28, [u, 35, 8, 16]), (x, 7))
    };
    match n {
        ..10 => vec![digit(n, 29)],
        _ => vec![digit(n / 10 % 10, 25), digit(n % 10, 33)],
    }
}

/// An item in the bag that a slot stands for.
pub fn item(kind: u32, bag: &Bag) -> Option<u32> {
    let mut own = bag.items.iter();
    let own = own.find(|i| i.kind == kind && i.place < WORN && !bag.locks(i, TRANSFORMED));
    own.map(|i| i.id)
}

/// A line for each: page, key, what it is, its number and the level. Before there were macros it was saved like this.
pub fn read(text: &str) -> Slots {
    let mut slots = [[None; KEYS]; 3];
    for line in text.lines() {
        let words: Vec<_> = line.split(' ').collect();
        let (page, key, entry) = match words[..] {
            [page, key, "skill", id, level] => {
                let skill = id.parse().ok().zip(level.parse().ok());
                (page, key, skill.map(|(id, level)| Entry::Skill(id, level)))
            }
            [page, key, "item", kind] => (page, key, kind.parse().ok().map(Entry::Item)),
            [page, key, "gesture", id] => (page, key, id.parse().ok().map(Entry::Gesture)),
            _ => continue,
        };
        let place = page.parse::<usize>().ok().zip(key.parse::<usize>().ok());
        let page = place.and_then(|(page, key)| slots.get_mut(page)?.get_mut(key));
        if let Some(slot) = page {
            *slot = entry;
        }
    }
    slots
}

/// What was dragged out of another window.
pub fn dropped(item: u32, from: u16, bag: &Bag) -> Option<Entry> {
    match from {
        skills::WINDOW => {
            let (id, level) = skills::dropped(item);
            Some(Entry::Skill(id, level))
        }
        stock::ITEMS | stock::EQUIPMENT => {
            let item = bag.get(item).filter(|i| !bag.locks(i, TRANSFORMED));
            item.map(|i| Entry::Item(i.kind))
        }
        EMOTIONS => Some(Entry::Gesture(item)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_put_used_and_kept() {
        let (bag, mut desktop, mut bar) = (Bag::default(), Desktop::default(), Bar::default());
        let bolt = Entry::Skill(3001, 2);
        let mut drop = |bar: &mut Bar, item, from, to: Option<u16>| {
            let to = to.map(|slot| (WINDOW, Some(SLOT + slot)));
            desktop.dropped = Some(Drop { item, from, to });
            assert_eq!(bar.mouse(&bag, &mut desktop), None);
            assert!(desktop.dropped.is_none());
        };
        drop(&mut bar, skills::dragged(3001, 2), skills::WINDOW, Some(3));
        // The same is on a page once.
        drop(&mut bar, skills::dragged(3001, 2), skills::WINDOW, Some(5));
        assert_eq!((bar.slots[0][3], bar.slots[0][5]), (None, Some(bolt)));
        drop(&mut bar, skills::dragged(3006, 1), skills::WINDOW, Some(12));
        drop(&mut bar, 5, WINDOW, Some(12));
        assert_eq!(bar.slots[1][0], Some(bolt));
        assert_eq!(bar.slots[0][5], Some(Entry::Skill(3006, 1)));

        drop(&mut bar, 4504, EMOTIONS, Some(30));
        assert_eq!(bar.slots[2][6], Some(Entry::Gesture(4504)));
        bar.slots[2][11] = Some(Entry::Item(10_000_000));
        drop(&mut bar, 4504, EMOTIONS, Some(30));
        assert_eq!(bar.slots[2][6], Some(Entry::Gesture(4504)));
        assert!(std::mem::take(&mut bar.changed));
        let old = read("0 5 skill 3006 1\n2 6 gesture 4504\n9 1 item 5\n0 12 item 5\nx");
        assert_eq!((old[0][5], old[2][6]), (bar.slots[0][5], bar.slots[2][6]));
        assert_eq!(old.iter().flatten().flatten().count(), 2);
        bar.restore([2, 0, 1]);
        assert_eq!((bar.shown(), bar.kept()), (2, [2, 0, 1]));
        bar.restore([0; 3]);

        let mut press = |bar: &mut Bar, key| {
            bar.key(key, true);
            let used = bar.mouse(&bag, &mut desktop);
            bar.key(key, true);
            assert_eq!(bar.mouse(&bag, &mut desktop), None);
            bar.key(key, false);
            used
        };
        assert_eq!(press(&mut bar, 5), bar.slots[0][5]);
        bar.hold(true, true);
        assert_eq!(press(&mut bar, 0), Some(bolt));
        bar.hold(false, false);
        bar.turn(2);
        assert_eq!(press(&mut bar, 11), bar.slots[2][11]);
        bar.turn(2);
        assert_eq!(press(&mut bar, 11), None);
        desktop.dropped = Some(Drop {
            item: 5,
            from: WINDOW,
            to: None,
        });
        bar.mouse(&bag, &mut desktop);
        assert_eq!(bar.slots[0][5], None);
    }
}
