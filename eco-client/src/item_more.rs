//! More about an item: its cards, what a chip does, what it looks like, partners and what they eat and wear.
//!
//! From eco.exe: rows `0x73e800`, tabs `0x746d90` and `0x74aa60`, partners `0x7498c0`, kinds of card slots `0x8c5f60`, frames of the
//! cards `0x7435d0`.
//!
//! The values of the pets of `pet.csv` are in [`crate::old_pets`].

use crate::cards::Deck;
use crate::info::Texts;
use crate::item_change::Changes;
use crate::item_info::{LESS, Row, note, pair, title};
use crate::look::{self, LEVEL, Tables, cell, number};
use crate::partners::Book;
use crate::text::BROWN;
use crate::ui::{Art, Control, Kind, Sheet, Sprite};
use eco_assets::ssp::Skills;
use eco_protocol::item::{Item, TRAINED};
use std::collections::{HashMap, HashSet};
use std::io::Result;

pub const GREY: u32 = 0xFFC0_C0C0;
const BLUE: u32 = 0xFF00_99FF;
const RED: u32 = 0xFFFF_0033;
/// Its card slots cannot be changed for now.
const LOCKED: u32 = 0x20;
/// Column with the card slots of a new one.
const SLOTS: usize = 23;
/// The columns with a skill that it lets one use, that it has, and the same for who possesses it.
const SKILLS: [(usize, &str); 4] = [
    (28, "USE"),
    (29, "PASSIVE"),
    (30, "POSSESS_USE"),
    (31, "POSSESS_PASSIVE"),
];

/// Lumeris does not say how many a new item has.
pub fn slots(item: &Item, row: &look::Item) -> usize {
    match item.slots {
        0 => row.column(SLOTS) as usize,
        n => n.into(),
    }
}

struct Chip {
    kind: u32,
    picture: String,
    level: u32,
    /// HP, MP and SP in hundredths, then STR DEX INT VIT AGI MAG.
    values: [i32; 9],
    skills: [u32; 3],
    about: String,
}

/// Tables about single kinds of items.
pub struct More {
    /// Names of the cards.
    cards: HashMap<u32, String>,
    /// What adds a card slot, for items of which levels.
    materials: Vec<(u32, i32, i32)>,
    /// Items that somebody dyes or exchanges.
    exchanges: HashMap<u32, u32>,
    /// Items with powers that are shut at first.
    shut: HashSet<u32>,
    chips: HashMap<u32, Chip>,
    pub changes: Changes,
    pub deck: Deck,
    pub furniture: HashMap<u32, crate::furniture::Row>,
}

impl More {
    pub fn open(table: &mut dyn FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let changes = Changes::read(&table("item_transform.csv")?);
        let deck = Deck::read(table)?;
        let furniture = crate::furniture::read(table)?;
        let mut map = |name: &str| {
            let rows = table(name)?.into_iter();
            Ok::<_, std::io::Error>(rows.map(|r| (number(&r, 0), r)).collect::<Vec<_>>())
        };
        let signed = |r: &[String], i| cell(r, i).parse().unwrap_or(0);
        let materials = map("slot_enchant.csv")?.into_iter();
        let materials = materials.filter(|(_, r)| cell(r, 2) == "SLOT_MATERIAL");
        let mut exchanges = HashMap::new();
        for (_, r) in map("item_exchange.csv")?.iter().filter(|(n, _)| *n == 1) {
            // Only some can be changed back.
            let last = if number(r, 1) != 0 { 18 } else { 2 };
            for item in (2..=last).map(|i| number(r, i)).filter(|i| *i != 0) {
                exchanges.entry(item).or_insert(number(r, 19));
            }
        }
        let chips = map("demic_chip.csv")?.into_iter().map(|(_, r)| {
            let chip = Chip {
                kind: number(&r, 3) / 10,
                picture: cell(&r, 4).to_owned(),
                level: number(&r, 8).max(1),
                values: [11, 12, 13, 14, 17, 19, 16, 18, 15].map(|i| signed(&r, i)),
                skills: [20, 21, 22].map(|i| number(&r, i)),
                about: cell(&r, 23).to_owned(),
            };
            (number(&r, 1), chip)
        });
        Ok(Self {
            materials: materials
                .map(|(n, r)| (n, signed(&r, 3), signed(&r, 4)))
                .collect(),
            exchanges,
            changes,
            deck,
            furniture,
            chips: chips.collect(),
            cards: map("iris_card.csv")?
                .into_iter()
                .map(|(n, r)| (n, cell(&r, 3).to_owned()))
                .collect(),
            shut: map("item_spec_open.csv")?
                .into_iter()
                .map(|r| r.0)
                .collect(),
        })
    }

