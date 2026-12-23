//! What there is to know about an item, by the right button.
//!
//! From eco.exe: opening `0x741460`, the window `0x7420a0`, its rows `0x746d90` and `0x73e800`, jobs `0x748d60` and `0x741850`, drawing
//! `0x7435d0`.
//!
//! The rows of cards, chips, looks and partners are in [`crate::item_more`].

use crate::cards;
use crate::fitting;
use crate::hud::wrap;
use crate::info::Texts;
use crate::item_change;
use crate::item_more as more;
use crate::look::{
    self, DYE, EVENT, LEVEL, NEEDS, REBIRTH, REPAIR, STACKABLE, Tables, USABLE, VOLUME, WEIGHT,
    WORN_VOLUME,
};
use crate::partners;
use crate::side::Side;
use crate::social_ui::Emblem;
use crate::stock::{Shelf, VALUE_COLUMNS, as_new, name, time_left, wearable};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CLOSE, Command, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window,
    caption,
};
use eco_assets::ssp::Skills;
use eco_protocol::item::{IDENTIFIED, Item, WORN};

pub const INFO: u16 = 0x31;
const TAB: u16 = 0x40;
/// Shows the recipes for the item (`0x742488`).
pub const RECIPE: u16 = 0x1519;
const SCROLL: u16 = 0x50;
const ABOUT_SCROLL: u16 = 0x51;
/// Shows how it looks.
const PREVIEW: u16 = 0x60;

pub const WIDTH: i32 = 300;
pub const MORE: u32 = 0xFF53_9BFF;
pub const LESS: u32 = 0xFFFF_3C64;
/// Height of a row, and where label, value and difference start.
const ROW: i32 = 19;
const VALUE_AT: i32 = 117;
pub const BONUS_AT: i32 = 169;
/// Lines of the description that show.
const ABOUT_ROWS: usize = 4;

/// Pieces of a line: how far from the left, and in which colour.
pub type Row = Vec<(i32, String, u32)>;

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
    pub side: Side,
}

pub fn title(text: &str) -> Row {
    vec![(9, text.to_owned(), BROWN)]
}

pub fn note(text: &str) -> Row {
    vec![(9, text.to_owned(), DARK_BROWN)]
}

pub fn pair(label: &str, value: impl ToString) -> Row {
    vec![
        (9, label.to_owned(), DARK_BROWN),
        (VALUE_AT, value.to_string(), BROWN),
    ]
}

/// First the place of a job in the tables, then its number.
const FIRST_JOBS: [i32; 12] = [1, 11, 21, 31, 41, 51, 61, 71, 81, 91, 101, 111];

/// A line that another look has changed.
const CHANGED: (u32, u32) = (0xFF0F_285A, 0xFF00_99FF);

/// Who can wear it.
fn jobs(fits_job: &dyn Fn(u32) -> bool, texts: &Texts) -> Vec<Row> {
    let tiers = |first: i32| [0, 2, 4, 6].map(|n| first + n);
    let all = |group: &[i32]| {
        let mut jobs = group.iter().flat_map(|&first| tiers(first));
        jobs.all(|job| fits_job(job as u32))
    };
    let (novice, joker) = (fits_job(0), fits_job(120));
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
            names.extend(one.filter(|&j| fits_job(j as u32)).map(|j| texts.job(j)));
        }
    }
    let label = |i| if i == 0 { word("JOB") } else { "" };
    let rows = names.into_iter().enumerate();
    rows.map(|(i, name)| pair(label(i), name)).collect()
}

