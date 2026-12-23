//! Golems that stand while their owner is away: what is written over them, selling to one that buys, telling the own one what to buy, and what it
//! has gathered. Those that sell have the windows of the shops of players.
//!
//! From eco.exe: the figure `0x8d6800`, what is over it `0x8dfe30`, going there `0x912800`, selling to it `0x6f9a80`, `0x6fafa0`, `0x6fcd10`, `0x6fed60`,
//! `0x6ff650`, `0x6f97b0`, `0x6ffb00` and `0x6febb0`, what it buys `0x6f98a0`, `0x6f9fa0`, `0x6fc0e0`, `0x700440`, `0x6fbe00`, `0x6ff810`, `0x6ffc60`, `0x6fe7b0` and
//! `0x6ff3d0`, orders `0x853180` and `0x704960`, what it brings home `0x70a570` and `0x6f96a0`, what it has gathered `0x70d0f0`, `0x70d570`, `0x70cf50`,
//! `0x70dff0`, `0x70cea0` and `0x70d4e0`.

use crate::bag::{Bag, Change};
use crate::balloon;
use crate::info::Texts;
use crate::look::{EVENT, Tables, VOLUME, WEIGHT};
use crate::shop::price_color;
use crate::stall::{
    CHOSEN, LABEL, amount, comment, grid_slot, label, lines, moved, name_field, right, scroll,
    sellable, sum, typed,
};
use crate::stock::{Deed, Purpose, Shelf, as_new, cross, name};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CANCEL, CLOSE, Control, Desktop, Font, LOCK, OK, Painter, Sheet, Slot, Sprite, Window,
    caption, commas,
};
use eco_protocol::item::{EXCHANGEABLE, IDENTIFIED, Item, TRANSFORMED};
use eco_protocol::stall::{self, KINDS, Row, Stall};
use std::collections::BTreeMap;

const SELLING: u16 = 0x2EE;
/// Number 700 in the client, like the windows of golems that sell.
const WANTING: u16 = 702;
const HOME: u16 = 0x26C;
pub const WINDOWS: [u16; 3] = [SELLING, WANTING, HOME];

const DEAL: u16 = 0x156;
const LEFT: u16 = 0x200;
const RIGHT: u16 = 0x230;
const LIST: u16 = 0x260;
const SCROLL_LEFT: u16 = 0x240;
const SCROLL_RIGHT: u16 = 0x241;
const SCROLL_LIST: u16 = 0x242;
const PRICES: u16 = 0x270;
const COUNTS: u16 = 0x280;
const UP: u16 = 0x290;
const DOWN: u16 = 0x2A0;
const LIMIT: u16 = 0x2B0;
const TITLE: u16 = 0x2B1;

const ROWS: usize = 10;
const MOST_GOLD: u64 = 999_999_999_999;
/// The most of one kind that a golem buys, and that lies in one place.
const MOST_COUNT: u16 = 9999;
const WHITE: u32 = u32::MAX;
const RED: u32 = 0xFFFF_0000;
/// Of what is wanted: nothing like it here, some of it offered, all of it.
const NOTHING: u32 = 0xFF5F_5F5F;
const SOME: u32 = 0xFFFF_6347;

/// What is written over a golem that sells, and over one that buys.
const COLORS: [u32; 2] = [balloon::SHOP, balloon::PARTY];

/// A golem in the map.
pub struct Stands {
    pub job: u8,
    pub title: String,
}

impl Stands {
    /// The row of its menu. Those that gather have none.
    pub fn row(&self) -> Option<&'static str> {
        match self.job {
            0 => Some("GAME_RMENU_GOLEM_ACCESS"),
            1 => Some("GAME_RMENU_GOLEM_HOCK_ACCESS"),
            _ => None,
        }
    }

    pub fn color(&self) -> u32 {
        COLORS.get(usize::from(self.job)).copied().unwrap_or(WHITE)
    }
}

/// Selling to a golem.
struct Selling {
    golem: u32,
    /// Kinds of items.
    wanted: Vec<Row>,
    limit: u64,
    /// Own items and how many.
    offer: Vec<(u32, u16)>,
}

/// What the own golem shall buy. The items are samples from the bag.
struct Wanting {
    rows: Vec<Row>,
    /// What can be spent at most.
    gold: u64,
    limit: u64,
    title: String,
    typing: Option<(u16, u32)>,
    first: usize,
}

struct Home {
    items: Vec<Item>,
    title: String,
    /// The server has not answered yet.
    busy: bool,
}

#[derive(Default)]
pub struct Golems {
    pub all: BTreeMap<u32, Stands>,
    selling: Option<Selling>,
    wanting: Option<Wanting>,
    home: Option<Home>,
    /// The own golem has something to do when the player leaves (`0x640ee7c`).
    pub ordered: bool,
    pub message: Option<String>,
}

/// Whether a golem takes an item of the own bag.
fn takes(item: &Item, bag: &Bag, tables: &Tables) -> bool {
    let locked = |kind, bit| {
        let row = tables.items.get(kind);
        row.is_some_and(|r| r.column(EVENT) & bit != 0)
    };
    item.flags & IDENTIFIED != 0
        && !bag.locks(item, EXCHANGEABLE | TRANSFORMED)
        && !locked(&item.kind, 0x40)
        && !locked(&item.look, 0x200)
}