    /// The file with the picture of a chip, in the archive of the chips.
    pub fn chip_picture(&self, item: u32) -> Option<String> {
        Some(format!("{}_icon.png", self.chips.get(&item)?.picture))
    }

    /// Whether somebody dyes it, or exchanges it for others.
    pub fn exchange(&self, item: u32, texts: &Texts) -> Option<Row> {
        let kind = self.exchanges.get(&item)?;
        Some(title(texts.get(&format!("GAME_ITEM_EXCHANGE_{kind}"))))
    }

    /// Whether the powers of an item that has some are open.
    pub fn powers(&self, item: &Item, texts: &Texts) -> Option<Row> {
        const OPEN: u32 = 0x1000;
        let name = match () {
            _ if item.flags & OPEN != 0 => "GAME_ITEM_SPEC_OPEN",
            _ if self.shut.contains(&item.kind) => "GAME_ITEM_SPEC_CLOSE",
            _ => return None,
        };
        Some(title(texts.get(name)))
    }

    /// What a partner is; what it wants of its owner follows (`0x7498c0`).
    pub fn partner(
        &self,
        item: &Item,
        row: &look::Item,
        tables: &Tables,
        texts: &Texts,
    ) -> Vec<Row> {
        let text = |name: &str| texts.get(&format!("GAME_ITEM_{name}"));
        let mut rows = Vec::new();
        let durability = item.durability as i16;
        match durability {
            0 => {}
            1.. => rows.push(title(text("OPERATION_GOODS"))),
            _ => rows.push(title(text("DORMANCY"))),
        }
        rows.extend(self.exchange(item.kind, texts));
        if durability > 0 {
            rows.extend(looks_like(item, row, tables, texts));
            rows.push(pair(text("DURABLE_1"), durability));
        }
        if item.most_durability != 0 {
            rows.push(pair(text("MAX_DURABLE_1"), item.most_durability as i16));
        }
        if matches!(row.class, 0x55 | 0x58) {
            let level = match item.partner_level as i8 {
                ..1 => "-".to_owned(),
                n => n.to_string(),
            };
            rows.push(pair(text("PARTNER_LEVEL"), level));
            let reborn = match item.partner_rebirth as i8 {
                ..0 => "-",
                n => text(&format!("PARTNER_TRANS{n}")),
            };
            rows.push(pair(text("PARTNER_TRANSTAG"), reborn));
            let system = tables.pets.partner(row.pet).map_or(0, |p| p.system);
            let (system, kinds) = tables.pets.system(system);
            rows.push(pair(text("PARTNER_PETTYPE0"), system));
            if row.class != 0x58 {
                let names = (0..10).filter(|i| kinds >> i & 1 != 0);
                let names = names.map(|i| text(&format!("PARTNER_KIND_STR_{i}")));
                // Nothing stands between them (`0x573a10`).
                let names = names.collect::<String>();
                rows.push(pair(text("PARTNER_PETKIND0"), names));
            }
        }
        rows
    }
}

