//! The shops of players and of golems that sell: buying in one, and setting up the own one.
//!
//! From eco.exe: buying `0x7e18d0`, `0x7e1690`, `0x7e21a0`, `0x7e3d50`, `0x7e7640`, `0x7e6420`, `0x7e7050`, `0x7e7bb0` and `0x7e1740`, from a golem `0x7069a0`,
//! `0x708740`, `0x70c1c0`, `0x709810` and `0x707470`, what the mouse does with an icon `0x7e5610`, `0x7e5d60` and `0x7e3730`, the own shop `0x7e1a80`, `0x7e2bc0`,
//! `0x7e4aa0`, `0x7e6b20`, `0x7e6ea0`, `0x7e6890`, `0x7e1dd0`, `0x7e1e30` and `0x7e7c90`, that of the own golem `0x704f40`, `0x705aa0`, `0x707a00`, `0x70b830`, `0x70a760`
//! and `0x70be90`, weights `0x7cc080`.
//!
//! Not here: the warning about prices, and the kind of a golem's shop with the
//! catalogue it can be in.

use crate::bag::{Bag, Change};
use crate::fitting;
use crate::info::Texts;
use crate::look::{EVENT, PRICE, Tables, VOLUME, WEIGHT};
use crate::shop::price_color;
use crate::stock::{Deed, Purpose, Shelf, cross, name, wearable};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Slot,
    Sprite, Window, commas, text,
};
use eco_protocol::item::{EXCHANGEABLE, Item, TRANSFORMED};
use eco_protocol::stall::{self, KINDS, MOST, Row, Stall};

pub const BUYING: u16 = 0x654;
const SETTING: u16 = 0x640;
/// Both golem windows are number 700 in the client.
const BUYING_GOLEM: u16 = 700;
const SETTING_GOLEM: u16 = 701;
pub const WINDOWS: [u16; 4] = [BUYING, SETTING, BUYING_GOLEM, SETTING_GOLEM];

const DEAL: u16 = 0x156;
/// On the left the cart, or the bag; on the right the goods.
const LEFT: u16 = 0x200;
const RIGHT: u16 = 0x220;
const SCROLL_LEFT: u16 = 0x240;
const SCROLL_RIGHT: u16 = 0x241;
const PRICES: u16 = 0x250;
const VIEWS: u16 = 0x260;
const PREVIEW: u16 = 0x280;
const HIGHEST: u16 = 0x270;
const LOWEST: u16 = 0x271;
const TITLE: u16 = 0x272;

/// Marks what lies in the cart, or in the own shop, where the mouse takes it.
pub const CHOSEN: u32 = 1 << 31;
const ROWS: usize = 10;
/// How many digits of a price show (`0x685a90`).
const DIGITS: i64 = 10_000_000_000_000;

const RED: u32 = 0xFFFF_0000;
pub const PALE_RED: u32 = 0xFFFF_0033;
pub const LABEL: u32 = 0xFFCF_C0C0;
pub const HINT: u32 = 0xFFE9_CEBD;

/// Something that is sold, with so many as its count. Below 0 it can only be looked at.
struct Ware {
    item: Item,
    price: i64,
}

struct Visit {
    golem: bool,
    seller: u32,
    title: String,
    goods: Vec<Ware>,
    cart: Vec<Ware>,
}

struct Setting {
    /// The number of the golem's item, which cannot sell itself.
    golem: Option<u32>,
    goods: Vec<Row>,
    title: String,
    /// The amount that is being typed: its control, and the item it is for.
    typing: Option<(u16, u32)>,
    first: usize,
}

#[derive(Default)]
pub struct Stalls {
    visit: Option<Visit>,
    setting: Option<Setting>,
    /// The own shop is open as far as is known here.
    mine: bool,
    /// Whether the own golem has got something to sell just now.
    pub ordered: Option<bool>,
    /// For a message box.
    pub message: Option<String>,
}

/// Whether an item can be sold in the own shop.
pub fn sellable(item: &Item, bag: &Bag, tables: &Tables) -> bool {
    let Some(row) = tables.items.get(&item.kind) else {
        return false;
    };
    let look = tables.items.get(&item.look);
    row.column(EVENT) & 0x41 == 0
        && look.is_none_or(|r| r.column(EVENT) & 0x200 == 0)
        && !matches!(row.class, 0x10 | 0x0C)
        && !bag.locks(item, EXCHANGEABLE | TRANSFORMED)
}

/// What an item costs before the player says so. The two windows do not agree.
fn first_price(kind: u32, golem: bool, tables: &Tables) -> i64 {
    let price = tables.items.get(&kind).map_or(0, |r| r.column(PRICE));
    match golem {
        false if price > 10 => (price / 10).into(),
        true if price / 10 > 10 => (price / 10).into(),
        _ => 1,
    }
}

/// `most`: what a list may cost.
pub fn sum(rows: impl Iterator<Item = (u16, i64)>, most: u64) -> u64 {
    let rows = rows.filter(|r| r.1 >= 0);
    let sum = rows.map(|(n, price)| (price as u64).saturating_mul(n.into()));
    sum.fold(0, u64::saturating_add).min(most)
}

/// Moves so many of an item from one list to the other. A row that is empty goes.
fn carry(from: &mut Vec<Ware>, to: &mut Vec<Ware>, id: u32, n: u16) {
    let Some(at) = from.iter().position(|w| w.item.id == id && w.price >= 0) else {
        return;
    };
    let n = n.min(from[at].item.count);
    from[at].item.count -= n;
    match to.iter_mut().find(|w| w.item.id == id) {
        Some(row) => row.item.count += n,
        None => to.push(Ware {
            item: Item {
                count: n,
                ..from[at].item.clone()
            },
            price: from[at].price,
        }),
    }
    from.retain(|w| w.item.count > 0);
}

