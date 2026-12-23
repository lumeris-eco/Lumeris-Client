//! The shop where a DEM pays for chips with experience.
//!
//! From eco.exe: the window `0x69b950`, drawing `0x69c4e0`, using it `0x69c310`, `0x69c880`, `0x69ca70`, `0x69cac0` and `0x69ccb0`, the
//! basket `0x69d320` and `0x69b5a0`, sums `0x69ade0` and `0x69abe0`, buying `0x69d170`.

use crate::bag::Bag;
use crate::dem_ui::{Backs, DOWN, SIZE, UP, chooser, open, turn};
use crate::info::Texts;
use crate::look::{STACKABLE, Tables};
use crate::shop::price_color;
use crate::stock::{Deed, Icon, Shelf, as_new};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Drop, Font, Input, Kind, OK, Painter, Sheet,
    Slot, Sprite, caption, text,
};
use eco_protocol::dem::{self as wire, Dem, Offer};

pub const WINDOW: u16 = 0x189C;
const BUY: u16 = 0x18A1;
const SCROLL: u16 = 0x18A3;
const MORE: u16 = 0x18A6;
const LESS: u16 = 0x18AB;
const NUMBER: u16 = 0x18B0;
/// Not numbers of the original, which has one for all of a kind.
const LINE: u16 = 0x18C0;
const BASKET: u16 = 0x18D0;

const LINES: usize = 4;
/// Places in the basket, how many can share one, and all that can be carried.
const PLACES: usize = 10;
const STACK: u32 = 99;
const CARRIED: usize = 100;
const WHITE: u32 = 0xFFFF_FFFF;

struct Place {
    offer: Offer,
    count: u32,
}

#[derive(Default)]
pub struct ChipShop {
    categories: Vec<(u32, String)>,
    category: usize,
    offers: Vec<Offer>,
    basket: Vec<Place>,
    /// Own experience, and that of the job. Lumeris only says how much of the level that is.
    pub have: Option<[u32; 2]>,
}

impl ChipShop {
    pub fn hear(&mut self, news: Dem, desktop: &mut Desktop, texts: &Texts) -> Option<Deed> {
        match news {
            Dem::Shop(categories) => {
                *self = Self {
                    categories,
                    have: self.have,
                    ..Default::default()
                };
                open(WINDOW, "GAME_CHIPSHOP_TITLE", desktop, texts);
                return self.ask();
            }
            Dem::Category(id) => {
                self.offers.clear();
                let place = self.categories.iter().position(|c| c.0 == id);
                self.category = place.unwrap_or(self.category);
                let bar = desktop.window(WINDOW).and_then(|w| w.control(SCROLL));
                if let Some(Kind::Scroll { first, .. }) = bar.map(|c| &mut c.kind) {
                    *first = 0;
                }
            }
            Dem::Offer(offer) => self.offers.push(offer),
            Dem::Refused(code @ -4..=-1) => {
                let line = texts.get(&format!("GAME_CHIPSHOP_ERROR_{}", -1 - code));
                return Some(Deed::Line(line.to_owned()));
            }
            Dem::Experience(have) => self.have = Some(have),
            _ => {}
        }
        None
    }

    fn ask(&self) -> Option<Deed> {
        let (id, _) = self.categories.get(self.category)?;
        Some(Deed::Send(wire::ask_category(*id)))
    }

    pub fn choose(&mut self, row: u32) -> Option<Deed> {
        self.category = (row as usize).min(self.categories.len().saturating_sub(1));
        self.ask()
    }

    pub fn names(&self) -> Vec<(String, u32)> {
        let names = self.categories.iter().map(|c| c.1.clone());
        names.zip(0..).collect()
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        desktop.take(WINDOW)?;
        (self.offers, self.basket) = Default::default();
        Some(Deed::Send(wire::SHOP_CLOSED.to_vec()))
    }