/// Food and gear of partners.
pub fn for_partners(item: u32, class: u8, pets: &Book, texts: &Texts) -> Vec<Row> {
    let text = |name: &str| texts.get(&format!("GAME_ITEM_PARTNER_{name}"));
    let mut rows = Vec::new();
    if let Some((_, attack, system)) = pets.gear.get(&item) {
        rows.push(pair(text("PETTYPE1"), pets.system(*system).0));
        if class == 0x59 {
            rows.push(pair(text("ATKTYPE"), text(&format!("ATKTYPE{attack}"))));
        }
    }
    if let Some(food) = pets.foods.get(&item) {
        let ([low, high], [minutes, exp, trust]) = (food.ranks, food.gives);
        rows.push(pair(text("PETTYPE2"), pets.system(food.kind).0));
        rows.push(pair(text("FOOD_HI_RANK"), rank(high, texts)));
        rows.push(pair(text("FOOD_LOW_RANK"), rank(low, texts)));
        let unit = |n: u32, name| format!("{n} {}", texts.get(name));
        rows.push(pair(text("FOOD_USETIME"), unit(minutes, "MISC_MINUTE")));
        rows.push(pair(text("FOOD_EXP"), exp));
        rows.push(pair(text("FOOD_TRUSTUP"), unit(trust, "MISC_PARCENT")));
    }
    rows
}

/// The row that gear for partners has instead of a level.
pub fn gear_rank(item: u32, pets: &Book, texts: &Texts) -> Option<Row> {
    let label = texts.get("GAME_ITEM_EQUIP_PRANK");
    Some(pair(label, rank(pets.gear.get(&item)?.0, texts)))
}

/// Eleven groups of ten.
fn rank(n: u32, texts: &Texts) -> String {
    let below = n.saturating_sub(1);
    let group = texts.get(&format!("GAME_ITEM_PARTNER_FOOD_RANK{}", below / 10));
    group.replace("%d", &(below % 10 + 1).to_string())
}

fn heading(text: &str) -> Row {
    vec![(9, text.to_owned(), GREY)]
}

/// The look of a sketch or a figure is a monster, that of a scroll a skill (row `34`).
pub fn whose(
    item: &Item,
    class: u8,
    tables: &Tables,
    skills: &Skills,
    texts: &Texts,
) -> Option<Row> {
    let monster = || Some(tables.monsters.get(&item.look)?.name.as_str());
    let (text, name) = match class {
        0x0B => ("SKETCH", monster()?),
        // TODO: the figures of NPCs have no name, look them up when one is seen.
        0x14 => ("FIGURE", monster()?),
        0x15 => {
            let skill = skills.get(&(item.look as u16, 1))?;
            ("FREESCROLL", skill.name.as_str())
        }
        _ => return None,
    };
    let text = texts.get(&format!("GAME_ITEM_INFO_{text}"));
    Some(title(&text.replace("%s", name)))
}

/// The item that it looks like. For the types in [`whose`] it is something else.
pub fn other<'a>(item: &Item, class: u8, tables: &'a Tables) -> Option<&'a look::Item> {
    let has = item.look != 0 && !matches!(class, 0x0B | 0x14 | 0x15);
    tables.items.get(&item.look).filter(|_| has)
}

fn is_part(class: u8) -> bool {
    matches!(class, 0x76..=0x7D | 0x7F)
}

pub fn looks_like(item: &Item, row: &look::Item, tables: &Tables, texts: &Texts) -> Vec<Row> {
    let Some(other) = other(item, row.class, tables) else {
        return Vec::new();
    };
    let label = match is_part(row.class) {
        true => "GAME_ITEM_FUSION_SPECIAL",
        false => "GAME_ITEM_FUSION_NAME",
    };
    vec![heading(texts.get(label)), title(&other.name)]
}

pub fn skill_rows(row: &look::Item, skills: &Skills, texts: &Texts) -> Vec<Row> {
    if matches!(row.class, 0x16 | 0x54 | 0x55) {
        return Vec::new();
    }
    let has = SKILLS.iter().filter_map(|(column, name)| {
        let skill = skills.get(&(row.column(*column) as u16, 1))?;
        let label = texts.get(&format!("GAME_ITEM_{name}_SKILL_TAG"));
        Some([heading(label), title(&skill.name)])
    });
    has.flatten().collect()
}

