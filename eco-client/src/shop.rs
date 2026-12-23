//! Buying from an NPC and selling to it.
//!
//! From eco.exe: opening `0x7cbab0` and `0x7cb890`, buying `0x7cb940`, `0x7ccb90`, `0x7cefe0`, `0x7d1210`, `0x7d1da0` and `0x7ceb80`, selling
//! `0x7cdc40`, `0x7cfbc0`, `0x7d2e30`, `0x7d2fa0` and `0x7d2570`, what is chosen `0x7d2c90`, `0x7cbe80`, `0x7cc510`, `0x7d0ec0`, `0x7d0f80`,
//! `0x7cbd10` and `0x7cbf80`, sums `0x7d1cc0`, `0x7d1c10`, `0x7d2ad0` and `0x7d2850`, colours of prices `0x88f730`, closing `0x7cee80`.
//!
//! Names stand in fields (static controls that draw as `0x9a6e20`), and the button beside "Able" opens [`crate::fitting`].
//!
//! Not here: the shops in castles.

use crate::bag::Bag;
use crate::fitting;
use crate::info::Texts;
use crate::look::{EVENT, PRICE, STACKABLE, Tables, VOLUME, WEIGHT};
use crate::stock::{Deed, Shelf, as_new, name, wearable};
use crate::text::BROWN;
use crate::ui::{
    Art, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, LOCK, OK, Painter, Sheet,
    Slot, Sprite, Window, caption, commas,
};
use eco_protocol::goods::{self, Goods};
use eco_protocol::item::{BODY, EXCHANGEABLE, Item, TRANSFORMED};

const BUYING: u16 = 0x210;
const SELLING: u16 = 0x211;
pub const WINDOWS: [u16; 2] = [BUYING, SELLING];

const DEAL: u16 = 0x156;
const BANK: u16 = 0x12E;
const SCROLL: u16 = 0x300;
/// And one more for each row.
const ROW: u16 = 0x310;
const EDIT: u16 = 0x320;
const UP: u16 = 0x330;
const DOWN: u16 = 0x340;
const CART: u16 = 0x350;
/// Shows how the goods look.
const PREVIEW: u16 = 0x360;

/// Marks what lies in the cart where the mouse takes it.
const CARTED: u32 = 1 << 31;
const ROWS: usize = 10;
/// A bank card.
const CARD: u32 = 10_037_800;
const MOST_GOLD: u64 = 1_000_000_000_000;

const WHITE: u32 = u32::MAX;
const RED: u32 = 0xFFFF_0000;
const GREY: u32 = 0xFF80_8080;
const OUT_OF_REACH: u32 = 0xFF7F_7F7F;

/// `0x88f730`
pub fn price_color(price: u64) -> u32 {
    const COLORS: [u32; 10] = [
        WHITE,
        0xFF00_CC00,
        0xFF00_99FF,
        0xFFFF_99FF,
        0xFFFF_9933,
        0xFFFF_0033,
        0xFFCC_FF99,
        0xFFCC_FFFF,
        0xFFFF_CC99,
        0xFFFF_9999,
    ];
    // White up to three digits, and another colour for each one more.
    let digits = price.max(1).ilog10() as usize;
    COLORS[digits.saturating_sub(2).min(9)]
}

struct Deal {
    selling: bool,
    /// What is for sale here.
    kinds: Vec<u32>,
    rate: u32,
    /// The most that the shop pays for one piece.
    limit: u32,
    money: u64,
    bank: u64,
    currency: u8,
    /// Kinds of items, or own ones, and how many.
    cart: Vec<(u32, u32)>,
    with_bank: bool,
}

#[derive(Default)]
pub struct Shop {
    deal: Option<Deal>,
    /// Shows who can wear what, and has the buttons for how it looks.
    pub fitting: bool,
}

fn stacks(kind: u32, tables: &Tables) -> bool {
    let row = tables.items.get(&kind);
    row.is_some_and(|i| i.column(STACKABLE) != 0)
}

/// Name of the text that says why something cannot be chosen.
type Refused = Option<&'static str>;

impl Deal {
    /// Buying costs something, selling need not bring anything.
    fn price(&self, kind: u32, tables: &Tables) -> u64 {
        let price = tables
            .items
            .get(&kind)
            .map_or(0, |i| i.column(PRICE).max(0) as u64);
        let price = price * u64::from(self.rate) / 1000;
        if self.selling { price } else { price.max(1) }
    }

    fn kind(&self, id: u32, bag: &Bag) -> u32 {
        if self.selling {
            bag.get(id).map_or(0, |i| i.kind)
        } else {
            id
        }
    }

