//! The window that changes the iris cards of an item.
//!
//! From eco.exe: opening `0x732150` and `0x732d80`, drawing `0x734a80` and `0x7324a0`, the frame under the mouse `0x732720`, the mouse
//! `0x735210` and `0x735630`, buttons `0x7347b0`, boxes `0x735960`, what the cards do `0x736b80`, `0x735f40` and `0x7390d0`, its colours
//! `0x737880`, `0x7303d0` and `0x737b60`, errors `0x732d20`, kinds of items `0x8c5f60`.
//!
//! Not here: the lights when a card goes in or out (UI effects `0x641` to `0x643`), and what the server has not: combinations of cards
//! and the simple setting.

use crate::bag::Bag;
use crate::info::Texts;
use crate::item_more::slots;
use crate::look::{Tables, cell, number};
use crate::social_ui::Emblem;
use crate::stock::{Deed, Shelf, as_new, name};
use crate::text::Text;
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite,
    Window, caption, digits, question, text, white_digit,
};
use eco_protocol::iris::{self, Iris, Power};
use eco_protocol::item::{BODY, IDENTIFIED, Item, TRANSFORMED};
use std::collections::HashMap;

const WINDOW: u16 = 0x157C;
const ASK: u16 = 0x15DE;
pub const WINDOWS: [u16; 2] = [WINDOW, ASK];
/// In the item information.
pub const BUTTON: u16 = 0x62;

const LOCK: u16 = 0x1590;
const LEFT: u16 = 0x1591;
const RIGHT: u16 = 0x1592;
const VECTORS: u16 = 0x15CD;
const RELEASED: u16 = 0x15CE;
const CARDS: u16 = 0x15CF;
const CLEAR: u16 = 0x15EF;
const SIMPLE: u16 = 0x1612;
/// And one more for each place, card and tab.
const PLACE: u16 = 0x100;
const CARD: u16 = 0x110;
const TAB: u16 = 0x120;

/// Places and cards that show at once.
const PLACES: usize = 5;
const VIEW: usize = 10;
const SIZE: (i32, i32) = (640, 445);
/// Marks a card in a place where the mouse takes it.
const PLACED: u32 = 1 << 31;
/// Its card slots cannot be changed for now.
const LOCKED: u32 = 0x20;
/// Opens them again.
const KEY: u32 = 16_003_400;

const WHITE: u32 = u32::MAX;
const BETTER: u32 = 0xFF00_99CC;
const WORSE: u32 = 0xFFF2_6522;

/// What the tables say about cards.
#[derive(Default)]
pub struct Deck {
    cards: HashMap<u32, Card>,
    vectors: HashMap<u32, String>,
    /// Keys of their names, in the order of their numbers (`0xca9270`). The table of the texts has the same.
    released: Vec<String>,
}

struct Card {
    /// In the archive of the cards.
    picture: String,
    frame: String,
    /// Whether it fits weapons, armour and accessories.
    fits: [bool; 3],
}

impl Deck {
    pub fn read(
        table: &mut dyn FnMut(&str) -> std::io::Result<Vec<Vec<String>>>,
    ) -> std::io::Result<Self> {
        let cards = table("iris_card.csv")?.into_iter().map(|r| {
            let card = Card {
                picture: format!("{}iris_s.png", cell(&r, 1)),
                frame: format!("irisframe_act_{}_{}_s.png", cell(&r, 2), cell(&r, 11)),
                fits: [12, 13, 14].map(|i| number(&r, i) != 0),
            };
            (number(&r, 0), card)
        });
        let cards = cards.collect();
        let vectors = table("iris_ability_vector_info.csv")?.into_iter();
        let vectors = vectors.map(|r| (number(&r, 0), cell(&r, 1).to_owned()));
        let vectors = vectors.collect();
        let keys = table("strtable.csv")?.into_iter();
        let keys = keys.filter_map(|r| r.into_iter().next());
        Ok(Self {
            cards,
            vectors,
            released: keys
                .filter(|k| k.starts_with("GAME_RELEASE_ABILITY_"))
                .collect(),
        })
    }
}

