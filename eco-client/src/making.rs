//! Tables about what can be made: recipes and their catalogue, items for other items, and what goes into card slots and cards.
//!
//! From eco.exe: recipes `0x9586c0`, all of one item `0x7b6450`, the catalogue `0x7b40f0`, `0x7b3720` and `0x7b3970`, a search
//! `0x957c80` and `0x957dd0`, marks for what was made `0x7b3f10` and `0x7b2b90`, exchange `0x73d310`, slots `0x7280e0`,
//! cards `0x722de0`, experience `0x957fb0`.

pub use crate::look::Tables;
use crate::look::{cell, number};
use crate::stock::name;
use eco_protocol::item::{IDENTIFIED, Item};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Result;

/// Columns of items: whether a recipe for it can be seen, and whether there can be several in one place.
const KNOWN: usize = 15;
const STACKABLE: usize = crate::look::STACKABLE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Product {
    pub kind: u32,
    /// What it looks like, or 0.
    pub look: u32,
    pub rate: u32,
    /// Also when an NPC makes it.
    pub anywhere: bool,
}

pub struct Recipe {
    pub id: u32,
    pub skill: u16,
    pub level: u8,
    /// Another skill that it takes, or 0.
    pub second: u16,
    pub price: u32,
    /// Has to be there but is not used up, or 0.
    pub tool: u32,
    /// Item, or 0, and how many.
    pub materials: [(u32, u32); 4],
    /// The first is what it is for.
    pub products: Vec<Product>,
}

pub struct Group {
    pub name: String,
    /// Each with whether its recipes tell nothing about it.
    pub skills: Vec<(u16, bool)>,
}

/// One choice of somebody who takes items for other items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    choice: u32,
    back: bool,
    from: u32,
    to: Vec<u32>,
    /// Which of the texts.
    pub words: u32,
}

impl Exchange {
    /// What it can become, none if it is not taken.
    fn takes(&self, kind: u32) -> bool {
        self.from == kind || self.back && self.to.contains(&kind)
    }
}

/// What helps to add a slot or to make a card.
pub struct Help {
    pub part: Part,
    /// Levels of the items that it is for.
    pub levels: (i32, i32),
    /// By the slots that are there, or the rank of the card. 10000 is certain.
    pub rates: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Material,
    /// Raises the chance.
    Raise,
    /// Saves the item if it fails.
    Save,
}

impl Help {
    pub fn rate(&self, step: usize) -> u32 {
        self.rates.get(step).copied().unwrap_or(0)
    }
}

pub struct Card {
    /// 0 for the best.
    pub next: u32,
    pub rank: usize,
    pub rarity: usize,
}

pub struct Making {
    pub recipes: BTreeMap<u32, Recipe>,
    pub groups: Vec<Group>,
    exchanges: Vec<Exchange>,
    pub slots: HashMap<u32, Help>,
    pub cards: HashMap<u32, Card>,
    pub card_helps: HashMap<u32, Help>,
    /// Experience for a card by the own level: eight for each rarity, base and then job by rank.
    card_exp: HashMap<u32, Vec<u32>>,
    /// And for a slot: the levels that an item should have, then for each number of slots with an item below, in and
    /// above them, base and then job.
    slot_exp: HashMap<u32, Vec<u32>>,
}

fn recipe(r: &[String]) -> Recipe {
    let product = |i: usize| {
        let (kind, look) = cell(r, 18 + 3 * i)
            .split_once(':')
            .unwrap_or((cell(r, 18 + 3 * i), "0"));
        Product {
            kind: kind.parse().unwrap_or(0),
            look: look.parse().unwrap_or(0),
            rate: number(r, 20 + 3 * i),
            anywhere: i < 4,
        }
    };
    let product = (0..8).map(product).enumerate();
    Recipe {
        id: number(r, 0),
        skill: number(r, 5) as u16,
        level: number(r, 6) as u8,
        second: number(r, 7) as u16,
        price: number(r, 8),
        tool: number(r, 9),
        materials: std::array::from_fn(|i| (number(r, 10 + 2 * i), number(r, 11 + 2 * i))),
        products: product
            .filter(|(i, p)| *i == 0 || p.kind != 0)
            .map(|(_, p)| p)
            .collect(),
    }
}

