//! The shortcut bar: items and skills on F1 to F12.
//!
//! From eco.exe: the window `0x7d78c0` and `0x7d69d0`, putting something on it `0x7d72e0` and `0x7d5810`, using it `0x7d8140`,
//! its pages and keys `0x91aa50`, `0x7d7660` and `0x7d7690`.

use crate::actor::Loader;
use crate::bag::Bag;
use crate::info::Texts;
use crate::look::Tables;
use crate::skills::{self, Book, Icons};
use crate::social_ui::{EMOTIONS, SocialUi};
use crate::stock::{self, Stock};
use crate::ui::{Art, Command, Control, Desktop, Drop, Kind, Sheet, Slot, Sprite, Window};
use eco_assets::ssp::Skills;
use eco_protocol::item::{Item, TRANSFORMED, WORN};
use std::path::PathBuf;

pub const WINDOW: u16 = 0x1C2;

/// Of the buttons: the pages first, then the rows.
const PAGE: u16 = 1;
const ROW: u16 = 3;
const SLOT: u16 = 0x10;

const KEYS: usize = 12;
const WHITE: u32 = 0xFFFF_FFFF;
const HALF: u32 = 0x80FF_FFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// The kind of item.
    Item(u32),
    Skill(u16, u8),
    /// An emotion or a motion, see [`Gesture::key`](crate::words::Gesture::key).
    Gesture(u32),
}

#[derive(Default)]
pub struct Bar {
    slots: [[Option<Entry>; KEYS]; 3],
    /// The page that was chosen, and the one that a held key shows instead.
    page: usize,
    held: usize,
    /// The other two rows are open.
    rows: [bool; 2],
    /// The key that was pressed, and the one that is down.
    pressed: Option<usize>,
    down: Option<usize>,
    /// None until it was read.
    file: Option<PathBuf>,
}

impl Bar {
    /// Reads what was on it. The client keeps names, which several skills share in the English data, so this is a file of its own.
    /// TODO: one set of shortcuts and no macros, add them with their window.
    pub fn open(&mut self, file: PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            self.slots = read(&text);
        }
        self.file = Some(file);
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Err(e) = std::fs::write(file, write(&self.slots)) {
            eprintln!("the shortcuts cannot be saved: {e}");
        }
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

    fn get(&self, slot: u32) -> Option<Entry> {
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
                skills::WINDOW => {
                    let (id, level) = skills::dropped(item);
                    Some(Entry::Skill(id, level))
                }
                EMOTIONS => Some(Entry::Gesture(item)),
                stock::ITEMS | stock::EQUIPMENT => {
                    let item = bag.get(item).filter(|i| i.flags & TRANSFORMED == 0);
                    item.map(|i| Entry::Item(i.kind))
                }
                _ => None,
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
                self.save();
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
        book: &Book,
        desktop: &mut Desktop,
        (skills, icons): (&Skills, &mut Icons),
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
        social: &mut SocialUi,
    ) {
        if desktop.window(WINDOW).is_none() {
            desktop.put_behind(Window {
                id: WINDOW,
                at: (260, 17),
                bare: true,
                whole: true,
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
        let (mut art, mut over, mut controls) = (Vec::new(), Vec::new(), Vec::new());
        let frame = |u, w| Sprite(Sheet::Frames, [u, 195, w, 34]);
        for (row, &page) in rows.iter().enumerate() {
            let (top, high) = match row as i32 {
                0 => (0, 40),
                n => (2 + 38 * n, 38),
            };
            art.push(Art::Stretch(frame(0, 39), [0, top, 39, top + high]));
            let middle = Sprite(Sheet::Frames, [38, 195, 1, 1]);
            art.push(Art::Stretch(middle, [39, top, 517, top + high]));
            art.push(Art::Stretch(frame(39, 8), [517, top, 525, top + high]));
            let mark = |n: usize, on: bool, y| {
                let u = if n == 1 { 157 } else { 126 };
                let v = if on { 185 } else { 175 };
                Art::Sprite(Sprite(Sheet::Frames, [u, v, 31, 10]), (2, y))
            };
            if row == 0 {
                art.extend([mark(1, page == 1, 5), mark(2, page == 2, 18)]);
            } else {
                art.push(mark(page, false, top + 3));
            }
            for (n, entry) in self.slots[page].iter().enumerate() {
                let (x, y) = (42 + 36 * n as i32, if row == 0 { 2 } else { top });
                let rect = [x, y, x + 36, y + 36];
                art.push(Art::Stretch(Sprite(Sheet::Frames, [47, 195, 24, 24]), rect));
                over.push(Art::Sprite(
                    Sprite(Sheet::Labels, [84 + 11 * n as i32, 12, 11, 8]),
                    (x, y),
                ));
                let slot = (page * KEYS + n) as u32;
                let mut shown = match *entry {
                    Some(Entry::Skill(id, level)) => {
                        let skill = skills.get(&(id, level.max(1)));
                        let tint = if book.knows(id) { WHITE } else { HALF };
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
                    Some(Entry::Gesture(key)) => {
                        let gesture = tables.words.gesture(key);
                        gesture.map_or_else(Slot::default, |g| Slot {
                            picture: social.emblem(g.id, loader).map(|(id, at)| (id, at, WHITE)),
                            tip: g.name.clone(),
                            ..Default::default()
                        })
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
            controls.push(row.looks([0, 1, 0, 2, 0]).across());
        }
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

/// An item in the bag that a slot stands for.
pub fn item(kind: u32, bag: &Bag) -> Option<u32> {
    let own = bag.items.iter().find(|i| i.kind == kind && i.place < WORN);
    own.map(|i| i.id)
}

/// A line for each: page, key, what it is, its number and the level.
fn write(slots: &[[Option<Entry>; KEYS]; 3]) -> String {
    let all = slots.iter().flatten().enumerate();
    let lines = all.filter_map(|(n, entry)| {
        let (page, key) = (n / KEYS, n % KEYS);
        Some(match (*entry)? {
            Entry::Skill(id, level) => format!("{page} {key} skill {id} {level}\n"),
            Entry::Item(kind) => format!("{page} {key} item {kind}\n"),
            Entry::Gesture(id) => format!("{page} {key} gesture {id}\n"),
        })
    });
    lines.collect()
}

fn read(text: &str) -> [[Option<Entry>; KEYS]; 3] {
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
        let text = write(&bar.slots);
        assert!(
            text.starts_with(
                "0 5 skill 3006 1
"
            ),
            "{text}"
        );
        assert_eq!(read(&text), bar.slots);
        assert_eq!(
            read(
                "9 1 item 5
0 12 item 5
x"
            ),
            [[None; KEYS]; 3]
        );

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