/// The number beside a released ability (`0x7390d0`). Lumeris sends "none", 265, as well.
fn numbered(ability: u32, value: i32) -> String {
    match ability {
        0..0x109 => value.to_string(),
        _ => String::new(),
    }
}

/// 0 for weapons, 1 for armour, 2 for accessories.
fn kind(class: u8) -> Option<usize> {
    Some(match class {
        0x5D..=0x6A | 0x6C | 0x6D | 0x70..=0x7D => 0,
        0x3B | 0x44 | 0x4B | 0x4C | 0x4E | 0x4F => 1,
        0x39 | 0x51 => 2,
        _ => return None,
    })
}

pub fn button(item: &Item, class: u8, bag: &Bag) -> Option<Control> {
    let known = item.flags & IDENTIFIED != 0 && bag.get(item.id).is_some();
    let button = Control::button(BUTTON, [204, 67, 40, 17], Sheet::Part22, (216, 130));
    (known && kind(class).is_some()).then(|| button.looks([0, 1, 0, 1, 0]))
}

/// What a box asks for.
#[derive(Clone, Copy)]
enum Wish {
    Put(u32),
    Lock,
    Unlock,
    Clear,
}

struct Open {
    item: u32,
    kind: usize,
    worn: bool,
    locked: bool,
    /// The server has not answered yet, and nothing can be done until then.
    busy: bool,
    /// The first place in view.
    first: usize,
    tab: usize,
    wish: Option<Wish>,
    /// The list of the cards starts at its top again.
    turned: bool,
    /// Of the item, of all that is worn and the most, and the ones before.
    now: [Option<Power>; 3],
    before: [Option<Power>; 3],
    /// Of the frame under the mouse.
    seconds: f32,
}

fn cards(item: &Item) -> impl Iterator<Item = u32> {
    item.cards.iter().copied().filter(|c| *c != 0)
}

impl Open {
    /// Those of the bag that fit. Only the bag on the body shows.
    fn fitting<'a>(&self, bag: &'a Bag, tables: &Tables) -> Vec<&'a Item> {
        let fits = |i: &&Item| {
            let card = tables.more.deck.cards.get(&i.kind);
            i.place == BODY && card.is_some_and(|c| c.fits[self.kind])
        };
        bag.items.iter().filter(fits).collect()
    }

    /// Which of [`Self::now`] shows. Of what is not worn there are only two.
    fn shown(&self) -> usize {
        if self.tab == 1 && !self.worn {
            2
        } else {
            self.tab
        }
    }

    fn send(&mut self, packet: Vec<u8>) -> Option<Deed> {
        self.busy = true;
        Some(Deed::Send(packet))
    }
}

/// A row that is new or has another value than before, and which.
fn change(before: Option<&[(u32, i32)]>, id: u32, now: i32) -> (u32, u32) {
    let Some(before) = before else {
        return (WHITE, WHITE);
    };
    match before.iter().find(|b| b.0 == id).map(|b| b.1) {
        None => (BETTER, BETTER),
        Some(was) if was < now => (WHITE, BETTER),
        Some(was) if was > now => (WHITE, WORSE),
        _ => (WHITE, WHITE),
    }
}

/// The colour of an element. `best`: the highest one, which only shows for more than one item.
fn element(before: Option<u32>, now: u32, best: bool) -> u32 {
    match before.unwrap_or(now) {
        was if was < now => [BETTER, 0xFF00_9999][usize::from(best)],
        was if was > now => [0xFFFF_CC00, WORSE][usize::from(best)],
        _ => [0xFFBF_BFBF, WHITE][usize::from(best)],
    }
}

#[derive(Default)]
pub struct Cards {
    /// The item that the server was asked about.
    asked: u32,
    open: Option<Open>,
}