    fn total(&self, bag: &Bag, tables: &Tables) -> u64 {
        let rows = self.cart.iter();
        let sum = rows
            .map(|&(id, n)| {
                self.price(self.kind(id, bag), tables)
                    .saturating_mul(n.into())
            })
            .fold(0u64, u64::saturating_add);
        match (self.with_bank, self.selling) {
            (false, _) => sum,
            (true, false) => sum.saturating_mul(110) / 100,
            (true, true) => sum.saturating_mul(90) / 100,
        }
    }

    fn chosen(&self, id: u32) -> u32 {
        let rows = self.cart.iter().filter(|r| r.0 == id);
        rows.map(|r| r.1).sum()
    }

    /// Puts so many in the cart, whatever was there.
    fn set(&mut self, id: u32, n: u32, bag: &Bag, tables: &Tables) -> Refused {
        let stacks = self.selling || stacks(id, tables);
        let at = self.cart.iter().position(|r| r.0 == id);
        if let Some(at) = at.filter(|_| stacks) {
            match n {
                0 => _ = self.cart.remove(at),
                n => self.cart[at].1 = n,
            }
            return None;
        }
        // The others have a row each.
        let wanted = if stacks { n.min(1) } else { n };
        while self.chosen(id) > wanted {
            let at = self.cart.iter().rposition(|r| r.0 == id)?;
            self.cart.remove(at);
        }
        for _ in self.chosen(id)..wanted {
            if !self.selling && bag.items.len() + self.cart.len() + 1 > 100 {
                return Some("GAME_SMSG_WAREHOUSE_ERR5");
            }
            if self.cart.len() >= ROWS {
                return Some("GAME_SHOP_CANT_TRADE_ONCE");
            }
            self.cart.push((id, if stacks { n } else { 1 }));
        }
        None
    }

    /// The most that can be chosen of something, and what one more is after that.
    fn step(&mut self, id: u32, up: bool, bag: &Bag, tables: &Tables) -> Refused {
        let now = self.chosen(id);
        let stacks = stacks(id, tables);
        let most = match self.selling {
            true => bag.get(id).map_or(0, |i| i.count.into()),
            false if stacks => 999,
            false => u32::MAX,
        };
        let n = match up {
            true if now < most => now + 1,
            // The whole stack was in the cart. A shop starts again.
            true => u32::from(!self.selling),
            false if now > 0 => now - 1,
            false if self.selling || stacks => most,
            false => 1,
        };
        self.set(id, n, bag, tables)
    }

    /// Whether the number of it is grey (`0x7cfbc0`).
    fn grey(&self, item: &Item, bag: &Bag, tables: &Tables) -> bool {
        let flags = |kind| tables.items.get(&kind).map_or(0, |r| r.column(EVENT));
        self.price(item.kind, tables) > self.limit.into()
            || flags(item.kind) & 0x41 != 0
            || flags(item.look) & 0x200 != 0
            || tables.items.get(&item.kind).is_some_and(|r| r.locked)
            || bag.locks(item, EXCHANGEABLE | TRANSFORMED)
    }

    /// `0x7d2570`. What costs real money, money and chips cannot be sold either, though their number stays white.
    fn sells(&self, item: &Item, bag: &Bag, tables: &Tables) -> bool {
        let row = tables.items.get(&item.kind);
        row.is_some_and(|r| !r.cash && !matches!(r.class, 0x10 | 0x0C))
            && !self.grey(item, bag, tables)
    }

    /// Weight and volume of what is in the cart, in tenths.
    fn load(&self, bag: &Bag, tables: &Tables) -> [i64; 2] {
        [VOLUME, WEIGHT].map(|column| {
            let rows = self.cart.iter().map(|&(id, n)| {
                let row = tables.items.get(&self.kind(id, bag));
                i64::from(row.map_or(0, |i| i.column(column))) * i64::from(n)
            });
            rows.sum::<i64>() * if self.selling { -1 } else { 1 }
        })
    }

    fn price_text(&self, n: u64, texts: &Texts) -> String {
        let word = match self.currency {
            0 => "GAME_BBS_GOLD",
            2 => "GAME_BBS_ECOIN",
            _ => "GAME_BBS_POINT",
        };
        format!("{}{}", commas(n), texts.get(word))
    }
}

/// The number of a row in the window, if the control has one.
fn row(control: u16, first: u16) -> Option<usize> {
    let n = control.checked_sub(first)?;
    (n < 0x10).then_some(n.into())
}