/// `0x8c82d0`
pub fn category(kind: &str) -> String {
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
    skills: &Skills,
    font: &Text,
    reborn: bool,
) -> Vec<Row> {
    let get = |name: &str| texts.get(name);
    let other = more::other(item, row.class, tables);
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
    if matches!(row.class, 0x54..=0x58) {
        if tables.pets.pet(row.pet).is_some() {
            rows.extend(dyed(item, texts));
            // How often it was born again is where others have their charisma.
            let reborn = Some(item.values[7]).filter(|n| *n > 0);
            rows.extend(reborn.map(|n| pair(get("GAME_ITEM_PETPARAM_ADV"), n)));
        }
        rows.extend(more::settled(item, texts));
        rows.extend(tables.more.partner(item, row, tables, texts));
        rows.extend(carried(item, row, texts));
        rows.push(note(get("GAME_ITEM_EQUIP_TITLE")));
        rows.extend(wearers(row, None, None, texts, reborn).0);
        rows.extend([Vec::new(), Vec::new(), Vec::new()]);
        return rows;
    }
    rows.push(title(get("GAME_ITEM_HAS_JUDGED")));
    rows.extend(more::whose(item, row.class, tables, skills, texts));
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
    rows.extend(tables.more.exchange(item.kind, texts));
    if row.class != 0 {
        rows.push(pair(get("GAME_ITEM_KINDTYPE"), get(&category(row.kind()))));
    }
    if row.two_handed {
        rows.push(title(get("GAME_ITEM_BOTH_HANDS_EQUIP")));
    }
    rows.extend(more::for_partners(
        item.kind,
        row.class,
        &tables.pets,
        texts,
    ));
    if row.column(DYE) != 0 {
        let possible = get("GAME_ITEM_DYE_POSSIBLE");
        rows.push(pair(get("GAME_ITEM_DYE_INFO"), possible));
    }
    rows.extend(dyed(item, texts));
    let repair = tables.items.get(&(row.column(REPAIR) as u32));
    if let Some(repair) = repair.filter(|_| item.most_durability as i16 > 1) {
        rows.push(pair(get("GAME_ITEM_REPAIR"), &repair.name));
    }
    if wearable(row.class) {
        rows.push(note(get("GAME_ITEM_EQUIP_TITLE")));
    }
    let gear = more::gear_rank(item.kind, &tables.pets, texts);
    let (who, changed) = wearers(row, other, gear, texts, reborn);
    if changed {
        rows.insert(0, note(get("GAME_ITEM_EQUIP_CHANGE")));
    }
    rows.extend(who);
    rows.extend([Vec::new(), Vec::new(), Vec::new()]);
    rows
}

fn dyed(item: &Item, texts: &Texts) -> Option<Row> {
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
    let color = COLORS.get(usize::from(item.dye.checked_sub(1)?));
    let color = color.unwrap_or(&"SPECIAL");
    Some(title(texts.get(&format!("GAME_ITEM_DYE_{color}"))))
}

/// Who can wear it, and whether its other look has changed that (`0x6496d0`, `0x649770`). The rest is told of every item for
/// which the tables have it.
fn wearers(
    row: &look::Item,
    other: Option<&look::Item>,
    gear: Option<Row>,
    texts: &Texts,
    reborn: bool,
) -> (Vec<Row>, bool) {
    let get = |name: &str| texts.get(name);
    let mut rows: Vec<Row> = Vec::new();
    let mut any = false;
    let mut push = |rows: Vec<Row>, changed: bool, all: &mut Vec<Row>| {
        any |= changed;
        all.extend(rows.into_iter().map(|mut row| {
            if changed {
                (row[0].2, row[1].2) = CHANGED;
            }
            row
        }));
    };
    let pet = matches!(row.class, 0x54..=0x58);
    let other = other.filter(|_| !pet);
    let own = row.column(REBIRTH);
    let rebirth = match other.map_or(0, |o| o.column(REBIRTH)) {
        0 => own,
        n if own == 0 => n,
        n => n & own,
    };
    if let 1..=2 = rebirth {
        let when = get(&format!("GAME_ITEM_CHRONICLE{rebirth}"));
        let line = pair(get("GAME_ITEM_PETPARAM_ADV"), when);
        push(vec![line], rebirth != own, &mut rows);
    }
    let word = |name: &str| get(&format!("GAME_ITEM_EQUIP_POSSIBLE_{name}"));
    let mut races = row.races() & other.map_or(15, look::Item::races);
    let mut changed = races != row.races();
    if other.is_some() && matches!(row.class, 0x76..=0x81) {
        (races, changed) = (races | 8, false);
    }
    // Partners do not care about the DEM.
    let all = if pet { 7 } else { 15 };
    if races & all == all {
        push(vec![pair(word("RACE"), word("ALL_RACE"))], false, &mut rows);
    } else {
        let names = ["HUMAN", "ANGEL", "DEVIL", "DEM"].iter().enumerate();
        let names = names.filter(|(i, _)| races & all & 1 << i != 0);
        let lines = names.map(|(_, race)| pair(word("RACE"), get(&format!("GAME_RACE_{race}"))));
        push(lines.collect(), changed, &mut rows);
    }
    let genders = [0, 1].map(|i| row.genders[i] && other.is_none_or(|o| o.genders[i]));
    let sex = match genders {
        [true, true] => Some("UNISEX"),
        [true, false] => Some("MALE"),
        [false, true] => Some("FEMALE"),
        _ => None,
    };
    let line = sex.map(|sex| pair(word("SEX"), word(sex)));
    push(
        line.into_iter().collect(),
        genders != row.genders,
        &mut rows,
    );
    if let Some(lines) = more::part_level(row, other, texts) {
        push(lines, false, &mut rows);
    } else if gear.is_some() {
        rows.extend(gear);
    } else if wearable(row.class) && !pet {
        let own = row.column(LEVEL).max(1);
        let level = other.map_or(own, |o| o.column(LEVEL).max(own));
        let mut line = pair(word("LV"), level);
        // Ten levels less for who was born again, but not below the first.
        let less = (level - 1).min(10);
        if reborn && less > 0 {
            line.push((BONUS_AT, format!("{:+}", -less), LESS));
        }
        push(vec![line], level != own, &mut rows);
    }
    for i in 0..6 {
        let need = row.column(NEEDS + i);
        if need != 0 && !pet {
            let label = get(&format!("GAME_ITEM_EQUIP_PARAM_{i}"));
            rows.push(pair(label, need));
        }
    }
    let both = |job| row.fits_job(job) && other.is_none_or(|o| o.fits_job(job));
    let changed = (0..=120).any(|job| row.fits_job(job) != both(job));
    push(jobs(&both, texts), changed, &mut rows);
    let joint = row.joint & other.map_or(!0, |o| o.joint);
    let lines = more::joint_and_army(joint, 0, texts);
    push(lines, joint != row.joint, &mut rows);
    rows.extend(more::joint_and_army(0, row.armies, texts));
    (rows, any)
}