impl Cards {
    /// The button in the item information.
    pub fn ask(&mut self, item: Option<&Item>, busy: bool, texts: &Texts) -> Option<Deed> {
        let item = item?;
        let error = if busy {
            "GAME_CARDREPLACE_ERRLOG_1"
        } else if self.open.is_some() {
            return None;
        } else if item.flags & TRANSFORMED != 0 {
            "GAME_CARDREPLACE_ERRLOG_10"
        } else {
            self.asked = item.id;
            return Some(Deed::Send(iris::open(item.id)));
        };
        Some(Deed::Line(texts.get(error).to_owned()))
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.open.take()?;
        WINDOWS.iter().for_each(|id| desktop.close(*id));
        Some(Deed::Send(iris::closed()))
    }

    pub fn hear(
        &mut self,
        news: Iris,
        desktop: &mut Desktop,
        (bag, tables, texts): (&Bag, &Tables, &Texts),
    ) -> Option<Deed> {
        let error = |list: &[u8], n: i32| {
            let n = usize::try_from(-i64::from(n) - 1).ok()?;
            let key = format!("GAME_CARDREPLACE_ERRLOG_{}", list.get(n)?);
            Some(Deed::Line(texts.get(&key).to_owned()))
        };
        if let Iris::Opened(result) = news {
            if result != 0 {
                return error(&[0, 1, 9, 11], result);
            }
            let item = bag.get(self.asked)?;
            let kind = kind(tables.items.get(&item.kind)?.class)?;
            self.open = Some(Open {
                item: item.id,
                kind,
                worn: item.place >= 6,
                locked: item.flags & LOCKED != 0,
                busy: false,
                first: 0,
                tab: 0,
                wish: None,
                turned: true,
                now: Default::default(),
                before: Default::default(),
                seconds: 0.0,
            });
            let middle = |all: i32, own: i32| (all - own) / 2;
            desktop.open(Window {
                id: WINDOW,
                at: (
                    middle(desktop.size.0, SIZE.0),
                    middle(desktop.size.1, SIZE.1),
                ),
                size: SIZE,
                plain: true,
                title: Some(texts.get("GAME_IRISCARDREPLACE_TITLE").to_owned()),
                ..Default::default()
            });
            return None;
        }
        let open = self.open.as_mut()?;
        let page = |place: usize| place / PLACES * PLACES;
        let count = bag.get(open.item).map_or(0, |i| cards(i).count());
        match news {
            Iris::Power(kind, mut power) => {
                power.vectors.sort_by_key(|v| v.0);
                let kind = usize::from(kind).min(2);
                open.before[kind] = open.now[kind].replace(power);
                open.turned = true;
                return None;
            }
            // The card goes to the end of the others.
            Iris::Put(0) => open.first = page(count),
            Iris::Locked(0) => open.locked = true,
            Iris::Unlocked(0) => open.locked = false,
            _ => {}
        }
        open.busy = false;
        match news {
            Iris::Put(n) => error(&[2, 3, 4], n),
            Iris::Taken(n) => error(&[5, 6], n),
            Iris::Exchanged(n) => error(&[7, 2, 8], n),
            Iris::Cleared(n @ (-2 | -1)) => {
                let key = format!("GAME_CARDREPLACE_CLEAR_ERR_{}", -1 - n);
                Some(Deed::Line(texts.get(&key).to_owned()))
            }
            _ => None,
        }
    }

    /// What the mouse has in this window: a card as it is given out.
    pub fn item(&self, id: u32, bag: &Bag, tables: &Tables) -> Option<Item> {
        if id & PLACED == 0 {
            return bag.get(id).cloned();
        }
        let item = bag.get(self.open.as_ref()?.item)?;
        let card = cards(item).nth((id & !PLACED) as usize)?;
        Some(as_new(card, tables))
    }

    fn asks(&mut self, wish: Wish, desktop: &mut Desktop, (texts, text): (&Texts, &Text)) {
        let Some(open) = &mut self.open else { return };
        open.wish = Some(wish);
        let key = match wish {
            Wish::Put(_) => "GAME_IRIS_SLOTLOCK_INSERT_CAUTION",
            Wish::Lock => "GAME_CARDREPLACE_SLOT_LOCK",
            Wish::Unlock => "GAME_CARDREPLACE_SLOT_UNLOCK",
            Wish::Clear => "GAME_IRIS_SLOTCLEAR_CAUTION",
        };
        desktop.open(question(ASK, texts.get(key), text, desktop.size));
    }