impl Shop {
    fn id(&self) -> Option<u16> {
        self.deal
            .as_ref()
            .map(|d| if d.selling { SELLING } else { BUYING })
    }

    /// Opens the window that the script asks for.
    pub fn hear(&mut self, news: &Goods, bag: &Bag, desktop: &mut Desktop, texts: &Texts) {
        let deal = match *news {
            Goods::Buy {
                rate,
                ref kinds,
                money,
                bank,
                currency,
            } => Deal {
                selling: false,
                kinds: kinds.clone(),
                rate,
                limit: 0,
                money: match currency {
                    0 => bag.gold,
                    // The client keeps no more than this of the others.
                    _ => u64::from(money as u32).min(i32::MAX as u64),
                },
                bank,
                currency,
                cart: Vec::new(),
                with_bank: false,
            },
            Goods::Sell { rate, limit, bank } => Deal {
                selling: true,
                kinds: Vec::new(),
                rate,
                limit: limit.min(i32::MAX as u32),
                money: bag.gold,
                bank,
                currency: 0,
                cart: Vec::new(),
                with_bank: false,
            },
            _ => return,
        };
        let title = match deal.currency {
            1 => "GAME_SHOP_TITLE_CP",
            2 => "GAME_SHOP_TITLE_ECOIN",
            3 => "GAME_SHOP_TITLE_ABYSS",
            _ => "GAME_SHOP_TITLE",
        };
        self.deal = Some(deal);
        for id in [WINDOWS[0], WINDOWS[1], fitting::WINDOW] {
            desktop.close(id);
        }
        desktop.open(Window {
            id: self.id().unwrap_or(BUYING),
            at: (100, 60),
            // Its style has no grip (`0x12c08000` in `0x7cb940` and `0x7cbd10`), so it stays as large as this.
            size: (540, 301),
            title: Some(texts.get(title).to_owned()),
            ..Default::default()
        });
    }

