//! The windows with what the character carries and wears, and what the player does with it.
//!
//! From eco.exe: the item window `0x74f0a0`, `0x750ad0`, `0x750090` and `0x7506e0`, its sorting `0x750070`, icons `0x6899f0` and
//! `0x68b830`, their tips `0x68acf0` and `0x8c7bc0`, the equipment window `0x6bc5d0`, `0x6c1310` and `0x6c0620`, a double click
//! `0x8ce250`, using `0x91f8e0`, putting on `0x8c6c40`, taking off `0x8cb100`, dropping `0x8c69e0` and `0x68d2b0`, how many
//! `0x7a0d80`, `0x7a0f90`, `0x7a14b0`, `0x7a19b0` and `0x7a1f50`, a rented item `0x74ee60`.

use crate::actor::Loader;
use crate::bag::{Bag, Change, PARTS};
use crate::bar;
use crate::ground::{FUSED, LOCK, LOCKED};
use crate::info::Texts;
use crate::look::{EVENT, Tables};
use crate::machine;
use crate::text::Text;
use crate::tryon::SWITCHER;
use crate::ui::{
    Art, CANCEL, CLOSE, Command, Control, Desktop, Drop, Font, Input, Kind, OK, Painter, Sheet,
    Slot, Sprite, Window, brown_digit, caption, digits, question, red_digit,
};
use crate::values::Wearer;
use eco_assets::tex::Texture;
use eco_protocol::dem;
use eco_protocol::item::{
    self, BODY, BROKEN, EXCHANGEABLE, IDENTIFIED, Item, TRAINED, TRANSFORMED, WORN,
};
use eco_protocol::map::{self, Audience};
use eco_render::ui::TextureId;
use std::collections::HashMap;

pub const ITEMS: u16 = 0x32;
pub const EQUIPMENT: u16 = 0x38;
const MANY: u16 = 0xB9;
const DROPPING: u16 = 0xBA;
/// Not a number of the client.
const RENTING: u16 = 0xBB;
pub const WINDOWS: [u16; 5] = [ITEMS, EQUIPMENT, MANY, DROPPING, RENTING];

const SORT: u16 = 0xD0C;
const TRASH: u16 = 0xD0D;
const SCROLL: u16 = 0xD0E;
const AMOUNT: u16 = 0xD0F;
const MORE: u16 = 0xD10;
const LESS: u16 = 0xD11;
/// The first place for an item; in the equipment window the number of the place is added.
pub const SLOT: u16 = 0xE00;

/// The mark of a look that is only lent, and of a certificate with a name on it.
const RENTED: u32 = 10_000_008;
const NAMED: u32 = 10_000_005;
const CERTIFICATE: u32 = 10_043_085;

const BROWN: u32 = crate::text::BROWN;
const WHITE: u32 = u32::MAX;
const HALF: u32 = 0x80FF_FFFF;
const DARK: u32 = 0xF033_3333;

/// The question before an item is dropped answers itself.
const QUESTION_SECONDS: f32 = 10.0;
const PUT_ON_SECONDS: f32 = 0.5;
const ORDER_SECONDS: f32 = 0.6;
/// A dragged item this close to the edge of the icons moves them on by a row this often.
const EDGE: i32 = 10;
const EDGE_SECONDS: f32 = 0.1;

/// Number, place in the window and picture in `winparts_11` of what can be worn. 7 and 9 show in 6 and 8.
const PLACES: [(u8, i32, i32, (i32, i32)); 12] = [
    (6, 38, 27, (0, 0)),
    (8, 76, 27, (72, 0)),
    (10, 57, 65, (144, 0)),
    (13, 57, 103, (72, 36)),
    (14, 19, 103, (0, 36)),
    (15, 95, 103, (144, 36)),
    (11, 57, 141, (0, 72)),
    (12, 57, 179, (72, 72)),
    (16, 38, 217, (144, 72)),
    (17, 76, 217, (0, 144)),
    (18, 38, 255, (72, 180)),
    (19, 76, 255, (108, 100)),
];

pub enum Deed {
    Send(Vec<u8>),
    /// A line from the system.
    Line(String),
    /// The player has to choose somebody, or a place, for this item.
    Choose(u32, bool),
    /// So many of an item, for another window.
    Many(Purpose, u32, u16),
    Bag(Change),
    /// The values that were tried are over, and what is sent then.
    Untried(Option<Vec<u8>>),
}

/// Why it is asked how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Drop,
    TakeOff,
    /// Into the warehouse and out of it.
    Store,
    TakeOut,
    /// To whoever trades, and back.
    HandOver,
    TakeBack,
    /// Into a list of this window of a shop, or out of it.
    Shop(u16, bool),
    /// EP for the cost limit of a DEM.
    CostLimit,
    /// Chips on another one.
    Chips,
}

/// The usual question before something is dropped. A partner that has learnt something has two more before it, 0 and 1.
const USUAL: u8 = 2;

/// How many there can be for that.
fn most(bag: &Bag, id: u32, purpose: Purpose) -> Option<u16> {
    let (all, offered) = (bag.get(id)?.count, bag.offered(id));
    Some(match purpose {
        Purpose::HandOver => all.saturating_sub(offered),
        Purpose::TakeBack => offered,
        _ => all,
    })
}

pub type Icon = Option<(TextureId, (i32, i32))>;

struct Many {
    id: u32,
    have: u16,
    purpose: Purpose,
    /// The number so far. The field is empty unless one is being typed (`0x7a15a0`).
    chosen: u16,
}

impl Many {
    /// Takes what was typed once the field has no focus any more (`0x7a19b0`).
    fn take(&mut self, window: &mut Window) {
        let away = window.focused_id() != Some(AMOUNT);
        if let Some(Kind::Input(input)) = window.control(AMOUNT).map(|c| &mut c.kind)
            && away
            && let Ok(n) = input.text().parse::<u16>()
        {
            self.chosen = n.min(self.have);
            input.set("");
        }
    }
}

/// What the other windows with items are filled from.
pub struct Shelf<'a> {
    pub bag: &'a Bag,
    pub stock: &'a mut Stock,
    pub tables: &'a Tables,
    pub texts: &'a Texts,
    pub loader: &'a Loader,
    pub wearer: Wearer,
}