impl Selling {
    fn offered(&self, id: u32) -> u16 {
        self.offer.iter().find(|r| r.0 == id).map_or(0, |r| r.1)
    }

    fn wants(&self, kind: u32) -> Option<&Row> {
        self.wanted.iter().find(|r| r.0 == kind)
    }

    fn of_kind(&self, kind: u32, bag: &Bag) -> u16 {
        let of = |r: &&(u32, u16)| bag.get(r.0).is_some_and(|i| i.kind == kind);
        let counts = self.offer.iter().filter(of).map(|r| r.1);
        counts.fold(0, u16::saturating_add)
    }

    /// What is still in the bag of what it wants.
    fn left<'a>(&self, bag: &'a Bag, tables: &Tables) -> Vec<(&'a Item, u16)> {
        let own = bag.shown().into_iter();
        let own = own.filter(|i| takes(i, bag, tables) && self.wants(i.kind).is_some());
        own.map(|i| (i, i.count.saturating_sub(self.offered(i.id))))
            .filter(|r| r.1 > 0)
            .collect()
    }

    /// No more of a kind than it wants.
    fn carry(&mut self, id: u32, into: bool, n: u16, bag: &Bag) {
        let Some(item) = bag.get(id) else { return };
        let at = self.offer.iter().position(|r| r.0 == id);
        if !into {
            at.into_iter()
                .for_each(|at| self.offer[at].1 = self.offer[at].1.saturating_sub(n));
        } else {
            let wanted = self.wants(item.kind).map_or(0, |r| r.1);
            let room = wanted.saturating_sub(self.of_kind(item.kind, bag));
            let n = n.min(room).min(item.count.saturating_sub(self.offered(id)));
            match at {
                Some(at) => self.offer[at].1 += n,
                None if self.offer.len() < KINDS => self.offer.push((id, n)),
                None => {}
            }
        }
        self.offer.retain(|r| r.1 > 0);
    }

    fn rows(&self, bag: &Bag) -> Vec<(u32, Row)> {
        let row = |&(id, n): &(u32, u16)| {
            let kind = bag.get(id)?.kind;
            Some((kind, (id, n, self.wants(kind)?.2)))
        };
        self.offer.iter().filter_map(row).collect()
    }

    fn total(&self, bag: &Bag) -> u64 {
        let rows = self.rows(bag).into_iter();
        sum(rows.map(|(_, (_, n, price))| (n, price)), u64::MAX)
    }

    fn prepare(&mut self, window: &mut Window, shelf: &mut Shelf, painter: &Painter) {
        let bag = shelf.bag;
        self.offer.retain_mut(|r| {
            r.1 = r.1.min(bag.get(r.0).map_or(0, |i| i.count));
            r.1 > 0
        });
        let (w, h) = window.size;
        let view = (((h - 19) / 46) as usize).min(ROWS);
        let mut art = vec![Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (1, 24))];
        lines(&mut art, 215, h, true);
        let mut controls = vec![cross(w)];
        let left = self.left(bag, shelf.tables);
        let offered: Vec<_> = self
            .offer
            .iter()
            .filter_map(|&(id, n)| Some((bag.get(id)?, n)))
            .collect();
        for (list, first_id, bar, mark, y) in [
            (&left, LEFT, SCROLL_LEFT, 0, 51),
            (&offered, RIGHT, SCROLL_RIGHT, CHOSEN, 141),
        ] {
            let rows = list.len().div_ceil(5);
            let top = window.scrolled(bar).min(rows.saturating_sub(2));
            for n in 0..10 {
                let slot = list.get(top * 5 + n).map(|&(item, count)| {
                    let mut slot = shelf.slot(item, true);
                    (slot.item, slot.count) = (Some(mark | item.id), count);
                    slot
                });
                let at = (13 + 36 * (n % 5) as i32, y + 36 * (n / 5) as i32);
                controls.push(grid_slot(first_id + n as u16, at, slot.unwrap_or_default()));
            }
            controls.push(scroll(bar, [195, y - 1, 211, y + 72], rows, 2, top));
        }

        let texts = shelf.texts;
        let total = self.total(bag);
        let over = total > self.limit;
        for (i, (key, n, color)) in [
            ("GOLD", total, if over { RED } else { BROWN }),
            ("LIMIT_PRICE", self.limit, BROWN),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 20 * i as i32;
            let text = texts
                .get(&format!("GAME_GOLEMHOCK_PURCHASE_{key}"))
                .to_owned();
            art.push(Art::Text(Font::Small, (7, 223 + y), text, LABEL, true));
            art.push(Art::Light([80, 220 + y, 210, 236 + y]));
            right(painter, &mut art, commas(n), (210, 222 + y), color);
        }

        let first = window.scrolled(SCROLL_LIST);
        let first = first.min(self.wanted.len().saturating_sub(view));
        for (i, &(kind, count, price)) in self.wanted.iter().skip(first).take(view).enumerate() {
            let y = 46 * i as i32;
            let mut slot = shelf.slot(&as_new(kind, shelf.tables), true);
            (slot.item, slot.count) = (Some(kind), 0);
            controls.push(grid_slot(LIST + i as u16, (224, 24 + y), slot));
            let title = shelf.tables.items.get(&kind).map_or("", |r| &r.name);
            let mine = self.of_kind(kind, bag);
            let color = match () {
                _ if mine > 0 && mine == count => RED,
                _ if mine > 0 => SOME,
                _ if count == 0 || left.iter().all(|r| r.0.kind != kind) => NOTHING,
                _ => BROWN,
            };
            name_field(painter, &mut art, [264, 23 + y, w - 289], title, color);
            art.push(Art::Sprite(label(72, 144), (267, 46 + y)));
            art.push(Art::Dark([294, 44 + y, w - 94, 60 + y]));
            let color = price_color(price as u64);
            right(
                painter,
                &mut art,
                commas(price as u64),
                (w - 96, 47 + y),
                color,
            );
            art.push(Art::Sprite(label(144, 144), (w - 90, 46 + y)));
            art.push(Art::Light([w - 60, 44 + y, w - 25, 60 + y]));
            let text = texts.get("GAME_GOLEMHOCK_SELL_LIST_NUM");
            let text = text.replace("%3d", &format!("{count:3}"));
            art.push(Art::Text(Font::Small, (w - 55, 47 + y), text, BROWN, false));
        }
        controls.push(scroll(
            SCROLL_LIST,
            [w - 20, 24, w - 4, h - 11],
            self.wanted.len(),
            view,
            first,
        ));
        let can = !self.offer.is_empty() && !over && bag.gold.saturating_add(total) <= MOST_GOLD;
        let at = |x| [x, h - 25, 56, 16];
        controls.push(Control::button(DEAL, at(30), Sheet::Buttons, (168, 80)).when(can));
        controls.push(Control::button(CANCEL, at(120), Sheet::Buttons, (56, 0)));
        window.art = art;
        window.refill(controls);
    }
}

