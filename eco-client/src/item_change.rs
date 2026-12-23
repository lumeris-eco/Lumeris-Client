//! Items that turn into others, with the button for that in the item information.
//!
//! From eco.exe: the button `0x742e30`, which changes there are `0x74c710` and `0x95a5b0`, the file `0x8f5bbe`, the list `0x74ca50`
//! to `0x74df90`, the packets `0x819aa0`, `0x85b760`, `0x85b820` and `0x85b6f0`.
//!
//! Changes that take several items go on in [`crate::fusion`].

use crate::bag::Bag;
use crate::fusion::{self, Fusion};
use crate::item_info::INFO;
use crate::look::{self, number};
use crate::rows::{Line, List};
use crate::stock::{Deed, Shelf, as_new, cross, name};
use crate::text::BROWN;
use crate::ui::{CANCEL, Command, Control, Desktop, Kind, OK, Painter, Sheet, Window};
use eco_protocol::item::{self, BODY, BROKEN, EXCHANGEABLE, Item, TRANSFORMED};
use std::collections::HashMap;

pub const WINDOW: u16 = 0x2008;
/// In the item information.
const CHANGE: u16 = 0x61;
const BAR: u16 = 0x2009;
/// Column of what can change.
const CHANGES: usize = 24;

/// Changes and what comes of them, by the items that they take, and those items by the change.
#[derive(Default)]
pub struct Changes(HashMap<u32, Vec<(u32, u32)>>, HashMap<u32, Vec<u32>>);

impl Changes {
    pub fn read(rows: &[Vec<String>]) -> Self {
        let mut all = Self::default();
        let starts = |r: &Vec<String>| r.first().is_some_and(|c| c == "TRANSFORM");
        for change in rows.chunk_by(|_, next| !starts(next)) {
            // More rows are more items that it takes together.
            if let [first, sources @ ..] = change
                && starts(first)
            {
                let to = (number(first, 1), number(first, 2));
                let sources: Vec<_> = sources.iter().map(|s| number(s, 0)).collect();
                for source in &sources {
                    all.0.entry(*source).or_default().push(to);
                }
                all.1.insert(to.0, sources);
            }
        }
        all
    }

    pub fn sources(&self, change: u32) -> &[u32] {
        self.1.get(&change).map_or(&[], Vec::as_slice)
    }

    /// Those of an item. `fusion`: only the ones that take several items, or only the others.
    fn of(&self, item: u32, fusion: Option<bool>) -> Vec<(u32, u32)> {
        let all = self.0.get(&item).into_iter().flatten().copied();
        let fits = |c: &(u32, u32)| fusion.is_none_or(|f| f == (self.sources(c.0).len() > 1));
        all.filter(fits).collect()
    }
}

pub fn button(item: &Item, row: &look::Item, bag: &Bag) -> Option<Control> {
    let shown = row.column(CHANGES) == 1 || item.flags & EXCHANGEABLE != 0;
    let mut button = Control::button(CHANGE, [234, 30, 56, 16], Sheet::Part22, (200, 0));
    if let Kind::Button { enabled, .. } = &mut button.kind {
        *enabled = bag.get(item.id).is_some() && !bag.locks(item, TRANSFORMED);
    }
    shown.then_some(button)
}

/// The client closes both when an answer comes, which not every server sends.
fn close(desktop: &mut Desktop) {
    desktop.close(WINDOW);
    desktop.close(INFO);
}

/// The item that the list is for, the row that is chosen, and which changes it has.
#[derive(Default)]
pub struct Change {
    item: u32,
    chosen: Option<usize>,
    fusion: Option<bool>,
    pub together: Fusion,
}