    /// Puts so many more in the basket. Gives the name of a text if there is no room.
    fn add(
        &mut self,
        offer: &Offer,
        count: u32,
        carried: usize,
        tables: &Tables,
    ) -> Option<&'static str> {
        let row = tables.items.get(&offer.item)?;
        let stacks = row.column(STACKABLE) != 0;
        let mut left = count;
        while left > 0 {
            let same = self.basket.iter_mut().find(|p| p.offer.item == offer.item);
            if let Some(place) = same.filter(|_| stacks) {
                place.count = (place.count + left).min(STACK);
                return None;
            }
            if carried + self.basket.len() >= CARRIED {
                return Some("GAME_SMSG_WAREHOUSE_ERR5");
            }
            if self.basket.len() >= PLACES {
                return Some("GAME_SHOP_CANT_TRADE_ONCE");
            }
            let count = if stacks { left.min(STACK) } else { 1 };
            self.basket.push(Place {
                offer: offer.clone(),
                count,
            });
            left = if stacks { 0 } else { left - 1 };
        }
        None
    }

    fn take(&mut self, item: u32, mut count: u32) {
        while count > 0 {
            let Some(at) = self.basket.iter().rposition(|p| p.offer.item == item) else {
                return;
            };
            let place = &mut self.basket[at];
            let n = count.min(place.count);
            place.count -= n;
            count -= n;
            if place.count == 0 {
                self.basket.remove(at);
            }
        }
    }

    fn costs(&self) -> [u64; 2] {
        [0, 1].map(|i| {
            let cost = |p: &Place| u64::from(p.offer.costs[i]) * u64::from(p.count);
            self.basket.iter().map(cost).sum()
        })
    }

    /// Experience that is left after it, where that is known.
    fn left(&self) -> Option<[i64; 2]> {
        let (have, costs) = (self.have?, self.costs());
        Some([0, 1].map(|i| i64::from(have[i]) - costs[i] as i64))
    }

    fn can_buy(&self) -> bool {
        !self.basket.is_empty() && self.left().is_none_or(|left| left.iter().all(|n| *n >= 0))
    }

    pub fn command(
        &mut self,
        (_, control): Command,
        bag: &Bag,
        desktop: &mut Desktop,
        (tables, texts): (&Tables, &Texts),
    ) -> Vec<Deed> {
        let first = desktop.window(WINDOW).map_or(0, |w| w.scrolled(SCROLL));
        let offer = |row: u16| self.offers.get(first + usize::from(row)).cloned();
        let row = |from: u16| {
            let row = control.checked_sub(from).filter(|n| *n < LINES as u16)?;
            offer(row)
        };
        let mut wrong = None;
        match control {
            CLOSE | CANCEL => return self.close(desktop).into_iter().collect(),
            BUY if self.can_buy() => {
                let goods: Vec<_> = self
                    .basket
                    .iter()
                    .map(|p| (p.offer.item, p.count))
                    .collect();
                let buy = Some(Deed::Send(wire::buy(&goods)));
                return buy.into_iter().chain(self.close(desktop)).collect();
            }
            UP | DOWN => {
                self.category = turn(self.category, control == UP, self.categories.len());
                return self.ask().into_iter().collect();
            }
            // Enter: that many of it are in the basket then.
            OK => {
                let window = desktop.window(WINDOW);
                let field = window.and_then(|w| {
                    let row = w.focused_id()?.checked_sub(NUMBER)?;
                    match &mut w.control(NUMBER + row)?.kind {
                        Kind::Input(input) => {
                            let number = input.text().parse::<u32>().ok();
                            input.set("");
                            Some((row, number?))
                        }
                        _ => None,
                    }
                });
                if let Some((offer, number)) = field.and_then(|(row, n)| Some((offer(row)?, n))) {
                    let same = self.basket.iter().filter(|p| p.offer.item == offer.item);
                    let now: u32 = same.map(|p| p.count).sum();
                    self.take(offer.item, now.saturating_sub(number));
                    let more = number.saturating_sub(now);
                    wrong = self.add(&offer, more, bag.items.len(), tables);
                }
            }
            _ => {
                if let Some(offer) = row(MORE) {
                    wrong = self.add(&offer, 1, bag.items.len(), tables);
                } else if let Some(offer) = row(LESS) {
                    self.take(offer.item, 1);
                }
            }
        }
        let line = |key| Deed::Line(texts.get(key).to_owned());
        wrong.map(line).into_iter().collect()
    }

    /// Two clicks or dragging: from a line one more, from the basket all of a place or one less.
    pub fn mouse(
        &mut self,
        bag: &Bag,
        desktop: &mut Desktop,
        (tables, texts): (&Tables, &Texts),
    ) -> Option<Deed> {
        let twice = desktop.twice.take_if(|(window, _)| *window == WINDOW);
        let dropped = desktop.dropped.take_if(|d| d.from == WINDOW);
        let onto = |to: Option<(u16, Option<u16>)>| matches!(to, Some((WINDOW, Some(c))) if (BASKET..BASKET + PLACES as u16).contains(&c));
        let (item, all, onto) = match (twice, dropped) {
            (Some((_, item)), _) => (item, true, true),
            (_, Some(Drop { item, to, .. })) => (item, false, onto(to)),
            _ => return None,
        };
        if item & IN_BASKET != 0 {
            if all || !onto {
                self.take(item & !IN_BASKET, if all { STACK } else { 1 });
            }
            return None;
        }
        if !onto {
            return None;
        }
        let offer = self.offers.iter().find(|o| o.item == item)?.clone();
        let wrong = self.add(&offer, 1, bag.items.len(), tables)?;
        Some(Deed::Line(texts.get(wrong).to_owned()))
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        backs: &mut Backs,
        shelf: &mut Shelf,
        chip: &mut dyn FnMut(u32) -> Icon,
        painter: &mut Painter,
    ) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (tables, texts) = (shelf.tables, shelf.texts);
        let back = backs.art("chipshop", (1, 16), shelf.loader, painter);
        let mut art: Vec<_> = back.into_iter().collect();
        let painter = &*painter;
        let write = |[l, t, r, b]: [i32; 4], line: String, color, to| {
            // A number on the right stands in the middle of its height.
            let t = if matches!(to, At::Right) { t - 4 } else { t };
            text(painter, [l, t, r - l, b - t], Font::Small, line, color, to)
        };
        let first = window
            .scrolled(SCROLL)
            .min(self.offers.len().saturating_sub(LINES));
        let mut controls = vec![
            caption(CLOSE, SIZE.0, 0, false),
            Control::button(BUY, [53, 393, 56, 18], Sheet::World01, (144, 0)).when(self.can_buy()),
            Control::button(CANCEL, [171, 393, 56, 18], Sheet::World01, (200, 0)),
            Control {
                id: SCROLL,
                rect: [594, 73, 610, 422],
                kind: Kind::Scroll {
                    rows: self.offers.len(),
                    view: LINES,
                    first,
                },
            },
        ];
        controls.extend(chooser((275, 43), (569, 47)));
        if let Some((_, name)) = self.categories.get(self.category) {
            art.push(write([296, 43, 566, 66], name.clone(), WHITE, At::Left));
        }
        for i in 0..LINES {
            let (down, id) = (88 * i as i32, i as u16);
            let y = 87 + down;
            let Some(offer) = self.offers.get(first + i) else {
                let left = Sprite(Sheet::Part27, [0, 171, 256, 85]);
                let right = Sprite(Sheet::Part27, [198, 86, 58, 85]);
                art.push(Art::Sprite(left, (273, 72 + down)));
                art.push(Art::Sprite(right, (529, 72 + down)));
                continue;
            };
            let thing = as_new(offer.item, tables);
            let slot = shelf.slot(&thing, true);
            controls.push(Control {
                id: LINE + id,
                rect: [274, y - 13, 330, y + 43],
                kind: Kind::Slot(Slot {
                    item: Some(offer.item),
                    picture: chip(offer.item)
                        .map(|(id, size)| (id, size, WHITE))
                        .or(slot.picture),
                    ..slot
                }),
            });
            let name = crate::stock::name(&thing, tables, texts);
            let name = painter.small.shorten(&name, 252);
            art.push(write([329, y - 18, 581, y], name, WHITE, At::Left));
            let about = offer.about.replace("$r", "$R");
            for (line, n) in about.split("$R").zip(0..3) {
                let y = y + 12 * n;
                art.push(write(
                    [329, y, 581, y + 16],
                    line.to_owned(),
                    WHITE,
                    At::Left,
                ));
            }
            for (cost, y) in offer.costs.iter().zip([y + 23, y + 46]) {
                let cost = (*cost).min(999_999_999);
                let color = price_color(cost.into());
                art.push(write(
                    [475, y, 538, y + 14],
                    cost.to_string(),
                    color,
                    At::Right,
                ));
            }
            let mut number = Input::plain(2, &painter.small);
            number.digits = true;
            let arrow = |id, y, u| Control::button(id, [568, y, 14, 8], Sheet::World01, (u, 57));
            controls.extend([
                Control {
                    id: NUMBER + id,
                    rect: [539, y + 43, 567, y + 61],
                    kind: Kind::Input(number),
                },
                arrow(MORE + id, y + 45, 68),
                arrow(LESS + id, y + 59, 82),
            ]);
        }
        for n in 0..PLACES {
            let (x, y) = (50 + 36 * (n % 5) as i32, 65 + 36 * (n / 5) as i32);
            let place = self.basket.get(n);
            let slot = place.map_or_else(Slot::default, |p| Slot {
                item: Some(p.offer.item | IN_BASKET),
                count: p.count as u16,
                ..shelf.slot(&as_new(p.offer.item, tables), true)
            });
            controls.push(Control {
                id: BASKET + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(Slot {
                    frame: Some(Sprite(Sheet::World01, [0, 48, 36, 36])),
                    ..slot
                }),
            });
        }
        let (costs, left) = (self.costs(), self.left());
        for (i, top) in [(0, 172), (1, 284)] {
            let have = self.have.map(|have| i64::from(have[i]));
            let numbers = [have, Some(costs[i] as i64), left.map(|left| left[i])];
            for (n, y) in numbers.into_iter().zip([top, top + 23, top + 46]) {
                if let Some(n) = n {
                    let color = price_color(n.unsigned_abs());
                    art.push(write(
                        [183, y, 246, y + 14],
                        n.to_string(),
                        color,
                        At::Right,
                    ));
                }
            }
        }
        window.art = art;
        window.refill(controls);
    }

    /// The item with this number in one of the slots, for the window that describes it.
    pub fn item(number: u32, tables: &Tables) -> eco_protocol::item::Item {
        as_new(number & !IN_BASKET, tables)
    }
}