impl Wanting {
    /// One of each kind.
    fn samples<'a>(bag: &'a Bag, tables: &Tables) -> Vec<&'a Item> {
        let mut samples: Vec<&Item> = Vec::new();
        for item in bag.shown() {
            let fits = item.flags & IDENTIFIED != 0 && sellable(item, bag, tables);
            if fits && samples.iter().all(|i| i.kind != item.kind) {
                samples.push(item);
            }
        }
        samples
    }

    fn carry(&mut self, id: u32, into: bool, bag: &Bag) {
        if !into {
            return self.rows.retain(|r| r.0 != id);
        }
        let Some(item) = bag.get(id) else { return };
        if self.rows.len() < KINDS && self.rows.iter().all(|r| r.0 != id) {
            // Without a price from before it is 0 until the player says so (`0x6fddd0`).
            self.rows.push((id, 1, item.bought.0 as i64));
        }
    }

    fn row(&self, control: u16, first: u16) -> Option<usize> {
        let row = usize::from(control.checked_sub(first)?);
        (row < ROWS && self.first + row < self.rows.len()).then_some(self.first + row)
    }

    fn settle(&mut self, window: &mut Window) {
        let Some((control, item)) = self.typing.take() else {
            return;
        };
        let text = typed(window, control).unwrap_or_default();
        let n = text.parse::<u64>().unwrap_or(0);
        if control == LIMIT {
            self.limit = n.min(self.gold);
            return;
        }
        let Some(at) = self.rows.iter().position(|r| r.0 == item) else {
            return;
        };
        match control {
            PRICES..COUNTS => self.rows[at].2 = n.min(self.gold) as i64,
            _ if n == 0 => _ = self.rows.remove(at),
            _ => self.rows[at].1 = n.min(MOST_COUNT.into()) as u16,
        }
    }

    fn prepare(&mut self, window: &mut Window, active: bool, shelf: &mut Shelf, painter: &Painter) {
        self.rows.retain(|r| shelf.bag.get(r.0).is_some());
        let (w, h) = window.size;
        let view = (((h - 19) / 46) as usize).min(ROWS);
        let first = window.scrolled(SCROLL_LIST);
        let first = first.min(self.rows.len().saturating_sub(view));
        let focus = window.focused_id().filter(|_| active);
        if self.typing.is_some_and(|(id, _)| Some(id) != focus) || self.first != first {
            self.settle(window);
            if first != self.first {
                window.focus_on(CANCEL);
            }
        }
        self.first = first;
        let focus = window.focused_id().filter(|_| active);
        self.typing = focus.and_then(|id| {
            let row = self.row(id, PRICES).or(self.row(id, COUNTS));
            match id {
                LIMIT => Some((id, 0)),
                _ => Some((id, self.rows[row?].0)),
            }
        });

        let (tables, texts) = (shelf.tables, shelf.texts);
        let samples = Self::samples(shelf.bag, tables);
        let left: Vec<_> = samples
            .iter()
            .filter(|i| self.rows.iter().all(|r| r.0 != i.id))
            .collect();
        let rows = left.len().div_ceil(5);
        let top = window.scrolled(SCROLL_LEFT).min(rows.saturating_sub(2));
        let mut art = vec![Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (1, 24))];
        lines(&mut art, 209, h, false);
        let mut controls = vec![cross(w)];
        for n in 0..10 {
            let slot = left.get(top * 5 + n).map(|item| {
                let mut slot = shelf.slot(item, true);
                slot.count = 1;
                slot
            });
            let at = (9 + 36 * (n % 5) as i32, 51 + 36 * (n / 5) as i32);
            controls.push(grid_slot(LEFT + n as u16, at, slot.unwrap_or_default()));
        }
        controls.push(scroll(SCROLL_LEFT, [191, 50, 207, 123], rows, 2, top));

        let keys = [
            "FRAME",
            "PURCHASE_TOTAL_PRICE",
            "MONEY_LABEL",
            "TRADE_LIMIT_PRICE_LABEL",
        ];
        for (i, key) in keys.into_iter().enumerate() {
            let y = 20 * i as i32;
            let text = texts.get(&format!("GAME_GOLEMHOCK_{key}")).to_owned();
            art.push(Art::Text(Font::Small, (9, 147 + y), text, LABEL, true));
            let field = [70, 145 + y, 205, 161 + y];
            art.push(if i < 3 {
                Art::Light(field)
            } else {
                Art::Dark(field)
            });
        }
        let places = format!("{:3}/{:3}", shelf.bag.shown().len(), 100);
        art.push(Art::Text(Font::Small, (150, 148), places, BROWN, false));
        let total = sum(self.rows.iter().map(|r| (r.1, r.2)), 99_999_999_999_999);
        right(painter, &mut art, commas(total), (202, 168), BROWN);
        right(painter, &mut art, commas(self.gold), (202, 188), BROWN);
        let text = &painter.small;
        controls.push(amount(
            LIMIT,
            [78, 205, 125, 16],
            12,
            self.limit,
            WHITE,
            text,
        ));
        let title = (TITLE, 90, self.title.as_str());
        controls.push(comment(
            window,
            [10, 228, 187, 43],
            title,
            texts,
            text,
            &mut art,
        ));

        for (i, &(id, count, price)) in self.rows.iter().skip(first).take(view).enumerate() {
            let Some(item) = shelf.bag.get(id) else {
                continue;
            };
            let (y, i) = (46 * i as i32, i as u16);
            let mut slot = shelf.slot(item, true);
            (slot.item, slot.count) = (Some(CHOSEN | id), 0);
            controls.push(grid_slot(LIST + i, (218, 24 + y), slot));
            let title = name(item, tables, texts);
            name_field(painter, &mut art, [261, 24 + y, w - 282], &title, BROWN);
            art.push(Art::Sprite(label(72, 144), (260, 46 + y)));
            art.push(Art::Dark([289, 44 + y, w - 101, 60 + y]));
            let color = price_color(price as u64);
            let rect = [291, 44 + y, w - 392, 16];
            controls.push(amount(PRICES + i, rect, 12, price as u64, color, text));
            art.push(Art::Sprite(label(144, 144), (w - 98, 46 + y)));
            art.push(Art::Dark([w - 72, 44 + y, w - 36, 60 + y]));
            controls.push(amount(
                COUNTS + i,
                [w - 71, 44 + y, 38, 16],
                4,
                count.into(),
                WHITE,
                text,
            ));
            let arrow =
                |id, y0, u| Control::button(id, [w - 35, y0 + y, 14, 8], Sheet::Buttons, (u, 206));
            controls.extend([arrow(UP + i, 44, 224), arrow(DOWN + i, 53, 238)]);
        }
        controls.push(scroll(
            SCROLL_LIST,
            [w - 20, 24, w - 4, h - 11],
            self.rows.len(),
            view,
            first,
        ));
        let button = |id, x, u| Control::button(id, [x, h - 25, 56, 16], Sheet::Buttons, (u, 0));
        let fits = self.rows.iter().all(|r| r.2 as u64 <= self.limit);
        controls.extend([button(DEAL, 41, 0).when(fits), button(CANCEL, 124, 56)]);
        window.art = art;
        window.refill(controls);
    }

    /// First what it buys, then what it did buy and does not any more. The client means to do the same but sends what happens to
    /// be behind its list (`0x6fe9db`).
    fn packet(&self, bag: &Bag, title: &str) -> Option<Vec<u8>> {
        let gone = bag.items.iter().filter(|i| i.bought.1 > 0);
        let gone = gone.filter(|i| self.rows.iter().all(|r| r.0 != i.id));
        let gone = gone.map(|i| (i.id, 0, i.bought.0 as i64));
        let rows: Vec<_> = self.rows.iter().copied().chain(gone).collect();
        stall::set_up_buying(&rows, self.limit, title)
    }
}

