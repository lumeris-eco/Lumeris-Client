//! The shops that open from the menu: "ECO Shop" for shop points, "NC Shop", and the one for gold of an NPC.
//!
//! From eco.exe, the mall and then the other two, which are one class: creating `0x676740` and `0x5d2b40`, rows `0x675ce0` and `0x5d63b0`,
//! adding `0x67a490` and `0x5d5a80`, taking away `0x5d27f0`, sums `0x6757a0`, `0x5d19e0` and `0x5d1920`, colours `0x5d6060` and `0x5d5f60`,
//! buttons `0x5d3f80`, buying `0x67a020` and `0x5d56f0`, closing `0x678a80` and `0x5d46d0`.
//!
//! Not here: gifts, which the server does not have, and the button that opens a page of the shop's owner.

use crate::bag::Bag;
use crate::fitting;
use crate::hud::wrap;
use crate::info::Texts;
use crate::look::{STACKABLE, Tables, VOLUME, WEIGHT};
use crate::shop::price_color;
use crate::social_ui::Choice;
use crate::stock::{Deed, Shelf, as_new, wearable};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Slot,
    Sprite, Window, commas, question, text,
};
use eco_protocol::item::Item;
use eco_protocol::mall::{self, CART as PLACES, Money};

const MALL: u16 = 0xD48;
const POINTS: u16 = 0x3458;
/// Asks whether the player really buys.
const ASK: u16 = 0xD4A;
pub const WINDOWS: [u16; 3] = [MALL, POINTS, ASK];

const CART: u16 = 0x100;
/// And one more for each row.
const ROW: u16 = 0x110;
const EDIT: u16 = 0x120;
const UP: u16 = 0x130;
const DOWN: u16 = 0x140;
const PREVIEW: u16 = 0x150;
const SCROLL: u16 = 0x160;
const BUY: u16 = 0x161;
const GIFT: u16 = 0x162;
const LEFT: u16 = 0x163;
const RIGHT: u16 = 0x164;
/// Opens the list of the categories.
pub const LIST: u16 = 0x165;
/// Where that goes: eight below and beside the name.
pub const LIST_AT: (i32, i32) = (402, 62 + TITLE);
const BANK: u16 = 0x166;

const ROWS: usize = 4;
const STEP: i32 = 94;
const TITLE: i32 = 16;
/// Marks what lies in the cart where the mouse takes it.
const CARTED: u32 = 1 << 31;
/// A bank card.
const CARD: u32 = 10_037_800;
/// An item that is only lent (`0xcd0b84`).
const RENTED: u32 = 0xFF00_99FF;
const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = u32::MAX;
const RED: u32 = 0xFFFF_0000;
const GREY: u32 = 0xFF80_8080;

struct Article {
    price: u32,
    item: u32,
    about: String,
}

/// One place of the cart: the category and the row that it comes from, item, price and how many.
struct Place {
    from: (u32, usize),
    item: u32,
    price: u32,
    count: u32,
}

struct Open {
    money: Money,
    purse: u64,
    bank: u64,
    with_bank: bool,
    categories: Vec<(u32, String)>,
    category: u32,
    articles: Vec<Article>,
    cart: Vec<Place>,
    /// The field where a number is being typed, its article, and what is there.
    typed: Option<(u16, usize, String)>,
    /// The list starts at its top again.
    turned: bool,
    /// The player knows that something is only lent.
    warned: bool,
}

/// Name of the text that says why something cannot be chosen.
type Refused = Option<&'static str>;

fn row(control: u16, first: u16) -> Option<usize> {
    let n = control.checked_sub(first)?;
    (n < 0x10).then_some(n.into())
}

impl Open {
    fn window(&self) -> u16 {
        if self.money == Money::Shop {
            MALL
        } else {
            POINTS
        }
    }

    /// Of one article that stacks.
    fn most(&self) -> u32 {
        if self.money == Money::Gold { 999 } else { 99 }
    }

    fn chosen(&self, row: usize) -> u32 {
        let from = (self.category, row);
        let places = self.cart.iter().filter(|p| p.from == from);
        places.map(|p| p.count).sum()
    }