    /// However it closes, the script hears of it, and what was tried on goes with it (`0x7cee80`).
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        desktop.close(self.id()?);
        desktop.close(fitting::WINDOW);
        self.deal = None;
        Some(Deed::Send(goods::SHOP_CLOSED.to_vec()))
    }

    /// The goods to try on, if the button was one for that, and where.
    pub fn preview(
        &self,
        (id, control): Command,
        desktop: &mut Desktop,
    ) -> Option<((u32, u32), (i32, i32))> {
        let row = row(control, PREVIEW).filter(|_| id == BUYING)?;
        let window = desktop.window(id)?;
        let kind = self
            .deal
            .as_ref()?
            .kinds
            .get(window.scrolled(SCROLL) + row)?;
        Some(((*kind, 0), (window.at.0 - 16, window.at.1 + 16)))
    }

    /// What the mouse has in this window: the item, or what one like it is.
    pub fn item(&self, id: u32, bag: &Bag, tables: &Tables) -> Option<Item> {
        let deal = self.deal.as_ref()?;
        let id = match id & CARTED {
            0 => id,
            _ => deal.cart.get((id & !CARTED) as usize)?.0,
        };
        if deal.selling {
            return bag.get(id).cloned();
        }
        Some(as_new(id, tables))
    }

    /// The goods that show: item, and whether it can be chosen.
    fn goods(&self, bag: &Bag, tables: &Tables) -> Vec<(Item, bool)> {
        let Some(deal) = &self.deal else {
            return Vec::new();
        };
        if deal.selling {
            let own = bag.shown().into_iter();
            return own
                .map(|i| (i.clone(), deal.sells(i, bag, tables)))
                .collect();
        }
        let kinds = deal.kinds.iter();
        kinds.map(|&kind| (as_new(kind, tables), true)).collect()
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let goods = self.goods(shelf.bag, shelf.tables);
        let Some(deal) = &mut self.deal else { return };
        let id = if deal.selling { SELLING } else { BUYING };
        // Items may go while the window is open.
        if deal.selling {
            let there = |r: &(u32, u32)| shelf.bag.get(r.0).is_some_and(|i| i.place == BODY);
            deal.cart.retain(there);
        }
        let Some(window) = desktop.window(id) else {
            return;
        };
        let (texts, tables) = (shelf.texts, shelf.tables);
        let (w, h) = window.size;
        // Goods on the right when buying, on the left when selling, and the cart on the other side.
        let (side, cart) = if deal.selling { (0, w - 225) } else { (225, 0) };
        let step = if deal.selling || !self.fitting {
            46
        } else {
            69
        };
        let view = (((h - 19) / step) as usize).min(ROWS);
        let first = window
            .scrolled(SCROLL)
            .min(goods.len().saturating_sub(view));

        let label = |u, v, w| Sprite(Sheet::Labels, [u, v, w, 12]);
        let part = |u, v, w, h| Sprite(Sheet::Frames, [u, v, w, h]);
        let right = |text: &str, x: i32| x - painter.small.width(text);
        let mut art = vec![
            Art::Stretch(part(16, 84, 16, 16), [cart, 42, cart + 225, 58]),
            Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (cart + 10, 24)),
            // The two windows are not alike to the pixel.
            Art::Stretch(
                part(16, 84, 16, 16),
                match deal.selling {
                    true => [cart, 131, cart + 224, 147],
                    false => [1, 131, 225, 147],
                },
            ),
        ];
        let line = if deal.selling { cart } else { 225 };
        art.push(Art::Stretch(
            part(32, 84, 16, 16),
            [line, 16, line + 16, h - 1],
        ));
        let mut controls = vec![caption(CLOSE, w, 0, false), caption(LOCK, w, 1, false)];

        // The sums. The words for ecoin and abyss matter are in other places.
        let total = deal.total(shelf.bag, tables);
        let other = Sheet::Labels2;
        let words = match deal.currency {
            1 => [
                Sprite(other, [48, 240, 48, 12]),
                Sprite(other, [96, 240, 48, 12]),
            ],
            2 => [
                Sprite(other, [193, 12, 53, 12]),
                Sprite(other, [193, 24, 53, 12]),
            ],
            3 => [
                Sprite(other, [201, 108, 46, 12]),
                Sprite(other, [201, 120, 46, 12]),
            ],
            _ => [
                label(if deal.selling { 72 } else { 0 }, 132, 72),
                label(144, 132, 72),
            ],
        };
        let (x, field_down, text_down) = match deal.selling {
            false => (cart + 19, 0, [0, 0]),
            true => (cart + 15, 4, [1, 5]),
        };
        let short = !deal.selling && {
            let purse = if deal.with_bank {
                deal.bank
            } else {
                deal.money
            };
            purse < total
        };
        let bold = |chosen| match chosen {
            true if short => RED,
            true => BROWN,
            false => GREY,
        };
        let sums = [
            (total, BROWN),
            (deal.money, bold(!deal.with_bank)),
            (deal.bank, bold(deal.with_bank)),
        ];
        let lines = if deal.currency == 0 { 3 } else { 2 };
        let words = words.into_iter().chain([label(0, 144, 72)]);
        for (((sum, color), word), y) in sums.into_iter().zip(words).zip((0..lines).map(|i| 20 * i))
        {
            art.push(Art::Sprite(word, (x, 142 + y)));
            art.push(Art::Light([cart + 105, 140 + y, cart + 220, 156 + y]));
            let text = deal.price_text(sum, texts);
            let at = (right(&text, cart + 220), 142 + y + text_down[0]);
            art.push(Art::Text(Font::Small, at, text, color, false));
        }
        let load = deal.load(shelf.bag, tables);
        for (i, (word, n)) in [
            (label(84, 168, 84), 1),
            (label(0, 180, 84), 0),
            (label(84, 180, 84), 0),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 200 + 20 * i as i32;
            art.push(Art::Sprite(word, (x, y + 2)));
            let top = y + field_down;
            art.push(Art::Light([cart + 105, top, cart + 220, top + 16]));
            let now = ((i64::from(shelf.bag.load[n]) + load[n]) / 10).clamp(0, 99_999);
            let most = i64::from(shelf.bag.most[n] / 10);
            let text = format!("{now:4}/{most:4}");
            let color = if now > most { RED } else { BROWN };
            let at = (right(&text, cart + 218), y + 2 + text_down[1]);
            art.push(Art::Text(Font::Small, at, text, color, false));
        }
        if deal.currency == 0 {
            let at = if deal.selling {
                (cart + 3, 182)
            } else {
                (6, 182)
            };
            if shelf.bag.items.iter().any(|i| i.kind == CARD) {
                let u = if deal.with_bank { 36 } else { 24 };
                let rect = [at.0, at.1, 10, 10];
                controls.push(Control::button(BANK, rect, Sheet::Buttons, (u, 240)).looks([0; 5]));
            } else {
                let to = [at.0, at.1, at.0 + 10, at.1 + 10];
                art.push(Art::Stretch(Sprite(Sheet::Buttons, [0, 240, 12, 12]), to));
            }
        }
        let (deal_at, cancel_at) = match deal.selling {
            true => (cart + 34, cart + 113),
            false => (40, 124),
        };
        let (sheet, corner) = match deal.currency {
            0 if deal.selling => (Sheet::Buttons, (168, 80)),
            0 => (Sheet::Buttons, (112, 80)),
            _ => (Sheet::Leave, (200, 64)),
        };
        controls.push(Control::button(
            DEAL,
            [deal_at, h - 25, 56, 16],
            sheet,
            corner,
        ));
        let cancel = [cancel_at, h - 25, 56, 16];
        controls.push(Control::button(CANCEL, cancel, Sheet::Buttons, (56, 0)));
        for n in 0..ROWS {
            let (x, y) = (
                cart + if deal.selling { 12 } else { 13 } + 36 * (n % 5) as i32,
                51 + 36 * (n / 5) as i32,
            );
            let mut slot = Slot {
                tip: texts
                    .get(if deal.selling {
                        "GAME_SHOP_SELL_HELP_2"
                    } else {
                        "GAME_SHOP_BUY_HELP_2"
                    })
                    .to_owned(),
                ..Default::default()
            };
            if let Some(&(id, count)) = deal.cart.get(n) {
                let item = match deal.selling {
                    true => shelf.bag.get(id).cloned().unwrap_or_default(),
                    false => as_new(id, tables),
                };
                slot = shelf.slot(&item, true);
                (slot.item, slot.count) = (Some(CARTED | n as u32), count as u16);
            }
            slot.frame = Some(part(104, 0, 36, 36));
            controls.push(Control {
                id: CART + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }

        // Before the rows: the mouse holds it by its number, and rows have more or fewer controls.
        let bar = match deal.selling {
            true => [cart - 21, 24, cart - 5, h - 11],
            false => [w - 22, 24, w - 6, h - 12],
        };
        controls.push(Control {
            id: SCROLL,
            rect: bar,
            kind: Kind::Scroll {
                rows: goods.len(),
                view,
                first,
            },
        });

        let edited = window.focused_id().and_then(|id| row(id, EDIT));
        for (i, (item, allowed)) in goods.iter().skip(first).take(view).enumerate() {
            let (y, id, n) = (
                step * i as i32,
                i as u16,
                if deal.selling { item.id } else { item.kind },
            );
            let mut slot = shelf.slot(item, true);
            let chosen = deal.chosen(n);
            // What is wholly chosen cannot be taken again (`0x7d2570`).
            let full = deal.selling && chosen >= item.count.into();
            slot.item = (*allowed && !full).then_some(n);
            slot.frame = Some(part(if *allowed && !full { 104 } else { 140 }, 0, 36, 36));
            let place = |x: i32, y0: i32, w: i32, h: i32| [x, y0 + y, w, h];
            let to = |[x, y, w, h]: [i32; 4]| [x, y, x + w, y + h];
            controls.push(Control {
                id: ROW + id,
                rect: to(place(side + 9, 24, 36, 36)),
                kind: Kind::Slot(slot),
            });
            let title = name(item, tables, texts);
            // One is cut to its field (`0x9ab610`), the other is not (`0x9ab680`).
            let (field, title) = match deal.selling {
                true => {
                    let field = [56, 24 + y, cart - 21, 42 + y];
                    (field, painter.small.cut(&title, field[2] - field[0] - 8))
                }
                false => ([277, 23 + y, 515, 41 + y], title.as_str()),
            };
            art.push(Art::Light(field));
            let at = (field[0] + 4, field[1] + 4);
            art.push(Art::Text(Font::Small, at, title.to_owned(), BROWN, false));
            let word = match deal.currency {
                0 => label(72, 144, 72),
                2 => Sprite(other, [193, 0, 30, 12]),
                _ => Sprite(other, [144, 240, 30, 12]),
            };
            let word_at = side + if deal.currency == 0 { 62 } else { 57 };
            art.push(Art::Sprite(word, (word_at, 46 + y)));
            let (field, price_end) = match deal.selling {
                true => (place(89, 44, 104, 16), 190),
                false => (place(314, 44, 110, 16), 419),
            };
            art.push(Art::Dark(to(field)));
            let price = deal.price(item.kind, tables);
            let text = deal.price_text(price, texts);
            let at = (right(&text, price_end), 47 + y);
            art.push(Art::Text(Font::Small, at, text, price_color(price), true));
            // From the end of the side.
            let end = if deal.selling { cart } else { w };
            let (word, field, number, edit) = match deal.selling {
                true => (98, (69, 27, 15), 63, (66, 32, 15)),
                false => (96, (68, 25, 16), 64, (66, 28, 16)),
            };
            art.push(Art::Sprite(label(144, 144, 72), (end - word, 46 + y)));
            art.push(Art::Dark(to(place(end - field.0, 44, field.1, field.2))));
            if edited != Some(i) {
                let grey = deal.selling && deal.grey(item, shelf.bag, tables);
                let color = if grey { OUT_OF_REACH } else { WHITE };
                let at = (end - number, 47 + y);
                art.push(Art::Text(
                    Font::Small,
                    at,
                    format!("{chosen:3}"),
                    color,
                    true,
                ));
            }
            if *allowed {
                let mut input = Input::plain(3, &painter.text);
                (input.digits, input.bare) = (true, true);
                controls.push(Control {
                    id: EDIT + id,
                    rect: to(place(end - edit.0, 44, edit.1, edit.2)),
                    kind: Kind::Input(input),
                });
            }
            let up = Control::button(
                UP + id,
                place(end - 41, 44, 14, 8),
                Sheet::Buttons,
                (224, 206),
            );
            let down = Control::button(
                DOWN + id,
                place(end - 41, 53, 14, 8),
                Sheet::Buttons,
                (238, 206),
            );
            controls.extend([up.when(*allowed && !full), down.when(*allowed)]);
            if let Some(item) = tables.items.get(&item.kind)
                && !deal.selling
                && self.fitting
            {
                let able = shelf.wearer.can_wear(item);
                if wearable(item.class) && item.class != 0x56 {
                    let word = Sprite(Sheet::Wear, [0, if able { 84 } else { 98 }, 66, 14]);
                    art.push(Art::Sprite(word, (281, 65 + y)));
                }
                if let Some(thing) = fitting::button_in_shop(item, &shelf.wearer) {
                    let v = if thing { 165 } else { 147 };
                    let at = [353, 65 + y, 63, 18];
                    controls.push(Control::button(PREVIEW + id, at, Sheet::Wear, (0, v)).across());
                }
            }
        }
        window.art = art;
        window.refill(controls);
    }

    /// The goods in a row of the window, if they can be chosen.
    fn at(&self, row: usize, desktop: &mut Desktop, bag: &Bag, tables: &Tables) -> Option<u32> {
        let first = desktop.window(self.id()?)?.scrolled(SCROLL);
        let (item, allowed) = self.goods(bag, tables).into_iter().nth(first + row)?;
        let selling = self.deal.as_ref()?.selling;
        allowed.then_some(if selling { item.id } else { item.kind })
    }

    /// What the mouse did in these windows.
    pub fn mouse(
        &mut self,
        desktop: &mut Desktop,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
    ) -> Option<Deed> {
        let id = self.id()?;
        let twice = desktop.twice.take_if(|(window, _)| *window == id);
        let drop = desktop.dropped.take_if(|d| d.from == id);
        let deal = self.deal.as_mut()?;
        let mut refused = None;
        match twice {
            Some((_, item)) if item & CARTED != 0 => {
                let at = (item & !CARTED) as usize;
                if at < deal.cart.len() {
                    deal.cart.remove(at);
                }
            }
            Some((_, item)) if deal.selling => {
                let all = bag.get(item).map_or(0, |i| i.count.into());
                refused = deal.set(item, all, bag, tables);
            }
            Some((_, item)) => refused = deal.step(item, true, bag, tables),
            None => {}
        }
        if let Some(drop) = drop {
            let to_cart = drop.to.is_some_and(|(window, control)| {
                window == id && control.is_some_and(|c| row(c, CART).is_some())
            });
            let carted = drop.item & CARTED != 0;
            if to_cart && !carted {
                refused = deal.step(drop.item, true, bag, tables);
            } else if carted && !to_cart {
                let at = (drop.item & !CARTED) as usize;
                if let Some(&(item, n)) = deal.cart.get(at) {
                    refused = match n {
                        0..=1 => {
                            deal.cart.remove(at);
                            None
                        }
                        n => deal.set(item, n - 1, bag, tables),
                    };
                }
            }
        }
        refused.map(|text| Deed::Line(texts.get(text).to_owned()))
    }

    pub fn command(
        &mut self,
        control: u16,
        desktop: &mut Desktop,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
    ) -> Vec<Deed> {
        let Some(id) = self.id() else {
            return Vec::new();
        };
        let (up, down) = (row(control, UP), row(control, DOWN));
        let typed = match control {
            OK => desktop.window(id).and_then(|w| row(w.focused_id()?, EDIT)),
            _ => None,
        };
        let item = up.or(down).or(typed);
        let item = item.and_then(|i| self.at(i, desktop, bag, tables));
        let Some(deal) = &mut self.deal else {
            return Vec::new();
        };
        let line = |name: &str| vec![Deed::Line(texts.get(name).to_owned())];
        if up.or(down).is_some() {
            let Some(item) = item else {
                return Vec::new();
            };
            let refused = deal.step(item, up.is_some(), bag, tables);
            return refused.map_or_else(Vec::new, line);
        }
        match control {
            CLOSE | CANCEL => return self.close(desktop).into_iter().collect(),
            // Enter after a number.
            OK => {
                let Some(window) = desktop.window(id) else {
                    return Vec::new();
                };
                let Some(i) = window.focused_id().and_then(|c| row(c, EDIT)) else {
                    return Vec::new();
                };
                let typed = match window.control(EDIT + i as u16).map(|c| &mut c.kind) {
                    Some(Kind::Input(input)) => {
                        let n = input.text().parse::<u32>().ok();
                        input.set("");
                        n
                    }
                    _ => None,
                };
                window.focus_on(CANCEL);
                if let (Some(n), Some(item)) = (typed, item) {
                    let most = match deal.selling {
                        true => bag.get(item).map_or(0, |i| i.count.into()),
                        false => 999,
                    };
                    return deal
                        .set(item, n.min(most), bag, tables)
                        .map_or_else(Vec::new, line);
                }
            }
            _ => {}
        }
        match control {
            BANK => deal.with_bank = !deal.with_bank,
            DEAL if !deal.cart.is_empty() => {
                let total = deal.total(bag, tables);
                let purse = if deal.with_bank {
                    deal.bank
                } else {
                    deal.money
                };
                if deal.selling {
                    if total.saturating_add(bag.gold) >= MOST_GOLD {
                        return Vec::new();
                    }
                    if deal.cart.iter().any(|r| bag.get(r.0).is_none()) {
                        return line("GAME_SHOP_FAILED_SELL");
                    }
                } else if purse < total {
                    return line(match deal.currency {
                        1 => "GAME_SHOP_SHORT_CP",
                        2 => "GAME_SHOP_SHORT_ECOIN",
                        3 => "GAME_SHOP_SHORT_ABYSS",
                        _ => "GAME_SHOP_SHORT_MONEY",
                    });
                }
                if deal.cart.iter().any(|r| r.1 > 999) {
                    return line("GAME_SMSG_TRANSPORT_ERR3");
                }
                let packet = match deal.selling {
                    true => goods::sell(&deal.cart, deal.with_bank),
                    false => goods::buy(&deal.cart, deal.with_bank),
                };
                let deeds = [Some(Deed::Send(packet)), self.close(desktop)];
                return deeds.into_iter().flatten().collect();
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wholly_chosen_can_be_put_back() {
        let tables = Tables::open(std::path::Path::new("../../data")).unwrap();
        let mut item = as_new(50_000_006, &tables);
        (item.id, item.place) = (7, BODY);
        let mut bag = Bag::default();
        bag.items.push(item);
        let texts = Texts::open(std::path::Path::new("../../data")).unwrap();
        let mut desktop = Desktop::default();
        let mut shop = Shop::default();
        let news = Goods::Sell {
            rate: 100,
            limit: 1_000_000,
            bank: 0,
        };
        shop.hear(&news, &bag, &mut desktop, &texts);
        let cart = |shop: &Shop| shop.deal.as_ref().unwrap().chosen(7);
        shop.command(UP, &mut desktop, &bag, &tables, &texts);
        assert_eq!(cart(&shop), 1);
        shop.command(DOWN, &mut desktop, &bag, &tables, &texts);
        assert_eq!(cart(&shop), 0);
        // What was tried on goes with the shop.
        desktop.open(Window {
            id: fitting::WINDOW,
            ..Default::default()
        });
        assert!(shop.close(&mut desktop).is_some());
        assert!(desktop.window(fitting::WINDOW).is_none());
    }

    #[test]
    fn why_something_is_not_sold() {
        let tables = Tables::open(std::path::Path::new("../../data")).unwrap();
        let deal = Deal {
            selling: true,
            kinds: Vec::new(),
            rate: 100,
            limit: 1_000_000,
            money: 0,
            bank: 0,
            currency: 0,
            cart: Vec::new(),
            with_bank: false,
        };
        let of = |item: &Item| {
            let bag = Bag::default();
            (
                deal.sells(item, &bag, &tables),
                deal.grey(item, &bag, &tables),
            )
        };
        let mut drink = as_new(10_000_101, &tables);
        assert_eq!(of(&drink), (true, false));
        drink.flags |= EXCHANGEABLE;
        assert_eq!(of(&drink), (false, true));
        // Bought with real money: in a picture of the client its number is white.
        assert_eq!(of(&as_new(16_000_105, &tables)), (false, false));
        // For an event.
        assert_eq!(of(&as_new(10_043_085, &tables)), (false, true));
    }

    #[test]
    fn carts_and_what_they_cost() {
        let tables = Tables::open(std::path::Path::new("../../data")).unwrap();
        let bag = Bag::default();
        let priced = |stack| {
            let mut kinds = tables.items.iter();
            let found = kinds.find(|(k, i)| i.column(PRICE) > 9 && stacks(**k, &tables) == stack);
            *found.unwrap().0
        };
        let (many, single) = (priced(true), priced(false));
        let mut deal = Deal {
            selling: false,
            kinds: vec![many, single],
            rate: 500,
            limit: 0,
            money: 0,
            bank: 0,
            currency: 0,
            cart: Vec::new(),
            with_bank: false,
        };
        let half = |kind: u32| tables.items[&kind].column(PRICE) as u64 / 2;
        assert_eq!(deal.price(many, &tables), half(many));
        // Stacks are one row, the others have one each.
        assert_eq!(deal.set(many, 7, &bag, &tables), None);
        assert_eq!(deal.set(single, 2, &bag, &tables), None);
        assert_eq!(deal.cart, [(many, 7), (single, 1), (single, 1)]);
        let sum = 7 * half(many) + 2 * half(single);
        assert_eq!(deal.total(&bag, &tables), sum);
        // The bank takes a tenth.
        deal.with_bank = true;
        assert_eq!(deal.total(&bag, &tables), sum * 110 / 100);
        // Down from nothing is the most, and up from there starts again.
        deal.set(many, 0, &bag, &tables);
        deal.step(many, false, &bag, &tables);
        assert_eq!(deal.chosen(many), 999);
        deal.step(many, true, &bag, &tables);
        assert_eq!(deal.chosen(many), 1);
        // For nothing at all a shop still wants one.
        deal.rate = 0;
        assert_eq!(deal.price(many, &tables), 1);
        deal.selling = true;
        assert_eq!(deal.price(many, &tables), 0);
    }

    /// Rows of what cannot be sold have fewer controls, and the bar must not lose the mouse over that.
    #[test]
    fn the_bar_is_pulled_past_what_cannot_be_sold() {
        let data = std::path::Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let painter = Painter::open(&renderer, data).unwrap();
        let loader = crate::actor::Loader::start(data.into());
        let (mut stock, mut shop) = (Default::default(), Shop::default());
        let (mut bag, mut desktop) = (Bag::default(), Desktop::default());
        desktop.resize((1024, 768));
        let drink = as_new(10_000_101, &tables);
        bag.items = (1..=12)
            .map(|id| Item {
                id,
                place: 2,
                count: 5,
                flags: if id > 6 { EXCHANGEABLE } else { drink.flags },
                ..drink.clone()
            })
            .collect();
        let news = Goods::Sell {
            rate: 100,
            limit: 1_000_000,
            bank: 0,
        };
        shop.hear(&news, &bag, &mut desktop, &texts);
        let mut shelf = Shelf {
            bag: &bag,
            stock: &mut stock,
            tables: &tables,
            texts: &texts,
            loader: &loader,
            wearer: Default::default(),
        };
        shop.prepare(&mut desktop, &mut shelf, &painter);
        let fields = |desktop: &mut Desktop| {
            let window = desktop.window(SELLING).unwrap();
            let all = window.controls.iter();
            all.filter(|c| matches!(c.kind, Kind::Input(_))).count()
        };
        assert!(fields(&mut desktop) > 0);
        let window = desktop.window(SELLING).unwrap();
        let (x, y) = window.at;
        let [left, top, _, bottom] = window.control(SCROLL).unwrap().rect;
        desktop.mouse_move(x + left + 8, y + top + 20);
        desktop.mouse_down();
        for down in (top..bottom + 50).step_by(5) {
            desktop.mouse_move(x + left + 8, y + down);
            shop.prepare(&mut desktop, &mut shelf, &painter);
        }
        assert_eq!(fields(&mut desktop), 0);
        let view = shop.goods(&bag, &tables).len();
        let first = desktop.window(SELLING).unwrap().scrolled(SCROLL);
        assert!(first > 5 && first < view, "{first}");
    }
}