/// Name of the text for an answer.
pub fn answer(opcode: u16, code: i32) -> Option<String> {
    let n = code.checked_neg()?;
    let (key, most) = match opcode {
        0x1901 => ("GAME_SMSG_STALL_ACS_ERR", 13),
        0x191B => ("GAME_SMSG_STALL_VEN_DEAL_ERR", 10),
        0x190E => ("GAME_SMSG_STALL_VEN_ERR", 3),
        0x190B => ("GAME_SMSG_STALL_VEN_OPEN_ERR", 3),
        0x17FD => ("GAME_SMSG_GOLEM_ACCESSERR", 10),
        0x1804 => ("GAME_SMSG_GOLEM_SHOPDEALERR", 9),
        0x17EC => ("GAME_SMSG_GOLEM_SETSHOPERR", 5),
        _ => return None,
    };
    let least = i32::from(opcode != 0x17EC);
    (least..=most).contains(&n).then(|| format!("{key}{n}"))
}

/// A line of text on a window, from the right end.
pub fn right(painter: &Painter, art: &mut Vec<Art>, text: String, (x, y): (i32, i32), color: u32) {
    let at = (x - painter.small.width(&text), y);
    let shadow = color != BROWN && color != RED;
    art.push(Art::Text(Font::Small, at, text, color, shadow));
}

/// The name of a thing, cut to the field that it stands in (a static control with the number 2 at `+0x178`, `0x9a6e20`).
pub fn name_field(
    painter: &Painter,
    art: &mut Vec<Art>,
    [x, y, w]: [i32; 3],
    name: &str,
    color: u32,
) {
    art.push(Art::Light([x, y, x + w, y + 18]));
    let name = painter.small.cut(name, w - 8);
    let place = [x, y, w, 18];
    art.push(text(painter, place, Font::Small, name, color, At::Left));
}

/// The lines between the parts of a window: across at 131, and down.
pub fn lines(art: &mut Vec<Art>, x: i32, h: i32, across: bool) {
    let part = |u| Sprite(Sheet::Frames, [u, 84, 16, 16]);
    if across {
        art.push(Art::Stretch(part(16), [1, 131, x, 147]));
    }
    art.push(Art::Stretch(part(32), [x, 16, x + 16, h - 1]));
}

pub fn label(u: i32, v: i32) -> Sprite {
    let w = if v < 168 { 72 } else { 84 };
    Sprite(Sheet::Labels, [u, v, w, 12])
}

pub fn grid_slot(id: u16, (x, y): (i32, i32), mut slot: Slot) -> Control {
    slot.frame = Some(Sprite(Sheet::Frames, [104, 0, 36, 36]));
    Control {
        id,
        rect: [x, y, x + 36, y + 36],
        kind: Kind::Slot(slot),
    }
}

pub fn scroll(id: u16, rect: [i32; 4], rows: usize, view: usize, first: usize) -> Control {
    let kind = Kind::Scroll { rows, view, first };
    Control { id, rect, kind }
}

/// A field for an amount.
pub fn amount(
    id: u16,
    [x, y, w, h]: [i32; 4],
    max: usize,
    n: u64,
    color: u32,
    text: &Text,
) -> Control {
    let mut input = Input::plain(max, text);
    (input.digits, input.money, input.bare) = (true, true, true);
    input.color = Some(color);
    input.set(&n.to_string());
    Control {
        id,
        rect: [x, y, x + w, y + h],
        kind: Kind::Input(input),
    }
}

/// What is written over a shop, with a hint while there is nothing.
pub fn comment(
    window: &mut Window,
    [x, y, w, h]: [i32; 4],
    (id, max, title): (u16, usize, &str),
    texts: &Texts,
    text: &Text,
    art: &mut Vec<Art>,
) -> Control {
    let rect = [x, y, x + w, y + h];
    art.push(Art::Dark(rect));
    let focused = window.focused_id() == Some(id);
    let input = match window.control(id).map(|c| &mut c.kind) {
        // `Window::refill` keeps the line that is typed in.
        Some(Kind::Input(_)) if focused => Input::default(),
        Some(Kind::Input(input)) => std::mem::take(input),
        _ => {
            let mut input = Input::plain(max, text);
            (input.ascii, input.bare) = (false, true);
            input.set(title);
            input
        }
    };
    if input.text.is_empty() && !focused {
        let hint = texts.get("GAME_COMMENT_INPUT_COLUMN").to_owned();
        art.push(Art::Text(Font::Small, (x + 8, y + 8), hint, HINT, true));
    }
    let kind = Kind::Input(input);
    Control { id, rect, kind }
}

pub fn typed(window: &mut Window, id: u16) -> Option<String> {
    match &window.control(id)?.kind {
        Kind::Input(input) => Some(input.text()),
        _ => None,
    }
}

impl Visit {
    fn id(&self) -> u16 {
        if self.golem { BUYING_GOLEM } else { BUYING }
    }

    fn total(&self) -> u64 {
        let rows = self.cart.iter().map(|w| (w.item.count, w.price));
        sum(rows, DIGITS as u64 - 1)
    }

    /// Weight and volume of the cart.
    fn load(&self, column: usize, tables: &Tables) -> i64 {
        let rows = self.cart.iter().map(|w| {
            let row = tables.items.get(&w.item.kind);
            i64::from(row.map_or(0, |r| r.column(column))) * i64::from(w.item.count)
        });
        rows.sum()
    }

