//! The window to make items out of others.
//!
//! From eco.exe: opening `0x7eec70`, places `0x7ef620`, list `0x7f0c50`, limits `0x7eee90`, counts `0x7f0b30`, drawing `0x7efcf0`.
//!
//! Not here: the experience that a backpack gives for it. No packet for that was ever seen.

use crate::bag::Bag;
use crate::look::Tables;
use crate::making::{Recipe, owned, stacks};
use crate::stock::{Deed, Shelf, as_new, cross};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CANCEL, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite, Window, text,
};
use eco_protocol::craft::{SYNTHESIS_CLOSED, synthesize};
use eco_protocol::item::{BODY, IDENTIFIED, WORN};
use std::collections::HashMap;

/// Not a number of the client, which gives it none.
pub const WINDOW: u16 = 0x13B5;

const UP: u16 = 0x1CE;
const DOWN: u16 = 0x1D4;
const RECIPE: u16 = 0x1DB;
const BAR: u16 = 0x61;

const ROWS: usize = 6;
const MOST: u32 = 999;
/// Making figures. What does not stack is told apart by its look.
const FIGURES: u16 = 2024;

const HEAD: u32 = 0xFF5A_280F;
/// Over what is not there.
const HALF: u32 = 0x80FF_FFFF;
/// Behind every item.
pub const FRAME: Sprite = Sprite(Sheet::Frames, [104, 0, 36, 36]);

/// What came of a click.
pub enum Used {
    Deeds(Vec<Deed>),
    /// The player wants to see this recipe.
    Recipe(u32),
}

struct Row {
    recipe: u32,
    /// Which look the material has, or 0.
    look: u32,
    chosen: u32,
    most: u32,
}

#[derive(Default)]
pub struct Synthesis {
    paid: bool,
    skill: u16,
    rows: Vec<Row>,
}

/// The look counts only for figures.
fn look(skill: u16, kind: u32, look: u32, tables: &Tables) -> u32 {
    if skill == FIGURES && !stacks(kind, tables) {
        look
    } else {
        0
    }
}

/// Whether the tool is there, or none is asked for.
fn equipped(recipe: &Recipe, bag: &Bag) -> bool {
    recipe.tool == 0 || owned(&bag.items, recipe.tool, 0, true) > 0
}

impl Synthesis {
    /// What can be made, from the last recipe to the first. One thing may be missing (`0x7f0c50`).
    fn list(&mut self, level: u8, bag: &Bag, tables: &Tables) {
        let recipes = tables.making.recipes.values().rev();
        let recipes = recipes.filter(|r| r.skill == self.skill && r.level <= level);
        self.rows.clear();
        for recipe in recipes {
            let asked = recipe.materials.iter().filter(|m| m.0 != 0);
            let there = asked
                .clone()
                .filter(|m| owned(&bag.items, m.0, 0, true) >= m.1);
            let (any, all) = (there.count(), asked.count());
            let tool = equipped(recipe, bag);
            let missing = all - any + usize::from(!tool);
            if missing > 1 || any == 0 && (recipe.tool == 0 || !tool) {
                continue;
            }
            let mut looks = Vec::new();
            let single = recipe.materials.iter().map(|m| m.0);
            let mut single = single.filter(|k| *k != 0 && !stacks(*k, tables));
            if let Some(kind) = single.next().filter(|_| self.skill == FIGURES) {
                // Only what can be used for it (`0x8c7e70`).
                let own = bag.items.iter().filter(|i| i.kind == kind && i.look != 0);
                let own =
                    own.filter(|i| i.flags & IDENTIFIED != 0 && (BODY..WORN).contains(&i.place));
                looks = own.map(|i| i.look).collect();
                looks.sort_unstable();
                looks.dedup();
            }
            if looks.is_empty() {
                looks.push(0);
            }
            self.rows.extend(looks.into_iter().map(|look| Row {
                recipe: recipe.id,
                look,
                chosen: 0,
                most: 0,
            }));
        }
    }

    fn cost(&self, tables: &Tables) -> u64 {
        let chosen = self.rows.iter().filter(|r| self.paid && r.chosen > 0);
        let price = |r: &Row| u64::from(tables.making.recipes[&r.recipe].price);
        chosen.map(price).sum()
    }

