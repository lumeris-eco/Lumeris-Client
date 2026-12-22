//! What there is to know about an item, by the right button.
//!
//! From eco.exe: opening `0x741460`, the window `0x7420a0`, its rows `0x746d90` and `0x73e800`, jobs `0x748d60` and `0x741850`, drawing
//! `0x7435d0`.
//!
//! Not here: the pages of cards, chips and looks, the page of partners (`0x7498c0`), rows about skills, exchanges and items that can be
//! opened up, and the buttons for other windows.

use crate::hud::wrap;
use crate::info::Texts;
use crate::look::{
    self, DYE, LEVEL, NEEDS, REBIRTH, REPAIR, STACKABLE, Tables, USABLE, VOLUME, WEIGHT,
    WORN_VOLUME,
};
use crate::stock::{Shelf, VALUE_COLUMNS, name, time_left, wearable};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{Art, CLOSE, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window};
use eco_protocol::item::{IDENTIFIED, Item};

pub const INFO: u16 = 0x31;
const TAB: u16 = 0x40;
const SCROLL: u16 = 0x50;
const ABOUT_SCROLL: u16 = 0x51;

const WIDTH: i32 = 300;
const MORE: u32 = 0xFF53_9BFF;
const LESS: u32 = 0xFFFF_3C64;
/// Height of a row, and where label, value and difference start.
const ROW: i32 = 19;
const VALUE_AT: i32 = 117;
const BONUS_AT: i32 = 169;
/// Lines of the description that show.
const ABOUT_ROWS: usize = 4;

/// Pieces of a line: how far from the left, and in which colour.
type Row = Vec<(i32, String, u32)>;

/// An item with more power than others of its kind.
const POTENTIAL: u32 = 0x100;
/// Column that is set where HP, MP, SP and speed are in hundredths.
const IN_PERCENT: usize = 37;

/// How the number of the table is written.
#[derive(Clone, Copy)]
enum Form {
    Plain,
    Plus,
    Percent,
}

#[derive(Default)]
pub struct Details {
    shown: Option<Item>,
    page: usize,
}

fn title(text: &str) -> Row {
    vec![(9, text.to_owned(), BROWN)]
}

fn note(text: &str) -> Row {
    vec![(9, text.to_owned(), DARK_BROWN)]
}

fn pair(label: &str, value: impl ToString) -> Row {
    vec![
        (9, label.to_owned(), DARK_BROWN),
        (VALUE_AT, value.to_string(), BROWN),
    ]
}

/// First the place of a job in the tables, then its number.
const FIRST_JOBS: [i32; 12] = [1, 11, 21, 31, 41, 51, 61, 71, 81, 91, 101, 111];

/// Who can wear it.
fn jobs(row: &look::Item, texts: &Texts) -> Vec<Row> {
    let tiers = |first: i32| [0, 2, 4, 6].map(|n| first + n);
    let all = |group: &[i32]| {
        let mut jobs = group.iter().flat_map(|&first| tiers(first));
        jobs.all(|job| row.fits_job(job as u32))
    };
    let (novice, joker) = (row.fits_job(0), row.fits_job(120));
    let word = |name: &str| texts.get(&format!("GAME_ITEM_EQUIP_POSSIBLE_{name}"));
    let mut names = Vec::new();
    if novice && joker && all(&FIRST_JOBS) {
        names.push(word("ALL_JOB").to_owned());
    } else {
        names.extend(novice.then(|| texts.job(0)));
        names.extend(joker.then(|| texts.job(120)));
        let groups = ["ALLFIGHTER", "ALLSPELLUSER", "ALLBACKPACKER"];
        for (group, name) in FIRST_JOBS.chunks(4).zip(groups) {
            if all(group) {
                names.push(word(name).to_owned());
                continue;
            }
            let one = group.iter().flat_map(|&first| tiers(first));
            names.extend(
                one.filter(|&j| row.fits_job(j as u32))
                    .map(|j| texts.job(j)),
            );
        }
    }
    let label = |i| if i == 0 { word("JOB") } else { "" };
    let rows = names.into_iter().enumerate();
    rows.map(|(i, name)| pair(label(i), name)).collect()
}