    fn prepare(&self, window: &mut Window, shelf: &mut Shelf, painter: &Painter, fitting: bool) {
        let (w, h) = window.size;
        let texts = shelf.texts;
        let step = if fitting { 69 } else { 46 };
        let view = (((h - 23) / step) as usize).min(ROWS);
        let first = window.scrolled(SCROLL_RIGHT);
        let first = first.min(self.goods.len().saturating_sub(view));
        let cart_rows = self.cart.len().div_ceil(5);
        let top = window
            .scrolled(SCROLL_LEFT)
            .min(cart_rows.saturating_sub(2));

        let mut art = vec![Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (1, 24))];
        lines(&mut art, 215, h, true);
        let mut controls = vec![cross(w)];
        for n in 0..10 {
            let ware = self.cart.get(top * 5 + n);
            let mut slot = ware.map_or_else(Slot::default, |w| shelf.slot(&w.item, true));
            slot.item = slot.item.map(|id| CHOSEN | id);
            let at = (9 + 36 * (n % 5) as i32, 51 + 36 * (n / 5) as i32);
            controls.push(grid_slot(LEFT + n as u16, at, slot));
        }
        controls.push(scroll(SCROLL_LEFT, [192, 51, 208, 123], cart_rows, 2, top));

        let words = [(0, 132), (144, 132), (84, 168), (0, 180), (84, 180)];
        for (i, (u, v)) in words.into_iter().enumerate() {
            let (y, x) = (20 * i as i32, if i < 2 { 84 } else { 94 });
            art.push(Art::Sprite(label(u, v), (6, 142 + y)));
            art.push(Art::Light([x, 140 + y, 212, 156 + y]));
        }
        let (total, gold) = (self.total(), shelf.bag.gold);
        let color = if total > gold { RED } else { BROWN };
        right(painter, &mut art, commas(total), (207, 142), color);
        right(painter, &mut art, commas(gold), (207, 162), color);
        for (i, (column, n)) in [(WEIGHT, 1), (VOLUME, 0), (VOLUME, 0)]
            .into_iter()
            .enumerate()
        {
            let (mut mine, most) = (i64::from(shelf.bag.load[n]), shelf.bag.most[n] / 10);
            let color = if mine / 10 > most.into() { RED } else { BROWN };
            if self.golem && column == VOLUME {
                mine = mine / 10 * 10;
            }
            let now = (mine + self.load(column, shelf.tables)).min(99_999) / 10;
            let text = format!("{now:4}/{most:4}");
            let y = 182 + 20 * i as i32;
            match self.golem {
                true => right(painter, &mut art, text, (205, y), color),
                false => art.push(Art::Text(Font::Small, (145, y), text, color, false)),
            }
        }
        art.push(Art::Light([18, 242, 204, 285]));
        for (i, line) in crate::hud::wrap(&self.title, 178, &painter.small)
            .iter()
            .take(3)
            .enumerate()
        {
            let at = (22, 245 + painter.small.line() * i as i32);
            art.push(Art::Text(Font::Small, at, line.clone(), BROWN, false));
        }

        for (i, ware) in self.goods.iter().skip(first).take(view).enumerate() {
            let y = step * i as i32;
            controls.push(grid_slot(
                RIGHT + i as u16,
                (224, 28 + y),
                shelf.slot(&ware.item, true),
            ));
            let field = match self.golem {
                true => [266, 28 + y, w - 292],
                false => [264, 25 + y, w - 292],
            };
            let title = name(&ware.item, shelf.tables, texts);
            name_field(painter, &mut art, field, &title, BROWN);
            if ware.price < 0 {
                let text = texts.get("GAME_GOLEM_TRY_PRICE").to_owned();
                art.push(Art::Text(Font::Usual, (267, 51 + y), text, PALE_RED, true));
            } else {
                art.push(Art::Sprite(label(72, 144), (267, 51 + y)));
                art.push(Art::Dark([294, 51 + y, w - 97, 67 + y]));
                let price = (ware.price % DIGITS) as u64;
                let at = (w - if self.golem { 99 } else { 98 }, 53 + y);
                right(painter, &mut art, commas(price), at, price_color(price));
                art.push(Art::Sprite(label(144, 144), (w - 89, 51 + y)));
                art.push(Art::Light([w - 61, 51 + y, w - 34, 67 + y]));
                let text = format!("{:3}", ware.item.count);
                art.push(Art::Text(Font::Small, (w - 57, 54 + y), text, BROWN, false));
            }
            if let Some(row) = shelf.tables.items.get(&ware.item.kind)
                && fitting
                && wearable(row.class)
                && row.class != 0x56
            {
                let v = if shelf.wearer.can_wear(row) { 84 } else { 98 };
                let x = if self.golem { 270 } else { 268 };
                art.push(Art::Sprite(
                    Sprite(Sheet::Wear, [0, v, 66, 14]),
                    (x, 72 + y),
                ));
            }
            let row = shelf.tables.items.get(&ware.item.kind).filter(|_| fitting);
            let look = |row| fitting::button_with_hair(ware.item.kind, row, shelf);
            if let Some(thing) = row.and_then(look) {
                let v = if thing { 165 } else { 147 };
                let place = [if self.golem { 342 } else { 340 }, 72 + y, 63, 18];
                let button = Control::button(PREVIEW + i as u16, place, Sheet::Wear, (0, v));
                controls.push(button.across());
            }
        }
        controls.push(scroll(
            SCROLL_RIGHT,
            [w - 20, 24, w - 4, h - 11],
            self.goods.len(),
            view,
            first,
        ));
        let button = |id, x, u| Control::button(id, [x, h - 22, 56, 16], Sheet::Buttons, (u, 0));
        controls.push(button(DEAL, 33, 0).when(!self.cart.is_empty() && total <= gold));
        controls.push(button(CANCEL, 117, 56));
        window.art = art;
        window.refill(controls);
    }
}

impl Setting {
    fn id(&self) -> u16 {
        if self.golem.is_some() {
            SETTING_GOLEM
        } else {
            SETTING
        }
    }