impl Home {
    fn prepare(&self, window: &mut Window, shelf: &mut Shelf, painter: &Painter) {
        let (w, h) = window.size;
        let bag = shelf.bag;
        let own = bag.shown();
        let mut art = vec![Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (1, 24))];
        lines(&mut art, 208, h - 1, true);
        let mut controls = vec![cross(w), caption(LOCK, w, 1, false)];
        for (list, first_id, bar, (x, y), places, at) in [
            (
                own.clone(),
                LEFT,
                SCROLL_LEFT,
                (9, 51),
                10,
                [187, 51, 203, 121],
            ),
            (
                self.items.iter().collect(),
                RIGHT,
                SCROLL_RIGHT,
                (216, 26),
                35,
                [398, 24, 414, 280],
            ),
        ] {
            let (rows, view) = (list.len().div_ceil(5), places / 5);
            let top = window.scrolled(bar).min(rows.saturating_sub(view));
            for n in 0..places {
                let item = list.get(top * 5 + n);
                let mut slot = item.map_or_else(Slot::default, |i| shelf.slot(i, true));
                if first_id == RIGHT {
                    slot.item = slot.item.map(|id| CHOSEN | id);
                }
                let at = (x + 36 * (n % 5) as i32, y + 36 * (n / 5) as i32);
                controls.push(grid_slot(first_id + n as u16, at, slot));
            }
            controls.push(scroll(bar, at, rows, view, top));
        }
        let words = [(84, 168), (0, 180), (84, 180), (168, 180)];
        for (i, (u, v)) in words.into_iter().enumerate() {
            let y = 20 * i as i32;
            art.push(Art::Sprite(label(u, v), (9, 142 + y)));
            art.push(Art::Light([105, 140 + y, 197, 156 + y]));
            let n = usize::from([WEIGHT, VOLUME, VOLUME][i.min(2)] == WEIGHT);
            let (now, most) = match i {
                3 => (own.len() as u32, 100),
                _ => (bag.load[n] / 10, bag.most[n] / 10),
            };
            let text = if i == 3 {
                format!(" {now:3}/ {most:3}")
            } else {
                format!("{now:4}/{most:4}")
            };
            let color = if now > most { RED } else { BROWN };
            art.push(Art::Text(Font::Small, (134, 142 + y), text, color, false));
        }
        let title = (TITLE, 87, self.title.as_str());
        controls.push(comment(
            window,
            [10, 221, 187, 43],
            title,
            shelf.texts,
            &painter.text,
            &mut art,
        ));
        controls.push(Control::button(
            DEAL,
            [80, 268, 56, 16],
            Sheet::Buttons,
            (0, 0),
        ));
        window.art = art;
        window.refill(controls);
    }
}