fn helps(
    rows: Vec<Vec<String>>,
    (part, item, levels, rates): (usize, usize, Option<usize>, std::ops::Range<usize>),
) -> HashMap<u32, Help> {
    let rows = rows.into_iter().filter_map(|r| {
        let part = match cell(&r, part).rsplit('_').next()? {
            "MATERIAL" => Part::Material,
            "RATEUP" => Part::Raise,
            "PREVENT" => Part::Save,
            _ => return None,
        };
        let level = |i| number(&r, i) as i32;
        let help = Help {
            part,
            levels: levels.map_or((0, 0), |i| (level(i), level(i + 1))),
            rates: rates.clone().map(|i| number(&r, i)).collect(),
        };
        Some((number(&r, item), help))
    });
    rows.collect()
}

impl Making {
    pub fn open(table: &mut dyn FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let recipes = table("item_synthe1.csv")?;
        let recipes = recipes.iter().map(|r| recipe(r)).filter(|r| r.id != 0);
        let mut groups: BTreeMap<u32, Group> = BTreeMap::new();
        for r in table("recipe_catalog_group.csv")? {
            let group = groups.entry(number(&r, 0)).or_insert_with(|| Group {
                name: cell(&r, 1).to_owned(),
                skills: Vec::new(),
            });
            let skill = (number(&r, 2) as u16, number(&r, 3) != 0);
            group.skills.push(skill);
        }
        let exchanges = table("item_exchange.csv")?;
        let exchanges = exchanges.iter().map(|r| Exchange {
            choice: number(r, 0),
            back: number(r, 1) != 0,
            from: number(r, 2),
            to: (3..19).map(|i| number(r, i)).filter(|k| *k != 0).collect(),
            words: number(r, 19),
        });
        let card = |r: &Vec<String>| {
            let card = Card {
                next: number(r, 10),
                rank: number(r, 11) as usize,
                rarity: number(r, 8) as usize,
            };
            (number(r, 0), card)
        };
        let mut exp = |name: &str, columns: usize| -> Result<HashMap<u32, Vec<u32>>> {
            let numbers = |r: &Vec<String>| (1..columns).map(|i| number(r, i)).collect();
            let rows = table(name)?;
            Ok(rows.iter().map(|r| (number(r, 0), numbers(r))).collect())
        };
        let card_exp = exp("card_assembly_exptable.csv", 33)?;
        let slot_exp = exp("slot_enchant_exptable.csv", 63)?;
        Ok(Self {
            recipes: recipes.map(|r| (r.id, r)).collect(),
            groups: groups.into_values().collect(),
            exchanges: exchanges.collect(),
            slots: helps(table("slot_enchant.csv")?, (2, 0, Some(3), 5..15)),
            cards: table("iris_card.csv")?.iter().map(card).collect(),
            card_helps: helps(table("card_assembly.csv")?, (0, 1, None, 3..7)),
            card_exp,
            slot_exp,
        })
    }

    /// Whether the recipe window tells about this skill: it is in the catalogue and not hidden there (`0x957bf0`).
    pub fn tells(&self, skill: u16) -> bool {
        let mut skills = self.groups.iter().flat_map(|g| &g.skills);
        skills.find(|s| s.0 == skill).is_some_and(|s| !s.1)
    }

