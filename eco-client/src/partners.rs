//! What the tables say of partners, pets, what is ridden, and what a partner wears and eats.
//!
//! From eco.exe: `partner_info.csv` `0x5576b0`, `pet.csv` `0x61f110`, systems `0x968b10` and `0x968b70`, what is ridden
//! `0x8da870`, its motions `0x9044c0`, looks `0x8e8737`, who can wear what `0x8c9f00`, snacks `0x5bdbd0` and `0x5b94c0`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::look::{Tables, cell, number};
use crate::old_pets::OldPets;
use crate::stock::Deed;
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::login::Character;
use eco_protocol::map::Outfit;
use eco_protocol::partner::{self, Basic};
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;

/// Places in the equipment where partners and pets are.
pub const PLACE: u8 = 18;
/// Classes of items.
pub const PARTNER: u8 = 0x55;
pub const RIDE_PARTNER: u8 = 0x58;
pub const WEAPON: u8 = 0x59;
pub const COSTUME: u8 = 0x5A;
pub const FOOD: u8 = 0x5C;

/// A row of `partner_info.csv` or `pet.csv`.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Info {
    pub pict: u32,
    /// Pets have none.
    pub scale: Option<f32>,
    /// Row of the motion table.
    pub set: u32,
    /// Whoever rides it is not seen.
    pub hides: bool,
    /// Has neither equipment nor snacks.
    pub bare: bool,
    pub system: u32,
    /// 0 none, 1 blow, 2 slash, 3 thrust.
    pub attack: u8,
}