/// Rows of the page of its look, before who can wear that. Two are empty for the picture.
pub fn look_page(
    other: &look::Item,
    class: u8,
    category: &str,
    tables: &Tables,
    texts: &Texts,
) -> Vec<Row> {
    let text = |name: &str| texts.get(&format!("GAME_ITEM_{name}"));
    let heading = match class {
        0x76..=0x81 => "PARTS_FUSION",
        _ => "LOOK_INFO",
    };
    let mut rows = vec![
        title(text(heading)),
        pair(text("LOOK_ITEM"), &other.name),
        Vec::new(),
        Vec::new(),
        pair(text("KINDTYPE"), category),
    ];
    if other.two_handed {
        rows.push(title(text("BOTH_HANDS_EQUIP")));
    }
    let repair = tables.items.get(&(other.column(look::REPAIR) as u32));
    if let Some(repair) = repair.filter(|_| other.column(21) > 1) {
        rows.push(pair(text("REPAIR"), &repair.name));
    }
    rows
}

/// How many rows of cards an item can have, by its type.
pub fn card_lines(class: u8) -> usize {
    match class {
        0x39 | 0x51 => 1,
        0x3B | 0x44 | 0x4B | 0x4C | 0x4E | 0x4F => 2,
        0x5D..=0x6A | 0x6C | 0x6D | 0x70..=0x7D => 2,
        _ => 0,
    }
}

impl More {
    pub fn card_rows(
        &self,
        item: &Item,
        row: &look::Item,
        tables: &Tables,
        texts: &Texts,
    ) -> Vec<Row> {
        let level = row.column(LEVEL);
        let mut fits = self
            .materials
            .iter()
            .filter(|m| (m.1..=m.2).contains(&level));
        let material = fits.next().and_then(|m| tables.items.get(&m.0));
        let mut rows = Vec::new();
        if let Some(material) = material {
            rows.push(pair(texts.get("GAME_ITEM_SLOTITEM"), &material.name));
        }
        rows.push(title(texts.get("GAME_ITEM_EQUIPCARD")));
        let cards = item.cards.iter().filter(|c| **c != 0);
        let names = cards.filter_map(|c| self.cards.get(c)).zip(1..);
        rows.extend(names.map(|(name, n)| title(&format!("  {n:2}  {name}"))));
        rows.resize(rows.len() + 4 * card_lines(row.class), Vec::new());
        rows
    }

    /// The frames of the cards, over the empty rows. `top`: of the first of those; `bottom`: of the window.
    pub fn card_frames(
        &self,
        item: &Item,
        row: &look::Item,
        (top, bottom): (i32, i32),
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
    ) {
        if item.left > 0 || row.column(look::EVENT) != 0 {
            return;
        }
        let mut draw = |sheet, [u, v, w, h]: [i32; 4], (x, y): (i32, i32)| {
            let h = h.min(bottom - y);
            if h > 0 && y >= 90 {
                art.push(Art::Sprite(Sprite(sheet, [u, v, w, h]), (x, y)));
            }
        };
        let cards: Vec<u32> = item.cards.iter().copied().filter(|c| *c != 0).collect();
        let slots = slots(item, row);
        for line in 0..card_lines(row.class) {
            let y = top + 6 + 76 * line as i32;
            draw(Sheet::Part24, [0, 130, 54, 75], (4, y - 4));
            for i in 1..4 {
                draw(Sheet::Part24, [54, 130, 52, 75], (6 + 52 * i, y - 4));
            }
            draw(Sheet::Part24, [106, 130, 54, 75], (0xD6, y - 4));
            for i in 0..5 {
                let (n, x) = (5 * line + i, 52 * i as i32);
                let digit = [13 * n as i32, 231, 13, 13];
                let card = cards.get(n);
                let u = match () {
                    _ if card.is_some() && item.flags & LOCKED != 0 => 144,
                    _ if card.is_some() => 0,
                    _ if n < slots => 48,
                    _ => 96,
                };
                draw(Sheet::Part22, [u, 152, 48, 67], (8 + x, y));
                if card.is_some() || n < slots {
                    let y = y + 0x37 - i32::from(card.is_none());
                    draw(Sheet::Part22, digit, (43 + x, y));
                }
                if let Some(name) = card.and_then(|c| self.cards.get(c)) {
                    let x = 8 + 53 * i as i32;
                    controls.push(Control {
                        id: 0,
                        rect: [x, y, x + 48, (y + 67).min(bottom)],
                        kind: Kind::Tip(name.clone()),
                    });
                }
            }
        }
    }