impl Change {
    /// Whether the button was one of these, and what it does.
    pub fn command(
        &mut self,
        (window, control): Command,
        shown: Option<u32>,
        busy: bool,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Option<Vec<Deed>> {
        let (bag, texts, tables) = (shelf.bag, shelf.texts, shelf.tables);
        let line = |name: &str| {
            let text = texts.get(&format!("GAME_ITEMTRANS_ERROR{name}"));
            Some(vec![Deed::Line(text.to_owned())])
        };
        let changes = &tables.more.changes;
        if fusion::WINDOWS.contains(&window) {
            let row = fusion::chosen((window, control), desktop);
            if let Some((row @ 0..=1, item)) = row.zip(bag.get(self.item)) {
                return Some(self.begin(item, Some(row == 1), desktop, shelf));
            }
            let packet = self.together.command((window, control), desktop);
            return Some(packet.map(Deed::Send).into_iter().collect());
        }
        if window == WINDOW {
            let change = bag
                .get(self.item)
                .zip(self.chosen.filter(|_| control == OK));
            let Some((item, n)) = change else {
                desktop.close(WINDOW);
                return Some(Vec::new());
            };
            let all = changes.of(item.kind, self.fusion);
            let to = *all.get(n)?;
            return Some(self.start(to, item, desktop, shelf));
        }
        if (window, control) != (INFO, CHANGE) {
            return None;
        }
        let item = shown.and_then(|id| bag.get(id)).filter(|i| i.place == BODY);
        let partner = |i: &Item| {
            let row = tables.items.get(&i.kind);
            row.is_some_and(|r| matches!(r.class, 0x54..=0x58))
        };
        match item {
            _ if busy => line("_EVENT"),
            None => line("_NOTBODY"),
            Some(i) if i.flags & EXCHANGEABLE != 0 => {
                close(desktop);
                Some(vec![Deed::Send(item::change_back(i.id))])
            }
            Some(_) if bag.items.iter().filter(|i| i.place == BODY).count() >= 100 => {
                line("_ITEMOVER")
            }
            Some(i) if i.flags & BROKEN != 0 && partner(i) => line("_DORMANCY"),
            Some(i) if i.flags & BROKEN != 0 => line("_TROUBLE"),
            Some(i) => Some(self.begin(i, None, desktop, shelf)),
        }
    }

    /// `0x74c710`
    fn begin(
        &mut self,
        item: &Item,
        fusion: Option<bool>,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Vec<Deed> {
        let texts = shelf.texts;
        let changes = &shelf.tables.more.changes;
        (self.item, self.chosen, self.fusion) = (item.id, None, fusion);
        match changes.of(item.kind, fusion)[..] {
            // The list opens and closes at once, for it is empty.
            [] => {
                desktop.close(INFO);
                let line = texts.get("GAME_ITEMTRANS_ERROR_NOTLIST");
                return vec![Deed::Line(line.to_owned())];
            }
            [change] => return self.start(change, item, desktop, shelf),
            _ => desktop.close(INFO),
        }
        let some = |f| !changes.of(item.kind, Some(f)).is_empty();
        if fusion.is_none() && some(true) && some(false) {
            fusion::ask(desktop, texts);
            return Vec::new();
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: WINDOW,
            at: ((w - 320) / 2, (h - 295) / 2),
            size: (320, 295),
            plain: true,
            title: Some(texts.get("GAME_TRANSLIST_TITTLE").to_owned()),
            ..Default::default()
        });
        Vec::new()
    }

    /// `0x74de40`
    fn start(
        &mut self,
        to: (u32, u32),
        item: &Item,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Vec<Deed> {
        close(desktop);
        let changes = &shelf.tables.more.changes;
        if changes.sources(to.0).len() > 1 {
            self.together = Fusion::open(to, item, changes, desktop, shelf.texts);
            return Vec::new();
        }
        vec![Deed::Send(item::change(to.0, &[item.id]))]
    }

    /// What was clicked in the list.
    pub fn mouse(&mut self, desktop: &mut Desktop) {
        desktop.dropped.take_if(|d| d.from == WINDOW);
        let once = desktop.once.take_if(|(window, _)| *window == WINDOW);
        let twice = desktop.twice.take_if(|(window, _)| *window == WINDOW);
        if let Some((_, row)) = twice.or(once) {
            self.chosen = Some(row as usize);
        }
    }

    /// The list (`0x74cbf0`).
    pub fn prepare(&self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let active = desktop.active() == Some(WINDOW);
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (bag, tables) = (shelf.bag, shelf.tables);
        let kind = bag.get(self.item).map_or(0, |i| i.kind);
        let changes = tables.more.changes.of(kind, self.fusion);
        let button = |id, x, u| Control::button(id, [x, 266, 56, 16], Sheet::Buttons, (u, 0));
        let ok = button(OK, 100, 0).when(self.chosen.is_some());
        let mut controls = vec![ok, button(CANCEL, 200, 56), cross(320)];
        window.art.clear();
        let list = List {
            at: [4, 20, 292, 241],
            rows: changes.len(),
            first: window.scrolled(BAR),
            shift: 2,
            bar: (BAR, 300),
            active,
        };
        let line = |row: usize| {
            let item = as_new(changes[row].1, tables);
            Line {
                id: row as u32,
                slot: shelf.slot(&item, true),
                name: name(&item, tables, shelf.texts),
                color: BROWN,
                dim: false,
            }
        };
        let out = (&mut window.art, &mut controls);
        list.fill(out, painter, |row| self.chosen == Some(row), line);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::info::Texts;
    use crate::look::Tables;
    use crate::ui::CLOSE;
    use std::path::Path;

    #[test]
    fn an_item_changes_and_back() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let changes = &tables.more.changes.0;
        let single = |c: &(u32, u32)| tables.more.changes.sources(c.0).len() == 1;
        let fits = |c: &(&u32, &Vec<_>), n| c.1.len() == n && c.1.iter().all(single);
        let take = |n: usize| *changes.iter().find(|c| fits(c, n)).unwrap().0;
        assert!(changes.values().all(|c| c.len() <= 6));
        let (one, two) = (take(1), take(2));

        let mut change = Change::default();
        let mut desktop = Desktop::default();
        let mut stock = Default::default();
        let loader = crate::actor::Loader::start(data.to_owned());
        let row = |n: u16| (WINDOW, 0x20 + n);
        let mut press = |kind, flags, command: Command, busy| {
            if let (WINDOW, Some(n)) = (command.0, command.1.checked_sub(0x20)) {
                desktop.once = Some((WINDOW, n.into()));
                change.mouse(&mut desktop);
                return None;
            }
            let mut bag = Bag::default();
            let (id, place) = (7, BODY);
            let item = as_new(kind, &tables);
            bag.items.push(Item {
                id,
                place,
                flags,
                ..item
            });
            let shelf = Shelf {
                bag: &bag,
                stock: &mut stock,
                tables: &tables,
                texts: &texts,
                loader: &loader,
                wearer: Default::default(),
            };
            let deeds = change.command(command, Some(7), busy, &mut desktop, &shelf);
            deeds.map(|d| match d.into_iter().next() {
                Some(Deed::Send(packet)) => Ok(packet),
                Some(Deed::Line(line)) => Err(line),
                _ => Err(String::new()),
            })
        };
        let button = (INFO, CHANGE);
        let packet = |kind, n: usize| Some(Ok(item::change(changes[&kind][n].0, &[7])));
        assert_eq!(press(one, 1, button, false), packet(one, 0));
        assert_eq!(press(two, 1, button, false), Some(Err(String::new())));
        let list = |control| (WINDOW, control);
        assert_eq!(press(two, 1, row(1), false), None);
        assert_eq!(press(two, 1, list(OK), false), packet(two, 1));
        // The cross chooses nothing, so that nothing can be sent after it.
        press(two, 1, button, false);
        press(two, 1, list(CLOSE), false);
        assert_eq!(press(two, 1, list(OK), false), Some(Err(String::new())));
        // Nothing can come of it.
        let nothing = texts.get("GAME_ITEMTRANS_ERROR_NOTLIST").to_owned();
        let potion = press(10_000_102, 1, button, false);
        assert_eq!(potion, Some(Err(nothing)));
        let back = Some(Ok(item::change_back(7)));
        assert_eq!(press(one, EXCHANGEABLE, button, false), back);
        let refused = texts.get("GAME_ITEMTRANS_ERROR_EVENT").to_owned();
        assert_eq!(press(one, 1, button, true), Some(Err(refused)));
        assert_eq!(press(one, 1, (INFO, 1), false), None);
    }
}