/// What a partner eats.
pub struct Food {
    /// Lowest and highest rank.
    pub ranks: [u32; 2],
    /// Row of the systems, like that of a partner.
    pub kind: u32,
    /// Minutes, experience and trust.
    pub gives: [u32; 3],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cube {
    pub item: u32,
    /// Condition, action, active skill, passive skill.
    pub kind: u8,
    pub name: String,
    pub rank: u32,
    /// 0 is no matter.
    pub system: u32,
    /// A bit for each kind of partner.
    pub kinds: u32,
    pub trust: u32,
    pub reborn: u32,
    pub about: String,
    pub skill: u32,
    /// Whether it can be forgotten.
    pub limit: bool,
    /// The condition: how many percent of whose, 1 master, 2 itself, 3 enemy, 4 friend, and whether that or more.
    pub percent: u8,
    pub target: u8,
    pub more: bool,
    /// Percent and target can be chosen.
    pub free: bool,
}

#[derive(Default)]
pub struct Book {
    partners: HashMap<u32, Info>,
    pets: HashMap<u32, Info>,
    /// What they can do.
    pub old: OldPets,
    /// Name, and a bit for each kind that belongs to it.
    systems: Vec<(String, u32)>,
    /// Least rank, attack and system for what a partner wears; 0 is no matter.
    pub gear: HashMap<u32, (u32, u8, u32)>,
    pub foods: HashMap<u32, Food>,
    /// By the item of the partner and the number of the motion.
    motions: Vec<(u32, u32)>,
    /// Look, scale and motions of a god soul, by its item.
    souls: HashMap<u32, (u32, f32, u32)>,
    pub cubes: HashMap<u32, Cube>,
    /// What the owner of a partner can let it say, by its item.
    pub talks: HashMap<u32, Vec<u32>>,
    /// The events of that.
    pub events: Vec<(u32, String)>,
}

fn attack(name: &str) -> u8 {
    let names = ["BLOW", "SLASH", "STAB"];
    names
        .iter()
        .position(|n| *n == name)
        .map_or(0, |i| i as u8 + 1)
}

impl Book {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        // Without one of them that part is not known, and the rest still is.
        let mut table = |name: &str| -> Result<Vec<Vec<String>>> {
            let bytes = archive.read(name)?.unwrap_or_default();
            let mut rows = parse_table(&bytes);
            rows.retain(|r| cell(r, 0).parse::<u32>().is_ok());
            Ok(rows)
        };
        let partner = |r: &Vec<String>| {
            let info = Info {
                pict: number(r, 2),
                scale: cell(r, 3).parse().ok(),
                set: number(r, 4),
                hides: number(r, 5) % 2 == 1,
                bare: cell(r, 6).contains("_NOPITEM"),
                system: number(r, 7),
                attack: attack(cell(r, 10)),
            };
            (number(r, 0), info)
        };
        let pet = |r: &Vec<String>| {
            let info = Info {
                pict: number(r, 2),
                set: number(r, 6),
                hides: number(r, 7) % 2 == 1,
                ..Default::default()
            };
            (number(r, 0), info)
        };
        let bits = |r: &Vec<String>, first: usize| {
            let bit = |i| u32::from(number(r, first + i) != 0) << i;
            (0..10).map(bit).sum()
        };
        let more: Vec<u32> = table("partner_actcube_process.csv")?
            .iter()
            .filter(|r| number(r, 1) == 1)
            .map(|r| number(r, 0))
            .collect();
        let cube = |r: &Vec<String>| {
            let cube = Cube {
                item: number(r, 1),
                kind: number(r, 2) as u8,
                name: cell(r, 3).to_owned(),
                rank: number(r, 4),
                system: number(r, 5),
                kinds: bits(r, 6),
                trust: number(r, 16),
                reborn: number(r, 17),
                about: cell(r, 18).replace("$R", "\n").replace("$r", "\n"),
                skill: number(r, 19),
                limit: number(r, 20) != 0,
                percent: number(r, 22) as u8,
                target: number(r, 23) as u8,
                more: more.contains(&number(r, 21)),
                free: number(r, 25) == 1,
            };
            (number(r, 0), cube)
        };
        let events = table("partner_talk_custom_index.csv")?;
        let events: Vec<_> = events
            .iter()
            .map(|r| (number(r, 0), cell(r, 1).to_owned()))
            .collect();
        let talks = table("partner_talk_custom_info.csv")?;
        // The columns have the order of the events.
        let may = |r: &Vec<String>| {
            let which = events.iter().zip(1..);
            let which = which.filter(|(_, i)| number(r, *i) != 0);
            (number(r, 0), which.map(|(e, _)| e.0).collect())
        };
        let talks = talks.iter().map(may).collect();
        let old = table("pet.csv")?;
        Ok(Self {
            old: OldPets::read(&old, &table("pet_robot_limit.csv")?, attack),
            partners: table("partner_info.csv")?.iter().map(partner).collect(),
            pets: old.iter().map(pet).collect(),
            systems: table("partner_type.csv")?
                .iter()
                .map(|r| (cell(r, 1).to_owned(), bits(r, 2)))
                .collect(),
            gear: table("partner_equip.csv")?
                .iter()
                .map(|r| {
                    (
                        number(r, 0),
                        (number(r, 38), attack(cell(r, 39)), number(r, 40)),
                    )
                })
                .collect(),
            foods: table("partner_food.csv")?
                .iter()
                .map(|r| {
                    let food = Food {
                        ranks: [number(r, 1), number(r, 2)],
                        kind: number(r, 3),
                        gives: [4, 5, 6].map(|i| number(r, i)),
                    };
                    (number(r, 0), food)
                })
                .collect(),
            motions: table("partner_motion_together.csv")?
                .iter()
                .map(|r| (number(r, 0), number(r, 1)))
                .collect(),
            souls: table("partner_soul_status_param.csv")?
                .iter()
                .map(|r| {
                    let scale = cell(r, 2).parse().unwrap_or(1.0);
                    (number(r, 0), (number(r, 1), scale, number(r, 3)))
                })
                .collect(),
            cubes: table("partner_actcube.csv")?.iter().map(cube).collect(),
            talks,
            events,
        })
    }

    pub fn partner(&self, id: u32) -> Option<&Info> {
        self.partners.get(&id)
    }

    /// An animal of the old kind.
    pub fn pet(&self, id: u32) -> Option<&Info> {
        self.pets.get(&id)
    }