    fn add(&mut self, row: usize, n: u32, bag: &Bag, tables: &Tables) -> Refused {
        let (from, most) = ((self.category, row), self.most());
        let article = self.articles.get(row)?;
        let stacks = tables.items.get(&article.item)?.column(STACKABLE) != 0;
        let (item, price) = (article.item, article.price);
        // More than fits starts again with one.
        let fits = |n: u32| if n > most { 1 } else { n };
        if stacks && let Some(place) = self.cart.iter_mut().find(|p| p.from == from) {
            place.count = fits(place.count + n);
            return None;
        }
        for _ in 0..if stacks { 1 } else { n } {
            if bag.items.len() + self.cart.len() > 99 {
                return Some("GAME_SMSG_WAREHOUSE_ERR5");
            }
            if self.cart.len() >= PLACES {
                return Some("GAME_SHOP_CANT_TRADE_ONCE");
            }
            self.cart.push(Place {
                from,
                item,
                price,
                count: if stacks { fits(n) } else { 1 },
            });
        }
        None
    }

    /// What is not in the cart at all comes into it, as many as fit.
    fn take(&mut self, row: usize, n: u32, bag: &Bag, tables: &Tables) -> Refused {
        let from = (self.category, row);
        let Some(at) = self.cart.iter().position(|p| p.from == from) else {
            let item = self.articles.get(row).map_or(0, |a| a.item);
            let stacks = tables.items.get(&item)?.column(STACKABLE) != 0;
            let n = if stacks { self.most() } else { 1 };
            return self.add(row, n, bag, tables);
        };
        self.drop_from(at, n);
        None
    }

    fn drop_from(&mut self, at: usize, n: u32) {
        match self.cart.get_mut(at) {
            Some(place) if place.count > n => place.count -= n,
            Some(_) => _ = self.cart.remove(at),
            None => {}
        }
    }

    /// Brings the cart to a number that was typed.
    fn set(&mut self, row: usize, n: u32, bag: &Bag, tables: &Tables) -> Refused {
        let now = self.chosen(row);
        if n > now {
            return self.add(row, n - now, bag, tables);
        }
        for _ in n..now {
            let places = self.cart.iter();
            if let Some(at) = places.rev().position(|p| p.from == (self.category, row)) {
                self.drop_from(self.cart.len() - 1 - at, 1);
            }
        }
        None
    }

    fn cost(&self) -> u64 {
        let sum = self.cart.iter().fold(0u64, |sum, p| {
            sum.saturating_add(u64::from(p.price) * u64::from(p.count))
        });
        if self.with_bank {
            sum.saturating_mul(110) / 100
        } else {
            sum
        }
    }

    fn left(&self) -> i64 {
        let purse = if self.with_bank {
            self.bank
        } else {
            self.purse
        };
        let part = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        part(purse) - part(self.cost())
    }

    fn step(&self, by: isize) -> Option<u32> {
        let at = self.categories.iter().position(|c| c.0 == self.category);
        let count = self.categories.len() as isize;
        let next = (at.unwrap_or(0) as isize + by).rem_euclid(count.max(1));
        self.categories.get(next as usize).map(|c| c.0)
    }
}

#[derive(Default)]
pub struct Mall {
    open: Option<Open>,
    /// Whether the last shop was for gold: it is closed before the answer to a purchase comes (`0x820ab0`).
    gold: bool,
    /// For a box.
    pub message: Option<String>,
}

impl Mall {
    pub fn open(&self) -> bool {
        self.open.is_some()
    }