    /// Two rows are empty for the picture.
    pub fn chip_rows(&self, item: u32, skills: &Skills, texts: &Texts) -> Vec<Row> {
        let Some(chip) = self.chips.get(&item) else {
            return Vec::new();
        };
        let text = |name: &str| texts.get(&format!("GAME_ITEM_CHIP_{name}"));
        let grey = |label: &str, value: String, color| {
            let mut row = pair(label, value);
            (row[0].2, row[1].2) = (GREY, color);
            row
        };
        let kind = match chip.kind {
            n @ 1..=3 => text(&format!("KINDTYPE{}", n - 1)),
            _ => "",
        };
        let mut rows = vec![
            heading(text("ICON")),
            Vec::new(),
            Vec::new(),
            grey(text("KIND"), kind.to_owned(), BROWN),
            grey(text("LV"), chip.level.to_string(), BROWN),
        ];
        for (i, value) in chip.values.into_iter().enumerate() {
            let (label, value, unit) = match i {
                0..3 => {
                    let value = if value == 0 { 0 } else { value - 100 };
                    (text(&format!("STATUS{i}")), value, "%")
                }
                _ => {
                    let name = format!("GAME_DEMIC_CHIP_STATUS_{}", i - 3);
                    (texts.get(&name), value, "")
                }
            };
            rows.push(match value {
                0 => grey(label, "-".to_owned(), BROWN),
                1.. => grey(label, format!("{value:+}{unit}"), BLUE),
                _ => grey(label, format!("{value}{unit}"), RED),
            });
        }
        rows.push(heading(texts.get("GAME_SKILL_TITLE")));
        let names = chip.skills.iter().take_while(|s| **s != 0);
        let names = names.filter_map(|s| skills.get(&(*s as u16, 1)));
        let names: Vec<_> = names
            .map(|s| title(&format!("\u{3000}{}", s.name)))
            .collect();
        match names.is_empty() {
            true => rows.push(title("\u{3000}-")),
            false => rows.extend(names),
        }
        rows.push(heading(text("EFFECT")));
        rows.push(title(&format!("\u{3000}{}", chip.about)));
        rows
    }
}

/// Breeders and gardeners, and the armies.
pub fn joint_and_army(joint: u8, armies: u8, texts: &Texts) -> Vec<Row> {
    let mut rows = Vec::new();
    for i in (0..2).filter(|i| joint >> i & 1 != 0) {
        let label = if rows.is_empty() {
            texts.get("GAME_ITEM_EQUIP_POSSIBLE_JOINTJOB")
        } else {
            ""
        };
        rows.push(pair(label, texts.get(&format!("GAME_JOINTJOB_{}", 41 + i))));
    }
    if armies != 15 {
        for (i, name) in ["EAST", "WEST", "SOUTH", "NORTH"].iter().enumerate() {
            if armies >> i & 1 != 0 {
                let name = texts.get(&format!("GAME_ITEM_ASSIGN_AKRO_{name}"));
                rows.push(pair(texts.get("GAME_ITEM_EQUIP_COND"), name));
            }
        }
    }
    rows
}

/// Said of a partner that has learnt something.
pub fn settled(item: &Item, texts: &Texts) -> Option<Row> {
    (item.flags & TRAINED != 0 && item.id != 0).then(|| note(texts.get("GAME_ITEM_PARTNER_OLD")))
}

