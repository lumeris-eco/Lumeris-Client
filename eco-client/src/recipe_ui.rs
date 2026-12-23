//! The catalogue of recipes, the window to search in it, and the window about one recipe.
//!
//! From eco.exe: the catalogue `0x7b1be0`, `0x7b1f60`, `0x7b2bd0`, `0x7b2d80`, `0x7b2fd0`, `0x7b40f0`, `0x7b1940`, the search
//! `0x7b1ca0`, `0x7b3720` and `0x7b3970`, one recipe `0x7b52d0`, `0x7b54a0`, `0x7b65a0`, `0x7b6ea0`, `0x7b6120` and `0x7b6450`.

use crate::making::{self, Entry, Made, Recipe, known, owned, search};
use crate::rows::{Line, List, MISSING, STEP, icon};
use crate::skills::{Icons, Learnt, tip};
use crate::stock::{Shelf, as_new, cross};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Slot,
    Sprite, Window, text,
};
use eco_assets::ssp::Skill;
use std::collections::HashMap;

pub const CATALOGUE: u16 = 0x76C;
pub const SEARCH: u16 = 0x55A;
pub const RECIPE: u16 = 0x6F5;
pub const WINDOWS: [u16; 3] = [CATALOGUE, SEARCH, RECIPE];

const MODES: [u16; 2] = [0x779, 0x77A];
const GROUPS: u16 = 0x772;
const KINDS: u16 = 0x77B;
/// Not numbers of the client.
const LEVEL: [u16; 2] = [0x780, 0x781];
const PAGE: [u16; 2] = [0x782, 0x783];
const NEXT: [u16; 2] = [0x700, 0x701];
const WORDS: u16 = 0x10;
const BAR: u16 = 0x61;

const PAGE_ROWS: usize = 50;
const HEAD: u32 = 0xFF5A_280F;
const GREEN: u32 = 0xFF00_AA00;
const GREY: u32 = 0xFF5F_5F5F;
const RED: u32 = 0xFFFF_0033;
const ORANGE: u32 = 0xFFFF_9933;
/// Over the picture of what is not there.
const HALF: u32 = 0x80FF_FFFF;
/// Across a window.
const LINE: Sprite = Sprite(Sheet::Frames, [16, 84, 16, 16]);

/// What the player wants besides.
#[derive(Debug, PartialEq, Eq)]
pub enum Wish {
    None,
    /// A list to choose a group from, or what to search for.
    Choose(Vec<String>),
    /// A box with this text.
    Say(&'static str),
}

#[derive(Default)]
struct Catalogue {
    group: usize,
    /// From 0, as is the page.
    level: u8,
    page: usize,
    /// It shows what was searched for instead of a group, and whether that is what a recipe needs.
    search: bool,
    material: bool,
    /// What the list is for.
    found: Option<u32>,
    entries: Vec<Entry>,
    chosen: Option<usize>,
}

#[derive(Default)]
pub struct RecipeUi {
    pub made: Made,
    catalogue: Catalogue,
    /// Items with the text in their name, and the one that is chosen.
    hits: (Vec<u32>, Option<usize>),
    /// Recipes for one item, and which of them shows.
    recipes: (Vec<u32>, usize),
}

/// Parts of 100, with one place after the point, and dots if there are more (`0x7b6ea0`).
fn percent(rate: u32, all: u32) -> String {
    let (rate, all) = (u64::from(rate) * 1000, u64::from(all.max(1)));
    let (whole, tenth) = (rate / all / 10, rate / all % 10);
    match (rate % all, tenth) {
        (0, 0) => format!("{whole}%"),
        (0, _) => format!("{whole}.{tenth}%"),
        _ => format!("{whole}.{tenth}...%"),
    }
}

/// Back and on again, beside a number. Where they are is a guess, for the pager `0x688210` places them itself.
fn pager(ids: [u16; 2], [x, y]: [i32; 2], w: i32, (page, pages): (usize, usize)) -> [Control; 2] {
    let on = [page > 0, page + 1 < pages];
    [0, 1].map(|i| {
        let at = [x + i as i32 * (w - 16), y, 16, 16];
        let button = Control::button(ids[i], at, Sheet::Part23, (32 * i as i32, 240));
        button.looks([0, 40, 0, 0, 0]).when(on[i])
    })
}

fn line(y: i32, w: i32) -> Art {
    Art::Stretch(LINE, [1, y, w - 1, y + 16])
}

fn put(painter: &Painter, at: [i32; 4], words: &str, color: u32) -> Art {
    text(painter, at, Font::Small, words, color, At::Middle)
}

/// Head of a part of a window, from its left edge.
fn head(painter: &Painter, (x, y): (i32, i32), words: &str) -> Art {
    text(painter, [x, y, 0, 0], Font::Small, words, HEAD, At::Left)
}

impl Catalogue {
    fn fill(&mut self, made: &Made, tables: &making::Tables) {
        self.entries = match (self.search, self.found) {
            (false, _) => making::catalogue(self.group, self.level + 1, made, tables),
            (true, Some(kind)) => making::found(kind, self.material, made, tables),
            _ => Vec::new(),
        };
        self.chosen = None;
        self.page = self.page.min(self.pages() - 1);
    }