impl Shelf<'_> {
    pub fn slot(&mut self, item: &Item, about: bool) -> Slot {
        let (tables, texts, loader) = (self.tables, self.texts, self.loader);
        self.stock.slot(item, about, tables, texts, loader)
    }
}

/// An item as a shop gives it out.
pub fn as_new(kind: u32, tables: &Tables) -> Item {
    let mut item = Item {
        kind,
        count: 1,
        flags: IDENTIFIED,
        left: -1,
        ..Default::default()
    };
    if let Some(row) = tables.items.get(&kind) {
        let column = |n| row.column(n) as i16;
        item.carry = [43, 44].map(column);
        item.values = VALUE_COLUMNS.map(column);
        item.elements = std::array::from_fn(|i| column(70 + i));
        item.states = std::array::from_fn(|i| column(77 + i));
        (item.durability, item.most_durability) = (column(21) as u16, column(21) as u16);
    }
    item
}

/// Where the item tables have [`Item::values`]; nothing for the recovery of SP.
pub const VALUE_COLUMNS: [usize; 29] = [
    46, 47, 48, 49, 50, 51, 52, 53, 40, 42, 41, 45, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65,
    66, 67, 68, 69, 0,
];

#[derive(Default)]
pub struct Stock {
    /// None as long as it is loading.
    icons: HashMap<u32, Icon>,
    fresh: Vec<(u32, Texture)>,
    many: Option<Many>,
    /// What is to be dropped, how many, for how long that is asked, and which question it is.
    dropping: Option<(u32, u16, f32, u8)>,
    /// Since the last item was put on, and since the server heard of the order.
    put_on: Option<f32>,
    ordered: Option<f32>,
    /// The [`Bag::sorted`] that the server knows.
    told: u32,
    /// The item for another face that the server was asked about.
    pub switcher: u32,
    /// The rented item that is not used yet, and how it would be.
    renting: Option<(u32, Deed)>,
    /// Whether items are dropped without a question.
    pub unasked: bool,
    /// Since the last row at the edge.
    edge: f32,
}

fn usable(class: u8) -> bool {
    matches!(class, 1..=4 | 0x0C..=0x35 | 0x5B | 0x5C)
}

pub fn wearable(class: u8) -> bool {
    matches!(class, 0x36..=0x81) && !matches!(class, 0x59..=0x5C)
}

/// The other places that an item fills (`0x6c1600`).
fn fills(class: u8, two_handed: bool) -> &'static [u8] {
    match class {
        0x36 | 0x37 => &[7],
        0x38 => &[9],
        0x44 | 0x47 | 0x4B => &[12],
        0x48 => &[7, 9, 8],
        0x4C => &[12, 17, 16],
        0x4E => &[9, 8, 12, 17, 16],
        0x4F => &[7, 6, 9, 8, 12, 17, 16],
        0x50 => &[6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19],
        0x70 => &[11, 15, 12, 18],
        0x74 | 0x75 => &[12, 16],
        0x5D..=0x82 if class != 0x66 && two_handed => &[15],
        _ => &[],
    }
}

/// What an item is called before it is identified.
fn balloon(class: u8, kind: &str) -> &str {
    match class {
        0 | 0x0B | 0x15 => "NONE",
        1 => "POTION",
        2 => "FOOD",
        3 | 4 | 0x0D => "MARIO",
        5..=7 => "BOX",
        8 | 9 => "SEED",
        0x0A => "IRIS_CARD",
        0x0C => "DEM_CHIP",
        0x0E => "SCROLL",
        0x0F | 0x6C => "BOOK",
        0x10 => "MONEY",
        0x12 => "STAMP",
        0x14 => "FURNITURE",
        0x16 => "USE",
        0x36 | 0x48 => "HELM",
        0x37..=0x3A | 0x49 | 0x4A => "ACCESORY",
        0x3B | 0x3C | 0x44 | 0x45 | 0x4B | 0x4C | 0x4E | 0x4F => "ARMOR",
        0x3D => "BACKPACK",
        0x3E => "COAT",
        0x3F | 0x46 | 0x47 | 0x4D => "BOOTS",
        0x40 => "SHIELD",
        0x41 => "ARROW",
        0x42 => "BULLET",
        0x43 => "SOCKS",
        0x50 | 0x70 | 0x73 => "ETC",
        0x2A..=0x2E => "PETFOOD",
        0x2F..=0x34 => "ROBOT_GROW",
        0x19..=0x22 => "BASEBUILD",
        0x23..=0x29 => "FF_BASEBUILD",
        _ => kind,
    }
}

/// Days, hours and minutes, the last one begun (`0x8c7520`).
pub fn time_left(seconds: i32, texts: &Texts) -> String {
    let minutes = (seconds.max(0) + 59) / 60;
    let word = |name| texts.get(name);
    let (days, hours) = (minutes / 1440, minutes / 60 % 24);
    let days = match days {
        0 => String::new(),
        _ => format!("{days:2}{}", word("MISC_DAY")),
    };
    let (h, m) = (word("MISC_HOUR"), word("MISC_MINUTE"));
    format!("{days}{hours:02}{h}{:02}{m}", minutes % 60)
}

/// What the tip of an item says. `about`: also what it is good for.
/// TODO: without the date when the rent ends, add it once something knows the local time.
fn tip(item: &Item, tables: &Tables, texts: &Texts, about: bool) -> String {
    let mut tip = name(item, tables, texts);
    let row = tables.items.get(&item.kind).filter(|r| !r.about.is_empty());
    if about
        && item.flags & (IDENTIFIED | BROKEN) == IDENTIFIED
        && let Some(row) = row
    {
        tip = format!("{tip}\n\n{}", row.about);
    }
    if item.running || item.left > 0 {
        let (label, time) = (
            texts.get("GAME_ITEM_REMAINTIME"),
            time_left(item.left, texts),
        );
        tip = format!("{tip}\n{label}{time}");
    }
    tip
}