    pub fn hear(&mut self, news: mall::Mall, desktop: &mut Desktop, texts: &Texts) -> Vec<Deed> {
        let open = match (news, &mut self.open) {
            (
                mall::Mall::Open {
                    money,
                    purse,
                    bank,
                    categories,
                },
                _,
            ) => Open {
                money,
                // The gold is that of the packet, and it is sent as the character has it.
                purse,
                bank,
                with_bank: false,
                category: categories.first().map_or(0, |c| c.0),
                categories,
                articles: Vec::new(),
                cart: Vec::new(),
                typed: None,
                turned: true,
                warned: false,
            },
            (mall::Mall::Bought(0), _) => return self.close(desktop).into_iter().collect(),
            (mall::Mall::Bought(n), _) => {
                let name = match n {
                    3 | -3 if self.gold => "GAME_POINTSHOP_BUY_ERROR-3_1".to_owned(),
                    _ => format!("GAME_POINTSHOP_BUY_ERROR{n}"),
                };
                return vec![Deed::Line(texts.get(&name).to_owned())];
            }
            (_, None) => return Vec::new(),
            (mall::Mall::Page(category), Some(open)) => {
                (open.category, open.turned, open.typed) = (category, true, None);
                open.articles.clear();
                return Vec::new();
            }
            (mall::Mall::Article { price, item, about }, Some(open)) => {
                open.articles.push(Article { price, item, about });
                return Vec::new();
            }
            (mall::Mall::Points(points), Some(open)) => {
                open.purse = points.into();
                return Vec::new();
            }
        };
        let mut deeds: Vec<_> = self.close(desktop).into_iter().collect();
        if !open.categories.is_empty() {
            deeds.push(Deed::Send(mall::ask(open.money, open.category)));
        }
        let size = (666, 488);
        let middle = |all: i32, own: i32| (all - own) / 2;
        desktop.open(Window {
            id: open.window(),
            at: (
                middle(desktop.size.0, size.0),
                middle(desktop.size.1, size.1),
            ),
            size,
            bare: true,
            whole: true,
            paper: true,
            handle: Some([0, 0, size.0, 38]),
            ..Default::default()
        });
        self.gold = open.money == Money::Gold;
        self.open = Some(open);
        deeds
    }