/// `0x8c82d0`
fn category(kind: &str) -> String {
    let kind = match kind {
        "FG_SEED" => "SEED",
        "DEMIC_CHIP" => "DEMCUSTOMIZE_CHIP",
        _ => kind,
    };
    let name = match (kind.strip_prefix("SETPARTS_"), kind.strip_prefix("PARTS_")) {
        (Some(rest), _) => format!("PEACE_SETFORM_{rest}"),
        (_, Some(rest)) => format!("PEACE_{rest}"),
        _ => kind.to_owned(),
    };
    format!("GAME_ITEM_KIND_{name}")
}

/// What it is and who can use it.
fn about(
    item: &Item,
    row: &look::Item,
    tables: &Tables,
    texts: &Texts,
    font: &Text,
    reborn: bool,
) -> Vec<Row> {
    let get = |name: &str| texts.get(name);
    let mut rows = Vec::new();
    if item.running || item.left > 0 {
        rows.push(pair(
            get("GAME_ITEM_REMAINTIME"),
            time_left(item.left, texts),
        ));
    }
    let tenths = |column| format!("{:4.1}", f64::from(row.column(column)) / 10.0);
    let word = font.width(get("GAME_WEIGHT"));
    let mut sizes = vec![
        (9, get("GAME_WEIGHT"), WEIGHT, 15),
        (117, get("GAME_CAPACITY"), VOLUME, 15),
    ];
    if row.column(WORN_VOLUME) != 0 {
        sizes[1].0 = 84;
        sizes.push((159, get("GAME_ITEM_EQUIP_CAPACITY"), WORN_VOLUME, 52));
    }
    let sizes = sizes.into_iter().flat_map(|(x, label, column, gap)| {
        [
            (x, label.to_owned(), DARK_BROWN),
            (x + word + gap, tenths(column), BROWN),
        ]
    });
    rows.push(sizes.collect());
    if item.flags & IDENTIFIED == 0 {
        rows.push(title(get("GAME_ITEM_UNJUDGE")));
        return rows;
    }
    rows.push(title(get("GAME_ITEM_HAS_JUDGED")));
    if row.column(STACKABLE) != 0 {
        rows.push(title(get("GAME_ITEM_STOCK_POSSIBLE")));
    }
    if row.column(USABLE) != 0 {
        rows.push(title(get("GAME_ITEM_USE_EXTINCT")));
    }
    // What is broken has a negative durability.
    if item.durability as i16 > 0 {
        rows.push(title(get("GAME_ITEM_OPERATION_GOODS")));
    }
    if row.class != 0 {
        rows.push(pair(get("GAME_ITEM_KINDTYPE"), get(&category(row.kind()))));
    }
    if row.two_handed {
        rows.push(title(get("GAME_ITEM_BOTH_HANDS_EQUIP")));
    }
    if row.column(DYE) != 0 {
        let possible = get("GAME_ITEM_DYE_POSSIBLE");
        rows.push(pair(get("GAME_ITEM_DYE_INFO"), possible));
    }
    if item.dye != 0 {
        const COLORS: [&str; 12] = [
            "RED",
            "PURPLE",
            "BLUE",
            "LIGHT_BLUE",
            "GREEN",
            "PEA_GREEN",
            "GOLD",
            "ORANGE",
            "BLACK",
            "GRAY",
            "SILVER",
            "WHITE",
        ];
        let color = COLORS.get(usize::from(item.dye) - 1).unwrap_or(&"SPECIAL");
        rows.push(title(get(&format!("GAME_ITEM_DYE_{color}"))));
    }
    let repair = tables.items.get(&(row.column(REPAIR) as u32));
    if let Some(repair) = repair.filter(|_| item.most_durability as i16 > 1) {
        rows.push(pair(get("GAME_ITEM_REPAIR"), &repair.name));
    }
    let worn = wearable(row.class);
    if worn {
        rows.push(note(get("GAME_ITEM_EQUIP_TITLE")));
    }
    // The rest is told of every item for which the tables have it.
    if let rebirth @ 1..=2 = row.column(REBIRTH) {
        let when = get(&format!("GAME_ITEM_CHRONICLE{rebirth}"));
        rows.push(pair(get("GAME_ITEM_PETPARAM_ADV"), when));
    }
    let word = |name: &str| get(&format!("GAME_ITEM_EQUIP_POSSIBLE_{name}"));
    match row.races() {
        15 => rows.push(pair(word("RACE"), word("ALL_RACE"))),
        races => {
            for (i, race) in ["HUMAN", "ANGEL", "DEVIL", "DEM"].iter().enumerate() {
                if races >> i & 1 != 0 {
                    rows.push(pair(word("RACE"), get(&format!("GAME_RACE_{race}"))));
                }
            }
        }
    }
    let sex = match row.genders {
        [true, true] => Some("UNISEX"),
        [true, false] => Some("MALE"),
        [false, true] => Some("FEMALE"),
        _ => None,
    };
    rows.extend(sex.map(|sex| pair(word("SEX"), word(sex))));
    if worn {
        let level = row.column(LEVEL).max(1);
        let mut line = pair(word("LV"), level);
        // Ten levels less for who was born again, but not below the first.
        let less = (level - 1).min(10);
        if reborn && less > 0 {
            line.push((BONUS_AT, format!("{:+}", -less), LESS));
        }
        rows.push(line);
    }
    for i in 0..6 {
        let need = row.column(NEEDS + i);
        if need != 0 {
            let label = get(&format!("GAME_ITEM_EQUIP_PARAM_{i}"));
            rows.push(pair(label, need));
        }
    }
    rows.extend(jobs(row, texts));
    rows.extend([Vec::new(), Vec::new(), Vec::new()]);
    rows
}