    /// Name of a system, and a bit for each kind that belongs to it.
    pub fn system(&self, id: u32) -> (&str, u32) {
        let system = self.systems.get(id as usize);
        system.map_or(("", 0), |(name, kinds)| (name, *kinds))
    }

    /// The number of the cube that is this item.
    pub fn cube_of(&self, item: u32) -> Option<u32> {
        let mut cubes = self.cubes.iter();
        cubes.find(|(_, c)| c.item == item).map(|(id, _)| *id)
    }

    /// Whether both can do this together (`0x8c2a80`).
    pub fn together(&self, partner: u32, motion: u32) -> bool {
        self.motions.contains(&(partner, motion))
    }

    /// Look, scale and motions of a god soul.
    pub fn soul(&self, item: u32) -> Option<(u32, f32, u32)> {
        self.souls.get(&item).copied()
    }

    /// Whether a partner of this rank can wear it. `class`: of the item.
    pub fn can_wear(&self, partner: &Info, rank: u8, item: u32, class: u8) -> bool {
        let Some(&(least, attack, system)) = self.gear.get(&item) else {
            return false;
        };
        matches!(class, WEAPON | COSTUME)
            && u32::from(rank) >= least
            && (attack == 0 || attack == partner.attack)
            && (system == 0 || system == partner.system)
    }

    /// The order in which snacks are kept. The client also looks at another number of the item, which is the same for all.
    pub fn sort(&self, snacks: &mut [u32]) {
        let key = |id: &u32| {
            let food = self.foods.get(id);
            (food.map(|f| (f.ranks[0], f.kind)), *id)
        };
        snacks.sort_by_key(key);
    }

    /// The snack for a partner of this rank: the last one that it can eat and that is there. Gives the number in the bag.
    pub fn meal(&self, snacks: &[u32], rank: u8, bag: &Bag) -> Option<u32> {
        let fits = |id: &&u32| {
            let food = self.foods.get(id);
            food.is_some_and(|f| (f.ranks[0]..=f.ranks[1]).contains(&rank.into()))
        };
        let found = snacks.iter().rev().filter(fits);
        let mut found = found.filter_map(|id| bag.items.iter().find(|i| i.kind == *id));
        found.next().map(|item| item.id)
    }
}

/// What someone sits on.
pub struct Ridden {
    pub pict: u32,
    pub scale: f32,
    pub hides: bool,
}

impl Tables {
    /// What a character with this outfit rides. A machine body never does, nor does anyone ride its parts (`0x8e8610`).
    /// TODO: always in its usual colour, the client dyes one item (10018750); add that when it is asked for.
    pub fn ridden(&self, look: &Character, outfit: &Outfit) -> Option<Ridden> {
        let item = self.items.get(&outfit.mount.item)?;
        if matches!(item.class, 0x7A..=0x7D) || (look.race, look.form) == (3, 1) {
            return None;
        }
        let (partner, pet) = (self.pets.partner(item.pet), self.pets.pets.get(&item.pet));
        let shape = partner.or(pet)?;
        Some(Ridden {
            pict: shape.pict,
            scale: shape.scale.unwrap_or(1.0),
            // The other way round (`0x8daafb`).
            hides: pet.or(partner)?.hides,
        })
    }

    /// The motions of a pet that looks like this, or of a partner with this item (`0x8e8737`).
    pub fn follower_set(&self, partner: bool, pict: u32, item: u32) -> u32 {
        match partner {
            true => self
                .items
                .get(&item)
                .filter(|_| item > 0)
                .map(|i| i.sets[0]),
            false => self.pets.pets.get(&pict).map(|p| p.set),
        }
        .unwrap_or_else(|| self.partner_set(pict))
    }
}

/// Letter from H to SSS, and how many of nine parts are full.
pub fn rank(rank: u8) -> (usize, usize) {
    match (usize::from(rank / 10), usize::from(rank % 10)) {
        (letter, 0) => (letter.saturating_sub(1).min(10), 9),
        (letter, part) => (letter.min(10), part - 1),
    }
}