/// The name of an item as its tip shows it.
pub fn name(item: &Item, tables: &Tables, texts: &Texts) -> String {
    let row = tables.items.get(&item.kind);
    let (class, table) = row.map_or((0, ""), |r| (r.class, r.name.as_str()));
    let pet = matches!(class, 0x54..=0x58);
    let name = match () {
        _ if item.flags & IDENTIFIED == 0 => {
            let kind = row.map_or("NONE", |r| r.kind());
            texts.get(&format!("GAME_ITEM_BALLOON_{}", balloon(class, kind)))
        }
        _ if pet && !item.name.is_empty() => &item.name,
        _ => table,
    };
    if item.flags & BROKEN == 0 {
        return name.to_owned();
    }
    let text = if pet {
        "GAME_ITEM_BREAKPET"
    } else {
        "GAME_ITEM_BREAK"
    };
    texts.get(text).replace("%s", name)
}

/// The cross in the corner of a window with its title above.
pub fn cross(width: i32) -> Control {
    caption(CLOSE, width, 0, false)
}

/// Twelve places, and what is right of a comma makes room for it (`0x7a2290`).
fn gold(art: &mut Vec<Art>, gold: u64, (x, y): (i32, i32)) {
    let count = gold.to_string().len().min(12) as i32;
    let (mut rest, mut shift) = (gold, (count - 1) / 3 * 2);
    for i in 0..count {
        let at = x + (12 - i) * 6 + shift;
        art.push(Art::Sprite(brown_digit((rest % 10) as i32), (at, y)));
        rest /= 10;
        if i % 3 == 2 && i < count - 1 {
            let comma = Sprite(Sheet::Labels, [228, 12, 2, 12]);
            art.push(Art::Sprite(comma, (at - 2, y)));
            shift -= 2;
        }
    }
}

/// Columns and rows of the item window.
fn grid((w, h): (i32, i32)) -> (usize, usize) {
    let columns = ((w - 35) / 36).clamp(5, 10);
    let rows = (h.max(143) - 143) / 36 + 1;
    (columns as usize, rows.clamp(1, 10) as usize)
}

/// The pictures over that of an item, the lowest first (`0x68bcd0`, `0x6899f0`).
fn marks(item: &Item, tables: &Tables) -> impl Iterator<Item = u32> {
    let row = |kind| tables.items.get(&kind);
    let look = (item.look != 0).then(|| match row(item.look) {
        Some(look) if look.column(EVENT) & 0x200 != 0 => RENTED,
        _ => FUSED,
    });
    let marks = [
        look,
        row(item.kind).and_then(|r| r.mark),
        (item.kind == CERTIFICATE && !item.name.is_empty()).then_some(NAMED),
        (item.flags & LOCK != 0).then_some(LOCKED),
    ];
    marks.into_iter().flatten()
}

impl Stock {
    pub fn toggle(&mut self, id: u16, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(id).is_some() {
            return;
        }
        let width = desktop.size.0;
        let (at, size, limits, title) = match id {
            ITEMS => (
                (width - 219 - 8, 182),
                (219, 327),
                Some([219, 399, 148, 472]),
                "GAME_ITEM_TITLE",
            ),
            _ => ((width - 148 - 8, 250), (148, 308), None, "GAME_EQUIP_TITLE"),
        };
        desktop.open(Window {
            id,
            at,
            size,
            limits,
            plain: id == ITEMS,
            icon: true,
            // `0x74f680` and `0x6bc820`
            badge: Some((80, if id == ITEMS { 200 } else { 0 })),
            title: Some(texts.get(title).to_owned()),
            ..Default::default()
        });
    }

    pub fn loaded(&mut self, id: u32, picture: Option<Texture>) {
        self.fresh.extend(picture.map(|p| (id, p)));
    }

    fn icon(&mut self, id: u32, loader: &Loader) -> Icon {
        *self.icons.entry(id).or_insert_with(|| {
            loader.icon(id);
            None
        })
    }

    /// The picture of a kind of item.
    pub fn picture(&mut self, kind: u32, tables: &Tables, loader: &Loader) -> Icon {
        let icon = tables.items.get(&kind).map_or(10_000_000, |r| r.icon);
        self.icon(icon, loader)
    }

    /// `about`: the tip says what it is good for.
    pub fn slot(
        &mut self,
        item: &Item,
        about: bool,
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
    ) -> Slot {
        let icon = tables.items.get(&item.kind).map_or(10_000_000, |r| r.icon);
        let tint = match () {
            _ if item.flags & TRANSFORMED != 0 => DARK,
            _ if item.flags & BROKEN != 0 || (item.durability as i16) < 0 => HALF,
            _ => WHITE,
        };
        let picture = self.icon(icon, loader).map(|(id, size)| (id, size, tint));
        Slot {
            frame: None,
            item: Some(item.id),
            picture,
            marks: marks(item, tables)
                .filter_map(|id| Some(self.icon(id, loader)?.0))
                .collect(),
            outlined: item.flags & EXCHANGEABLE != 0,
            count: item.count,
            level: 0,
            tip: tip(item, tables, texts, about),
            button: false,
        }
    }

    /// Fills the windows that are open.
    pub fn prepare(
        &mut self,
        bag: &Bag,
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
        painter: &mut Painter,
    ) {
        for (id, picture) in std::mem::take(&mut self.fresh) {
            let size = (picture.width as i32, picture.height as i32);
            self.icons
                .insert(id, Some((painter.ui.add(&picture), size)));
        }
        if let Some(window) = desktop.window(ITEMS) {
            self.items(bag, window, tables, texts, loader, &painter.text);
        }
        if let Some(window) = desktop.window(EQUIPMENT) {
            self.equipment(bag, window, tables, texts, loader);
        }
        if self.dropping.is_some_and(|(id, ..)| bag.get(id).is_none()) {
            self.dropping = None;
            desktop.close(DROPPING);
        }
        // It ends with the item, and when there are more or fewer of it (`0x7a0d10`).
        let gone = |m: &Many| {
            !matches!(
                m.purpose,
                Purpose::TakeOut | Purpose::Shop(..) | Purpose::CostLimit | Purpose::Chips
            ) && most(bag, m.id, m.purpose) != Some(m.have)
        };
        if self.many.as_ref().is_some_and(gone)
            || desktop.active() != Some(MANY) && self.many.is_some()
        {
            self.many = None;
            desktop.close(MANY);
        }
        if let Some(many) = &mut self.many
            && let Some(window) = desktop.window(MANY)
        {
            many.take(window);
            window.over.clear();
            if window.focused_id() != Some(AMOUNT) {
                let text = many.chosen.to_string();
                let x = 95 + (32 - painter.small.width(&text)) / 2;
                let art = Art::Text(Font::Small, (x, 52), text, WHITE, false);
                window.over.push(art);
            }
        }
    }