    /// What the mouse did in this window.
    pub fn mouse(
        &mut self,
        dt: f32,
        desktop: &mut Desktop,
        (bag, tables): (&Bag, &Tables),
        letters: (&Texts, &Text),
    ) -> Option<Deed> {
        let twice = desktop.twice.take_if(|(window, _)| *window == WINDOW);
        let dropped = desktop.dropped.take_if(|d| d.from == WINDOW);
        let open = self.open.as_mut()?;
        open.seconds = (open.seconds + dt) % 1.0;
        let Some(item) = bag.get(open.item) else {
            return self.close(desktop);
        };
        if open.busy {
            return None;
        }
        let place = |id: u32| (id & PLACED != 0).then_some((id & !PLACED) as u16);
        let slots = tables.items.get(&item.kind).map_or(0, |r| slots(item, r));
        let free = cards(item).count() < slots;
        let mut put = None;
        if let Some((_, id)) = twice {
            match place(id) {
                Some(at) if !open.locked => return open.send(iris::take(at)),
                None if !open.locked || free => put = Some(id),
                _ => {}
            }
        }
        if let Some(drop) = dropped
            && let Some((WINDOW, Some(to))) = drop.to
        {
            let row = |first: u16, view| to.checked_sub(first).filter(|n| usize::from(*n) < view);
            let slot = row(PLACE, PLACES).map(|n| n + open.first as u16);
            let under = desktop.window(WINDOW)?.control(to).map(|c| &c.kind);
            let under = match under {
                Some(Kind::Slot(slot)) => slot.item,
                _ => None,
            };
            // Nothing waits for an answer to an exchange, for not every server has one.
            match (place(drop.item), slot, row(CARD, VIEW)) {
                (None, Some(n), _) if usize::from(n) < slots => match under {
                    Some(_) => return Some(Deed::Send(iris::exchange(drop.item, n))),
                    None => put = Some(drop.item),
                },
                (Some(at), _, Some(_)) if !open.locked => {
                    return match under {
                        Some(card) => Some(Deed::Send(iris::exchange(card, at))),
                        None => open.send(iris::take(at)),
                    };
                }
                _ => {}
            }
        }
        let card = put?;
        if open.locked {
            self.asks(Wish::Put(card), desktop, letters);
            return None;
        }
        open.send(iris::put(card))
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        bag: &Bag,
        letters: (&Texts, &Text),
    ) -> Option<Deed> {
        if (window, control) == (WINDOW, CLOSE) {
            return self.close(desktop);
        }
        let open = self.open.as_mut()?;
        if window == ASK {
            desktop.close(ASK);
            let wish = open.wish.take().filter(|_| control == OK && !open.busy)?;
            return match wish {
                Wish::Put(card) => open.send(iris::put(card)),
                Wish::Lock => Some(Deed::Send(iris::lock())),
                Wish::Unlock => Some(Deed::Send(iris::unlock())),
                // See the exchange.
                Wish::Clear => Some(Deed::Send(iris::clear())),
            };
        }
        if open.busy {
            return None;
        }
        match control {
            LEFT => open.first = open.first.saturating_sub(PLACES),
            RIGHT => open.first = PLACES,
            LOCK if !open.locked => self.asks(Wish::Lock, desktop, letters),
            LOCK if bag.items.iter().any(|i| i.kind == KEY) => {
                self.asks(Wish::Unlock, desktop, letters);
            }
            CLEAR => self.asks(Wish::Clear, desktop, letters),
            TAB..=0x122 => open.tab = usize::from(control - TAB),
            _ => {}
        }
        None
    }