    fn pages(&self) -> usize {
        self.entries.len().div_ceil(PAGE_ROWS).max(1)
    }

    fn shown(&self) -> &[Entry] {
        let rest = &self.entries[(self.page * PAGE_ROWS).min(self.entries.len())..];
        &rest[..rest.len().min(PAGE_ROWS)]
    }
}

impl RecipeUi {
    /// New marks, for the list too.
    pub fn refresh(&mut self, tables: &making::Tables) {
        self.catalogue.fill(&self.made, tables);
    }

    /// The catalogue in the middle, or in front if it is there (`0x7b1be0`).
    pub fn open(&mut self, desktop: &mut Desktop, shelf: &Shelf) {
        if desktop.window(CATALOGUE).is_some() {
            return desktop.show(CATALOGUE);
        }
        self.catalogue = Catalogue::default();
        self.refresh(shelf.tables);
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: CATALOGUE,
            at: ((w - 270) / 2, (h - 520) / 2),
            size: (270, 520),
            title: Some(shelf.texts.get("GAME_RECIPE_LIST_TITLE").to_owned()),
            ..Default::default()
        });
    }

    /// All recipes for an item, or those of the catalogue `within` a group and a level (`0x7b6450`). `recipe`: the first
    /// that shows.
    pub fn show(
        &mut self,
        kind: u32,
        recipe: Option<u32>,
        within: Option<(usize, u8)>,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) {
        let recipes = shelf.tables.making.of(kind, within);
        if recipes.is_empty() {
            return;
        }
        let first = recipes.iter().position(|r| Some(*r) == recipe);
        self.recipes = (recipes, first.unwrap_or(0));
        if desktop.window(RECIPE).is_some() {
            return desktop.show(RECIPE);
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: RECIPE,
            at: ((w - 285) / 2, (h - 625) / 2),
            size: (285, 625),
            title: Some(shelf.texts.get("GAME_RECIPE_TITLE").to_owned()),
            ..Default::default()
        });
    }

    pub fn close(&mut self, desktop: &mut Desktop) {
        WINDOWS.into_iter().for_each(|window| desktop.close(window));
    }

    /// From the list that [`Wish::Choose`] asks for.
    pub fn choose(&mut self, n: usize, tables: &making::Tables) {
        let catalogue = &mut self.catalogue;
        if catalogue.search {
            (catalogue.material, catalogue.found) = (n == 1, None);
        } else {
            (catalogue.group, catalogue.level) = (n, 0);
        }
        catalogue.page = 0;
        self.refresh(tables);
    }

    fn found(&mut self, kind: Option<u32>, tables: &making::Tables) {
        (self.catalogue.found, self.catalogue.page) = (kind, 0);
        self.refresh(tables);
    }

    fn typed(&mut self, desktop: &mut Desktop, shelf: &Shelf) -> Wish {
        let window = desktop.window(CATALOGUE);
        let input = window.and_then(|w| match &w.control(WORDS)?.kind {
            Kind::Input(input) => Some(input.text()),
            _ => None,
        });
        let Some(words) = input.filter(|w| !w.is_empty()) else {
            return Wish::None;
        };
        let tables = shelf.tables;
        let hits = search(&words, self.catalogue.material, tables);
        // The very name of an item needs no choice (`0x951e10`).
        let same = hits.iter().find(|k| tables.items[k].name == words);
        if let Some(kind) = same {
            self.found(Some(*kind), tables);
            return Wish::None;
        }
        if hits.is_empty() {
            self.found(Some(0), tables);
            return Wish::Say("GAME_RECIPE_SEARCH_ERR");
        }
        self.hits = (hits, None);
        let (w, h) = desktop.size;
        desktop.close(SEARCH);
        desktop.open(Window {
            id: SEARCH,
            plain: true,
            at: ((w - 300) / 2, (h - 264) / 2),
            size: (300, 264),
            title: Some(shelf.texts.get("GAME_RECIPE_SEARCH_WND").to_owned()),
            ..Default::default()
        });
        Wish::None
    }

    fn take_hit(&mut self, desktop: &mut Desktop, tables: &making::Tables) {
        if let Some(kind) = self.hits.1.and_then(|n| self.hits.0.get(n)) {
            self.found(Some(*kind), tables);
            desktop.close(SEARCH);
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Wish {
        let tables = shelf.tables;
        let catalogue = &mut self.catalogue;
        match (window, control) {
            (SEARCH, OK) => self.take_hit(desktop, tables),
            (SEARCH, _) => desktop.close(SEARCH),
            (RECIPE, control) if NEXT.contains(&control) => {
                let last = self.recipes.0.len().saturating_sub(1);
                let at = &mut self.recipes.1;
                *at = if control == NEXT[1] {
                    last.min(*at + 1)
                } else {
                    at.saturating_sub(1)
                };
            }
            (RECIPE, CLOSE | CANCEL) => desktop.close(RECIPE),
            (CATALOGUE, CLOSE | CANCEL) => {
                desktop.close(SEARCH);
                desktop.close(CATALOGUE);
            }
            (CATALOGUE, control) if MODES.contains(&control) => {
                *catalogue = Catalogue {
                    search: control == MODES[1],
                    ..Default::default()
                };
                desktop.close(SEARCH);
                self.refresh(tables);
            }
            (CATALOGUE, GROUPS) => {
                let groups = tables.making.groups.iter();
                return Wish::Choose(groups.map(|g| g.name.clone()).collect());
            }
            (CATALOGUE, KINDS) => {
                let kind = |n| shelf.texts.get(&format!("GAME_RECIPE_SEARCH_TYPE{n}"));
                return Wish::Choose([0, 1].map(|n| kind(n).to_owned()).to_vec());
            }
            (CATALOGUE, OK) if catalogue.search => return self.typed(desktop, shelf),
            (CATALOGUE, control) if LEVEL.contains(&control) || PAGE.contains(&control) => {
                if let Some(up) = LEVEL.iter().position(|c| *c == control) {
                    catalogue.level = (catalogue.level + up as u8).saturating_sub(1 - up as u8);
                    catalogue.page = 0;
                } else {
                    let on = control == PAGE[1];
                    catalogue.page =
                        (catalogue.page + usize::from(on)).saturating_sub((!on).into());
                }
                self.refresh(tables);
            }
            _ => {}
        }
        Wish::None
    }

    /// What is in a row of the lists (`0x6852a0`).
    pub fn kind(&self, window: u16, row: u32) -> Option<u32> {
        match window {
            SEARCH => self.hits.0.get(row as usize).copied(),
            _ => self.catalogue.shown().get(row as usize).map(|e| e.kind),
        }
    }

    /// What was clicked in the lists.
    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &Shelf) {
        let own = |window: u16| window == CATALOGUE || window == SEARCH;
        desktop.dropped.take_if(|d| own(d.from));
        let once = desktop.once.take_if(|(window, _)| own(*window));
        let twice = desktop.twice.take_if(|(window, _)| own(*window));
        match twice.or(once) {
            Some((SEARCH, n)) => self.hits.1 = Some(n as usize),
            Some((_, n)) => self.catalogue.chosen = Some(n as usize),
            None => {}
        }
        match twice {
            Some((SEARCH, _)) => self.take_hit(desktop, shelf.tables),
            Some((_, n)) => {
                let catalogue = &self.catalogue;
                let within = (catalogue.group, catalogue.level + 1);
                if let Some(entry) = catalogue.shown().get(n as usize) {
                    let (kind, recipe) = (entry.kind, Some(entry.recipe));
                    let within = (!catalogue.search).then_some(within);
                    self.show(kind, recipe, within, desktop, shelf);
                }
            }
            None => {}
        }
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        (skills, icons, learnt): (&HashMap<(u16, u8), Skill>, &mut Icons, &Learnt),
        painter: &Painter,
    ) {
        let active = desktop.active();
        if let Some(window) = desktop.window(CATALOGUE) {
            let active = active == Some(CATALOGUE);
            self.catalogue.prepare(window, active, shelf, painter);
        }
        if let Some(window) = desktop.window(SEARCH) {
            let first = window.scrolled(BAR);
            let (hits, chosen) = &self.hits;
            window.art = Vec::new();
            let ok = Control::button(OK, [74, 238, 56, 16], Sheet::Buttons, (0, 0));
            let cancel = Control::button(CANCEL, [180, 238, 56, 16], Sheet::Buttons, (56, 0));
            let mut controls = vec![ok.when(chosen.is_some()), cancel, cross(300)];
            let list = List {
                at: [8, 24, 264, 200],
                rows: hits.len(),
                first,
                shift: 2,
                bar: (BAR, 280),
                active: active == Some(SEARCH),
            };
            let line = |n: usize| item_line(n, hits[n], 0, BROWN, shelf);
            let out = (&mut window.art, &mut controls);
            list.fill(out, painter, |n| Some(n) == *chosen, line);
            window.refill(controls);
        }
        let recipe = self.recipes.0.get(self.recipes.1);
        let recipe = recipe.and_then(|id| shelf.tables.making.recipes.get(id));
        if let (Some(window), Some(recipe)) = (desktop.window(RECIPE), recipe) {
            self.recipe(window, recipe, shelf, (skills, icons, learnt), painter);
        }
    }
}