/// What it does for who wears it.
fn values(item: &Item, row: &look::Item, texts: &Texts) -> Vec<Row> {
    let get = |name: &str, n: usize| texts.get(&format!("GAME_ITEM_{name}{n}"));
    let mut rows = Vec::new();
    if item.flags & POTENTIAL != 0 {
        rows.push(title(texts.get("GAME_ITEM_POTENTIAL_FORCE")));
    }
    let durability = item.durability as i16;
    if durability < 0 {
        rows.push(title(texts.get("GAME_ITEM_BREAK_GOODS")));
    }
    if item.refined as i16 > 0 {
        rows.push(pair(texts.get("GAME_ITEM_BOOST"), item.refined));
    }
    let pet = usize::from(matches!(row.class, 0x54..=0x58));
    if durability > 0 {
        rows.push(pair(get("DURABLE_", pet), durability));
    }
    if item.most_durability != 0 {
        rows.push(pair(get("MAX_DURABLE_", pet), item.most_durability as i16));
    }
    if row.column(34) > 0 {
        rows.push(pair(texts.get("GAME_ITEM_RANGE"), row.column(34)));
    }
    // Of the table, and how this very item differs from it.
    let mut add = |label: &str, now: i32, table: i32, form: Form| {
        if now == 0 {
            return;
        }
        let value = match form {
            Form::Plus => format!("{table:+}"),
            Form::Percent => format!("+{table}%"),
            Form::Plain => table.to_string(),
        };
        let mut line = pair(label, value);
        if now != table {
            let color = if now > table { MORE } else { LESS };
            line.push((BONUS_AT, format!("{:+}", now - table), color));
        }
        rows.push(line);
    };
    let value = |i: usize| (i32::from(item.values[i]), row.column(VALUE_COLUMNS[i]));
    let share = match row.column(IN_PERCENT) {
        0 => Form::Plus,
        _ => Form::Percent,
    };
    // HP, MP, SP.
    for (n, i) in [8, 10, 9].into_iter().enumerate() {
        let (now, table) = value(i);
        add(get("RISE_", n), now, table, share);
    }
    for (n, now) in item.carry.into_iter().enumerate() {
        let table = row.column(43 + n) / 10;
        add(get("RISE_", 3 + n), i32::from(now) / 10, table, Form::Plus);
    }
    let (now, table) = value(11);
    add(get("RISE_", 5), now, table, share);
    // STR DEX INT VIT AGI MAG, and nothing of LUK and CHA.
    for i in [0, 3, 5, 2, 4, 1] {
        let (now, table) = value(i);
        add(get("RISE_STATUS_", i), now, table, Form::Plus);
    }
    // The record has no rates of the defences.
    let fighting = [0, 1, 2, 3, 4, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    for (n, i) in fighting.into_iter().zip(12..) {
        let (now, table) = value(i);
        add(get("STATUS_", n), now, table, Form::Plain);
    }
    for (n, now) in item.speeds.into_iter().enumerate() {
        add(get("STATUS_", 19 + n), now.into(), 0, Form::Plain);
    }
    for (i, now) in item.elements.into_iter().enumerate() {
        add(get("ATTR_", i), now.into(), row.column(70 + i), Form::Plain);
    }
    for (i, now) in item.states.into_iter().enumerate() {
        // One byte in the client, and never a number.
        match now as i8 {
            0 => {}
            ..0 => rows.push(note(get("UNUSUAL_STATUS_", i))),
            1.. => rows.push(note(get("RECOVERY_STATUS_", i))),
        }
    }
    rows
}

impl Details {
    /// Shows this item; the page stays.
    pub fn show(&mut self, item: Item, desktop: &mut Desktop, texts: &Texts) {
        self.shown = Some(item);
        if desktop.window(INFO).is_some() {
            return desktop.show(INFO);
        }
        let ((x, y), (w, h)) = (desktop.cursor, desktop.size);
        desktop.open(Window {
            id: INFO,
            at: ((x.min(w - WIDTH - 8)).max(8), y.min(h - 300 - 8).max(8)),
            size: (WIDTH, 300),
            limits: Some([WIDTH, WIDTH, 248, 402]),
            title: Some(texts.get("GAME_ITEM_INFO_TITLE").to_owned()),
            ..Default::default()
        });
    }

    pub fn command(&mut self, control: u16, desktop: &mut Desktop) {
        match control {
            CLOSE => {
                self.shown = None;
                desktop.close(INFO);
            }
            TAB..=0x41 => self.page = usize::from(control - TAB),
            _ => {}
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let (Some(item), Some(window)) = (&self.shown, desktop.window(INFO)) else {
            return;
        };
        // It may have changed since.
        let item = shelf.bag.get(item.id).filter(|i| i.kind == item.kind);
        let item = item.unwrap_or(self.shown.as_ref().expect("just looked"));
        let (tables, texts, small) = (shelf.tables, shelf.texts, &painter.small);
        let Some(row) = tables.items.get(&item.kind) else {
            return;
        };
        let more = match item.flags & IDENTIFIED != 0 && !matches!(row.class, 0x55 | 0x58) {
            true => values(item, row, texts),
            false => Vec::new(),
        };
        let page = if more.is_empty() { 0 } else { self.page };
        let two = !more.is_empty();
        let rows = match page {
            0 => about(item, row, tables, texts, small, shelf.wearer.reborn),
            _ => more,
        };
        let h = window.size.1;
        let view = ((h - 96) / ROW) as usize;
        let first = window.scrolled(SCROLL).min(rows.len().saturating_sub(view));

        let title = name(item, tables, texts);
        let title = painter.text.shorten(&title, WIDTH - 72 - 52);
        let mut art = vec![Art::Text(Font::Usual, (52, 32), title, BROWN, false)];
        for (i, line) in rows.iter().skip(first).take(view).enumerate() {
            for (x, text, color) in line {
                let at = (*x, 97 + ROW * i as i32);
                art.push(Art::Text(Font::Small, at, text.clone(), *color, false));
            }
        }
        let mut slot = shelf.slot(item, false);
        (slot.item, slot.frame) = (None, Some(Sprite(Sheet::Frames, [104, 0, 36, 36])));
        slot.tip = String::new();
        let mut controls = vec![Control {
            id: 0,
            rect: [9, 24, 45, 60],
            kind: Kind::Slot(Slot { ..slot }),
        }];
        for i in 0..=usize::from(two) {
            let v = if i == page { 21 } else { 2 };
            let at = [40 * i as i32, 69, 40, 17];
            let sprite = (160 + 40 * i as i32, v);
            controls.push(Control::button(TAB + i as u16, at, Sheet::Tabs, sprite).looks([0; 5]));
        }
        controls.push(Control {
            id: SCROLL,
            rect: [WIDTH - 24, 96, WIDTH - 8, h - 16],
            kind: Kind::Scroll {
                rows: rows.len(),
                view,
                first,
            },
        });
        // The description stands in the empty rows at the end.
        let top = 97 + ROW * (rows.len() as i32 - 3 - first as i32);
        if page == 0 && item.flags & IDENTIFIED != 0 && top + 12 < h - 3 && !row.about.is_empty() {
            let lines = wrap(&row.about, WIDTH - 61 - 40, small);
            let fits = ((h - 3 - top) / small.line()).clamp(1, ABOUT_ROWS as i32) as usize;
            let bar = window.scrolled(ABOUT_SCROLL);
            let line = bar.min(lines.len().saturating_sub(fits));
            for (i, text) in lines.iter().skip(line).take(fits).enumerate() {
                let at = (40, top + small.line() * i as i32);
                art.push(Art::Text(Font::Small, at, text.clone(), BROWN, false));
            }
            if lines.len() > fits {
                controls.push(Control {
                    id: ABOUT_SCROLL,
                    rect: [WIDTH - 60, top, WIDTH - 44, (top + 52).min(h - 3)],
                    kind: Kind::Scroll {
                        rows: lines.len(),
                        view: fits,
                        first: line,
                    },
                });
            }
        }
        let cross = [WIDTH - 28, -13, 24, 24];
        controls.push(Control::button(CLOSE, cross, Sheet::Title, (208, 28)));
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock::as_new;
    use std::path::Path;

    #[test]
    fn rows_of_a_sword() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let club = 60_040_000;
        let mut item = as_new(club, &tables);
        let row = &tables.items[&club];
        let plain = values(&item, row, &texts);
        // A new one is as the table says.
        assert!(plain.iter().all(|r| r.len() == 2), "{plain:?}");
        let blow = texts.get("GAME_ITEM_STATUS_0");
        assert!(plain.iter().any(|r| r[0].1 == blow), "{plain:?}");
        item.values[12] += 5;
        let better = values(&item, row, &texts);
        assert!(better.iter().any(|r| r.get(2).is_some_and(|b| b.1 == "+5")));
        // The record has SP before MP, and states are only named.
        (item.values[9], item.values[10], item.states[0]) = (2, 3, -1);
        item.durability = -1i16 as u16;
        let rows = values(&item, row, &texts);
        let bonus = |name: &str| {
            let row = rows.iter().find(|r| r[0].1 == texts.get(name));
            row.map(|r| r.get(2).map_or("", |b| &b.1))
        };
        assert_eq!(bonus("GAME_ITEM_RISE_1"), Some("+3"));
        assert_eq!(bonus("GAME_ITEM_RISE_2"), Some("+2"));
        assert_eq!(bonus("GAME_ITEM_UNUSUAL_STATUS_0"), Some(""));
        assert_eq!(bonus("GAME_ITEM_DURABLE_0"), None);
        assert_eq!(rows[0][0].1, texts.get("GAME_ITEM_BREAK_GOODS"));
        assert_eq!(texts.get(&category("SETPARTS_BLOW")), "DEM Part(Blow)");
        let kinds = tables.items.values().filter(|r| r.class != 0);
        let nameless: std::collections::HashSet<_> = kinds
            .map(|r| r.kind())
            .filter(|k| texts.get(&category(k)).is_empty())
            .collect();
        // The text table of the client has none for these either.
        assert_eq!(nameless, ["FG_FLYING_SAIL"].into());
        assert!(!jobs(row, &texts).is_empty());
        // Ten levels less after the rebirth, but never below the first.
        let font = Text::open(12).unwrap();
        let level = |kind: u32, reborn| {
            let row = &tables.items[&kind];
            let rows = about(&as_new(kind, &tables), row, &tables, &texts, &font, reborn);
            let label = texts.get("GAME_ITEM_EQUIP_POSSIBLE_LV");
            let line = rows.into_iter().find(|r| r[0].1 == label).unwrap();
            line.get(2).map(|less| less.1.clone())
        };
        let of = |n: i32| {
            let mut all = tables.items.iter();
            *(all.find(|(_, r)| wearable(r.class) && r.column(LEVEL) == n))
                .unwrap()
                .0
        };
        assert_eq!(level(of(50), true).as_deref(), Some("-10"));
        assert_eq!(level(of(5), true).as_deref(), Some("-4"));
        assert_eq!((level(of(1), true), level(of(50), false)), (None, None));
    }
}