    /// `picture`: gives one by its file.
    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        picture: &mut dyn FnMut(&str) -> Emblem,
        painter: &Painter,
    ) {
        let Some(open) = &mut self.open else { return };
        let (bag, tables, texts) = (shelf.bag, shelf.tables, shelf.texts);
        let deck = &tables.more.deck;
        let Some(item) = bag.get(open.item) else {
            return;
        };
        let (under, held) = (desktop.under(), desktop.pressed());
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (mut art, mut over, mut controls) = (Vec::new(), Vec::new(), Vec::new());
        let sprite = |sheet, from, at| Art::Sprite(Sprite(sheet, from), at);
        let back = ["weapon", "armor", "acs"][open.kind];
        if let Some((id, (w, h))) = picture(&format!("interface/iris/winbg_chg_{back}.bmp")) {
            art.push(Art::Picture(
                id,
                [1, 16, 1 + w, 16 + h],
                [0, 0, w, h],
                WHITE,
            ));
        }
        let mut slot = |card: u32, item: u32| {
            let card = deck.cards.get(&card);
            let mut look = |file: Option<&String>| picture(file?).map(|(id, _)| id);
            let (face, frame) = (look(card.map(|c| &c.picture)), look(card.map(|c| &c.frame)));
            Slot {
                item: Some(item),
                picture: face.map(|id| (id, (68, 95), WHITE)),
                marks: frame.into_iter().collect(),
                ..Default::default()
            }
        };

        let mut icon = shelf.slot(item, false);
        (icon.item, icon.frame) = (None, Some(Sprite(Sheet::Frames, [104, 0, 36, 36])));
        controls.push(Control {
            id: 0,
            rect: [8, 23, 44, 59],
            kind: Kind::Slot(icon),
        });
        let full = name(item, tables, texts);
        let line = painter.small.shorten(&full, 164);
        let place = [48, 31, 168, 12];
        art.push(text(painter, place, Font::Small, line, WHITE, At::Shade));
        controls.push(Control {
            id: 0,
            rect: [48, 31, 216, 43],
            kind: Kind::Tip(full),
        });
        let middle = |[x, y, w, h]: [i32; 4], line: String, color| {
            let letters = &painter.small;
            let at = (
                x + (w - letters.width(&line)) / 2,
                y + (h - letters.line()) / 2,
            );
            Art::Text(Font::Small, at, line, color, true)
        };
        let letter = ["WEAPON", "ARMOR", "ACS"][open.kind];
        let letter = texts.get(&format!("GAME_IRIS_EQUIPTYPE_{letter}"));
        art.push(middle([278, 26, 61, 12], letter.to_owned(), WHITE));
        let most = if open.kind == 2 { 5 } else { 10 };
        let slots = tables.items.get(&item.kind).map_or(0, |r| slots(item, r));
        let line = format!("{slots}/{most}");
        art.push(middle([293, 45, 31, 12], line, WHITE));

        let placed: Vec<u32> = cards(item).collect();
        for n in 0..PLACES {
            let (at, x) = (open.first + n, 80 * n as i32);
            let u = if at < slots { 0 } else { 76 };
            art.push(sprite(Sheet::Part25, [u, 0, 76, 103], (16 + x, 80)));
            let number = [21 * at as i32, 244, 21, 12];
            art.push(sprite(Sheet::Part22, number, (16 + x, 72)));
            let mut shown = Slot::default();
            if let Some(card) = placed.get(at) {
                shown = slot(*card, PLACED | at as u32);
                shown.tip = tables.items.get(card).map_or("", |r| &r.name).to_owned();
            }
            controls.push(Control {
                id: PLACE + n as u16,
                rect: [20 + x, 84, 88 + x, 179],
                kind: Kind::Slot(shown),
            });
        }
        art.push(sprite(Sheet::Part25, [152, 0, 77, 61], (346, 17)));
        if open.locked {
            over.push(sprite(Sheet::Part24, [0, 0, 82, 130], (12, 67)));
            for i in 1..4 {
                let at = (14 + 80 * i, 67);
                over.push(sprite(Sheet::Part24, [82, 0, 80, 130], at));
            }
            over.push(sprite(Sheet::Part24, [162, 0, 82, 130], (334, 67)));
            over.push(sprite(Sheet::Part24, [0, 229, 256, 27], (86, 170)));
        }
        if open.kind != 2 {
            let page = |id, x, u| Control::button(id, [x, 67, 10, 130], Sheet::Part29, (u, 0));
            controls.push(page(LEFT, 2, 0).across().looks([0, 1, 0, 2, 0]));
            controls.push(page(RIGHT, 416, 30).across().looks([2, 0, 2, 1, 2]));
        }

        let bags = open.fitting(bag, tables);
        let rows = bags.len().div_ceil(PLACES);
        let scrolled = if std::mem::take(&mut open.turned) {
            0
        } else {
            window.scrolled(CARDS)
        };
        let scrolled = scrolled.min(rows.saturating_sub(2));
        for n in 0..VIEW {
            let (x, y) = (76 * (n % PLACES) as i32, 103 * (n / PLACES) as i32);
            let mut shown = Slot::default();
            if let Some(card) = bags.get(PLACES * scrolled + n) {
                shown = slot(card.kind, card.id);
                shown.tip = tables
                    .items
                    .get(&card.kind)
                    .map_or("", |r| &r.name)
                    .to_owned();
                if card.count > 1 {
                    let at = (63 + x, 312 + y);
                    digits(&mut over, card.count.into(), 3, at, white_digit);
                }
            }
            controls.push(Control {
                id: CARD + n as u16,
                rect: [22 + x, 229 + y, 90 + x, 324 + y],
                kind: Kind::Slot(shown),
            });
        }
        let bar = |id, x, y, height, (rows, view, first)| Control {
            id,
            rect: [x, y, x + 16, y + height],
            kind: Kind::Scroll { rows, view, first },
        };
        controls.push(bar(CARDS, 398, 229, 198, (rows, 2, scrolled)));
        art.push(sprite(Sheet::Part23, [24, 212, 40, 14], (242, 207)));
        // The card under the mouse has a red frame that goes on and off.
        if let Some((WINDOW, Some(id))) = under
            && let Some(card) = controls.iter().find(|c| c.id == id && id < TAB)
            && matches!(&card.kind, Kind::Slot(Slot { item: Some(_), .. }))
        {
            // From 85 to 255 and back, 500 in a second.
            let light = 85.0 + ((open.seconds * 500.0) % 340.0 - 170.0).abs();
            let color = (light as u32) << 24 | 0xFF_0000;
            let [l, t, r, b] = card.rect;
            for side in [
                [l - 1, t - 1, r + 1, t + 1],
                [l - 1, b - 1, r + 1, b + 1],
                [l - 1, t + 1, l + 1, b - 1],
                [r - 1, t + 1, r + 1, b - 1],
            ] {
                over.push(Art::Fill(side, color));
            }
        }

        let lock = match (open.locked, held, under) {
            (true, ..) => Control::button(LOCK, [346, 31, 76, 20], Sheet::Part25, (152, 61))
                .looks([0, 1, 0, 2, 0]),
            (_, held, under) => {
                let own = (WINDOW, LOCK);
                let from = match () {
                    _ if placed.is_empty() => (180, 160),
                    _ if held == Some(own) => (180, 236),
                    _ if under == Some((own.0, Some(own.1))) => (180, 216),
                    _ => (104, 160),
                };
                Control::button(LOCK, [346, 31, 76, 20], Sheet::Part23, from).looks([0; 5])
            }
        };
        let key = bag.items.iter().any(|i| i.kind == KEY);
        controls.push(lock.when(!placed.is_empty() && (!open.locked || key)));
        let wide = |id, x, y, v| {
            Control::button(id, [x, y, 75, 25], Sheet::Places, (108, v)).looks([0, 1, 0, 1, 0])
        };
        controls.push(wide(CLEAR, 166, 196, 0).when(!placed.is_empty() && !open.locked));
        controls.push(wide(SIMPLE, 92, 197, 50).when(!bags.is_empty() && !open.locked));

        let tabs = [
            (Sheet::Part23, (144, 226), (144, 212)),
            (Sheet::Part24, (32, 215), (0, 215)),
            (Sheet::Part23, (74, 166), (74, 152)),
        ];
        let tabs = tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| open.worn || *i != 1);
        let step = if open.worn { 30 } else { 60 };
        for (n, (_, (sheet, dark, bright))) in tabs.enumerate() {
            let from = if n == open.tab { bright } else { dark };
            let at = [548 + step * n as i32, 33, 26, 14];
            controls.push(Control::button(TAB + n as u16, at, *sheet, *from).looks([0; 5]));
        }

        let nothing = Power::default();
        let shown = open.shown();
        let power = open.now[shown].as_ref().unwrap_or(&nothing);
        let before = open.before[shown].as_ref();
        const ELEMENTS: [(i32, i32); 7] = [
            (48, 244),
            (0, 220),
            (0, 232),
            (24, 220),
            (0, 244),
            (24, 232),
            (24, 244),
        ];
        // An item has only the one that belongs to its kind.
        let whole = shown == 1;
        let both = [
            (
                &power.attack,
                before.map(|b| &b.attack),
                whole || open.kind == 0,
            ),
            (
                &power.defence,
                before.map(|b| &b.defence),
                whole || open.kind == 1,
            ),
        ];
        for ((now, was, used), y) in both.into_iter().zip([0, 51]) {
            let best = now.iter().copied().max().filter(|n| *n > 0 && shown > 0);
            let best = now.iter().position(|n| Some(*n) == best);
            for (n, (u, v)) in ELEMENTS.into_iter().enumerate() {
                let x = 25 * n as i32;
                art.push(sprite(
                    Sheet::TalkButtons,
                    [u, v, 24, 12],
                    (445 + x, 67 + y),
                ));
                let of = |all: &Vec<u32>| all.get(n).copied().filter(|_| used).unwrap_or(0);
                let color = element(was.map(of), of(now), best == Some(n));
                art.push(middle([455 + x, 82 + y, 6, 12], of(now).to_string(), color));
            }
        }

        let field = |x, y, w| [x, y, w, 10];
        let tiny =
            |place, line: String, color, at| text(painter, place, Font::Tiny, line, color, at);
        let pairs = |p: &Power| p.vectors.iter().map(|v| (v.0, v.1)).collect::<Vec<_>>();
        let was = before.map(pairs);
        let last = power.vectors.len().saturating_sub(10);
        let first = window.scrolled(VECTORS).min(last);
        for ((id, value, level), y) in power
            .vectors
            .iter()
            .skip(first)
            .take(10)
            .zip((166..).step_by(10))
        {
            let (new, color) = change(was.as_deref(), *id, *value);
            let label = deck.vectors.get(id).cloned().unwrap_or_default();
            art.push(tiny(field(436, y, 130), label, new, At::Shade));
            art.push(tiny(
                field(583, y, 8),
                value.to_string(),
                color,
                At::RightShade,
            ));
            let level = format!("Lv{level}");
            art.push(tiny(field(594, y, 20), level, color, At::RightShade));
        }
        controls.push(bar(
            VECTORS,
            612,
            170,
            100,
            (power.vectors.len(), 10, first),
        ));

        let last = power.released.len().saturating_sub(14);
        let first = window.scrolled(RELEASED).min(last);
        let was = before.map(|b| b.released.as_slice());
        for ((id, value), y) in power
            .released
            .iter()
            .skip(first)
            .take(14)
            .zip((289..).step_by(10))
        {
            let key = deck.released.get(*id as usize).map_or("", String::as_str);
            // They are in tenths.
            let tenths = matches!(
                key.strip_prefix("GAME_RELEASE_ABILITY_"),
                Some("PAYLOAD_FIX_UP" | "CAPACITY_FIX_UP")
            );
            let (new, color) = change(was, *id, *value);
            let label = texts.get(key).to_owned();
            art.push(tiny(field(436, y, 140), label, new, At::Shade));
            let value = if tenths { value / 10 } else { *value };
            art.push(tiny(
                field(592, y, 20),
                numbered(*id, value),
                color,
                At::RightShade,
            ));
        }
        controls.push(bar(
            RELEASED,
            612,
            293,
            140,
            (power.released.len(), 14, first),
        ));
        controls.push(caption(CLOSE, SIZE.0, 0, false));
        (window.art, window.over) = (art, over);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::{Item, WORN};
    use std::path::Path;

    #[test]
    fn cards_go_in_and_out() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let deck = &tables.more.deck;
        assert_eq!(deck.released[0], "GAME_RELEASE_ABILITY_HP_MAX_UP");
        assert_eq!(deck.released[49], "GAME_RELEASE_ABILITY_PAYLOAD_FIX_UP");
        assert_eq!(deck.released.len(), 264);
        assert_eq!(
            (numbered(264, 5), numbered(265, 0)),
            ("5".into(), "".into())
        );
        let card = |fits: [bool; 3]| *deck.cards.iter().find(|c| c.1.fits == fits).unwrap().0;
        let (blade, plate) = (card([true, false, false]), card([false, true, false]));

        let mut bag = Bag::default();
        let mut add = |id, kind, place| {
            let item = as_new(kind, &tables);
            bag.items.push(Item { id, place, ..item });
        };
        let sword = tables.items.iter().find(|(_, r)| r.class == 0x5D).unwrap();
        add(1, *sword.0, BODY);
        add(2, blade, BODY);
        add(3, plate, BODY);
        add(4, blade, WORN);
        bag.items[0].slots = 2;
        bag.items[0].cards = vec![blade, 0];

        let (mut cards, mut desktop) = (Cards::default(), Desktop::default());
        desktop.size = (1024, 768);
        let letters = Text::open(12).unwrap();
        let sent = |deed: Option<Deed>| match deed {
            Some(Deed::Send(packet)) => packet,
            _ => Vec::new(),
        };
        assert_eq!(sent(cards.ask(bag.get(1), false, &texts)), iris::open(1));
        let about = (&bag, &tables, &texts);
        assert!(cards.hear(Iris::Opened(0), &mut desktop, about).is_none());
        let open = cards.open.as_ref().unwrap();
        let fitting = open.fitting(&bag, &tables);
        assert_eq!(fitting.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);

        let mut twice = |cards: &mut Cards, id| {
            desktop.twice = Some((WINDOW, id));
            sent(cards.mouse(0.0, &mut desktop, (&bag, &tables), (&texts, &letters)))
        };
        assert_eq!(twice(&mut cards, PLACED), iris::take(0));
        // Until the answer comes.
        assert!(twice(&mut cards, 2).is_empty());
        let mut other = Desktop::default();
        assert!(cards.hear(Iris::Taken(-2), &mut other, about).is_some());
        assert_eq!(twice(&mut cards, 2), iris::put(2));
        cards.hear(Iris::Put(0), &mut other, about);
        cards.hear(Iris::Locked(0), &mut other, about);
        assert!(twice(&mut cards, PLACED).is_empty());
        // A card that goes into a locked item is asked for first.
        assert!(twice(&mut cards, 2).is_empty());
        let ok = cards.command((ASK, OK), &mut other, &bag, (&texts, &letters));
        assert_eq!(sent(ok), iris::put(2));
        assert_eq!(sent(cards.close(&mut other)), iris::closed());
    }

    #[test]
    fn what_changed_has_a_colour() {
        let was = [(1, 5), (2, 5)];
        let of = |id, now| change(Some(&was), id, now);
        assert_eq!(of(1, 5), (WHITE, WHITE));
        assert_eq!(of(1, 6), (WHITE, BETTER));
        assert_eq!(of(2, 4), (WHITE, WORSE));
        assert_eq!(of(3, 1), (BETTER, BETTER));
        assert_eq!(change(None, 3, 1), (WHITE, WHITE));
        assert_eq!(element(None, 3, true), WHITE);
        assert_eq!(element(Some(4), 3, false), 0xFFFF_CC00);
    }
}