    /// What is left in the bag of what could be sold.
    fn left<'a>(&self, bag: &'a Bag, tables: &Tables) -> Vec<(&'a Item, u16)> {
        let sold = |id| self.goods.iter().find(|r| r.0 == id).map_or(0, |r| r.1);
        let own = bag.shown().into_iter();
        // TODO: only from the bag itself, a golem could also sell what is in the bags that are worn; add those with their pages.
        let own = own.filter(|i| Some(i.id) != self.golem && sellable(i, bag, tables));
        own.map(|i| (i, i.count.saturating_sub(sold(i.id))))
            .filter(|r| r.1 > 0)
            .collect()
    }

    fn carry(&mut self, id: u32, into: bool, n: u16, bag: &Bag, tables: &Tables) {
        let Some(item) = bag.get(id) else { return };
        let at = self.goods.iter().position(|r| r.0 == id);
        if !into {
            if let Some(at) = at {
                self.goods[at].1 = self.goods[at].1.saturating_sub(n);
                self.goods.retain(|r| r.1 > 0);
            }
            return;
        }
        match at {
            Some(at) => {
                let most = item.count.min(MOST);
                self.goods[at].1 = self.goods[at].1.saturating_add(n).min(most);
            }
            None if self.goods.len() < KINDS && n > 0 => {
                let kept = if self.golem.is_some() {
                    item.price
                } else {
                    item.stall.0
                };
                let price = match kept as i64 {
                    0 => first_price(item.kind, self.golem.is_some(), tables),
                    price => price,
                };
                self.goods.push((id, n.min(item.count).min(MOST), price));
            }
            None => {}
        }
    }

    /// The highest and the lowest price.
    fn ends(&self) -> [i64; 2] {
        let prices = || self.goods.iter().map(|r| r.2).filter(|&p| p >= 0);
        [prices().max().unwrap_or(0), prices().min().unwrap_or(0)]
    }

    /// An amount that was typed counts when something else gets the keys.
    fn settle(&mut self, window: &mut Window) {
        let Some((control, item)) = self.typing.take() else {
            return;
        };
        let text = typed(window, control).unwrap_or_default();
        let n = text.parse::<i64>().unwrap_or(0);
        let [highest, lowest] = self.ends();
        let priced = self.goods.iter_mut().filter(|r| r.2 >= 0);
        match control {
            HIGHEST if n < highest => priced.for_each(|r| r.2 = r.2.min(n.max(1))),
            LOWEST if n > lowest => priced.for_each(|r| r.2 = r.2.max(n)),
            HIGHEST | LOWEST => {}
            _ => priced.filter(|r| r.0 == item).for_each(|r| r.2 = n.max(1)),
        }
    }

    /// The item in a row of the window.
    fn row(&self, control: u16, first: u16) -> Option<u32> {
        let row = usize::from(control.checked_sub(first)?);
        (row < ROWS).then(|| self.goods.get(self.first + row).map(|r| r.0))?
    }

    fn prepare(&mut self, window: &mut Window, active: bool, shelf: &mut Shelf, painter: &Painter) {
        let golem = self.golem.is_some();
        self.goods.retain_mut(|r| {
            r.1 = r.1.min(shelf.bag.get(r.0).map_or(0, |i| i.count));
            r.1 > 0
        });
        let (w, h) = window.size;
        let view = (((h - 19) / 46) as usize).min(ROWS);
        let first = window.scrolled(SCROLL_RIGHT);
        let first = first.min(self.goods.len().saturating_sub(view));
        let focus = window.focused_id().filter(|_| active);
        if self.typing.is_some_and(|(id, _)| Some(id) != focus) || self.first != first {
            self.settle(window);
            if first != self.first {
                window.focus_on(CANCEL);
            }
        }
        self.first = first;
        let focus = window.focused_id().filter(|_| active);
        self.typing = focus.and_then(|id| match id {
            HIGHEST | LOWEST => Some((id, 0)),
            _ => Some((id, self.row(id, PRICES)?)),
        });

        let (tables, texts) = (shelf.tables, shelf.texts);
        let left = self.left(shelf.bag, tables);
        let bag_rows = left.len().div_ceil(5);
        let top = window.scrolled(SCROLL_LEFT).min(bag_rows.saturating_sub(2));
        let line = if golem { 209 } else { 205 };
        let mut art = vec![Art::Sprite(
            Sprite(Sheet::Tabs, [0, 19, 40, 19]),
            (1, if golem { 22 } else { 24 }),
        )];
        lines(&mut art, line, h, !golem);
        let mut controls = vec![cross(w)];
        for n in 0..10 {
            let slot = left.get(top * 5 + n).map(|&(item, count)| {
                let mut slot = shelf.slot(item, true);
                slot.count = count;
                slot
            });
            let y = if golem { 48 } else { 51 } + 36 * (n / 5) as i32;
            let at = (9 + 36 * (n % 5) as i32, y);
            controls.push(grid_slot(LEFT + n as u16, at, slot.unwrap_or_default()));
        }
        let x = if golem { 191 } else { 189 };
        controls.push(scroll(SCROLL_LEFT, [x, 50, x + 16, 123], bag_rows, 2, top));

        for (i, key) in [
            "NUM_KIND_SELL",
            "SELL_TOTAL_PRICE",
            "MAX_SET_PRICE",
            "MIN_SET_PRICE",
        ]
        .into_iter()
        .enumerate()
        {
            let y = 142 + 20 * i as i32;
            let text = texts.get(&format!("GAME_GOLEMSHOP_{key}")).to_owned();
            art.push(Art::Text(Font::Small, (4, y), text, LABEL, true));
            let field = [78, y - 2, 203, y + 14];
            art.push(if i < 2 {
                Art::Light(field)
            } else {
                Art::Dark(field)
            });
        }
        let end = if golem { 202 } else { 199 };
        let count = format!("{}/{KINDS}", self.goods.len());
        right(painter, &mut art, count, (end, 142), BROWN);
        let rows = self.goods.iter().map(|r| (r.1, r.2));
        let total = commas(sum(rows, DIGITS as u64 - 1));
        right(
            painter,
            &mut art,
            total,
            (if golem { 202 } else { 200 }, 162),
            BROWN,
        );
        for ((id, n), y) in [HIGHEST, LOWEST]
            .into_iter()
            .zip(self.ends())
            .zip([180, 200])
        {
            let color = price_color(n as u64);
            controls.push(amount(
                id,
                [78, y, 125, 16],
                12,
                n as u64,
                color,
                &painter.small,
            ));
        }
        let field = if golem {
            [10, 225, 187, 43]
        } else {
            [10, 225, 188, 46]
        };
        let title = (TITLE, 90, self.title.as_str());
        controls.push(comment(
            window,
            field,
            title,
            texts,
            &painter.small,
            &mut art,
        ));

        // Before the rows: the mouse holds it by its number, and a row without a price has one control less.
        controls.push(scroll(
            SCROLL_RIGHT,
            [w - 20, 24, w - 4, h - 11],
            self.goods.len(),
            view,
            first,
        ));
        for (i, &(id, count, price)) in self.goods.iter().skip(first).take(view).enumerate() {
            let Some(item) = shelf.bag.get(id) else {
                continue;
            };
            let (y, i) = (46 * i as i32, i as u16);
            let mut slot = shelf.slot(item, true);
            (slot.item, slot.count) = (Some(CHOSEN | id), count);
            controls.push(grid_slot(RIGHT + i, (214, 24 + y), slot));
            let field = match golem {
                true => [257, 24 + y, w - 281],
                false => [254, 23 + y, w - 282],
            };
            let title = name(item, tables, texts);
            name_field(painter, &mut art, field, &title, BROWN);
            controls.push(Control {
                id: VIEWS + i,
                rect: [w - 74, 48 + y, w - 62, 60 + y],
                kind: Kind::Check(price < 0),
            });
            let text = texts.get("GAME_GOLEM_TRY_ITEM").to_owned();
            art.push(Art::Text(
                Font::Small,
                (w - 60, 48 + y),
                text,
                DARK_BROWN,
                false,
            ));
            if price < 0 {
                let text = texts.get("GAME_GOLEM_TRY_PRICE").to_owned();
                art.push(Art::Text(Font::Usual, (257, 46 + y), text, PALE_RED, true));
                continue;
            }
            let x = if golem { 281 } else { 284 };
            art.push(Art::Sprite(label(72, 144), (x - 27, 46 + y)));
            art.push(Art::Dark([284, 44 + y, w - 138, 60 + y]));
            let color = price_color(price as u64);
            let rect = [x, 44 + y, w - 138 - x, 16];
            controls.push(amount(
                PRICES + i,
                rect,
                12,
                price as u64,
                color,
                &painter.small,
            ));
            art.push(Art::Sprite(label(144, 144), (w - 132, 46 + y)));
            art.push(Art::Light([w - 105, 44 + y, w - 77, 60 + y]));
            let at = (w - if golem { 98 } else { 102 }, 47 + y);
            art.push(Art::Text(
                Font::Small,
                at,
                format!("{count:3}"),
                BROWN,
                false,
            ));
        }
        let button = |id, x, u| Control::button(id, [x, h - 25, 56, 16], Sheet::Buttons, (u, 0));
        controls.extend([button(DEAL, 40, 0), button(CANCEL, 124, 56)]);
        window.art = art;
        window.refill(controls);
    }

    /// What the server has to know. None if there is too much of something.
    fn packet(&self, bag: &Bag, title: &str) -> Option<Vec<u8>> {
        let golem = self.golem.is_some();
        // First what is not sold any more. For the own shop the client forgets that if the first item of the bag is sold as well (`0x7e6ed0`).
        let gone = bag.items.iter().filter_map(|i| {
            let (price, count) = if golem {
                (i.price, i.shop_count)
            } else {
                i.stall
            };
            let sold = self.goods.iter().any(|r| r.0 == i.id);
            (count > 0 && !sold).then_some((i.id, 0, price as i64))
        });
        // A golem is told only what has changed.
        let new = self.goods.iter().filter(|r| {
            !golem
                || bag
                    .get(r.0)
                    .is_none_or(|i| (i.shop_count, i.price as i64) != (r.1, r.2))
        });
        let rows: Vec<_> = gone.chain(new.copied()).collect();
        stall::set_up(golem, &rows, title)
    }
}