    /// The server waits for this before it opens the next one.
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let open = self.open.take()?;
        for id in [open.window(), ASK, fitting::WINDOW] {
            desktop.close(id);
        }
        Some(Deed::Send(mall::closed(open.money)))
    }

    pub fn preview(
        &self,
        (id, control): Command,
        desktop: &mut Desktop,
    ) -> Option<((u32, u32), (i32, i32))> {
        let open = self.open.as_ref().filter(|o| o.window() == id)?;
        let row = row(control, PREVIEW)?;
        let window = desktop.window(id)?;
        let article = open.articles.get(window.scrolled(SCROLL) + row)?;
        Some(((article.item, 0), (window.at.0 - 16, window.at.1 + 16)))
    }

    /// What the mouse has in this window.
    pub fn item(&self, id: u32, tables: &Tables) -> Option<Item> {
        let open = self.open.as_ref()?;
        let at = (id & !CARTED) as usize;
        let kind = match id & CARTED {
            0 => open.articles.get(at)?.item,
            _ => open.cart.get(at)?.item,
        };
        Some(as_new(kind, tables))
    }

    /// The number of an article counts when its field is left.
    fn typed(&mut self, desktop: &mut Desktop, bag: &Bag, tables: &Tables, leave: bool) -> Refused {
        let open = self.open.as_mut()?;
        let window = desktop.window(open.window())?;
        let first = window.scrolled(SCROLL);
        if leave {
            window.focus = 0;
        }
        let id = window.focused_id().filter(|&c| row(c, EDIT).is_some());
        let now = id.and_then(|id| match &window.control(id)?.kind {
            Kind::Input(input) => Some((id, first + usize::from(id - EDIT), input.text())),
            _ => None,
        });
        if let Some((field, was, text)) = &open.typed
            && now.as_ref().is_none_or(|(_, at, _)| at != was)
        {
            let (row, n) = (*was, text.parse().ok());
            // The list moved under the field.
            if id == Some(*field) {
                window.focus = 0;
            }
            open.typed = None;
            return open.set(row, n?, bag, tables);
        }
        open.typed = now;
        None
    }

    /// What the mouse did in this window.
    pub fn mouse(
        &mut self,
        desktop: &mut Desktop,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
    ) -> Option<Deed> {
        let mut refused = self.typed(desktop, bag, tables, false);
        let open = self.open.as_mut()?;
        let id = open.window();
        let twice = desktop.twice.take_if(|(window, _)| *window == id);
        if let Some((_, item)) = twice {
            let at = (item & !CARTED) as usize;
            match item & CARTED {
                0 => refused = open.add(at, 1, bag, tables),
                _ => open.drop_from(at, u32::MAX),
            }
        }
        if let Some(drop) = desktop.dropped.take_if(|d| d.from == id) {
            let to_cart = drop.to.is_some_and(|(window, control)| {
                window == id && control.is_some_and(|c| row(c, CART).is_some())
            });
            let at = (drop.item & !CARTED) as usize;
            match (drop.item & CARTED != 0, to_cart) {
                (false, true) => refused = open.add(at, 1, bag, tables),
                (true, false) => open.drop_from(at, 1),
                _ => {}
            }
        }
        refused.map(|name| Deed::Line(texts.get(name).to_owned()))
    }

    /// The categories to choose from.
    pub fn list(&self) -> Vec<(String, u32, Choice)> {
        let open = self.open.iter();
        let rows = open.flat_map(|open| {
            open.categories.iter().map(|(id, name)| {
                let ask = Choice::Ask(mall::ask(open.money, *id));
                (name.clone(), BROWN, ask)
            })
        });
        rows.collect()
    }

    /// `text`: the letters of a box.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        bag: &Bag,
        tables: &Tables,
        (texts, text): (&Texts, &Text),
    ) -> Vec<Deed> {
        let enter = window != ASK && control == OK;
        let refused = self.typed(desktop, bag, tables, enter);
        let line = |name: &str| Deed::Line(texts.get(name).to_owned());
        let mut deeds: Vec<_> = refused.map(line).into_iter().collect();
        let Some(open) = &mut self.open else {
            return deeds;
        };
        if window == ASK {
            desktop.close(ASK);
            if control == OK && open.lent(tables) && !open.warned {
                open.warned = true;
                let message = open.question(tables, texts);
                desktop.open(question(ASK, &message, text, desktop.size));
            } else if control == OK {
                deeds.extend(self.buy(desktop, texts));
            }
            return deeds;
        }
        let first = desktop.window(window).map_or(0, |w| w.scrolled(SCROLL));
        let step = |by| open.step(by).map(|id| mall::ask(open.money, id));
        let refused = match control {
            CANCEL => {
                deeds.extend(self.close(desktop));
                return deeds;
            }
            LEFT | RIGHT => {
                let ask = step(if control == LEFT { -1 } else { 1 });
                deeds.extend(ask.map(Deed::Send));
                return deeds;
            }
            BANK => {
                open.with_bank = !open.with_bank;
                None
            }
            BUY if !open.cart.is_empty() => {
                open.warned = false;
                let message = open.question(tables, texts);
                desktop.open(question(ASK, &message, text, desktop.size));
                None
            }
            _ => match (row(control, UP), row(control, DOWN)) {
                (Some(row), _) => open.add(first + row, 1, bag, tables),
                (_, Some(row)) => open.take(first + row, 1, bag, tables),
                _ => None,
            },
        };
        deeds.extend(refused.map(line));
        deeds
    }

    fn buy(&mut self, desktop: &mut Desktop, texts: &Texts) -> Vec<Deed> {
        let Some(open) = self.open.as_ref().filter(|o| !o.cart.is_empty()) else {
            return Vec::new();
        };
        if open.left() < 0 {
            let name = match open.money {
                Money::Shop => "GAME_CHGSHOP_NOTENOUGH_POINT",
                Money::Nc => "GAME_POINTSHOP_NOTENOUGH_POINT",
                Money::Gold => "GAME_POINTSHOP_NOTENOUGH_GOLD",
            };
            self.message = Some(texts.get(name).to_owned());
            return Vec::new();
        }
        let rows = open.cart.iter().map(|p| (p.item, p.count, p.price));
        let rows: Vec<_> = rows.collect();
        let packet = mall::buy(open.money, &rows, open.purse, open.with_bank);
        let closed = self.close(desktop);
        [Deed::Send(packet)].into_iter().chain(closed).collect()
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let Some(open) = &mut self.open else { return };
        let Some(window) = desktop.window(open.window()) else {
            return;
        };
        let turned = std::mem::take(&mut open.turned);
        let last = open.articles.len().saturating_sub(ROWS);
        let first = if turned { 0 } else { window.scrolled(SCROLL) }.min(last);
        let gold = open.money == Money::Gold;
        let world = |u, v, w, h| Sprite(Sheet::World01, [u, v, w, h]);
        let part = |u, v, w, h| Sprite(Sheet::World02, [u, v, w, h]);
        let (back, deal, deal_at) = match open.money {
            Money::Shop => (Sheet::World00, (Sheet::World01, (144, 0)), 22),
            Money::Nc => (Sheet::World04, (Sheet::World03, (0, 152)), 51),
            Money::Gold => (Sheet::World05, (Sheet::Wear, (144, 0)), 51),
        };
        let mut art = vec![Art::Sprite(Sprite(back, [0, 0, 666, 488]), (0, 0))];

        let mut controls = Vec::new();
        for n in 0..PLACES {
            let (x, y) = (31 + 36 * (n % 5) as i32, 72 + 36 * (n / 5) as i32);
            let mut slot = Slot::default();
            if let Some(place) = open.cart.get(n) {
                slot = shelf.slot(&as_new(place.item, shelf.tables), true);
                (slot.item, slot.count) = (Some(CARTED | n as u32), place.count as u16);
            }
            slot.frame = Some(world(0, 48, 36, 36));
            controls.push(Control {
                id: CART + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }

        // Weight and volume, in tenths.
        let load = |column: usize| {
            let rows = open.cart.iter().map(|p| {
                let row = shelf.tables.items.get(&p.item);
                i64::from(row.map_or(0, |i| i.column(column))) * i64::from(p.count)
            });
            rows.sum::<i64>()
        };
        let load = [load(VOLUME), load(WEIGHT)];
        let down = if open.money == Money::Shop { 0 } else { 7 };
        let words = [
            (part(0, 0, 128, 13), 1),
            (part(128, 0, 128, 13), 0),
            (part(0, 13, 128, 13), 0),
        ];
        for ((word, n), y) in words.into_iter().zip([177, 197, 217]) {
            let picture = if down == 0 { y + 1 } else { y + 11 };
            art.push(Art::Sprite(word, (25, picture)));
            let now = (i64::from(shelf.bag.load[n]) + load[n]) / 10;
            let most = i64::from(shelf.bag.most[n] / 10);
            let color = if now > most { RED } else { WHITE };
            let line = format!("{now:3} / {most:3}");
            let place = [129, y + down, 90, 16];
            art.push(text(
                painter,
                place,
                Font::Small,
                line,
                color,
                At::RightShade,
            ));
        }

        let unit = if gold { " G" } else { "" };
        let amount = |n: i64| {
            let sign = if n < 0 { "-" } else { "" };
            format!("{sign}{}{unit}", commas(n.unsigned_abs()))
        };
        let signed = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let used = |bank| if open.with_bank == bank { WHITE } else { GREY };
        let left = open.left();
        let rest = (left, if left < 0 { RED } else { WHITE });
        let (purse, cost) = (
            (signed(open.purse), used(false)),
            (signed(open.cost()), WHITE),
        );
        let labels = |u, v, w| Sprite(Sheet::Labels, [u, v, w, 12]);
        let sums: Vec<(Sprite, i32, i32, (i64, u32))> = match open.money {
            Money::Shop => vec![
                (part(128, 52, 83, 15), 262, 258, purse),
                (part(0, 52, 83, 15), 290, 286, cost),
                (part(0, 67, 83, 15), 318, 314, rest),
            ],
            Money::Nc => vec![
                (part(128, 52, 83, 15), 292, 284, purse),
                (part(0, 110, 83, 13), 320, 312, cost),
                (part(0, 67, 83, 15), 348, 340, rest),
            ],
            Money::Gold => vec![
                (labels(144, 132, 72), 288, 280, purse),
                (
                    Sprite(Sheet::Load, [0, 180, 53, 12]),
                    312,
                    304,
                    (signed(open.bank), used(true)),
                ),
                (labels(0, 132, 72), 336, 328, cost),
                (Sprite(Sheet::Load, [58, 180, 50, 12]), 360, 352, rest),
            ],
        };
        for (word, picture, y, (n, color)) in sums {
            let (x, place, font) = match gold {
                true => (28, [83, y, 136, 22], Font::Small),
                false => (23, [108, y, 111, 22], Font::Usual),
            };
            art.push(Art::Sprite(word, (x, picture)));
            art.push(text(painter, place, font, amount(n), color, At::RightShade));
        }
        if gold {
            let card = shelf.bag.items.iter().any(|i| i.kind == CARD);
            let u = if open.with_bank { 12 } else { 0 };
            let looks = [u / 12, u / 12, u / 12, 1, u / 12];
            let check = Control::button(BANK, [16, 314, 10, 10], Sheet::Buttons, (0, 240));
            let check = check.looks(looks).across().when(card);
            controls.push(check);
        }
        let caution = match open.money {
            Money::Nc => part(0, 123, 203, 13),
            _ => part(0, 39, 201, 13),
        };
        art.push(Art::Sprite(caution, (23, 412)));

        let button = |id, x, sheet, from| Control::button(id, [x, 433, 56, 18], sheet, from);
        controls.push(button(BUY, deal_at, deal.0, deal.1));
        let mut cancel_at = 135;
        if open.money == Money::Shop {
            // Without use here: the server has no gifts.
            controls.push(button(GIFT, 94, Sheet::World01, (200, 175)).when(false));
            cancel_at = 165;
        }
        controls.push(button(CANCEL, cancel_at, Sheet::World01, (200, 0)));

        let named = open.categories.iter().find(|c| c.0 == open.category);
        let name = painter.small.shorten(named.map_or("", |c| &c.1), 224);
        let place = [394, 33, 232, 21];
        art.push(text(painter, place, Font::Small, name, WHITE, At::Left));
        for (id, y, u) in [(LEFT, 30, 100), (RIGHT, 44, 118)] {
            let step = Control::button(id, [372, y, 18, 13], Sheet::World01, (u, 48));
            controls.push(step.looks([0, 1, 0, 2, 0]));
        }
        let list = Control::button(LIST, [628, 34, 18, 19], Sheet::World01, (0, 112));
        controls.push(list.across());
        controls.push(Control {
            id: SCROLL,
            rect: [631, 81, 647, 449],
            kind: Kind::Scroll {
                rows: open.articles.len(),
                view: ROWS,
                first,
            },
        });

        let edited = window.focused_id().and_then(|id| row(id, EDIT));
        let shown = open.articles.iter().enumerate().skip(first).take(ROWS);
        for ((at, article), i) in shown.zip(0u16..) {
            let y = STEP * i32::from(i);
            let place = |x, top, w, h| [x, top + y, w, h];
            let to = |x, top, w, h| [x, top + y, x + w, top + y + h];
            let mut slot = shelf.slot(&as_new(article.item, shelf.tables), true);
            slot.item = Some(at as u32);
            slot.frame = Some(Sprite(Sheet::Frames, [104, 0, 36, 36]));
            controls.push(Control {
                id: ROW + i,
                rect: to(248, 84, 36, 36),
                kind: Kind::Slot(slot),
            });
            let row = shelf.tables.items.get(&article.item);
            let name = painter.text.shorten(row.map_or("", |r| &r.name), 253);
            let lent = row.is_some_and(|r| r.rented);
            let color = if lent { RENTED } else { BLACK };
            let field = place(291, 83, 261, 24);
            art.push(text(painter, field, Font::Usual, name, color, At::Left));
            let lines = wrap(&article.about, 324, &painter.small);
            for (line, n) in lines.into_iter().zip(0..32 / painter.small.line()) {
                let top = 109 + n * painter.small.line();
                let field = place(291, top, 332, 32);
                art.push(text(painter, field, Font::Small, line, BLACK, At::Left));
            }
            let (word, price_at) = match gold {
                true => (labels(72, 144, 72), (426, 121)),
                false => (part(0, 26, 73, 13), (466, 81)),
            };
            art.push(Art::Sprite(word, (392, 144 + y)));
            let price = format!("{}{unit}", commas(article.price.into()));
            let field = place(price_at.0, 143, price_at.1, 22);
            let color = price_color(article.price.into());
            art.push(text(
                painter,
                field,
                Font::Usual,
                price,
                color,
                At::RightShade,
            ));
            art.push(Art::Sprite(part(128, 13, 128, 13), (550, 144 + y)));
            let letters = if gold { 3 } else { 2 };
            if edited != Some(i.into()) {
                let count = format!("{:letters$}", open.chosen(at));
                art.push(Art::Text(Font::Usual, (583, 146 + y), count, WHITE, true));
            }
            let mut input = Input::plain(letters, &painter.text);
            (input.digits, input.bare) = (true, true);
            let mall = open.money == Money::Shop;
            controls.push(Control {
                id: EDIT + i,
                rect: to(579, 143, if mall { 26 } else { 36 }, 22),
                kind: Kind::Input(input),
            });
            let x = if mall { 606 } else { 616 };
            for (id, top, u) in [(UP, 143, 68), (DOWN, 158, 82)] {
                let rect = place(x, top, 14, 8);
                controls.push(Control::button(id + i, rect, Sheet::World01, (u, 57)));
            }
            let Some(row) = row else { continue };
            if wearable(row.class) && row.class != 0x56 {
                let v = if shelf.wearer.can_wear(row) { 84 } else { 98 };
                art.push(Art::Sprite(world(0, v, 66, 14), (251, 143 + y)));
            }
            let motion = !shelf.texts.motions_of(article.item).is_empty();
            let look = fitting::button_in_shop(row, &shelf.wearer);
            if let Some(thing) = look.or(motion.then_some(true)) {
                let v = if thing { 153 } else { 131 };
                let rect = place(321, 143, 63, 22);
                let button = Control::button(PREVIEW + i, rect, Sheet::World01, (0, v));
                controls.push(button.across());
            }
        }
        // The places of the layout count from below the title, which the background includes.
        for art in &mut art[1..] {
            if let Art::Sprite(_, at) | Art::Text(_, at, ..) = art {
                at.1 += TITLE;
            }
        }
        for control in &mut controls {
            control.rect[1] += TITLE;
            control.rect[3] += TITLE;
        }
        window.art = art;
        window.refill(controls);
    }
}

impl Open {
    fn lent(&self, tables: &Tables) -> bool {
        let mut rows = self.cart.iter();
        rows.any(|p| tables.items.get(&p.item).is_some_and(|r| r.rented))
    }

    /// What is in the cart, and whether that is right.
    fn question(&self, tables: &Tables, texts: &Texts) -> String {
        let rows = self.cart.iter();
        let rows: Vec<_> = rows
            .filter_map(|p| Some((tables.items.get(&p.item)?, p.count)))
            .collect();
        let of = |mall: &str, other: &str| {
            let name = if self.money == Money::Shop {
                mall
            } else {
                other
            };
            texts.get(name).to_owned()
        };
        if self.lent(tables) && !self.warned {
            return of(
                "GAME_CHGSHOP_WARNING_RENTALITEM_STR",
                "GAME_POINTSHOP_WARNING_RENTALITEM_STR",
            );
        }
        let pieces = of("GAME_CHGSHOP_STR_A_PIECE", "GAME_POINTSHOP_STR_A_PIECE");
        let lines = rows.iter();
        let mut message: String = lines
            .map(|(row, n)| format!("{} {n}{pieces}\n", row.name))
            .collect();
        let sure = match self.money {
            Money::Shop => "GAME_CHGSHOP_STR_CONFIRM",
            Money::Nc => "GAME_POINTSHOP_STR_CONFIRM",
            Money::Gold => "GAME_POINTSHOP_STR_CONFIRM_GOLD",
        };
        let caution = of("GAME_CHGSHOP_STR_CAUTION", "GAME_POINTSHOP_STR_CAUTION");
        message.push_str(&format!("\n{}\n\n{caution}", texts.get(sure)));
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_cart_follows_the_client() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (bag, mut desktop, mut mall) = (Bag::default(), Desktop::default(), Mall::default());
        desktop.resize((1024, 768));
        let categories = vec![(1, "A".to_owned()), (2, "B".to_owned())];
        let news = mall::Mall::Open {
            money: Money::Shop,
            purse: 1000,
            bank: 0,
            categories,
        };
        let deeds = mall.hear(news, &mut desktop, &texts);
        assert!(matches!(&deeds[..], [Deed::Send(p)] if *p == mall::ask(Money::Shop, 1)));
        assert!(desktop.window(MALL).is_some());
        // Potions stack, shoes do not.
        for (price, item) in [(10, 10_000_103), (300, 50_060_000)] {
            let about = String::new();
            mall.hear(
                mall::Mall::Article { price, item, about },
                &mut desktop,
                &texts,
            );
        }
        let open = mall.open.as_mut().unwrap();
        let stacks = |id: u32| tables.items[&id].column(STACKABLE) != 0;
        assert!(stacks(10_000_103) && !stacks(50_060_000));
        // Down on nothing is the most, and one more starts again.
        assert_eq!(open.take(0, 1, &bag, &tables), None);
        assert_eq!(open.chosen(0), 99);
        open.add(0, 1, &bag, &tables);
        assert_eq!(open.chosen(0), 1);
        open.set(1, 3, &bag, &tables);
        assert_eq!((open.cart.len(), open.cost(), open.left()), (4, 910, 90));
        assert_eq!(
            open.set(1, 12, &bag, &tables),
            Some("GAME_SHOP_CANT_TRADE_ONCE")
        );
        assert_eq!(open.cart.len(), PLACES);
        open.set(1, 1, &bag, &tables);
        assert_eq!((open.chosen(1), open.cost()), (1, 310));
        // The same row of another category is something else.
        open.category = 2;
        assert_eq!(
            (open.chosen(0), open.step(1), open.step(-1)),
            (0, Some(1), Some(1))
        );
        assert!(open.question(&tables, &texts).contains(" 1 Piece(s)\n"));
        let deeds = mall.buy(&mut desktop, &texts);
        assert_eq!(deeds.len(), 2);
        assert!(!mall.open() && desktop.window(MALL).is_none());
        assert!(matches!(&deeds[1], Deed::Send(p) if *p == mall::closed(Money::Shop)));
        // The answer comes to a closed shop.
        let deeds = mall.hear(mall::Mall::Bought(-2), &mut desktop, &texts);
        let line = texts.get("GAME_POINTSHOP_BUY_ERROR-2");
        assert!(!line.is_empty() && matches!(&deeds[..], [Deed::Line(l)] if l == line));
    }

    #[test]
    fn a_typed_number_counts_when_its_field_is_left() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let text = Text::open(crate::text::LINE).unwrap();
        let (bag, mut desktop, mut mall) = (Bag::default(), Desktop::default(), Mall::default());
        let news = mall::Mall::Open {
            money: Money::Nc,
            purse: 1000,
            bank: 0,
            categories: Vec::new(),
        };
        mall.hear(news, &mut desktop, &texts);
        for _ in 0..6 {
            let (price, item, about) = (10, 10_000_103, String::new());
            let article = mall::Mall::Article { price, item, about };
            mall.hear(article, &mut desktop, &texts);
        }
        let fill = |desktop: &mut Desktop, first| {
            let field = |id| Control {
                id,
                rect: [0; 4],
                kind: Kind::Input(Input::plain(2, &text)),
            };
            let list = Control {
                id: SCROLL,
                rect: [0; 4],
                kind: Kind::Scroll {
                    rows: 6,
                    view: ROWS,
                    first,
                },
            };
            let window = desktop.window(POINTS).unwrap();
            window.refill(vec![list, field(EDIT), field(EDIT + 1)]);
        };
        let mut pass = |desktop: &mut Desktop| {
            mall.typed(desktop, &bag, &tables, false);
            let open = mall.open.as_ref().unwrap();
            [0, 1, 2].map(|row| open.chosen(row))
        };
        fill(&mut desktop, 0);
        desktop.window(POINTS).unwrap().focus_on(EDIT);
        desktop.typed("3");
        assert_eq!(pass(&mut desktop), [0, 0, 0]);
        // Straight into the next field, which keeps the keys.
        desktop.window(POINTS).unwrap().focus_on(EDIT + 1);
        assert_eq!(pass(&mut desktop), [3, 0, 0]);
        assert_eq!(desktop.typing(), Some((POINTS, EDIT + 1)));
        desktop.typed("4");
        pass(&mut desktop);
        // The same field is another article once the list has moved.
        fill(&mut desktop, 1);
        assert_eq!(pass(&mut desktop), [3, 4, 0]);
        assert_eq!(desktop.typing(), None);
    }
}