/// A part of a DEM that is a mixture of two has a limit of 110.
pub fn part_level(row: &look::Item, other: Option<&look::Item>, texts: &Texts) -> Option<Vec<Row>> {
    if !matches!(row.class, 0x76..=0x81) {
        return None;
    }
    let text = |name: &str| texts.get(&format!("GAME_ITEM_EQUIP_POSSIBLE_{name}"));
    let own = row.column(LEVEL);
    let level = other.map_or(own, |o| o.column(LEVEL).max(own)).max(1);
    let mut line = pair(text("LV"), level);
    if other.is_some() && is_part(row.class) && level > 110 {
        line.push((crate::item_info::BONUS_AT, (110 - level).to_string(), LESS));
    }
    let mut rows = vec![line];
    let before = match matches!(row.class, 0x76..=0x7D) {
        true => other.is_some(),
        false => own < level && other.is_some(),
    };
    if before {
        rows.push(pair(text("LV_BEFORE"), own));
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock::as_new;
    use std::path::Path;

    #[test]
    fn rows_of_the_other_pages() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let more = &tables.more;
        let find = |fits: &dyn Fn(&look::Item) -> bool| {
            let all = tables.items.iter().filter(|(_, r)| fits(r));
            *all.map(|(id, _)| id).min().unwrap()
        };
        let words = |rows: &[Row]| -> Vec<Vec<String>> {
            let words = |row: &Row| row.iter().map(|w| w.1.clone()).collect();
            rows.iter().map(words).collect()
        };

        // Two cards in a weapon of level 50.
        let sword = find(&|r| r.class == 0x5E && r.column(LEVEL) == 50);
        let mut item = as_new(sword, &tables);
        item.cards = vec![70_000_001, 0, 70_000_002];
        let row = &tables.items[&sword];
        let rows = more.card_rows(&item, row, &tables, &texts);
        assert_eq!(rows.len(), 2 + 2 + 8);
        assert_eq!(words(&rows)[3], ["   2  Eternal Paradise"]);
        let (mut art, mut controls) = (Vec::new(), Vec::new());
        more.card_frames(&item, row, (173, 297), &mut art, &mut controls);
        assert_eq!(controls.len(), 2);

        assert_eq!(
            (rank(1, &texts), rank(10, &texts)),
            ("H 1".into(), "H 10".into())
        );
        assert_eq!(
            (rank(41, &texts), rank(110, &texts)),
            ("D 1".into(), "SSS 10".into())
        );

        let ssp = std::fs::read(data.join("effect/effect.ssp")).unwrap();
        let skills = eco_assets::ssp::parse_skills(&ssp);
        let with = |r: &look::Item| skills.get(&(r.column(28) as u16, 1));
        let row = find(&|r| r.class > 0x58 && with(r).is_some());
        let row = &tables.items[&row];
        let name = &with(row).unwrap().name;
        let rows = words(&skill_rows(row, &skills, &texts));
        assert_eq!(rows[..2], [["Skill Option"], [name.as_str()]]);

        let rows = more.chip_rows(85_100_000, &skills, &texts);
        let rows = words(&rows);
        assert!(rows.contains(&vec!["STR".into(), "+1".into()]), "{rows:?}");
        assert!(rows.contains(&vec!["MAXHP".into(), "-".into()]));
        assert_eq!(
            more.chip_picture(85_100_000).as_deref(),
            Some("10010001_icon.png")
        );

        // A partner that is awake.
        let pururu = find(&|r| r.class == 0x55 && tables.pets.partner(r.pet).is_some());
        let mut item = as_new(pururu, &tables);
        (item.durability, item.partner_level) = (3, 7);
        let rows = words(&more.partner(&item, &tables.items[&pururu], &tables, &texts));
        assert_eq!(rows[0], ["Normal"]);
        assert!(rows.contains(&vec!["Partner LV".into(), "7".into()]));
        item.durability = -1i16 as u16;
        let rows = more.partner(&item, &tables.items[&pururu], &tables, &texts);
        assert_eq!(rows[0][0].1, "Resting");
        assert!(more.exchange(60_133_001, &texts).is_some());
        assert!(more.exchange(1, &texts).is_none());
    }
}