    /// The highest level of a recipe for one of the skills of a group.
    pub fn levels(&self, group: &Group) -> u8 {
        let of = |r: &&Recipe| group.skills.iter().any(|s| s.0 == r.skill);
        self.recipes
            .values()
            .filter(of)
            .map(|r| r.level)
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// The recipes whose first product this is. `within`: only those that the catalogue shows for a group and a level.
    pub fn of(&self, kind: u32, within: Option<(usize, u8)>) -> Vec<u32> {
        let group = within.and_then(|(n, level)| Some((self.groups.get(n)?, level)));
        let fits = |r: &&Recipe| {
            r.products[0].kind == kind
                && group.is_none_or(|(group, level)| {
                    let mut skills = group.skills.iter();
                    skills.any(|s| s.0 == r.skill && (s.1 || r.level == level))
                })
        };
        self.recipes.values().filter(fits).map(|r| r.id).collect()
    }

    /// The first row of a choice has its texts.
    pub fn exchange(&self, choice: u32) -> Option<&Exchange> {
        self.exchanges.iter().find(|e| e.choice == choice)
    }

    /// What an item becomes for this choice, nothing if it is not taken (`0x73d0a0`).
    pub fn exchanged(&self, choice: u32, kind: u32) -> Vec<u32> {
        let mut rows = self.exchanges.iter().filter(|e| e.choice == choice);
        let Some(row) = rows.find(|e| e.takes(kind)) else {
            return Vec::new();
        };
        let all = [row.from].into_iter().chain(row.to.iter().copied());
        all.filter(|k| *k != kind).collect()
    }

    /// Base and job experience for making a better card.
    pub fn card_exp(&self, card: &Card, (base, job): (u8, u8)) -> [u32; 2] {
        // The table starts with the common ones, which are rarity 1.
        let place = card.rarity.saturating_sub(1) * 8 + card.rank;
        [(base, 0), (job, 4)].map(|(level, by)| {
            let row = self.card_exp.get(&u32::from(level));
            row.and_then(|r| r.get(place + by)).copied().unwrap_or(0)
        })
    }
}

impl Making {
    /// Base and job experience for one more slot, and whether the item is not for this level (`0x725be0`).
    pub fn slot_exp(&self, slots: usize, item: u32, (base, job): (u8, u8)) -> ([u32; 2], bool) {
        let Some([low, high, ..]) = self.slot_exp.get(&base.into()).map(Vec::as_slice) else {
            return ([0, 0], false);
        };
        let part = match item {
            _ if item < *low => 0,
            _ if item <= *high => 1,
            _ => 2,
        };
        let of = |level: u8, by: usize| {
            let row = self.slot_exp.get(&level.into());
            row.and_then(|r| r.get(2 + by + 3 * slots + part))
                .copied()
                .unwrap_or(0)
        };
        ([of(base, 0), of(job, 30)], part != 1)
    }
}

/// Which recipes were made once.
#[derive(Default)]
pub struct Made(HashSet<u32>);

impl Made {
    pub fn all(&mut self, words: &[u64]) {
        let bits = words.iter().zip(0..).flat_map(|(word, i)| {
            let set = (0..64).filter(move |j| word >> j & 1 != 0);
            set.map(move |j| 64 * i + j + 1)
        });
        self.0 = bits.collect();
    }

    pub fn more(&mut self, recipes: Vec<u32>) {
        self.0.extend(recipes);
    }

    pub fn has(&self, recipe: u32) -> bool {
        self.0.contains(&recipe)
    }
}

/// A product in the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub recipe: u32,
    pub kind: u32,
    pub look: u32,
    /// How many of its recipes were made, and how many there are.
    pub made: [usize; 2],
    /// Nobody can learn it from the catalogue.
    pub special: bool,
}

/// Whether the recipe for an item is one of the usual ones.
pub fn known(kind: u32, tables: &Tables) -> bool {
    tables.items.get(&kind).is_none_or(|i| i.column(KNOWN) != 0)
}

/// Each product once, in the order in which its recipes come. The first recipe stands for it.
fn entries<'a>(
    recipes: impl Iterator<Item = &'a Recipe>,
    made: &Made,
    tables: &Tables,
) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    let mut places = HashMap::new();
    for recipe in recipes {
        let product = recipe.products[0];
        if !tables.items.contains_key(&product.kind) {
            continue;
        }
        let special = !known(product.kind, tables);
        let place = *places.entry(product.kind).or_insert(all.len());
        if place == all.len() {
            all.push(Entry {
                recipe: recipe.id,
                kind: product.kind,
                look: product.look,
                made: [0, 0],
                special,
            });
        }
        let entry = &mut all[place];
        entry.recipe = entry.recipe.min(recipe.id);
        entry.made[0] += usize::from(special || made.has(recipe.id));
        entry.made[1] += 1;
    }
    all
}

/// What the catalogue shows for a group and a level, from the last recipe to the first (`0x7b40f0`).
pub fn catalogue(group: usize, level: u8, made: &Made, tables: &Tables) -> Vec<Entry> {
    let making = &tables.making;
    let Some(group) = making.groups.get(group) else {
        return Vec::new();
    };
    let of = |r: &&Recipe| {
        let mut skills = group.skills.iter();
        skills.any(|s| s.0 == r.skill && (s.1 || r.level == level))
    };
    entries(making.recipes.values().rev().filter(of), made, tables)
}