    /// A digit of the number pad goes into the field by itself (`0x7a19b0`).
    pub fn pad(&self, desktop: &mut Desktop) {
        if self.many.is_some()
            && desktop.active() == Some(MANY)
            && let Some(window) = desktop.window(MANY)
        {
            window.focus_on(AMOUNT);
        }
    }

    fn items(
        &mut self,
        bag: &Bag,
        window: &mut Window,
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
        text: &Text,
    ) {
        let (w, h) = window.size;
        let (columns, rows) = grid((w, h));
        let mut shown = bag.shown();
        shown.retain(|i| i.count == 0 || bag.offered(i.id) < i.count);
        let all = shown.len().saturating_sub(1) / columns + 1;
        let first = match window.control(SCROLL).map(|c| &c.kind) {
            Some(Kind::Scroll { first, .. }) => (*first).min(all.saturating_sub(rows)),
            _ => 0,
        };
        let mut controls = vec![
            cross(w),
            Control::button(SORT, [15, h - 57, 48, 24], Sheet::Sort, (0, 219))
                .looks([0, 1, 2, 3, 4])
                .across(),
            Control::button(TRASH, [w - 30, 20, 24, 24], Sheet::Title, (112, 220))
                .looks([0, 2, 1, 3, 0])
                .across(),
            Control {
                id: 0,
                rect: [w - 30, 20, w - 6, 44],
                kind: Kind::Tip(texts.get("GAME_ITEMWND_DUST_TOOL").to_owned()),
            },
            Control {
                id: 0,
                rect: [8, h - 34, 118, h - 20],
                kind: Kind::Tip(
                    texts.get("GAME_ITEMWND_HASEQUIPNUM").replace(
                        "%d",
                        &bag.items
                            .iter()
                            .filter(|i| i.place >= WORN)
                            .count()
                            .to_string(),
                    ),
                ),
            },
            Control {
                id: SCROLL,
                rect: [w - 21, 49, w - 5, 49 + 36 * rows as i32],
                kind: Kind::Scroll {
                    rows: all,
                    view: rows,
                    first,
                },
            },
        ];
        for n in 0..rows * columns {
            let item = shown.get(first * columns + n);
            let mut slot =
                item.map_or_else(Slot::default, |i| self.slot(i, true, tables, texts, loader));
            slot.count -= item.map_or(0, |i| bag.offered(i.id)).min(slot.count);
            let apart = item.is_some_and(|i| bag.locks(i, TRANSFORMED));
            if let Some((.., tint)) = slot.picture.as_mut().filter(|_| apart) {
                *tint = DARK;
            }
            slot.frame = Some(Sprite(
                Sheet::Frames,
                [if apart { 140 } else { 104 }, 0, 36, 36],
            ));
            let (x, y) = (
                15 + 36 * (n % columns) as i32,
                49 + 36 * (n / columns) as i32,
            );
            controls.push(Control {
                id: SLOT + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }
        window.controls = controls;

        let label = |v, x| Art::Sprite(Sprite(Sheet::Load, [206, v, 28, 12]), (x, 24));
        let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        let mut art = vec![
            Art::Stretch(line, [0, 46, w, 61]),
            label(96, 8),
            label(108, 98),
        ];
        // Weight on the left, volume on the right.
        for (i, x) in [(1, 30), (0, 120)] {
            let (now, most) = (bag.load[i], bag.most[i]);
            let digit = if now > most { red_digit } else { brown_digit };
            digits(&mut art, (now / 10).min(9999).into(), 4, (x, 24), digit);
            art.push(Art::Sprite(brown_digit(10), (x + 32, 24)));
            digits(&mut art, (most / 10).into(), 4, (x + 32, 24), brown_digit);
        }
        // The first is in the middle of its place, the other four pixels inside (`0x74f680`, `0x9a5550`).
        let total = texts.get("GAME_ITEM_HASITEMNUM").to_owned();
        let x = 8 + (110 - text.width(&total)) / 2;
        art.push(Art::Text(Font::Usual, (x, h - 34), total, BROWN, false));
        let gold_text = texts.get("GAME_ITEM_HASGOLD").to_owned();
        art.push(Art::Text(Font::Usual, (8, h - 18), gold_text, BROWN, false));
        digits(
            &mut art,
            bag.items.len() as u64,
            3,
            (137, h - 34),
            brown_digit,
        );
        art.push(Art::Sprite(brown_digit(10), (163, h - 34)));
        digits(&mut art, 100, 3, (171, h - 34), brown_digit);
        gold(&mut art, bag.gold, (105, h - 18));
        art.push(Art::Sprite(
            Sprite(Sheet::Labels, [0, 156, 72, 12]),
            (195, h - 18),
        ));
        window.art = art;
    }

    pub fn equipment(
        &mut self,
        bag: &Bag,
        window: &mut Window,
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
    ) {
        let class = |item: &Item| {
            tables
                .items
                .get(&item.kind)
                .map_or((0, false), |r| (r.class, r.two_handed))
        };
        let mut controls = vec![cross(window.size.0)];
        for (place, x, y, (u, v)) in PLACES {
            let sheet = if place == 19 {
                Sheet::Places
            } else {
                Sheet::Chat
            };
            // Those of the head and of the face show what is worn on top.
            let above = matches!(place, 6 | 8)
                .then(|| bag.worn(place + 1))
                .flatten();
            let mut slot = match above.or(bag.worn(place)) {
                Some(item) => self.slot(item, false, tables, texts, loader),
                None => {
                    let mut worn = bag
                        .items
                        .iter()
                        .filter(|i| (WORN..PARTS).contains(&i.place));
                    let filling = worn.find(|i| {
                        let (class, two_handed) = class(i);
                        fills(class, two_handed).contains(&place)
                    });
                    let ghost = filling.map(|i| self.slot(i, false, tables, texts, loader));
                    let text = texts.get(&format!("GAME_EQUIP_PLACE_{}", place - WORN));
                    let ghost = ghost.unwrap_or_default();
                    Slot {
                        picture: ghost.picture.map(|(id, size, _)| (id, size, HALF)),
                        marks: ghost.marks,
                        tip: text.to_owned(),
                        ..Default::default()
                    }
                }
            };
            slot.frame = Some(Sprite(sheet, [u, v, 36, 36]));
            controls.push(Control {
                id: SLOT + u16::from(place),
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }
        window.controls = controls;
    }

    /// What the mouse did with an item. `busy`: the player may do nothing with items now.
    #[expect(clippy::too_many_arguments)]
    pub fn mouse(
        &mut self,
        bag: &Bag,
        desktop: &mut Desktop,
        (own, gender, busy, whole): (u32, u32, bool, bool),
        tables: &Tables,
        texts: &Texts,
        text: &Text,
        deeds: &mut Vec<Deed>,
    ) {
        let own_window = |id| matches!(id, ITEMS | EQUIPMENT);
        // An item on the shortcut bar is used like one in the bag.
        let twice = desktop
            .twice
            .take_if(|(window, _)| own_window(*window) || *window == bar::WINDOW);
        if let Some((window, id)) = twice
            && let Some(item) = bag.get(id)
        {
            let window = if window == bar::WINDOW { ITEMS } else { window };
            let class = tables.items.get(&item.kind).map_or(0, |r| r.class);
            let line = |name: &str| Deed::Line(texts.get(name).to_owned());
            // The rent starts only now (`0x8ce250`).
            let rent = item.left > 0 && !item.running;
            let before = deeds.len();
            match window {
                // Parts stay on here (`0x509ff0`).
                EQUIPMENT if item.place >= PARTS => {}
                EQUIPMENT if !busy => {
                    deeds.push(Deed::Send(item::move_to(id, BODY, item.count)));
                }
                ITEMS if item.flags & IDENTIFIED == 0 => {
                    deeds.push(line("GAME_SMSG_ITEM_USEERR12"))
                }
                ITEMS if usable(class) && !busy => {
                    // Money and chips are not used like this.
                    let target = tables.items.get(&item.kind).map_or("", |r| &r.target);
                    if class == SWITCHER {
                        self.switcher = id;
                        deeds.push(Deed::Send(eco_protocol::face::ask()));
                    } else if !matches!(class, 0x10 | 0x0C | 0x35) {
                        match target {
                            "SELF" | "NONE" => {
                                deeds.push(Deed::Send(item::use_on(id, own, (0xFF, 0xFF))));
                            }
                            "ONE" => deeds.push(Deed::Choose(id, false)),
                            "COORDINATES" => deeds.push(Deed::Choose(id, true)),
                            _ => {}
                        }
                    }
                }
                ITEMS if wearable(class) => {
                    let locked = bag.locks(item, TRANSFORMED);
                    deeds.extend(self.put_on(item, 0, gender, (busy, locked), tables, texts))
                }
                _ => {}
            }
            if window == ITEMS
                && rent
                && deeds.len() > before
                && let Some(how) = deeds.pop_if(|d| !matches!(d, Deed::Line(_)))
            {
                self.ask_to_rent(item, how, desktop, tables, texts, text);
            }
        }
        let own = |d: &mut Drop| own_window(d.from) && d.to.is_none_or(|(id, _)| own_window(id));
        let Some(Drop { item: id, from, to }) = desktop.dropped.take_if(own) else {
            return;
        };
        let Some(item) = bag.get(id) else { return };
        let (place, count) = (item.place, item.count);
        if place >= PARTS {
            return;
        }
        match to {
            Some((EQUIPMENT, control)) if from == ITEMS => {
                let place = control.and_then(|c| c.checked_sub(SLOT)).unwrap_or(0) as u8;
                let place = if place < PARTS { place } else { 0 };
                // The rent starts only now, and then the server finds the place.
                let rent = item.left > 0 && !item.running;
                let place = if rent { 0 } else { place };
                let locked = bag.locks(item, TRANSFORMED);
                match self.put_on(item, place, gender, (busy, locked), tables, texts) {
                    Some(how @ Deed::Send(_)) if rent => {
                        self.ask_to_rent(item, how, desktop, tables, texts, text);
                    }
                    deed => deeds.extend(deed),
                }
            }
            Some((ITEMS, control)) if place == BODY => {
                // Also on an empty place, but not beside the places.
                if let Some(cell) = control.filter(|&c| c >= SLOT) {
                    let target = slot_item(desktop, ITEMS, cell);
                    deeds.push(Deed::Bag(Change::Reorder(id, target)));
                }
            }
            Some((ITEMS, control)) if !busy => {
                let onto = control.is_some_and(|c| c >= SLOT);
                if onto && item.flags & (TRANSFORMED | EXCHANGEABLE) != 0 {
                    return;
                }
                if onto && count > 1 {
                    let kind = item.kind;
                    let many = (id, kind, count, Purpose::TakeOff);
                    self.ask_how_many(many, desktop, tables, texts, text);
                } else {
                    // One, however many there are.
                    deeds.push(Deed::Send(item::move_to(id, BODY, 1)));
                }
            }
            None if !busy && !bag.locks(item, TRANSFORMED | EXCHANGEABLE) => {
                if count > 1 && !whole {
                    let many = (id, item.kind, count, Purpose::Drop);
                    self.ask_how_many(many, desktop, tables, texts, text);
                } else {
                    deeds.extend(self.ask_to_drop(item, (count, 0), desktop, tables, texts, text));
                }
            }
            _ => {}
        }
    }

    /// `0x8c6c40`
    pub fn put_on(
        &mut self,
        item: &Item,
        place: u8,
        gender: u32,
        (busy, locked): (bool, bool),
        tables: &Tables,
        texts: &Texts,
    ) -> Option<Deed> {
        let line = |name: &str| Some(Deed::Line(texts.get(name).to_owned()));
        let row = tables.items.get(&item.kind);
        let Some(row) = row.filter(|r| wearable(r.class)) else {
            return line("GAME_NO_EQUIP_ITEM");
        };
        if locked {
            return None;
        }
        if !row.genders.get(gender as usize).is_some_and(|&fits| fits) {
            return line("GAME_HAVE_NOT_EQUIP_COND");
        }
        if self.put_on.is_some_and(|since| since <= PUT_ON_SECONDS) {
            return line("GAME_SMSG_ITEM_EQUIPERR100");
        }
        // Only while the window for parts is open, and a script waits then (`0x914350`).
        if machine::is_part(row.class) {
            self.put_on = Some(0.0);
            return Some(Deed::Send(dem::part(item.id, true)));
        }
        if busy {
            return None;
        }
        self.put_on = Some(0.0);
        Some(Deed::Send(item::put_on(item.id, place)))
    }

    /// Not over a question that is still open.
    fn ask_to_rent(
        &mut self,
        item: &Item,
        how: Deed,
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        text: &Text,
    ) {
        let what = format!(
            "{}{}{}",
            name(item, tables, texts),
            texts.get("GAME_ITEMWNDSTR"),
            time_left(item.left, texts)
        );
        let message = texts.get("GAME_ITEMUSEDMSG").replacen("%s", &what, 1);
        let message = message.replace("%s", texts.get("GAME_ITEMWNDSTR2"));
        desktop.open(question(RENTING, &message, text, desktop.size));
        self.renting = Some((item.id, how));
    }

    /// The item, its kind, how many there are, and what for.
    pub fn ask_how_many(
        &mut self,
        (id, kind, have, purpose): (u32, u32, u16, Purpose),
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        text: &Text,
    ) {
        let mut amount = Input::plain(4, text);
        amount.digits = true;
        let icon = tables.items.get(&kind).map_or(0, |r| r.icon);
        // It was on the screen before, so it is loaded.
        let picture = self.icons.get(&icon).copied().flatten();
        let (w, h) = desktop.size;
        let word = |u, x| Art::Sprite(Sprite(Sheet::Labels, [u, 60, 30, 12]), (x, 36));
        let arrow = |id, y, u| Control::button(id, [132, y, 14, 8], Sheet::Buttons, (u, 206));
        let mut window = Window {
            id: MANY,
            at: ((w - 154) / 2, (h - 105) / 2),
            size: (154, 105),
            plain: true,
            art: vec![
                Art::Text(
                    Font::Small,
                    (6, 11),
                    texts.get("GAME_HOW_MANY_MOVE").to_owned(),
                    BROWN,
                    false,
                ),
                word(48, 51),
                word(78, 96),
                Art::Sprite(Sprite(Sheet::Frames, [201, 47, 5, 10]), (85, 53)),
            ],
            controls: vec![
                Control::button(OK, [16, 78, 56, 16], Sheet::Buttons, (0, 0)),
                Control::button(CANCEL, [84, 78, 56, 16], Sheet::Buttons, (56, 0)),
                Control {
                    id: AMOUNT,
                    rect: [95, 48, 127, 66],
                    kind: Kind::Input(amount),
                },
                Control {
                    id: 0,
                    rect: [50, 48, 82, 66],
                    kind: Kind::Value(have.to_string(), 0),
                },
                Control {
                    id: 0,
                    rect: [11, 32, 47, 68],
                    kind: Kind::Slot(Slot {
                        frame: Some(Sprite(Sheet::Frames, [104, 0, 36, 36])),
                        picture: picture.map(|(id, size)| (id, size, WHITE)),
                        ..Default::default()
                    }),
                },
                arrow(MORE, 48, 224),
                arrow(LESS, 58, 238),
            ],
            ..Default::default()
        };
        if purpose == Purpose::CostLimit {
            // `0x7a0f90`
            let small = |at, name: &str| {
                Art::Text(Font::Small, at, texts.get(name).to_owned(), BROWN, false)
            };
            window.art.splice(
                ..3,
                [
                    small((6, 11), "GAME_HOW_MANY_INCREMENT"),
                    small((25, 32), "GAME_MOVEITEM_EP_0"),
                    small((92, 32), "GAME_MOVEITEM_EP_1"),
                ],
            );
            window.controls.retain(|c| !matches!(c.kind, Kind::Slot(_)));
        }
        if purpose == Purpose::Chips
            && let Some(Art::Text(_, _, label, ..)) = window.art.first_mut()
        {
            *label = texts.get("GAME_HOW_MANY_MOVE_CHIP").to_owned();
        }
        window.focus_on(OK);
        desktop.open(window);
        self.many = Some(Many {
            id,
            have,
            purpose,
            chosen: have,
        });
    }

    fn ask_to_drop(
        &mut self,
        item: &Item,
        (count, mut step): (u16, u8),
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        text: &Text,
    ) -> Option<Deed> {
        if item.flags & (TRAINED | IDENTIFIED) != TRAINED | IDENTIFIED {
            step = USUAL;
        }
        if step == USUAL && self.unasked {
            return Some(Deed::Send(item::drop(item.id, count)));
        }
        let message = match step {
            USUAL => texts.get("GAME_ITEM_DROP_CHECK"),
            n => texts.get(&format!("GAME_PARTNER_DROP_CONFIRMMSGBOX{n}")),
        };
        let message = message.replace("%s", &name(item, tables, texts));
        let message = message.replace("%d", &count.to_string());
        let message = message.replace("$r", "\n");
        desktop.open(question(DROPPING, &message, text, desktop.size));
        self.dropping = Some((item.id, count, 0.0, step));
        None
    }

    /// Dropping an item and starting a rent are not asked any more.
    pub fn close_questions(&mut self, desktop: &mut Desktop) {
        (self.dropping, self.renting) = (None, None);
        desktop.close(DROPPING);
        desktop.close(RENTING);
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        bag: &Bag,
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        text: &Text,
    ) -> Option<Deed> {
        match (window, control) {
            (ITEMS, SORT) => Some(Deed::Bag(Change::Sort)),
            // The server has a trash can of its own.
            (ITEMS, TRASH) => map::say(Audience::Near, "/dustbox").map(Deed::Send),
            (ITEMS | EQUIPMENT, CLOSE) => {
                desktop.close(window);
                None
            }
            (DROPPING, _) => {
                desktop.close(DROPPING);
                let (id, count, _, step) = self.dropping.take()?;
                let item = bag.get(id).filter(|_| control == OK)?;
                if step == USUAL {
                    return Some(Deed::Send(item::drop(id, count)));
                }
                self.ask_to_drop(item, (count, step + 1), desktop, tables, texts, text)
            }
            (RENTING, _) => {
                desktop.close(RENTING);
                let (id, how) = self.renting.take()?;
                bag.get(id).filter(|_| control == OK)?;
                Some(how)
            }
            (MANY, _) => {
                let many = self.many.as_mut()?;
                let most = many.have.max(1);
                let window = desktop.window(MANY)?;
                let typing = window.focused_id() == Some(AMOUNT);
                if typing && control == OK {
                    // Enter only ends the typing, and nothing typed is one (`0x7a1f50`).
                    window.focus_on(OK);
                    many.chosen = 1;
                    many.take(window);
                    many.chosen = many.chosen.max(1);
                    return None;
                }
                many.take(window);
                let (id, purpose, n) = (many.id, many.purpose, many.chosen);
                match control {
                    MORE => many.chosen = n % most + 1,
                    LESS => many.chosen = if n <= 1 { most } else { n - 1 },
                    _ => {
                        self.many = None;
                        desktop.close(MANY);
                        if control != OK || n == 0 {
                            return None;
                        }
                        return match purpose {
                            Purpose::TakeOff => Some(Deed::Send(item::move_to(id, BODY, n))),
                            Purpose::Drop => {
                                self.ask_to_drop(bag.get(id)?, (n, 0), desktop, tables, texts, text)
                            }
                            _ => Some(Deed::Many(purpose, id, n)),
                        };
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn update(&mut self, dt: f32, bag: &Bag, desktop: &mut Desktop) -> Option<Deed> {
        for time in [&mut self.put_on, &mut self.ordered].into_iter().flatten() {
            *time += dt;
        }
        if let Some((_, _, time, _)) = &mut self.dropping {
            *time += dt;
            if *time >= QUESTION_SECONDS {
                self.dropping = None;
                desktop.close(DROPPING);
            }
        }
        self.edge += dt;
        if self.edge >= EDGE_SECONDS && desktop.carried().is_some() {
            self.edge = 0.0;
            let y = desktop.cursor.1;
            let over = desktop.under().is_some_and(|(id, _)| id == ITEMS);
            if let Some(window) = desktop.window(ITEMS).filter(|_| over) {
                let top = window.at.1;
                if let Some(bar) = window.control(SCROLL) {
                    let (above, below) = (y - top - bar.rect[1], top + bar.rect[3] - y);
                    bar.scroll(match () {
                        _ if (0..EDGE).contains(&above) => -1,
                        _ if (0..EDGE).contains(&below) => 1,
                        _ => 0,
                    });
                }
            }
        }
        let closed = desktop.window(ITEMS).is_none();
        if self.told == bag.sorted || !closed && self.ordered.is_some_and(|t| t < ORDER_SECONDS) {
            return None;
        }
        (self.told, self.ordered) = (bag.sorted, Some(0.0));
        let body = bag.items.iter().filter(|i| i.place == BODY);
        item::order(&body.map(|i| i.id).collect::<Vec<_>>()).map(Deed::Send)
    }
}

pub fn slot_item(desktop: &mut Desktop, window: u16, control: u16) -> Option<u32> {
    match desktop.window(window)?.control(control)?.kind {
        Kind::Slot(Slot { item, .. }) => item,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn marks_lie_over_the_picture() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let of = |kind, look, name: &str, flags| {
            let item = Item {
                kind,
                look,
                name: name.to_owned(),
                flags,
                ..Default::default()
            };
            marks(&item, &tables).collect::<Vec<_>>()
        };
        assert!(of(10_000_101, 0, "x", IDENTIFIED).is_empty());
        // Bought with real money: the red ball in a picture of the client.
        assert_eq!(of(16_000_105, 0, "", IDENTIFIED), [10_000_004]);
        let all = of(16_000_105, 10_000_101, "", LOCK);
        assert_eq!(all, [FUSED, 10_000_004, LOCKED]);
        assert_eq!(of(CERTIFICATE, 0, "x", 0).last(), Some(&NAMED));
    }

    #[test]
    fn items_are_used_worn_and_dropped() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let text = Text::open(14).unwrap();
        let (mut stock, mut bag, mut desktop) =
            (Stock::default(), Bag::default(), Desktop::default());
        desktop.resize((1024, 768));
        let item = |id, kind, place, count| Item {
            id,
            kind,
            place,
            count,
            flags: IDENTIFIED,
            ..Default::default()
        };
        // A drink, a stack of them, a dress for women and one that is worn.
        bag.items = vec![
            item(1, 10_000_101, BODY, 1),
            item(2, 10_000_101, BODY, 5),
            item(3, 29_003_900, BODY, 1),
            item(4, 50_240_600, 16, 1),
        ];
        assert_eq!(name(&bag.items[0], &tables, &texts), "Magic Drink");
        let hidden = Item {
            flags: 0,
            ..bag.items[0].clone()
        };
        assert!(!["", "Magic Drink"].contains(&name(&hidden, &tables, &texts).as_str()));
        let act = |stock: &mut Stock, bag: &Bag, desktop: &mut Desktop, gender, whole| {
            let mut deeds = Vec::new();
            stock.mouse(
                bag,
                desktop,
                (9, gender, false, whole),
                &tables,
                &texts,
                &text,
                &mut deeds,
            );
            let packets = deeds.into_iter().map(|d| match d {
                Deed::Send(packet) => packet,
                Deed::Line(line) => line.into_bytes(),
                Deed::Choose(..) => Vec::new(),
                _ => panic!("for another window"),
            });
            packets.collect::<Vec<_>>()
        };
        desktop.twice = Some((ITEMS, 1));
        let used = act(&mut stock, &bag, &mut desktop, 1, false);
        assert_eq!(used, [item::use_on(1, 9, (255, 255))]);
        // From the shortcut bar, and rented: it is asked first.
        bag.items[0].left = 60;
        desktop.twice = Some((bar::WINDOW, 1));
        assert!(act(&mut stock, &bag, &mut desktop, 1, false).is_empty());
        let deed = stock.command((RENTING, OK), &bag, &mut desktop, &tables, &texts, &text);
        assert!(matches!(deed, Some(Deed::Send(p)) if p == item::use_on(1, 9, (255, 255))));
        bag.items[0].left = 0;
        desktop.twice = Some((ITEMS, 3));
        let worn = act(&mut stock, &bag, &mut desktop, 1, false);
        assert_eq!(worn, [item::put_on(3, 0)]);
        // Not again so soon, and not by a man.
        for (gender, name) in [
            (1, "GAME_SMSG_ITEM_EQUIPERR100"),
            (0, "GAME_HAVE_NOT_EQUIP_COND"),
        ] {
            desktop.twice = Some((ITEMS, 3));
            let refused = act(&mut stock, &bag, &mut desktop, gender, false);
            assert_eq!(refused, [texts.get(name).as_bytes()]);
        }
        desktop.twice = Some((EQUIPMENT, 4));
        let off = act(&mut stock, &bag, &mut desktop, 1, false);
        assert_eq!(off, [item::move_to(4, BODY, 1)]);

        // A stack: how many, then whether at all.
        let away = |item| Drop {
            item,
            from: ITEMS,
            to: None,
        };
        desktop.dropped = Some(away(2));
        assert!(act(&mut stock, &bag, &mut desktop, 1, false).is_empty());
        let press = |stock: &mut Stock, bag: &mut Bag, desktop: &mut Desktop, command| match stock
            .command(command, bag, desktop, &tables, &texts, &text)
        {
            Some(Deed::Send(packet)) => Some(packet),
            Some(Deed::Bag(change)) => {
                bag.apply(change, &tables);
                None
            }
            _ => None,
        };
        // OK has the focus. From five to one, and back by two.
        for control in [MORE, LESS, LESS, OK] {
            assert_eq!(
                press(&mut stock, &mut bag, &mut desktop, (MANY, control)),
                None
            );
        }
        let dropped = press(&mut stock, &mut bag, &mut desktop, (DROPPING, OK));
        assert_eq!(dropped, Some(item::drop(2, 4)));
        // Enter in the field ends the typing, a number that is too large is the whole stack.
        desktop.dropped = Some(away(2));
        act(&mut stock, &bag, &mut desktop, 1, false);
        let window = desktop.window(MANY).unwrap();
        window.focus_on(AMOUNT);
        let Some(Kind::Input(input)) = window.control(AMOUNT).map(|c| &mut c.kind) else {
            panic!("no field");
        };
        assert_eq!(input.text(), "");
        input.set("77");
        press(&mut stock, &mut bag, &mut desktop, (MANY, OK));
        assert!(desktop.window(MANY).is_some());
        stock.unasked = true;
        let dropped = press(&mut stock, &mut bag, &mut desktop, (MANY, OK));
        assert_eq!(dropped, Some(item::drop(2, 5)));
        // The pad types into the field from anywhere, and OK takes what is there.
        desktop.dropped = Some(away(2));
        act(&mut stock, &bag, &mut desktop, 1, false);
        stock.pad(&mut desktop);
        desktop.typed("3");
        desktop.window(MANY).unwrap().focus_on(OK);
        let dropped = press(&mut stock, &mut bag, &mut desktop, (MANY, OK));
        assert_eq!(dropped, Some(item::drop(2, 3)));
        stock.unasked = false;
        // The question answers itself.
        desktop.dropped = Some(away(1));
        act(&mut stock, &bag, &mut desktop, 1, false);
        assert!(desktop.window(DROPPING).is_some());
        stock.update(10.0, &bag, &mut desktop);
        assert!(desktop.window(DROPPING).is_none());
        // A partner that has learnt something is lost only after two more questions.
        let partner = bag.items.iter_mut().find(|i| i.id == 1).unwrap();
        partner.flags |= TRAINED | IDENTIFIED;
        desktop.dropped = Some(away(1));
        act(&mut stock, &bag, &mut desktop, 1, false);
        for _ in 0..2 {
            let dropped = press(&mut stock, &mut bag, &mut desktop, (DROPPING, OK));
            assert!(dropped.is_none() && desktop.window(DROPPING).is_some());
        }
        let dropped = press(&mut stock, &mut bag, &mut desktop, (DROPPING, OK));
        assert_eq!(dropped, Some(item::drop(1, 1)));

        press(&mut stock, &mut bag, &mut desktop, (ITEMS, SORT));
        let Some(Deed::Send(order)) = stock.update(1.0, &bag, &mut desktop) else {
            panic!("the server does not hear the order");
        };
        assert_eq!(order[..3], [0x09, 0xEA, 3]);
        assert!(stock.update(1.0, &bag, &mut desktop).is_none());
    }

    #[test]
    fn places_and_sizes() {
        assert_eq!(grid((219, 327)), (5, 6));
        assert_eq!(grid((399, 472)), (10, 10));
        assert_eq!(grid((219, 100)), (5, 1));
        assert!(wearable(0x36) && !wearable(0x59) && !usable(0) && usable(0x35));
        assert_eq!(fills(0x64, true), [15]);
        let mut art = Vec::new();
        gold(&mut art, 1_234_567, (0, 0));
        let places = art.iter().map(|a| match a {
            Art::Sprite(_, (x, _)) => *x,
            _ => panic!("not a digit"),
        });
        // 7 6 5 , 4 3 2 , 1
        let places: Vec<_> = places.collect();
        assert_eq!(places, [76, 70, 64, 62, 56, 50, 44, 42, 36]);
    }
}