/// How much more one can carry with it.
fn carried(item: &Item, row: &look::Item, texts: &Texts) -> Vec<Row> {
    let both = item.carry.into_iter().enumerate();
    let some = both.filter_map(|(n, now)| {
        let label = texts.get(&format!("GAME_ITEM_RISE_{}", 3 + n));
        compare(
            label,
            i32::from(now) / 10,
            row.column(43 + n) / 10,
            Form::Plus,
        )
    });
    some.collect()
}

/// The value of the table, and how this very item differs from it.
fn compare(label: &str, now: i32, table: i32, form: Form) -> Option<Row> {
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
    (now != 0).then_some(line)
}

/// What it does for who wears it.
fn values(
    item: &Item,
    row: &look::Item,
    tables: &Tables,
    skills: &Skills,
    texts: &Texts,
) -> Vec<Row> {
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
    rows.extend(more::skill_rows(row, skills, texts));
    rows.extend(tables.more.powers(item, texts));
    if durability > 0 {
        rows.push(pair(get("DURABLE_", 0), durability));
    }
    if item.most_durability != 0 {
        rows.push(pair(get("MAX_DURABLE_", 0), item.most_durability as i16));
    }
    if row.column(34) > 0 {
        rows.push(pair(texts.get("GAME_ITEM_RANGE"), row.column(34)));
    }
    let carried = carried(item, row, texts);
    let mut add = |label: &str, now, table, form| rows.extend(compare(label, now, table, form));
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
    rows.extend(carried);
    let mut add = |label: &str, now, table, form| rows.extend(compare(label, now, table, form));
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

/// The button that lets a partner possess the player (`0x742e30`).
pub const POSSESS: u16 = 0x1560;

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
            plain: true,
            limits: Some([WIDTH, WIDTH, 248, 402]),
            icon: true,
            badge: Some((80, 200)),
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
            TAB..=0x44 => self.page = usize::from(control - TAB),
            _ => self.side.command(control),
        }
    }

    /// The item to try on and what it looks like, if the button was the one for that, and where.
    pub fn preview(
        &self,
        command: Command,
        desktop: &mut Desktop,
    ) -> Option<((u32, u32), (i32, i32))> {
        let item = self.shown.as_ref().filter(|_| command == (INFO, PREVIEW))?;
        let (x, y) = desktop.window(INFO)?.at;
        Some(((item.kind, item.look), (x + 12, y + 44)))
    }

    pub fn shown(&self) -> Option<&Item> {
        self.shown.as_ref()
    }

    /// The file with the picture of the chip that is shown.
    pub fn chip(&self, tables: &Tables) -> Option<String> {
        tables.more.chip_picture(self.shown.as_ref()?.kind)
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        (skills, chip_picture): (&Skills, Emblem),
        painter: &Painter,
    ) {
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
        let known = item.flags & IDENTIFIED != 0;
        let other = more::other(item, row.class, tables);
        let more = match row.class {
            _ if !known => Vec::new(),
            0x54..=0x58 => tables.pets.old.rows(item, row, texts),
            _ => values(item, row, tables, skills, texts),
        };
        let cards = known && row.column(EVENT) == 0 && more::card_lines(row.class) != 0;
        let look = known && other.is_some() && !matches!(row.class, 0x55..=0x57);
        let chip = known && row.class == 0x0C;
        let there = [true, !more.is_empty(), cards, chip, look];
        let page = if there[self.page] { self.page } else { 0 };
        self.page = page;
        let rows = match (page, other) {
            (1, _) => more,
            (2, _) => tables.more.card_rows(item, row, tables, texts),
            (3, _) => tables.more.chip_rows(item.kind, skills, texts),
            (4, Some(other)) => {
                let kind = texts.get(&category(other.kind()));
                let mut rows = more::look_page(other, row.class, kind, tables, texts);
                rows.push(note(texts.get("GAME_ITEM_EQUIP_TITLE")));
                let reborn = shelf.wearer.reborn;
                rows.extend(wearers(other, None, None, texts, reborn).0);
                rows.extend([Vec::new(), Vec::new(), Vec::new()]);
                rows
            }
            _ => about(item, row, tables, texts, skills, small, shelf.wearer.reborn),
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
        let change = item_change::button(item, row, shelf.bag).filter(|_| known);
        let changes = change.is_some();
        let look = fitting::button_with_hair(item.kind, row, shelf).filter(|_| known);
        // Hair for the other gender has a button that does nothing.
        let strange = known && look.is_none() && texts.has_hair(item.kind);
        let look = look.or(strange.then_some(true));
        // Which partners the client shows it for is a guess: all that can walk, while they are in the bag.
        controls.extend(cards::button(item, row.class, shelf.bag));
        let mine = shelf.bag.get(item.id).is_some_and(|i| i.place < WORN);
        let sits = mine && row.class == partners::PARTNER;
        if let Some(mut change) = change {
            // They share the room. With the button of a partner that is a guess, some have both.
            let y = if look.is_some() || sits { 40 } else { 30 };
            change.rect = [234, y, 290, y + 16];
            controls.push(change);
        }
        if let Some(thing) = look {
            let v = if thing { 165 } else { 147 };
            let y = if changes { 19 } else { 29 };
            let place = [230, y, 63, 18];
            let button = Control::button(PREVIEW, place, Sheet::Wear, (0, v)).across();
            controls.push(button.when(!strange));
        }
        if known && !tables.making.of(item.kind, None).is_empty() {
            let recipe = Control::button(RECIPE, [250, 67, 40, 17], Sheet::Presets, (120, 0));
            controls.push(recipe.looks([0, 1, 0, 3, 0]));
        }
        let part = matches!(row.class, 0x76..=0x81);
        for (i, x) in (0..5).filter(|i| there[*i]).zip((0..).step_by(40)) {
            // Where its dark picture is, and how far down the bright one.
            let (sheet, u, v, step) = match i {
                0 | 1 => (Sheet::Tabs, 160 + 40 * i as i32, 2, 19),
                2 => (Sheet::Private, 426, 173, 17),
                3 => (Sheet::Part25, 0, 105, 0),
                _ => (Sheet::Private, 426, if part { 275 } else { 224 }, 17),
            };
            let on = i32::from(i == page);
            let sprite = (u + if i == 3 { 40 * on } else { 0 }, v + step * on);
            let at = [x, 69, 40, 17];
            controls.push(Control::button(TAB + i as u16, at, sheet, sprite).looks([0; 5]));
            let tip = match i {
                4 if part => "PARTS".to_owned(),
                _ => i.to_string(),
            };
            controls.push(Control {
                id: 0,
                rect: [x, 69, x + 40, 86],
                kind: Kind::Tip(texts.get(&format!("GAME_ITEM_TIP_{tip}")).to_owned()),
            });
        }
        let row_at = |n: i32| 97 + ROW * (n - first as i32);
        match (page, other) {
            (2, _) => {
                let empty = rows.iter().filter(|r| r.is_empty()).count();
                let top = row_at((rows.len() - empty) as i32);
                let all = &tables.more;
                all.card_frames(item, row, (top, h - 3), &mut art, &mut controls);
                // The title of the cards is right above them.
                let line = rows
                    .len()
                    .checked_sub(empty + item.cards.iter().filter(|c| **c != 0).count() + 1);
                if let Some(line) = line.filter(|n| item.flags & 0x20 != 0 && *n >= first) {
                    let lock = Sprite(Sheet::Part22, [0, 219, 128, 12]);
                    art.push(Art::Sprite(lock, (141, row_at(line as i32))));
                }
            }
            (3, _) if first <= 1 => {
                if let Some((id, (w, h))) = chip_picture {
                    let y = row_at(1) - 5;
                    let at = [17, y, 73, y + 56];
                    art.push(Art::Picture(id, at, [0, 0, w, h], !0));
                }
            }
            (4, Some(_)) if first <= 2 => {
                let mut slot = shelf.slot(&as_new(item.look, tables), false);
                (slot.item, slot.frame) = (None, None);
                slot.tip = String::new();
                let y = row_at(2) - 5;
                controls.push(Control {
                    id: 0,
                    rect: [120, y, 156, y + 36],
                    kind: Kind::Slot(slot),
                });
            }
            _ => {}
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
        let text = other.filter(|_| page == 4).map_or(&row.about, |o| &o.about);
        if matches!(page, 0 | 4) && known && top + 12 < h - 3 && !text.is_empty() {
            let lines = wrap(text, WIDTH - 61 - 40, small);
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
        if sits {
            let y = if look.is_some() || changes { 16 } else { 32 };
            let button = Control::button(POSSESS, [234, y, 56, 16], Sheet::Part53, (138, 0));
            controls.push(button.when(!shelf.bag.locks(item, 0)));
        }
        controls.push(caption(CLOSE, WIDTH, 0, false));
        window.art = art;
        self.side.prepare(item, tables, window, &mut controls);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The one page tells what is the matter with it, the other only what `pet.csv` has.
    #[test]
    fn pages_of_a_robot() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let font = Text::open(crate::text::SMALL).unwrap();
        let mut item = as_new(10_018_750, &tables);
        let row = &tables.items[&10_018_750];
        item.flags |= IDENTIFIED;
        let first = |item: &Item| about(item, row, &tables, &texts, &Skills::new(), &font, false);
        let before = first(&item).len();
        (item.dye, item.values[7]) = (3, 2);
        let rows = first(&item);
        assert_eq!(rows.len(), before + 2);
        assert_eq!(rows[1][0].1, texts.get("GAME_ITEM_DYE_BLUE"));
        assert_eq!(rows[2][1].1, "2");
    }

    #[test]
    fn rows_of_a_sword() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let skills = Skills::new();
        let club = 60_040_000;
        let mut item = as_new(club, &tables);
        let row = &tables.items[&club];
        let plain = values(&item, row, &tables, &skills, &texts);
        // A new one is as the table says.
        assert!(plain.iter().all(|r| r.len() == 2), "{plain:?}");
        let blow = texts.get("GAME_ITEM_STATUS_0");
        assert!(plain.iter().any(|r| r[0].1 == blow), "{plain:?}");
        item.values[12] += 5;
        let better = values(&item, row, &tables, &skills, &texts);
        assert!(better.iter().any(|r| r.get(2).is_some_and(|b| b.1 == "+5")));
        // The record has SP before MP, and states are only named.
        (item.values[9], item.values[10], item.states[0]) = (2, 3, -1);
        item.durability = -1i16 as u16;
        let rows = values(&item, row, &tables, &skills, &texts);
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
        assert!(!jobs(&|job| row.fits_job(job), &texts).is_empty());
        // Ten levels less after the rebirth, but never below the first.
        let font = Text::open(12).unwrap();
        let level = |kind: u32, reborn| {
            let row = &tables.items[&kind];
            let rows = about(
                &as_new(kind, &tables),
                row,
                &tables,
                &texts,
                &skills,
                &font,
                reborn,
            );
            let label = texts.get("GAME_ITEM_EQUIP_POSSIBLE_LV");
            let line = rows
                .into_iter()
                .find(|r| r.first().is_some_and(|w| w.1 == label))
                .unwrap();
            line.get(2).map(|less| less.1.clone())
        };
        // Pets, parts and what partners wear have levels of another kind.
        let of = |n: i32| {
            let all = tables.items.iter();
            let all = all.filter(|(_, r)| (0x5D..0x76).contains(&r.class) && r.column(LEVEL) == n);
            *all.map(|(id, _)| id).min().unwrap()
        };
        assert_eq!(level(of(50), true).as_deref(), Some("-10"));
        assert_eq!(level(of(5), true).as_deref(), Some("-4"));
        assert_eq!((level(of(1), true), level(of(50), false)), (None, None));

        // Another look can only take away who may wear it, and needs the higher level.
        let (low, high) = (&tables.items[&of(5)], &tables.items[&of(50)]);
        let (rows, changed) = wearers(low, Some(high), None, &texts, false);
        let label = texts.get("GAME_ITEM_EQUIP_POSSIBLE_LV");
        let line = rows
            .into_iter()
            .find(|r| r.first().is_some_and(|w| w.1 == label))
            .unwrap();
        assert!(changed);
        assert_eq!(line[1], (VALUE_AT, "50".to_owned(), CHANGED.1));
    }
}