fn item_line(n: usize, kind: u32, look: u32, color: u32, shelf: &mut Shelf) -> Line {
    let mut item = as_new(kind, shelf.tables);
    item.look = look;
    Line {
        id: n as u32,
        slot: shelf.slot(&item, true),
        name: making::title(kind, shelf.tables, shelf.texts),
        color,
        dim: false,
    }
}

impl Catalogue {
    fn prepare(&self, window: &mut Window, active: bool, shelf: &mut Shelf, painter: &Painter) {
        let (texts, making) = (shelf.texts, &shelf.tables.making);
        let first = window.scrolled(BAR);
        let words = window.control(WORDS).and_then(|c| match &c.kind {
            Kind::Input(input) => Some(input.text()),
            _ => None,
        });
        // The field gets the keys when it appears.
        let fresh = words.is_none();
        let small = |at, words: &str, color| put(painter, at, words, color);
        let left = |x, y, name: &str| head(painter, (x, y), texts.get(name));
        let mut art = vec![
            line(104, 270),
            line(131, 270),
            left(24, 19, "GAME_RECIPE_LIST_MODE0"),
            left(144, 19, "GAME_RECIPE_LIST_MODE1"),
        ];
        let check = |on: bool, id, x| {
            let v = if on { 12 } else { 0 };
            Control::button(id, [x, 23, 12, 12], Sheet::Arrows, (240, v)).looks([0; 5])
        };
        let list = |id, x| {
            let list = Control::button(id, [x, 44, 18, 19], Sheet::World01, (0, 112));
            list.looks([0, 1, 2, 3, 0]).across()
        };
        let mut controls = vec![
            cross(270),
            check(!self.search, MODES[0], 12),
            check(self.search, MODES[1], 132),
        ];
        let pages = self.pages();
        controls.extend(pager(PAGE, [100, 497], 76, (self.page, pages)));
        let page = format!("{}/{pages}", self.page + 1);
        art.push(small([100, 497, 76, 16], &page, BROWN));
        let field = |x: i32| Art::Light([x - 1, 44, x + 167, 62]);
        if self.search {
            let kind = format!("GAME_RECIPE_SEARCH_TYPE{}", u8::from(self.material));
            art.extend([field(45), small([45, 45, 166, 16], texts.get(&kind), BROWN)]);
            art.push(left(12, 69, "GAME_RECIPE_SEARCH"));
            controls.push(list(KINDS, 213));
            let mut input = Input::plain(90, painter.font(Font::Small));
            input.ascii = false;
            input.set(&words.unwrap_or_default());
            controls.push(Control {
                id: WORDS,
                rect: [100, 70, 258, 86],
                kind: Kind::Input(input),
            });
        } else if let Some(group) = making.groups.get(self.group) {
            art.extend([field(75), small([75, 45, 166, 16], &group.name, BROWN)]);
            art.push(left(8, 44, "GAME_RECIPE_SKILLNAME"));
            controls.push(list(GROUPS, 243));
            if !group.skills.iter().any(|s| s.1) {
                let levels = making.levels(group);
                art.push(left(8, 69, "GAME_RECIPE_SKILLLV"));
                let level = format!("{}/{levels}", self.level + 1);
                art.push(small([180, 69, 76, 16], &level, BROWN));
                let now = (self.level.into(), levels.into());
                controls.extend(pager(LEVEL, [180, 69], 76, now));
            }
        }
        let mode = u8::from(self.search);
        let mode = texts.get(&format!("GAME_RECIPE_SHOWMODE{mode}"));
        art.push(small([4, 87, 262, 16], mode, RED));
        let sum = |i: usize| {
            self.shown()
                .iter()
                .map(|e| e.made[i])
                .sum::<usize>()
                .to_string()
        };
        let count = match self.search {
            true => texts.get("GAME_RECIPE_STARCOUNT2").replace("%d", &sum(0)),
            false => {
                let count = texts
                    .get("GAME_RECIPE_STARCOUNT")
                    .replacen("%d", &sum(0), 1);
                count.replacen("%d", &sum(1), 1)
            }
        };
        let at = [15, 110, 245, 16];
        art.push(text(painter, at, Font::Usual, count, GREEN, At::Middle));
        if self.search && self.found.is_some() && self.entries.is_empty() {
            let none = texts.get("GAME_RECIPE_SEARCH_NOTITEM_ERR");
            art.push(small([4, 140, 242, 16], none, ORANGE));
        }
        let entries = self.shown();
        let list = List {
            at: [4, 135, 242, 361],
            rows: entries.len(),
            first,
            shift: 20,
            bar: (BAR, 250),
            active,
        };
        let star = texts.get("GAME_RECIPE_STAR");
        let begin = first.min(entries.len().saturating_sub(list.view()));
        for (n, entry) in entries.iter().skip(begin).take(list.view()).enumerate() {
            let color = match entry.made {
                [0, _] => continue,
                [made, all] if made == all => GREEN,
                _ => GREY,
            };
            let y = 135 + 12 + STEP * n as i32;
            art.push(Art::Text(Font::Small, (6, y), star.into(), color, false));
        }
        let line = |n: usize| {
            let entry = &entries[n];
            let color = if entry.special { RED } else { BROWN };
            item_line(n, entry.kind, entry.look, color, shelf)
        };
        let mut rows = Vec::new();
        let out = (&mut rows, &mut controls);
        list.fill(out, painter, |n| Some(n) == self.chosen, line);
        // The star lies over the row that is chosen.
        rows.append(&mut art);
        window.art = rows;
        window.refill(controls);
        if self.search && fresh {
            window.focus_on(WORDS);
        }
    }
}

