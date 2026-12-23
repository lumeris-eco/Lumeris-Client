//! What the information of an item says of an animal of the old kind, and of the robots.
//!
//! From eco.exe: the rows `0x7498c0`, how they are written `0x73e800` and `0x741640`.

use crate::info::Texts;
use crate::item_info::{BONUS_AT, LESS, MORE, Row, pair};
use crate::look::{self, cell, number};
use crate::stock::VALUE_COLUMNS;
use eco_protocol::item::Item;
use std::collections::HashMap;

/// The value of an item that adds something, and one that it has no more room for.
const RAISED: u32 = 0xFFFF_6600;
const FULL: u32 = 0xFF00_7E00;

/// Where an item has its strength and the like.
const STR: usize = 0;
const MAG: usize = 1;
const VIT: usize = 2;
const DEX: usize = 3;
const AGI: usize = 4;
const INT: usize = 5;

/// What an item has, by the place in its values or in its speeds.
#[derive(Clone, Copy)]
enum Own {
    Value(usize),
    Speed(usize),
    /// Of blow, slash or thrust the one that the animal does.
    Attack,
}

/// Column of `pet.csv`, what the item has, and what of it counts as well.
type Rule = (usize, Own, &'static [usize]);

/// Number of the text, column of `pet.csv`, what the item has, and what of it counts as well.
const ROWS: [(usize, usize, Own, &[usize]); 16] = [
    (3, 25, Own::Value(15), &[INT, MAG]),
    (4, 26, Own::Value(16), &[VIT]),
    (6, 28, Own::Value(17), &[MAG]),
    (8, 30, Own::Value(18), &[DEX]),
    (9, 31, Own::Value(19), &[INT]),
    (10, 32, Own::Value(20), &[INT]),
    (11, 33, Own::Value(21), &[AGI]),
    (12, 34, Own::Value(22), &[AGI]),
    (13, 35, Own::Value(23), &[MAG]),
    (14, 36, Own::Value(24), &[DEX]),
    (15, 37, Own::Value(25), &[AGI]),
    (19, 40, Own::Speed(0), &[STR]),
    (20, 41, Own::Speed(1), &[DEX]),
    (16, 38, Own::Value(26), &[VIT]),
    (17, 39, Own::Value(27), &[]),
    (18, 0, Own::Value(28), &[]),
];
/// HP and the attack come first, and have texts of their own.
const HP: Rule = (17, Own::Value(8), &[VIT, STR]);
const ATTACK: Rule = (22, Own::Attack, &[STR]);

struct Pet {
    /// By row, HP and attack first.
    base: [i32; 18],
    attack: u8,
    /// How much an item may add.
    limits: Option<[i32; 18]>,
}

#[derive(Default)]
pub struct OldPets(HashMap<u32, Pet>);

fn rows() -> impl Iterator<Item = Rule> {
    let others = ROWS
        .iter()
        .map(|(_, column, own, also)| (*column, *own, *also));
    [HP, ATTACK].into_iter().chain(others)
}

impl OldPets {
    /// `pets` and `limits`: `pet.csv` and `pet_robot_limit.csv`. `attack`: the number of a kind of attack.
    pub fn read(pets: &[Vec<String>], limits: &[Vec<String>], attack: impl Fn(&str) -> u8) -> Self {
        let value = |r: &[String], i: usize| cell(r, i).parse().unwrap_or(0);
        let columns: Vec<usize> = rows().map(|(column, ..)| column).collect();
        let pet = |r: &Vec<String>| {
            let id = number(r, 0);
            let base = |i| match columns[i] {
                0 => 0,
                column => value(r, column),
            };
            let limit = limits.iter().find(|l| number(l, 0) == id);
            // In the order of the texts, but for the speeds, which are the last there.
            let limited = |i: usize| match i {
                0..13 => 2 + i,
                13 | 14 => 5 + i,
                _ => i,
            };
            let pet = Pet {
                base: std::array::from_fn(base),
                attack: attack(cell(r, 23)),
                limits: limit.map(|l| std::array::from_fn(|i| value(l, limited(i)))),
            };
            (id, pet)
        };
        Self(pets.iter().map(pet).collect())
    }

    /// None is left out, not even with 0.
    pub fn rows(&self, item: &Item, row: &look::Item, texts: &Texts) -> Vec<Row> {
        let Some(pet) = self.0.get(&row.pet) else {
            return Vec::new();
        };
        let labels = ["GAME_ITEM_RISE_0", "GAME_ITEM_ATACK"].map(str::to_owned);
        let others = ROWS.iter().map(|r| format!("GAME_ITEM_STATUS_{}", r.0));
        let labels = labels.into_iter().chain(others);
        let value = |i: usize| item.values.get(i).map_or(0, |v| i32::from(*v));
        let line = |(i, (label, rule)): (usize, (String, Rule))| {
            let (_, own, also) = rule;
            let (own, place) = match own {
                Own::Value(i) => (value(i), Some(i)),
                Own::Speed(i) => (item.speeds[i].into(), None),
                Own::Attack => match pet.attack {
                    n @ 1..=3 => (value(11 + usize::from(n)), None),
                    _ => (0, None),
                },
            };
            let more = own + also.iter().map(|i| value(*i)).sum::<i32>();
            // Without a value of its own it has that of the table of items.
            let (base, more) = match (pet.base[i], place) {
                (0, Some(place)) => {
                    let table = row.column(VALUE_COLUMNS[place]);
                    (table, more - table)
                }
                (base, _) => (base, more),
            };
            let mut line = pair(texts.get(&label), base);
            // Less strength counts for the HP, too.
            if also.iter().any(|i| value(*i) > 0) || i == 0 && value(STR) != 0 {
                line[1].2 = RAISED;
            }
            if more != 0 {
                let color = match pet.limits {
                    Some(limits) if own >= limits[i] => FULL,
                    _ if more > 0 => MORE,
                    _ => LESS,
                };
                line.push((BONUS_AT, format!("{more:+}"), color));
            }
            line
        };
        labels.zip(rows()).enumerate().map(line).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::stock::as_new;
    use std::path::Path;

    /// The example of the trace: a robot that nobody has changed, and then a changed one.
    #[test]
    fn a_robot() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let row = &tables.items[&10_018_750];
        let mut item = as_new(10_018_750, &tables);
        (item.values, item.speeds) = ([0; 29], [0; 2]);
        let rows = |item: &Item| tables.pets.old.rows(item, row, &texts);
        let values: Vec<_> = rows(&item).into_iter().map(|r| r[1].1.clone()).collect();
        let wanted = [
            "2000", "150", "300", "50", "30", "100", "100", "100", "70", "60", "50", "10", "10",
            "250", "250", "120", "1", "0",
        ];
        assert_eq!(values, wanted);
        // It blows.
        (item.values[12], item.values[13], item.values[STR]) = (100, 7, 60);
        (item.values[8], item.values[MAG]) = (1200, -5);
        let changed = rows(&item);
        assert_eq!(changed[1][2], (BONUS_AT, "+160".into(), MORE));
        assert_eq!(changed[0][2], (BONUS_AT, "+1260".into(), FULL));
        assert_eq!(changed[2][2], (BONUS_AT, "-5".into(), LESS));
        assert_eq!((changed[0][1].2, changed[1][1].2), (RAISED, RAISED));
        let potion = &tables.items[&10_000_102];
        assert!(tables.pets.old.rows(&item, potion, &texts).is_empty());
    }
}