impl Stalls {
    /// `title`: what is written over a shop, and over a golem.
    pub fn hear(
        &mut self,
        news: &Stall,
        title: Option<String>,
        bag: &Bag,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
    ) -> Vec<Deed> {
        let line = |key: &str| vec![Deed::Line(texts.get(key).to_owned())];
        match *news {
            Stall::Answer(opcode, code) => {
                return answer(opcode, code).map_or(Vec::new(), |key| line(&key));
            }
            Stall::Opens(seller) | Stall::GolemOpens(seller) => {
                let golem = matches!(news, Stall::GolemOpens(_));
                if golem && title.is_none() {
                    return line("GAME_GOLEMSHOP_NOT_FOUND_GOLEM");
                }
                let closed = self.close_visit(desktop);
                let visit = Visit {
                    golem,
                    seller,
                    title: title.unwrap_or_default(),
                    goods: Vec::new(),
                    cart: Vec::new(),
                };
                let key = if golem {
                    "GAME_GOLEMSHOP_TITLE"
                } else {
                    "GAME_STALL_SELLTITLE"
                };
                desktop.open(Window {
                    id: visit.id(),
                    plain: golem,
                    at: (120, 100),
                    size: (528, 312),
                    title: Some(texts.get(key).to_owned()),
                    disabled: !golem,
                    ..Default::default()
                });
                self.visit = Some(visit);
                let setting = golem.then(|| self.close_setting(desktop)).flatten();
                return closed.into_iter().chain(setting).collect();
            }
            Stall::Goods(ref item) | Stall::GolemGoods(ref item) => {
                let golem = matches!(news, Stall::GolemGoods(_));
                let visit = self.visit.as_mut().filter(|v| v.golem == golem);
                let Some(visit) = visit.filter(|_| tables.items.contains_key(&item.kind)) else {
                    return Vec::new();
                };
                let (price, count) = match golem {
                    true => (item.price, item.shop_count),
                    false => item.stall,
                };
                let ware = Ware {
                    item: Item {
                        count,
                        ..(**item).clone()
                    },
                    price: price as i64,
                };
                let at = visit.goods.iter().position(|w| w.item.id == item.id);
                match at {
                    Some(at) => visit.goods[at] = ware,
                    None if visit.goods.len() < KINDS => visit.goods.push(ware),
                    None => {}
                }
            }
            Stall::Ready => {
                if let Some(window) = desktop.window(BUYING) {
                    window.disabled = false;
                }
            }
            Stall::Closes(n) => {
                let mut deeds = match n {
                    1..=6 | 8..=10 => line(&format!("GAME_SMSG_STALL_VEN_CLOSE_ERR{n}")),
                    _ => Vec::new(),
                };
                if self.visit.as_ref().is_some_and(|v| !v.golem) {
                    deeds.extend(self.close_visit(desktop));
                }
                return deeds;
            }
            Stall::Left(id, left) => {
                if let Some(visit) = self.visit.as_mut().filter(|v| !v.golem) {
                    if let Some(at) = visit.cart.iter().position(|w| w.item.id == id) {
                        let ware = visit.cart.remove(at);
                        if visit.goods.iter().all(|w| w.item.id != id) {
                            visit.goods.push(ware);
                        }
                    }
                    let mut goods = visit.goods.iter_mut();
                    if let Some(row) = goods.find(|w| w.item.id == id) {
                        row.item.count = left;
                    }
                    visit.goods.retain(|w| w.item.count > 0);
                }
            }
            Stall::SetUp { result, ref title } => {
                self.mine = false;
                if result < 0 {
                    return answer(0x190B, result).map_or(Vec::new(), |key| line(&key));
                }
                return self.open_setting(None, title, bag, desktop, texts, tables);
            }
            // Lumeris sends this to whoever has bought something, with the number of an item of the seller.
            Stall::Own((id, count, price)) if self.mine => {
                if let Some(mut item) = bag.get(id).cloned() {
                    item.stall = (price as u64, count);
                    return vec![Deed::Bag(Change::Items(vec![item]))];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// The window for the own shop, or for what the golem with this number sells.
    pub fn open_setting(
        &mut self,
        golem: Option<u32>,
        title: &str,
        bag: &Bag,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
    ) -> Vec<Deed> {
        let deeds = self.close_setting(desktop);
        let own = bag
            .shown()
            .into_iter()
            .filter(|i| sellable(i, bag, tables) && Some(i.id) != golem);
        let goods = own.filter_map(|i| {
            let (price, count) = match golem {
                Some(_) => (i.price, i.shop_count),
                None => i.stall,
            };
            let count = count.min(i.count);
            let price = match price as i64 {
                0 => first_price(i.kind, golem.is_some(), tables),
                price => price,
            };
            (count > 0).then_some((i.id, count, price))
        });
        let setting = Setting {
            golem,
            goods: goods.take(KINDS).collect(),
            title: title.chars().take(99).collect(),
            typing: None,
            first: 0,
        };
        desktop.open(Window {
            id: setting.id(),
            plain: true,
            at: (120, 100),
            size: (546, 301),
            title: Some(texts.get("GAME_GOLEM_SALEPRICE_TITLE").to_owned()),
            ..Default::default()
        });
        self.setting = Some(setting);
        deeds.into_iter().collect()
    }

    fn close_visit(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let visit = self.visit.take()?;
        desktop.close(visit.id());
        let packet = if visit.golem {
            stall::LEFT_GOLEM
        } else {
            stall::LEFT
        };
        Some(Deed::Send(packet.to_vec()))
    }

    fn close_setting(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let setting = self.setting.take()?;
        desktop.close(setting.id());
        let packet = match setting.golem {
            Some(_) => stall::SELLING_CLOSED,
            None => stall::SET_UP_CLOSED,
        };
        Some(Deed::Send(packet.to_vec()))
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Vec<Deed> {
        let deeds = [self.close_visit(desktop), self.close_setting(desktop)];
        deeds.into_iter().flatten().collect()
    }

    /// Asks for the window of the own shop, or closes it.
    pub fn toggle(&mut self, desktop: &mut Desktop) -> Deed {
        let open = self.setting.as_ref().is_some_and(|s| s.golem.is_none());
        let closed = open.then(|| self.close_setting(desktop)).flatten();
        closed.unwrap_or_else(|| Deed::Send(stall::SET_UP.to_vec()))
    }

    /// The goods to try on, if the button was one for that, and where.
    pub fn preview(
        &self,
        (id, control): Command,
        desktop: &mut Desktop,
    ) -> Option<((u32, u32), (i32, i32))> {
        let visit = self.visit.as_ref().filter(|v| v.id() == id)?;
        let row = control.checked_sub(PREVIEW).map(usize::from)?;
        let window = desktop.window(id)?;
        let ware = visit.goods.get(window.scrolled(SCROLL_RIGHT) + row)?;
        let (x, y) = window.at;
        Some(((ware.item.kind, ware.item.look), (x - 16, y + 16)))
    }

    /// What the mouse has in these windows.
    pub fn item(&self, window: u16, id: u32, bag: &Bag) -> Option<Item> {
        let number = id & !CHOSEN;
        match &self.visit {
            Some(visit) if visit.id() == window => {
                let list = if id == number {
                    &visit.goods
                } else {
                    &visit.cart
                };
                Some(list.iter().find(|w| w.item.id == number)?.item.clone())
            }
            _ => bag.get(number).cloned(),
        }
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &Painter,
        fitting: bool,
    ) {
        if let Some(visit) = &self.visit
            && let Some(window) = desktop.window(visit.id())
        {
            visit.prepare(window, shelf, painter, fitting);
        }
        if let Some(setting) = &mut self.setting {
            let active = desktop.active() == Some(setting.id());
            if let Some(window) = desktop.window(setting.id()) {
                setting.prepare(window, active, shelf, painter);
            }
        }
    }

    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, text: &Text) -> Vec<Deed> {
        let Some((window, id, whole)) = moved(desktop, &WINDOWS) else {
            return Vec::new();
        };
        let (number, into) = (id & !CHOSEN, id & CHOSEN == 0);
        let (bag, tables, texts) = (shelf.bag, shelf.tables, shelf.texts);
        let (kind, have) = if let Some(setting) = self.setting.as_ref().filter(|s| s.id() == window)
        {
            let Some(item) = bag.get(number) else {
                return Vec::new();
            };
            let sold = setting
                .goods
                .iter()
                .find(|r| r.0 == number)
                .map_or(0, |r| r.1);
            let left = item.count.saturating_sub(sold);
            (item.kind, if into { left } else { sold })
        } else if let Some(visit) = self.visit.as_mut() {
            let list = if into { &visit.goods } else { &visit.cart };
            let found = list.iter().find(|w| w.item.id == number && w.price >= 0);
            let Some(ware) = found else { return Vec::new() };
            (ware.item.kind, ware.item.count)
        } else {
            return Vec::new();
        };
        // TODO: without the two questions about a partner that has learnt something, add them once those texts are missed.
        let have = have.min(MOST);
        if have > 1 && !whole {
            let many = (number, kind, have, Purpose::Shop(window, into));
            shelf.stock.ask_how_many(many, desktop, tables, texts, text);
            return Vec::new();
        }
        self.carry((window, into), number, have, bag, tables, texts);
        Vec::new()
    }

    /// Moves so many of an item into the cart, or into the own shop, or back.
    pub fn carry(
        &mut self,
        (window, into): (u16, bool),
        id: u32,
        n: u16,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
    ) {
        if let Some(setting) = self.setting.as_mut().filter(|s| s.id() == window) {
            return setting.carry(id, into, n, bag, tables);
        }
        let Some(visit) = self.visit.as_mut().filter(|v| v.id() == window) else {
            return;
        };
        if !into {
            return carry(&mut visit.cart, &mut visit.goods, id, n);
        }
        // Only a golem's window counts the money already here.
        let ware = visit.goods.iter().find(|w| w.item.id == id);
        let more = ware.map_or(0, |w| sum([(n, w.price)].into_iter(), u64::MAX));
        if visit.golem && visit.total().saturating_add(more) > bag.gold {
            self.message = Some(texts.get("GAME_SHOP_SHORT_MONEY").to_owned());
            return;
        }
        carry(&mut visit.goods, &mut visit.cart, id, n);
    }

    pub fn command(
        &mut self,
        (window, control): (u16, u16),
        desktop: &mut Desktop,
        bag: &Bag,
        texts: &Texts,
    ) -> Vec<Deed> {
        let wrong = || vec![Deed::Line(texts.get("GAME_SMSG_TRANSPORT_ERR3").to_owned())];
        if let Some(visit) = self.visit.as_ref().filter(|v| v.id() == window) {
            let mut deeds = Vec::new();
            match control {
                CANCEL | CLOSE => {}
                DEAL => {
                    let cart = visit.cart.iter();
                    let rows: Vec<_> = cart.map(|w| (w.item.id, w.item.count, w.price)).collect();
                    match stall::buy(visit.golem, visit.seller, &rows) {
                        Some(packet) if rows.iter().all(|r| r.1 <= MOST) => {
                            deeds.push(Deed::Send(packet));
                        }
                        _ => return wrong(),
                    }
                }
                _ => return Vec::new(),
            }
            deeds.extend(self.close_visit(desktop));
            return deeds;
        }
        let Some(setting) = self.setting.as_mut().filter(|s| s.id() == window) else {
            return Vec::new();
        };
        let Some(open) = desktop.window(window) else {
            return Vec::new();
        };
        match control {
            // Enter after an amount or the title.
            OK => {
                setting.settle(open);
                open.focus_on(CANCEL);
                Vec::new()
            }
            DEAL => {
                setting.settle(open);
                let title = typed(open, TITLE).unwrap_or_default();
                let Some(packet) = setting.packet(bag, &title) else {
                    return wrong();
                };
                let golem = setting.golem.is_some();
                let mut items = bag.items.clone();
                for item in &mut items {
                    let row = setting.goods.iter().find(|r| r.0 == item.id);
                    match (golem, row) {
                        (true, Some(r)) => (item.shop_count, item.price) = (r.1, r.2 as u64),
                        (true, None) => item.shop_count = 0,
                        // What is sold the server tells itself, but not what is not sold any more.
                        (false, None) => item.stall.1 = 0,
                        (false, Some(_)) => {}
                    }
                }
                match golem {
                    true => self.ordered = Some(!setting.goods.is_empty()),
                    false => self.mine = true,
                }
                let mut deeds = vec![Deed::Bag(Change::Items(items)), Deed::Send(packet)];
                deeds.extend(self.close_setting(desktop));
                deeds
            }
            CANCEL | CLOSE => self.close_setting(desktop).into_iter().collect(),
            _ => {
                setting.settle(open);
                if let Some(id) = setting.row(control, VIEWS) {
                    let row = setting.goods.iter_mut().find(|r| r.0 == id);
                    row.into_iter()
                        .for_each(|r| r.2 = if r.2 < 0 { 1 } else { -1 });
                }
                Vec::new()
            }
        }
    }
}

/// What the mouse did with an icon of these windows: window and item, and whether all of it is meant. An icon that is let go of over its window
/// goes to the other list, wherever that is.
pub fn moved(desktop: &mut Desktop, windows: &[u16]) -> Option<(u16, u32, bool)> {
    let twice = desktop.twice.take_if(|(id, _)| windows.contains(id));
    let drop = desktop.dropped.take_if(|d| windows.contains(&d.from));
    let within = drop.filter(|d| d.to.is_some_and(|(id, _)| id == d.from));
    let twice = twice.map(|(window, id)| (window, id, true));
    twice.or(within.map(|d| (d.from, d.item, false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::BODY;

    fn some(id: u32, kind: u32, count: u16, stall: (u64, u16)) -> Item {
        Item {
            id,
            kind,
            count,
            place: BODY,
            stall,
            ..Default::default()
        }
    }

    #[test]
    fn a_cart_takes_and_gives_back() {
        let ware = |id, count, price| Ware {
            item: some(id, 1, count, (0, 0)),
            price,
        };
        let (mut goods, mut cart) = (vec![ware(5, 3, 7), ware(6, 1, -1)], Vec::new());
        carry(&mut goods, &mut cart, 5, 2);
        carry(&mut goods, &mut cart, 6, 1);
        assert_eq!((goods.len(), cart.len(), goods[0].item.count), (2, 1, 1));
        carry(&mut goods, &mut cart, 5, 9);
        assert_eq!((goods.len(), cart[0].item.count), (1, 3));
        assert_eq!(sum(cart.iter().map(|w| (w.item.count, w.price)), 100), 21);
        carry(&mut cart, &mut goods, 5, 3);
        assert_eq!((cart.len(), goods.len()), (0, 2));
    }

    #[test]
    fn answers_have_texts() {
        assert_eq!(answer(0x191B, -7).unwrap(), "GAME_SMSG_STALL_VEN_DEAL_ERR7");
        assert_eq!(answer(0x17EC, 0).unwrap(), "GAME_SMSG_GOLEM_SETSHOPERR0");
        assert_eq!((answer(0x191B, 0), answer(0x191B, i32::MIN)), (None, None));
    }

    #[test]
    fn the_own_shop() {
        let data = std::path::Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (mut desktop, mut bag, mut stalls) =
            (Desktop::default(), Bag::default(), Stalls::default());
        const POTION: u32 = 10_000_103;
        bag.items = vec![some(5, POTION, 3, (0, 0)), some(7, POTION, 9, (80, 20))];
        let news = Stall::SetUp {
            result: 0,
            title: "Hi".into(),
        };
        stalls.hear(&news, None, &bag, &mut desktop, &texts, &tables);
        // What was sold before starts there, up to what there is.
        assert_eq!(stalls.setting.as_ref().unwrap().goods, [(7, 9, 80)]);
        stalls.carry((SETTING, true), 5, 2, &bag, &tables, &texts);
        stalls.carry((SETTING, false), 7, 9, &bag, &tables, &texts);
        let first = first_price(POTION, false, &tables);
        let setting = stalls.setting.as_mut().unwrap();
        assert_eq!(setting.goods, [(5, 2, first)]);
        setting.goods.extend([(8, 1, -1), (9, 1, 500)]);
        let window = desktop.window(SETTING).unwrap();
        let text = Text::open(14).unwrap();
        // All above are lowered; what is only shown stays.
        window
            .controls
            .push(amount(HIGHEST, [0; 4], 13, 200, 0, &text));
        setting.typing = Some((HIGHEST, 0));
        setting.settle(window);
        assert_eq!(setting.goods[1..], [(8, 1, -1), (9, 1, 200)]);
        setting.goods.truncate(1);
        let deeds = stalls.command((SETTING, DEAL), &mut desktop, &bag, &texts);
        let packets = deeds.into_iter().filter_map(|d| match d {
            Deed::Send(packet) => Some(packet),
            Deed::Bag(change) => {
                bag.apply(change, &tables);
                None
            }
            _ => panic!("not a packet"),
        });
        let sent = stall::set_up(false, &[(7, 0, 80), (5, 2, first)], "").unwrap();
        assert_eq!(
            packets.collect::<Vec<_>>(),
            [sent, stall::SET_UP_CLOSED.to_vec()]
        );
        // Not while its partner possesses the player.
        assert!(sellable(&bag.items[0], &bag, &tables));
        bag.possessing[1] = 5;
        assert!(!sellable(&bag.items[0], &bag, &tables));
        assert!(sellable(&bag.items[1], &bag, &tables));
        // Its number is not that of the next time.
        assert_eq!(bag.items[1].stall, (80, 0));
        let own = Stall::Own((5, 2, first));
        let told = stalls.hear(&own, None, &bag, &mut desktop, &texts, &tables);
        for deed in told {
            if let Deed::Bag(change) = deed {
                bag.apply(change, &tables);
            }
        }
        assert_eq!(bag.items[0].stall, (first as u64, 2));
        stalls.mine = false;
        let late = Stall::Own((5, 1, 9));
        let told = stalls.hear(&late, None, &bag, &mut desktop, &texts, &tables);
        assert!(told.is_empty());
    }
}