/// The own partner, of the item with this number in the bag.
#[derive(Default)]
pub struct Own {
    pub basic: Basic,
    pub values: eco_protocol::partner::Values,
    /// Seconds to the next meal, and as long as the last one works.
    pub meal: f32,
    pub effect: f32,
    /// What it may eat by itself, and whether it does. The server keeps the list and never tells it.
    pub snacks: Vec<u32>,
    pub automatic: bool,
}

impl Own {
    /// Nothing is known of another partner before the server tells it.
    pub fn of(&mut self, slot: u32) {
        if self.basic.slot != slot {
            let snacks = std::mem::take(&mut self.snacks);
            *self = Self {
                snacks,
                automatic: self.automatic,
                ..Default::default()
            };
            self.basic.slot = slot;
        }
    }

    /// It eats by itself, or the reason why not (`0x5b94c0`).
    pub fn feed(&self, tables: &Tables, bag: &Bag, texts: &Texts) -> Vec<Deed> {
        let found = tables.pets.meal(&self.snacks, self.basic.rank, bag);
        // Without any snack the client also says that none can be used.
        let name = found.map_or("GAME_PARTNER_MEAL_NOUSE", |_| "GAME_PARTNER_MEAL_AUTO");
        let line = Deed::Line(texts.get(name).to_owned());
        let eat = found.map(|item| Deed::Send(partner::eat(self.basic.slot, item)));
        [line].into_iter().chain(eat).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::Item;
    use eco_protocol::map::Mount;

    #[test]
    fn letters_and_parts() {
        assert_eq!(
            [0, 1, 10, 11, 20, 110].map(rank),
            [(0, 9), (0, 0), (0, 9), (1, 0), (1, 9), (10, 9)]
        );
    }

    #[test]
    fn who_eats_wears_and_carries_what() {
        let data = Path::new("../../data");
        let tables = Tables::open(data).unwrap();
        let book = &tables.pets;
        let bawoo = book.partner(10_120_100).unwrap();
        assert_eq!((bawoo.system, bawoo.attack, bawoo.bare), (1, 2, false));
        assert_eq!(book.system(1), ("Animal", 1));
        assert!(book.can_wear(bawoo, 1, 65_000_000, WEAPON));
        assert!(!book.can_wear(bawoo, 0, 65_000_000, WEAPON));
        assert!(!book.can_wear(bawoo, 1, 65_000_000, FOOD));
        assert!(!book.can_wear(bawoo, 1, 60_000_000, WEAPON));

        let mut snacks: Vec<u32> = book.foods.keys().copied().collect();
        book.sort(&mut snacks);
        let least: Vec<u32> = snacks.iter().map(|id| book.foods[id].ranks[0]).collect();
        assert!(least.is_sorted());
        let mut bag = Bag::default();
        assert_eq!(book.meal(&snacks, 5, &bag), None);
        bag.items.push(Item {
            id: 7,
            kind: 68_500_179,
            count: 1,
            ..Default::default()
        });
        assert_eq!(book.meal(&snacks, 5, &bag), Some(7));
        assert_eq!(book.meal(&snacks, 21, &bag), None);
        assert_eq!(book.meal(&[], 5, &bag), None);

        let mount = Mount {
            item: 10_052_200,
            color: 0,
            set: 22,
        };
        let outfit = Outfit {
            mount,
            ..Default::default()
        };
        let look = Character::default();
        let ridden = tables.ridden(&look, &outfit).unwrap();
        assert_eq!(
            (ridden.pict, ridden.scale, ridden.hides),
            (10_750_000, 1.0, false)
        );
        assert_eq!(tables.set(&look, &outfit), 22);
        let machine = Character {
            race: 3,
            form: 1,
            ..look
        };
        assert!(tables.ridden(&machine, &outfit).is_none());
        assert!(tables.ridden(&machine, &Outfit::default()).is_none());
    }
}