    /// How often each can be made: the rows share materials and gold. Gold is asked for once in a row (`0x7eee90`).
    fn limit(&mut self, bag: &Bag, tables: &Tables) {
        let recipes = &tables.making.recipes;
        let skill = self.skill;
        let needs = |row: &Row| {
            let of = row.look;
            let materials = recipes[&row.recipe].materials.into_iter();
            let materials = materials.filter(|m| m.0 != 0);
            materials.map(move |(kind, n)| ((kind, look(skill, kind, of, tables)), n))
        };
        let there = |(kind, look)| owned(&bag.items, kind, look, true);
        let used = loop {
            let mut used = HashMap::new();
            for row in &self.rows {
                for (key, n) in needs(row) {
                    *used.entry(key).or_insert(0) += n * row.chosen;
                }
            }
            // All that share something of which there is too little start again.
            let short =
                |row: &&mut Row| row.chosen > 0 && needs(row).any(|(k, _)| used[&k] > there(k));
            let mut over = self.rows.iter_mut().filter(short).peekable();
            if over.peek().is_none() {
                break used;
            }
            over.for_each(|row| row.chosen = 0);
        };
        let cost = self.cost(tables);
        for row in &mut self.rows {
            let most = needs(row).map(|(key, n)| {
                let others = used[&key] - n * row.chosen;
                (there(key) - others) / n.max(1)
            });
            row.most = most.min().unwrap_or(0).min(MOST);
            let price = u64::from(recipes[&row.recipe].price);
            if self.paid && price > 0 && row.chosen == 0 && cost + price > bag.gold {
                row.most = 0;
            }
        }
    }

    /// Opens the window, or says why not, which the server also has to know (`0x7eec70`).
    pub fn open(
        &mut self,
        (skill, level, paid): (u16, u8, bool),
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Option<&'static str> {
        if desktop.window(WINDOW).is_some() {
            desktop.show(WINDOW);
            return None;
        }
        if shelf.bag.items.len() >= 100 {
            return Some("GAME_SYNTHE_FULL_ITEM");
        }
        (self.skill, self.paid) = (skill, paid);
        self.list(level, shelf.bag, shelf.tables);
        if self.rows.is_empty() {
            return Some("GAME_SYNTHE_HAVENT_ITEM");
        }
        self.limit(shelf.bag, shelf.tables);
        let size = (if paid { 627 } else { 547 }, 370);
        desktop.open(Window {
            id: WINDOW,
            at: ((desktop.size.0 - size.0) / 2, (desktop.size.1 - size.1) / 2),
            size,
            title: Some(shelf.texts.get("GAME_SYNTHE_TITLE").to_owned()),
            ..Default::default()
        });
        None
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let open = desktop.take(WINDOW);
        open.map(|_| Deed::Send(SYNTHESIS_CLOSED.to_vec()))
    }