impl Golems {
    /// `gold`: what the player has.
    pub fn hear(
        &mut self,
        news: Stall,
        bag: &Bag,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
    ) -> Vec<Deed> {
        let line = |key: &str| vec![Deed::Line(texts.get(key).to_owned())];
        let name = |kind: &u32| tables.items.get(kind).map_or("", |r| r.name.as_str());
        match news {
            Stall::GolemBuys(golem) => {
                if let Some(selling) = &mut self.selling {
                    selling.golem = golem;
                    desktop.show(SELLING);
                    return Vec::new();
                }
                self.selling = Some(Selling {
                    golem,
                    wanted: Vec::new(),
                    limit: 0,
                    offer: Vec::new(),
                });
                desktop.open(Window {
                    id: SELLING,
                    plain: true,
                    at: (100, 60),
                    size: (525, 301),
                    title: Some(texts.get("GAME_GOLEMHOCK_TITLE").to_owned()),
                    ..Default::default()
                });
            }
            Stall::Wanted(rows, limit) => {
                let Some(selling) = &mut self.selling else {
                    return Vec::new();
                };
                // Lumeris fills the list up with nothing.
                let rows = rows.into_iter();
                let rows = rows.filter(|r| r.0 != 0 && tables.items.contains_key(&r.0));
                (selling.wanted, selling.limit) = (rows.collect(), limit);
                selling.offer.clear();
                if selling.left(bag, tables).is_empty() {
                    return line("GAME_GOLEMHOCK_NO_SELL_ITEM");
                }
            }
            Stall::StillWanted(kind, left) => {
                if let Some(selling) = &mut self.selling {
                    let rows = selling.wanted.iter_mut().filter(|r| r.0 == kind);
                    rows.for_each(|r| r.1 = left);
                    selling
                        .offer
                        .retain(|r| bag.get(r.0).is_some_and(|i| i.kind != kind));
                }
            }
            Stall::Results { bought, gold, rows } => {
                let (all, each) = match (bought, gold, rows.is_empty()) {
                    (true, _, true) => ("GAME_GOLEMHOCK_CANT_BOUGHT", ""),
                    (true, ..) => (
                        "GAME_GOLEMHOCK_BOUGHT_PRICE_RESULT",
                        "GAME_GOLEMHOCK_BOUGHT_RESULT",
                    ),
                    (false, 0, _) => ("GAME_SMSG_GOLEM_SELLNOT", "GAME_SMSG_GOLEM_SELLINFO"),
                    (false, ..) => ("GAME_SMSG_GOLEM_SELLMONEY", "GAME_SMSG_GOLEM_SELLINFO"),
                };
                let all = with(texts.get(all), "", gold);
                let rows = rows
                    .iter()
                    .map(|(kind, n)| with(texts.get(each), name(kind), (*n).into()));
                return [all].into_iter().chain(rows).map(Deed::Line).collect();
            }
            Stall::Order { result, job } => {
                if result < 0 {
                    return self.refused(result, texts);
                }
                self.ordered = !matches!(job, 2 | 0xFF);
                return match job {
                    0 => vec![Deed::Send(stall::GOLEM_SELLS.to_vec())],
                    1 => vec![Deed::Send(stall::GOLEM_BUYS.to_vec())],
                    2 => vec![Deed::Send(stall::GOLEM_HOME.to_vec())],
                    3..=10 => {
                        let mut deeds = line("GAME_SMSG_GOLEM_SETCOLLECT");
                        deeds.push(Deed::Send(stall::GOLEM_HOME.to_vec()));
                        deeds
                    }
                    _ => Vec::new(),
                };
            }
            Stall::GolemSetUp {
                result,
                limit,
                title,
                ..
            } => {
                if result < 0 {
                    self.ordered = false;
                    return line(&format!(
                        "GAME_GOLEMHOCK_SETWND_OPEN_RESULT_ERR{}",
                        -i32::from(result)
                    ));
                }
                if self.wanting.is_some() {
                    desktop.show(WANTING);
                    return Vec::new();
                }
                let rows = Wanting::samples(bag, tables).into_iter();
                let rows = rows
                    .filter(|i| i.bought.1 > 0)
                    .map(|i| (i.id, i.bought.1, i.bought.0 as i64));
                self.wanting = Some(Wanting {
                    rows: rows.take(KINDS).collect(),
                    gold: bag.gold,
                    limit: if limit == 0 {
                        bag.gold
                    } else {
                        limit.min(bag.gold)
                    },
                    title,
                    typing: None,
                    first: 0,
                });
                desktop.open(Window {
                    id: WANTING,
                    at: (150, 64),
                    size: (518, 301),
                    plain: true,
                    title: Some(texts.get("GAME_GOLEMHOCK_SET_ITEM_PRICE").to_owned()),
                    ..Default::default()
                });
            }
            Stall::GolemWants(rows) => {
                let mut items = bag.items.clone();
                for item in &mut items {
                    let row = rows.iter().find(|r| r.0 == item.id);
                    item.bought = row.map_or((0, 0), |r| (r.2 as u64, r.1));
                }
                return vec![Deed::Bag(Change::Items(items))];
            }
            Stall::Home { result, title } => {
                if result < 0 {
                    return self.refused(result, texts);
                }
                let closed = self.close_home(desktop, None);
                self.home = Some(Home {
                    items: Vec::new(),
                    title,
                    busy: true,
                });
                desktop.open(Window {
                    id: HOME,
                    plain: true,
                    at: (342, 64),
                    size: (418, 290),
                    title: Some(texts.get("GAME_GOLEMWARE_TITLE").to_owned()),
                    disabled: true,
                    ..Default::default()
                });
                return closed.into_iter().collect();
            }
            Stall::HomeItem(item) => {
                let home = self.home.as_mut().filter(|h| h.items.len() < 10_000);
                if let Some(home) = home.filter(|_| tables.items.contains_key(&item.kind)) {
                    home.items.push(*item);
                }
            }
            Stall::HomeReady => {
                if let (Some(home), Some(window)) = (&mut self.home, desktop.window(HOME)) {
                    (home.busy, window.disabled) = (false, false);
                }
            }
            Stall::Answer(0x181E, code @ -3..=0) => {
                self.ordered &= code == 0;
                return line(match code {
                    0 => "GAME_SMSG_GOLEM_SETHOCK",
                    -1 => "GAME_GOLEMHOCK_FAILED_SET_GOLEM",
                    -2 => "GAME_GOLEMHOCK_LOSE_SET_GOLEM",
                    _ => "GAME_GOLEMHOCK_NOT_SET_GOODS",
                });
            }
            Stall::Answer(0x1828, code @ -7..=-1) => {
                let why = [
                    "FAILED_TRADE",
                    "LOSE_TRACK_GOLEM",
                    "CANT_TRADE_MY_GOLEM",
                    "NO_TRADE_GOODS",
                    "TRADE_PRICE_OVER",
                    "SHORT_MONEY",
                    "OVER_HAVE",
                ][(-code - 1) as usize];
                return line(&format!("GAME_GOLEMHOCK_{why}"));
            }
            Stall::Answer(0x17F9, code) => {
                if let Some(home) = &mut self.home {
                    home.busy = false;
                }
                if let 1..=5 | 7 = -i64::from(code) {
                    let mut deeds = line(&format!("GAME_SMSG_WAREHOUSE_ERR{}", -i64::from(code)));
                    deeds.extend(self.close_home(desktop, None));
                    return deeds;
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// The golem does not take its order (`0x704960`).
    pub fn refused(&mut self, result: i8, texts: &Texts) -> Vec<Deed> {
        self.ordered = false;
        let n = -i32::from(result);
        let text = |key: &str| {
            texts
                .get(&format!("GAME_SMSG_GOLEM_ORDERERR{key}"))
                .to_owned()
        };
        match n {
            1..=7 => vec![Deed::Line(text(&n.to_string()))],
            12 | 13 => {
                let two = [text("12_13_HEAD"), text(&n.to_string())];
                self.message = Some(two.join("\n"));
                two.map(Deed::Line).into()
            }
            _ => Vec::new(),
        }
    }

    fn close_selling(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.selling.take()?;
        desktop.close(SELLING);
        Some(Deed::Send(stall::LEFT_BUYER.to_vec()))
    }

    fn close_wanting(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.wanting.take()?;
        desktop.close(WANTING);
        Some(Deed::Send(stall::BUYING_CLOSED.to_vec()))
    }

    /// What is written on the golem is always sent, and is the old one unless the player agrees.
    fn close_home(&mut self, desktop: &mut Desktop, title: Option<String>) -> Option<Deed> {
        let home = self.home.take()?;
        desktop.close(HOME);
        let packet = stall::close_home(&title.unwrap_or(home.title));
        Some(Deed::Send(packet))
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Vec<Deed> {
        let deeds = [
            self.close_selling(desktop),
            self.close_wanting(desktop),
            self.close_home(desktop, None),
        ];
        deeds.into_iter().flatten().collect()
    }

    pub fn item(
        &self,
        window: u16,
        control: u16,
        id: u32,
        bag: &Bag,
        tables: &Tables,
    ) -> Option<Item> {
        let number = id & !CHOSEN;
        match &self.home {
            Some(home) if window == HOME && id != number => {
                home.items.iter().find(|i| i.id == number).cloned()
            }
            // What is wanted goes by its kind.
            _ if window == SELLING && (LIST..LIST + ROWS as u16).contains(&control) => {
                Some(as_new(self.selling.as_ref()?.wants(id)?.0, tables))
            }
            _ => bag.get(number).cloned(),
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let active = desktop.active() == Some(WANTING);
        if let (Some(selling), Some(window)) = (&mut self.selling, desktop.window(SELLING)) {
            selling.prepare(window, shelf, painter);
        }
        if let (Some(wanting), Some(window)) = (&mut self.wanting, desktop.window(WANTING)) {
            wanting.prepare(window, active, shelf, painter);
        }
        if let (Some(home), Some(window)) = (&self.home, desktop.window(HOME)) {
            home.prepare(window, shelf, painter);
        }
    }

    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, text: &Text) -> Vec<Deed> {
        let Some((window, id, whole)) = moved(desktop, &WINDOWS) else {
            return Vec::new();
        };
        let (number, into, bag) = (id & !CHOSEN, id & CHOSEN == 0, shelf.bag);
        let found = match window {
            // Only out of it.
            HOME if into => None,
            HOME => {
                let home = self.home.as_ref();
                let item = home.and_then(|h| h.items.iter().find(|i| i.id == number));
                item.map(|i| (i.kind, i.count))
            }
            WANTING => bag.get(number).map(|i| (i.kind, 1)),
            _ => self.selling.as_ref().zip(bag.get(number)).map(|(s, i)| {
                let offered = s.offered(i.id);
                (
                    i.kind,
                    if into {
                        i.count.saturating_sub(offered)
                    } else {
                        offered
                    },
                )
            }),
        };
        let Some((kind, have)) = found else {
            return Vec::new();
        };
        if have > 1 && !whole {
            let many = (number, kind, have, Purpose::Shop(window, into));
            shelf
                .stock
                .ask_how_many(many, desktop, shelf.tables, shelf.texts, text);
            return Vec::new();
        }
        self.carry((window, into), number, have, bag, shelf.texts)
            .into_iter()
            .collect()
    }

    pub fn carry(
        &mut self,
        (window, into): (u16, bool),
        id: u32,
        n: u16,
        bag: &Bag,
        texts: &Texts,
    ) -> Option<Deed> {
        match window {
            SELLING => self.selling.as_mut()?.carry(id, into, n, bag),
            WANTING => self.wanting.as_mut()?.carry(id, into, bag),
            _ => {
                let home = self.home.as_mut().filter(|h| !h.busy)?;
                let line = |key: &str| Some(Deed::Line(texts.get(key).to_owned()));
                if bag.shown().len() >= 100 {
                    return line("GAME_SMSG_WAREHOUSE_ERR7");
                }
                let at = home.items.iter().position(|i| i.id == id)?;
                let n = n.min(home.items[at].count);
                if n > MOST_COUNT {
                    return line("GAME_WARE_FAILED_MOVE_ITEM");
                }
                // The window changes at once, the item comes from the server.
                home.items[at].count -= n;
                if home.items[at].count == 0 {
                    home.items.remove(at);
                }
                home.busy = true;
                return Some(Deed::Send(stall::take_home(id, n)));
            }
        }
        None
    }

    pub fn command(
        &mut self,
        (window, control): (u16, u16),
        desktop: &mut Desktop,
        bag: &Bag,
        texts: &Texts,
    ) -> Vec<Deed> {
        let wrong = || vec![Deed::Line(texts.get("GAME_SMSG_TRANSPORT_ERR3").to_owned())];
        let mut deeds = Vec::new();
        let leave = matches!(control, CANCEL | CLOSE);
        match window {
            SELLING if control == DEAL => {
                let Some(selling) = &self.selling else {
                    return deeds;
                };
                match stall::sell(selling.golem, &selling.rows(bag)) {
                    Some(packet) => deeds.push(Deed::Send(packet)),
                    None => return wrong(),
                }
                deeds.extend(self.close_selling(desktop));
            }
            SELLING if leave => deeds.extend(self.close_selling(desktop)),
            HOME if control == DEAL => {
                let title = desktop.window(HOME).and_then(|w| typed(w, TITLE));
                deeds.extend(self.close_home(desktop, title));
            }
            HOME if leave => deeds.extend(self.close_home(desktop, None)),
            WANTING if leave => deeds.extend(self.close_wanting(desktop)),
            WANTING => {
                let (Some(wanting), Some(open)) = (&mut self.wanting, desktop.window(WANTING))
                else {
                    return deeds;
                };
                wanting.settle(open);
                let (up, down) = (wanting.row(control, UP), wanting.row(control, DOWN));
                if let Some(at) = up.or(down) {
                    wanting.rows[at].1 = step(wanting.rows[at].1, up.is_some());
                } else if control == OK {
                    open.focus_on(CANCEL);
                } else if control == DEAL {
                    let title = typed(open, TITLE).unwrap_or_default();
                    let Some(packet) = wanting.packet(bag, &title) else {
                        return wrong();
                    };
                    let mut items = bag.items.clone();
                    for item in &mut items {
                        let row = wanting.rows.iter().find(|r| r.0 == item.id);
                        item.bought = row.map_or((item.bought.0, 0), |r| (r.2 as u64, r.1));
                    }
                    self.ordered = !wanting.rows.is_empty();
                    deeds.extend([Deed::Bag(Change::Items(items)), Deed::Send(packet)]);
                    deeds.extend(self.close_wanting(desktop));
                }
            }
            _ => {}
        }
        deeds
    }
}

/// `0x6fbe00`: from 2 down it starts again at the end.
fn step(n: u16, up: bool) -> u16 {
    match up {
        true if n >= MOST_COUNT => 1,
        true => n + 1,
        false if n < 3 => MOST_COUNT,
        false => n - 1,
    }
}

/// Puts a name and a number in a text that has places for them.
fn with(text: &str, name: &str, n: u64) -> String {
    let text = text.replacen("%s", name, 1);
    text.replacen("%I64d", &n.to_string(), 1)
        .replacen("%d", &n.to_string(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::BODY;

    const POTION: u32 = 10_000_103;

    fn bag() -> Bag {
        let item = |id, count| Item {
            id,
            kind: POTION,
            count,
            place: BODY,
            flags: IDENTIFIED,
            ..Default::default()
        };
        let mut bag = Bag::default();
        (bag.items, bag.gold) = (vec![item(5, 3), item(6, 9)], 1000);
        bag
    }

    #[test]
    fn no_more_than_is_wanted() {
        let tables = Tables::open(std::path::Path::new("../../data")).unwrap();
        let bag = bag();
        let mut selling = Selling {
            golem: 1,
            wanted: vec![(POTION, 5, 7)],
            limit: 100,
            offer: Vec::new(),
        };
        selling.carry(5, true, 3, &bag);
        selling.carry(6, true, 9, &bag);
        assert_eq!(selling.offer, [(5, 3), (6, 2)]);
        assert_eq!(selling.total(&bag), 35);
        let left = selling.left(&bag, &tables);
        assert_eq!(
            left.iter().map(|r| (r.0.id, r.1)).collect::<Vec<_>>(),
            [(6, 7)]
        );
        selling.carry(5, false, 3, &bag);
        assert_eq!(selling.offer, [(6, 2)]);
    }

    #[test]
    fn what_a_golem_shall_buy() {
        let tables = Tables::open(std::path::Path::new("../../data")).unwrap();
        let mut bag = bag();
        // The second one was a sample before.
        bag.items[1].bought = (30, 4);
        assert_eq!(Wanting::samples(&bag, &tables).len(), 1);
        let mut wanting = Wanting {
            rows: Vec::new(),
            gold: 1000,
            limit: 1000,
            title: String::new(),
            typing: None,
            first: 0,
        };
        wanting.carry(5, true, &bag);
        wanting.carry(5, true, &bag);
        let packet = stall::set_up_buying(&[(5, 1, 0), (6, 0, 30)], 1000, "Hi");
        assert_eq!(wanting.packet(&bag, "Hi"), packet);
        // Not more than there is to spend, and none at all with 0.
        let mut window = Window::default();
        let text = Text::open(14).unwrap();
        for (control, n, row) in [
            (PRICES, 5000, Some((5, 1, 1000))),
            (COUNTS, 12, Some((5, 12, 1000))),
            (COUNTS, 0, None),
        ] {
            window.controls = vec![amount(control, [0; 4], 13, n, 0, &text)];
            wanting.typing = Some((control, 5));
            wanting.settle(&mut window);
            assert_eq!(wanting.rows.first().copied(), row);
        }
        assert_eq!(
            [step(2, false), step(3, false), step(9999, true)],
            [9999, 2, 1]
        );
    }

    #[test]
    fn results_have_all_of_the_gold() {
        assert_eq!(with("%s x%d", "Potion", 3), "Potion x3");
        assert_eq!(with("%dG", "", 5_000_000_000), "5000000000G");
    }
}