/// The same for one product, or for all that needs an item (`0x7b3720`, `0x7b3970`).
pub fn found(kind: u32, material: bool, made: &Made, tables: &Tables) -> Vec<Entry> {
    let all = || tables.making.recipes.values();
    let mut products = HashSet::from([kind]);
    if material {
        let takes = |r: &&Recipe| r.materials.iter().any(|m| m.0 == kind);
        products = all().filter(takes).map(|r| r.products[0].kind).collect();
    }
    let of = |r: &&Recipe| products.contains(&r.products[0].kind);
    let mut entries = entries(all().filter(of), made, tables);
    entries.sort_by_key(|e| e.kind);
    entries
}

/// Items with this in their name that a recipe makes, or needs.
pub fn search(words: &str, material: bool, tables: &Tables) -> Vec<u32> {
    let recipes = tables.making.recipes.values();
    let kinds = recipes.flat_map(|r| match material {
        true => r.materials.map(|m| m.0).to_vec(),
        false => vec![r.products[0].kind],
    });
    let named = |kind: &u32| {
        let item = tables.items.get(kind).filter(|_| *kind != 0);
        item.is_some_and(|i| i.name.contains(words))
    };
    let mut kinds: Vec<_> = kinds.filter(named).collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// How many of a kind there are, or only of those with a look (`0x8c68f0`).
/// `known`: only those that were identified.
pub fn owned(items: &[Item], kind: u32, look: u32, known: bool) -> u32 {
    let of = |i: &&Item| {
        i.kind == kind
            && (look == 0 || i.look == look)
            && (!known || i.flags & IDENTIFIED != 0)
            && (2..6).contains(&i.place)
    };
    items.iter().filter(of).map(|i| u32::from(i.count)).sum()
}

/// Whether many of them can be in one place.
pub fn stacks(kind: u32, tables: &Tables) -> bool {
    tables
        .items
        .get(&kind)
        .is_none_or(|i| i.column(STACKABLE) != 0)
}

/// The name of an item as it is new.
pub fn title(kind: u32, tables: &Tables, texts: &crate::info::Texts) -> String {
    name(&crate::stock::as_new(kind, tables), tables, texts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_catalogue_shows_what_was_made() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let making = &tables.making;
        let mut made = Made::default();
        // Bit 0 is recipe 1, and the second word starts with 65.
        made.all(&[1, 1 << 3]);
        assert!(made.has(1) && made.has(68) && !made.has(2));

        let entries = catalogue(0, 1, &Made::default(), &tables);
        let entry = entries
            .iter()
            .find(|e| !e.special && e.made[1] > 1)
            .unwrap();
        assert_eq!(entry.made[0], 0);
        let recipes = making.of(entry.kind, Some((0, 1)));
        assert_eq!((recipes[0], recipes.len()), (entry.recipe, entry.made[1]));
        made.more(vec![recipes[0]]);
        let entries = catalogue(0, 1, &made, &tables);
        let again = entries.iter().find(|e| e.kind == entry.kind).unwrap();
        assert_eq!(again.made, [1, entry.made[1]]);

        // A search for the item, and for what it is made of.
        let name = &tables.items[&entry.kind].name;
        assert!(search(name, false, &tables).contains(&entry.kind));
        assert_eq!(found(entry.kind, false, &made, &tables)[0].kind, entry.kind);
        let material = making.recipes[&recipes[0]].materials[0].0;
        let more = found(material, true, &made, &tables);
        assert!(more.is_sorted_by_key(|e| e.kind));
        assert!(more.iter().any(|e| e.kind == entry.kind));
        assert!(search("no such thing", false, &tables).is_empty());

        // Some have a look of their own.
        let looks = making.recipes.values().filter(|r| r.products[0].look != 0);
        assert!(looks.count() > 0);
        assert!(!making.tells(2018) && making.tells(2009) && !making.tells(1));
    }

    #[test]
    fn experience_by_level() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let making = &tables.making;
        // From the first row: 1,1,30, and for the tenth slot 1,78,39.
        assert_eq!(making.slot_exp(9, 30, (1, 1)), ([78, 78], false));
        assert_eq!(making.slot_exp(9, 31, (1, 1)), ([39, 39], true));
        assert_eq!(making.slot_exp(10, 31, (0, 1)), ([0, 0], false));
        let card = |rank, rarity| Card {
            next: 0,
            rank,
            rarity,
        };
        let row = &making.card_exp[&50];
        assert_eq!(making.card_exp(&card(3, 2), (50, 50)), [row[11], row[15]]);
        assert_eq!(making.card_exp(&card(9, 9), (50, 50)), [0, 0]);
    }
}