    pub fn command(
        &mut self,
        control: u16,
        desktop: &mut Desktop,
        bag: &Bag,
        tables: &Tables,
    ) -> Used {
        let first = desktop.window(WINDOW).map_or(0, |w| w.scrolled(BAR));
        let row = |from: u16| first + usize::from(control - from);
        match control {
            UP..DOWN | DOWN..RECIPE => {
                let up = control < DOWN;
                if let Some(row) = self.rows.get_mut(row(if up { UP } else { DOWN })) {
                    row.chosen = match (up, row.chosen) {
                        (true, n) if n < row.most => n + 1,
                        (true, _) => 0,
                        (false, 0) => row.most,
                        (false, n) => n - 1,
                    };
                }
                self.limit(bag, tables);
                Used::Deeds(Vec::new())
            }
            RECIPE..=0x1E0 => match self.rows.get(row(RECIPE)) {
                Some(row) => Used::Recipe(row.recipe),
                None => Used::Deeds(Vec::new()),
            },
            OK => {
                let chosen = self.rows.iter().filter(|r| r.chosen > 0);
                let chosen: Vec<_> = chosen
                    .map(|r| (r.recipe, r.look, r.chosen as u16))
                    .collect();
                let make = (!chosen.is_empty()).then(|| Deed::Send(synthesize(&chosen)));
                Used::Deeds(make.into_iter().chain(self.close(desktop)).collect())
            }
            _ => Used::Deeds(self.close(desktop).into_iter().collect()),
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        self.limit(shelf.bag, shelf.tables);
        let first = window
            .scrolled(BAR)
            .min(self.rows.len().saturating_sub(ROWS));
        let (right, bottom) = window.size;
        let button = |id, at, u| Control::button(id, at, Sheet::Buttons, (u, 0));
        let any = self.rows.iter().any(|r| r.chosen > 0);
        let bar = right - 20;
        let mut controls = vec![
            button(OK, [170, 343, 56, 16], 0).when(any),
            button(CANCEL, [258, 343, 56, 16], 56),
            cross(right),
            Control {
                id: BAR,
                rect: [bar, 38, bar + 16, 320],
                kind: Kind::Scroll {
                    rows: self.rows.len(),
                    view: ROWS,
                    first,
                },
            },
        ];
        let head = |u, v, w, x| Art::Sprite(Sprite(Sheet::Labels, [u, v, w, 12]), (x, 24));
        let mut art = vec![
            head(0, 192, 96, 9),
            head(96, 192, 96, 333),
            head(0, 204, 72, 401),
        ];
        let small = |at, line: String, color, how| text(painter, at, Font::Small, line, color, how);
        let money = |n: u64| {
            shelf
                .texts
                .get("GAME_SYNTHE_NEED_MONEY")
                .replace("%6d", &format!("{n:6}"))
        };
        if self.paid {
            art.push(head(72, 144, 72, 490));
            art.push(Art::Light([
                right - 98,
                bottom - 40,
                right - 21,
                bottom - 5,
            ]));
            let at = [right - 92, bottom - 32, 65, 20];
            art.push(Art::Light([at[0], at[1], at[0] + 65, at[1] + 20]));
            art.push(small(at, money(self.cost(shelf.tables)), BROWN, At::Middle));
            let label = shelf.texts.get("GAME_SYNTHE_TOTAL_PRICE").to_owned();
            art.push(small([at[0] - 70, at[1], 65, 20], label, HEAD, At::Middle));
        }
        for (n, row) in self.rows.iter().skip(first).take(ROWS).enumerate() {
            let (n, y) = (n as u16, 75 + 49 * n as i32);
            let recipe = &shelf.tables.making.recipes[&row.recipe];
            art.push(Art::Light([7, y - 39, 333, y + 3]));
            for (k, (kind, need)) in recipe.materials.into_iter().enumerate() {
                let x = 80 * k as i32;
                let look = if k == 0 { row.look } else { 0 };
                let there = owned(&shelf.bag.items, kind, 0, true) >= need;
                controls.push(place(kind, look, there, (10 + x, y - 36), shelf));
                let at = [52 + x + k as i32, y - 30, 31, 24];
                art.push(Art::Light([at[0], at[1], at[0] + 31, at[1] + 24]));
                if kind != 0 && need * row.chosen > 0 {
                    let count = format!("{:2}", need * row.chosen);
                    art.push(small(at, count, BROWN, At::Middle));
                }
            }
            let tool = equipped(recipe, shelf.bag);
            controls.push(place(recipe.tool, 0, tool, (346, y - 36), shelf));
            art.push(Art::Light([395, y - 37, 460, y + 1]));
            art.push(Art::Light([401, y - 31, 437, y - 5]));
            let count = format!("{:2}", row.chosen);
            art.push(small([401, y - 31, 36, 26], count, BROWN, At::Middle));
            if self.paid {
                art.push(Art::Light([470, y - 37, 540, y + 1]));
                art.push(Art::Light([476, y - 29, 534, y - 7]));
                let price = money(recipe.price.into());
                art.push(small([476, y - 29, 58, 22], price, BROWN, At::Middle));
            }
            let on = tool && row.most > 0;
            // One look below the other, at a distance of their height.
            let step = |id, top, u| {
                let at = [441, y - top, 14, 8];
                let arrow = Control::button(id, at, Sheet::Buttons, (u, 206));
                arrow.looks([0, 1, 4, 3, 0]).when(on)
            };
            controls.push(step(UP + n, 27, 224));
            controls.push(step(DOWN + n, 17, 238));
            let x = if self.paid { 546 } else { 466 };
            let about = Control::button(RECIPE + n, [x, y - 36, 53, 35], Sheet::Part38, (50, 186));
            controls.push(about.looks([11, 0, 11, 1, 10]));
        }
        window.art = art;
        window.refill(controls);
    }
}

/// An item in its frame, half to be seen if it is `missing`. Its number is the kind.
pub fn place(kind: u32, look: u32, there: bool, (x, y): (i32, i32), shelf: &mut Shelf) -> Control {
    let mut slot = Slot::default();
    if kind != 0 {
        let mut item = as_new(kind, shelf.tables);
        (item.look, item.count) = (look, 1);
        slot = shelf.slot(&item, true);
        slot.item = Some(kind);
        if let (false, Some(picture)) = (there, &mut slot.picture) {
            picture.2 = HALF;
        }
    }
    slot.frame = Some(FRAME);
    Control {
        id: 0,
        rect: [x, y, x + 36, y + 36],
        kind: Kind::Slot(slot),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::Item;
    use std::path::Path;

    fn bag(items: &[(u32, u16)], gold: u64, tables: &Tables) -> Bag {
        let items = items.iter().zip(1..).map(|(&(kind, count), id)| Item {
            id,
            count,
            place: BODY,
            ..as_new(kind, tables)
        });
        let mut bag = Bag::default();
        (bag.items, bag.gold) = (items.collect(), gold);
        bag
    }

    #[test]
    fn rows_share_what_there_is() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let recipes = &tables.making.recipes;
        assert_eq!(recipes.len(), 1751);
        // Two recipes of a skill that want the same.
        let pairs = recipes.values().flat_map(|a| {
            let same = recipes.values().filter(move |b| {
                let one = a.materials[1].0 == 0 && b.materials[1].0 == 0;
                (a.id, a.skill, a.materials[0].0) < (b.id, b.skill, b.materials[0].0)
                    && (a.skill, a.materials[0].0) == (b.skill, b.materials[0].0)
                    && one
                    && a.tool == b.tool
                    && a.price > 0
                    && b.price > 0
            });
            same.map(move |b| (a, b))
        });
        let (a, b) = pairs.into_iter().next().unwrap();
        let (kind, need) = a.materials[0];
        let count = need * 2 + b.materials[0].1;
        let gold = u64::from(a.price + b.price);
        let mut own = bag(&[(kind, count as u16), (a.tool, 1)], gold, &tables);
        let mut window = Synthesis {
            skill: a.skill,
            paid: true,
            rows: Vec::new(),
        };
        window.list(a.level.max(b.level), &own, &tables);
        let at = |w: &Synthesis, id| w.rows.iter().position(|r| r.recipe == id).unwrap();
        let (first, second) = (at(&window, a.id), at(&window, b.id));
        assert!(first > second, "from the last to the first");
        window.limit(&own, &tables);
        assert_eq!(window.rows[first].most, count / need);
        window.rows[first].chosen = 2;
        window.limit(&own, &tables);
        assert_eq!(window.rows[second].most, 1, "{} {}", a.id, b.id);
        window.rows[second].chosen = 1;
        window.limit(&own, &tables);
        assert_eq!(window.cost(&tables), gold, "once for a row");
        assert_eq!(window.rows[first].chosen, 2);
        // Less of it: both start again.
        own.items[0].count -= 1;
        window.limit(&own, &tables);
        assert_eq!(
            (window.rows[first].chosen, window.rows[second].chosen),
            (0, 0)
        );
        // Without gold nothing goes.
        own.gold = 0;
        window.limit(&own, &tables);
        assert_eq!(window.rows[first].most, 0);
        window.paid = false;
        window.limit(&own, &tables);
        assert!(window.rows[first].most > 0);
    }

    #[test]
    fn one_thing_may_be_missing() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let recipes = tables.making.recipes.values();
        let two = |r: &&Recipe| {
            let used = r.materials.iter().filter(|m| m.0 != 0);
            used.count() == 2 && r.skill != FIGURES
        };
        let with = |tool: bool| recipes.clone().filter(two).find(|r| (r.tool != 0) == tool);
        let shown = |recipe: &Recipe, items: &[(u32, u32)]| {
            let items: Vec<_> = items.iter().map(|i| (i.0, i.1 as u16)).collect();
            let mut window = Synthesis {
                skill: recipe.skill,
                ..Default::default()
            };
            window.list(recipe.level, &bag(&items, 0, &tables), &tables);
            window.rows.iter().any(|r| r.recipe == recipe.id)
        };
        let recipe = with(false).unwrap();
        let [one, two, ..] = recipe.materials;
        assert!(shown(recipe, &[one, two]) && shown(recipe, &[two]));
        assert!(!shown(recipe, &[]));
        let recipe = with(true).unwrap();
        let ([one, two, ..], tool) = (recipe.materials, (recipe.tool, 1));
        assert!(shown(recipe, &[one, two]) && shown(recipe, &[one, tool]));
        assert!(!shown(recipe, &[one]) && !shown(recipe, &[tool]));
    }

    #[test]
    fn a_figure_has_the_looks_of_what_is_there() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let single = |k: &u32| *k != 0 && !stacks(*k, &tables);
        let mut figures = tables
            .making
            .recipes
            .values()
            .filter(|r| r.skill == FIGURES);
        let found = figures.find_map(|r| Some((r, r.materials.iter().map(|m| m.0).find(single)?)));
        let (recipe, kind) = found.unwrap();
        let mut own = bag(&[(kind, 1); 3], 0, &tables);
        for (item, look) in own.items.iter_mut().zip(5..) {
            item.look = look;
        }
        own.items[1].place = WORN;
        own.items[2].flags &= !IDENTIFIED;
        let mut window = Synthesis {
            skill: FIGURES,
            ..Default::default()
        };
        window.list(recipe.level, &own, &tables);
        let rows = window.rows.iter().filter(|r| r.recipe == recipe.id);
        assert_eq!(rows.map(|r| r.look).collect::<Vec<_>>(), [5]);
    }
}