/// Marks an item of the basket, to tell it from one of the list.
const IN_BASKET: u32 = 1 << 31;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_basket() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let find = |stacks: bool| {
            let mut items = tables.items.iter();
            let found =
                items.find(|(_, r)| r.class == 0x0C && (r.column(STACKABLE) != 0) == stacks);
            found.map(|(id, _)| Offer {
                item: *id,
                costs: [100, 7],
                about: String::new(),
            })
        };
        let mut shop = ChipShop::default();
        let chip = find(true).or(find(false)).expect("no chips");
        let stacks = tables.items[&chip.item].column(STACKABLE) != 0;
        assert_eq!(shop.add(&chip, 3, 0, &tables), None);
        assert_eq!(shop.basket.len(), if stacks { 1 } else { 3 });
        assert_eq!((shop.costs(), shop.can_buy()), ([300, 21], true));
        shop.have = Some([299, 50]);
        assert_eq!((shop.left(), shop.can_buy()), (Some([-1, 29]), false));
        shop.take(chip.item, 1);
        assert!(shop.can_buy());
        shop.take(chip.item, u32::MAX);
        assert!(shop.basket.is_empty() && !shop.can_buy());
        assert_eq!(
            shop.add(&chip, 1, 100, &tables),
            Some("GAME_SMSG_WAREHOUSE_ERR5")
        );
        if stacks {
            shop.add(&chip, 200, 0, &tables);
            assert_eq!(shop.basket[0].count, STACK);
        }
    }

    #[test]
    fn categories_are_asked_for() {
        let (mut shop, mut desktop) = (ChipShop::default(), Desktop::default());
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let shelves = Dem::Shop(vec![(5, "a".into()), (9, "b".into())]);
        let asked = shop.hear(shelves, &mut desktop, &texts);
        assert!(matches!(asked, Some(Deed::Send(p)) if p == wire::ask_category(5)));
        let asked = shop.choose(1);
        assert!(matches!(asked, Some(Deed::Send(p)) if p == wire::ask_category(9)));
        assert!(shop.close(&mut desktop).is_some() && shop.close(&mut desktop).is_none());
    }
}