impl RecipeUi {
    /// Everything about one recipe.
    fn recipe(
        &self,
        window: &mut Window,
        recipe: &Recipe,
        shelf: &mut Shelf,
        (skills, icons, learnt): (&HashMap<(u16, u8), Skill>, &mut Icons, &Learnt),
        painter: &Painter,
    ) {
        let (texts, tables) = (shelf.texts, shelf.tables);
        let first = window.scrolled(BAR);
        let tells = tables.making.tells(recipe.skill);
        // The part about skills is this high.
        let up = if tells { 0 } else { 105 };
        window.size.1 = 625 - up;
        let mut art = vec![line(100, 285), line(250, 285), line(315, 285)];
        if tells {
            art.push(line(420, 285));
        }
        let mut controls = vec![cross(285)];
        let mut say = |x, y, name: &str| art.push(head(painter, (x, y), texts.get(name)));
        say(9, 15, "GAME_RECIPE_MAIN");
        say(9, 100, "GAME_RECIPE_OTHER");
        say(9, 250, "GAME_RECIPE_NEED_ITEM");
        say(9, 422 - up, "GAME_RECIPE_MAT_ITEM");
        if tells {
            say(9, 315, "GAME_RECIPE_NEED_SKILL");
        }
        let small = |at, words: &str, color| put(painter, at, words, color);
        for y in [15, 100] {
            let tag = texts.get("GAME_RECIPE_PER_TAG");
            art.push(small([219, y, 46, 16], tag, HEAD));
        }
        let product = recipe.products[0];
        let state = match known(product.kind, tables) {
            false => Some(("GAME_RECIPE_EVENT_ITEM", RED)),
            true if self.made.has(recipe.id) => Some(("GAME_RECIPE_STARLEARN", GREEN)),
            true => None,
        };
        if let Some((words, color)) = state {
            let at = [9, 80, 0, 0];
            art.push(text(
                painter,
                at,
                Font::Small,
                texts.get(words),
                color,
                At::Left,
            ));
        }
        if self.recipes.0.len() > 1 {
            let now = (self.recipes.1, self.recipes.0.len());
            controls.extend(pager(NEXT, [220, 80], 56, now));
        }
        // An item with its name, or a skill.
        let mut named = |mut slot: Slot, name: &str, (x, y): (i32, i32), there: bool| {
            if let (false, Some(picture)) = (there, &mut slot.picture) {
                picture.2 = HALF;
            }
            let count = std::mem::take(&mut slot.count);
            icon(&mut slot, (x, y), &mut art);
            if count > 1 {
                let at = [x, y + 22, 35, 14];
                art.push(text(
                    painter,
                    at,
                    Font::Tiny,
                    count.to_string(),
                    u32::MAX,
                    At::RightShade,
                ));
            }
            let name = painter.font(Font::Small).shorten(name, 150);
            let color = if there { BROWN } else { MISSING };
            art.push(small([x + 36, y, 150, 36], &name, color));
            controls.push(Control {
                id: 0,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        };
        let item = |kind, look, count, shelf: &mut Shelf| {
            let mut item = as_new(kind, tables);
            (item.look, item.count) = (look, count);
            let mut slot = shelf.slot(&item, true);
            slot.item = Some(kind);
            (slot, making::title(kind, tables, texts))
        };
        let (slot, name) = item(product.kind, product.look, 1, shelf);
        named(slot, &name, (9, 34), true);
        let others = &recipe.products[1..];
        let all: u32 = recipe.products.iter().map(|p| p.rate).sum();
        let mut rates = vec![(45, percent(product.rate, all))];
        let view = first.min(others.len().saturating_sub(3));
        for (n, other) in others.iter().skip(view).take(3).enumerate() {
            let y = 124 + STEP * n as i32;
            let (mut slot, name) = item(other.kind, other.look, 1, shelf);
            if !other.anywhere {
                slot.tip = format!("{}\n{}", slot.tip, texts.get("GAME_RECIPE_CANT_NPC"));
            }
            named(slot, &name, (9, y), true);
            rates.push((y + 11, percent(other.rate, all)));
        }
        if recipe.tool == 0 {
            named(Slot::default(), "", (9, 271), false);
        } else {
            let there = owned(&shelf.bag.items, recipe.tool, 0, false) > 0;
            let (slot, name) = item(recipe.tool, 0, 1, shelf);
            named(slot, &name, (9, 271), there);
        }
        let asked = [(recipe.skill, recipe.level, 340), (recipe.second, 1, 378)];
        for (id, level, y) in asked.into_iter().filter(|s| tells && s.0 != 0) {
            let Some(skill) = skills.get(&(id, level.max(1))) else {
                continue;
            };
            let picture = icons.get(skill, shelf.loader);
            let slot = Slot {
                picture: picture.map(|(id, size)| (id, size, u32::MAX)),
                tip: tip(skill, level, texts),
                ..Default::default()
            };
            named(slot, &skill.name, (9, y), learnt.learnt(id) >= level);
        }
        let materials = recipe.materials.into_iter().enumerate();
        for (n, (kind, need)) in materials.filter(|(_, m)| m.0 != 0) {
            let there = owned(&shelf.bag.items, kind, 0, false) >= need;
            let (slot, name) = item(kind, 0, need as u16, shelf);
            named(slot, &name, (9, 440 - up + 46 * n as i32), there);
        }
        for (y, rate) in rates {
            art.push(Art::Light([215, y - 4, 269, y + 20]));
            art.push(small([219, y, 46, 16], &rate, BROWN));
        }
        controls.push(Control {
            id: BAR,
            rect: [263, 130, 279, 235],
            kind: Kind::Scroll {
                rows: others.len(),
                view: 3,
                first: view,
            },
        });
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chances_have_one_place_after_the_point() {
        assert_eq!(percent(80, 100), "80%");
        assert_eq!(percent(1, 8), "12.5%");
        assert_eq!(percent(1, 3), "33.3...%");
        assert_eq!(percent(0, 0), "0%");
    }
}
