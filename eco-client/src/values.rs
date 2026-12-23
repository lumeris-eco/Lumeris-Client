//! What the own character is worth: its values, points and what it can wear. The windows are elsewhere.
//!
//! From eco.exe: who can wear what `0x8c6040`, prices of points `0x7ecc80`, points by level `0x7edf60`.

use crate::look::{self, LEVEL, NEEDS, REBIRTH};
use crate::machine::is_part;
use eco_protocol::map::Levels;
use eco_protocol::stats::{Fighting, Stats};

/// Who the own character is and how it does.
#[derive(Default)]
pub struct Own {
    pub name: String,
    pub levels: Levels,
    pub job: u32,
    pub joint: u32,
    /// Series of the dual job, or 0.
    pub dual: u32,
    /// Of a DEM, which has no jobs.
    pub cost_limit: Option<u32>,
    /// HP, MP, SP and EP, and how much there can be.
    pub points: [u64; 4],
    pub most: [u64; 4],
    /// Experience in the level and in that of the job, in thousandths.
    pub shares: [u32; 2],
}

impl Own {
    /// Of the joint job, or else of the dual one, or else of the job; or the cost limit (`0x7e9d40`, `0x53f980`).
    pub fn job_level(&self) -> u32 {
        match (self.joint, self.dual) {
            _ if self.cost_limit.is_some() => self.cost_limit.unwrap_or(0),
            (0, 1..) => self.levels.jobs[5],
            _ => self.levels.job(self.job, self.joint),
        }
    }
}

/// The type of an item that gives a joint job.
const JOINT: u8 = 0x51;

#[derive(Default)]
pub struct Values {
    /// STR DEX INT VIT AGI MAG: without what is worn, what that adds, and what one more costs.
    pub base: [i32; 6],
    pub added: [i32; 6],
    pub cost: [i32; 6],
    pub fighting: Fighting,
    /// A bit for each value that can go to 120 instead of 100.
    pub higher: u8,
    /// Points that came from items.
    pub extra: u32,
    /// Points left, where the server says so between two levels.
    pub left: Option<u32>,
    /// Of attacks and of the defence.
    pub elements: [[i16; 7]; 2],
    pub wrp: u32,
    /// Blow, slash or thrust.
    pub attack: u8,
    /// What would be with other values: fighting, HP MP SP, volume and weight.
    pub preview: Option<(Fighting, [u32; 3], [u32; 2])>,
}

/// Who wants to wear something.
#[derive(Default, Clone, Copy)]
pub struct Wearer {
    pub race: u32,
    pub gender: u32,
    pub job: u32,
    /// Series of the dual job, or 0.
    pub dual: u32,
    pub level: i32,
    pub reborn: bool,
    pub base: [i32; 6],
}

impl Values {
    pub fn hear(&mut self, news: Stats) {
        match news {
            Stats::Values { base, added, cost } => {
                (self.base, self.added, self.cost) = (base, added, cost);
            }
            Stats::Fighting(fighting) => self.fighting = fighting,
            Stats::Preview {
                fighting,
                most,
                load,
            } => self.preview = Some((fighting, most, load)),
            Stats::Higher(bits) => self.higher = bits,
            Stats::Extra { got, left } => (self.extra, self.left) = (got, Some(left)),
            Stats::Left(left) => self.left = Some(left),
            Stats::Elements(elements) => self.elements = elements,
            Stats::Wrp(wrp) => self.wrp = wrp,
            Stats::Attack { .. } => {}
        }
    }

    /// How high a value can go.
    pub fn most(&self, i: usize) -> i32 {
        if self.higher >> i & 1 != 0 { 120 } else { 100 }
    }

    /// What is left of the points when so many go to the values, and what the next one costs in each.
    pub fn after(&self, points: i32, spent: [i32; 6]) -> (i32, [i32; 6]) {
        let mut left = points;
        let mut costs = self.cost;
        for ((cost, base), n) in costs.iter_mut().zip(self.base).zip(spent) {
            for k in 0..n {
                left -= *cost;
                *cost = (base + 1 + k) / 6 + 1;
            }
        }
        (left, costs)
    }
}

/// Points that a character has got up to this level.
pub fn earned(level: u32) -> u32 {
    2 + (1..level.min(255)).map(|l| 3 + l / 3).sum::<u32>()
}

impl Wearer {
    /// TODO: a joint job does not count, add its columns (`0x74b330`) once something that only it can wear is missed.
    pub fn can_wear(&self, item: &look::Item) -> bool {
        // The items ask in the order STR MAG VIT DEX AGI INT.
        let [str, dex, int, vit, agi, mag] = self.base;
        let have = [str, mag, vit, dex, agi, int];
        let level = self.level + if self.reborn { 10 } else { 0 };
        item.genders.get(self.gender as usize) == Some(&true)
            && match (self.race, item.class) {
                // A DEM is not asked for its race by its parts, and has no joint job.
                (3, class) if is_part(class) => true,
                (3, JOINT) => false,
                (race, _) => item.races() >> race.min(31) & 1 != 0,
            }
            && match item.column(REBIRTH) {
                1 => self.reborn,
                2 => !self.reborn,
                _ => true,
            }
            && item.column(LEVEL) <= level
            && (0..6).all(|i| item.column(NEEDS + i) <= have[i])
            // A DEM is not asked for its job.
            && (self.race == 3
                || item.fits_job(self.job)
                // The third job of the series, as `dualjob_info.csv` has it.
                || self.dual > 0 && item.fits_job(10 * self.dual - 3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use std::path::Path;

    #[test]
    fn points_have_a_price() {
        assert_eq!([1, 2, 3, 4].map(earned), [2, 5, 8, 12]);
        let values = Values {
            base: [10; 6],
            cost: [2; 6],
            higher: 2,
            ..Default::default()
        };
        // From 10 to 11 for two points, and to 12 for two, then it costs three.
        let (left, costs) = values.after(9, [2, 0, 0, 0, 0, 0]);
        assert_eq!((left, costs[0], costs[1]), (5, 3, 2));
        assert_eq!((values.most(0), values.most(1)), (100, 120));
    }

    #[test]
    fn who_can_wear_what() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        // A dress for women.
        let dress = &tables.items[&29_003_900];
        let mut someone = Wearer {
            gender: 1,
            level: 200,
            base: [100; 6],
            ..Default::default()
        };
        assert!(someone.can_wear(dress));
        someone.gender = 0;
        assert!(!someone.can_wear(dress));
        // Something for swordmen with a level.
        let sword = tables.items.values().find(|i| {
            i.fits_job(1) && !i.fits_job(41) && i.column(LEVEL) > 10 && i.races() & 1 != 0
        });
        let sword = sword.expect("no such item");
        someone.job = 1;
        someone.gender = u32::from(!sword.genders[0]);
        someone.reborn = sword.column(REBIRTH) == 1;
        assert!(someone.can_wear(sword));
        assert!(!Wearer { job: 41, ..someone }.can_wear(sword));
        let dual = Wearer {
            job: 41,
            dual: 1,
            ..someone
        };
        assert!(dual.can_wear(sword) && !Wearer { dual: 5, ..dual }.can_wear(sword));
        let of = |class| tables.items.values().filter(move |r| r.class == class);
        let dem = Wearer { race: 3, ..someone };
        assert!(of(0x7E).any(|r| dem.can_wear(r)) && !of(0x7E).any(|r| someone.can_wear(r)));
        assert!(of(JOINT).any(|r| someone.can_wear(r)) && !of(JOINT).any(|r| dem.can_wear(r)));
        assert!(
            !Wearer {
                level: 0,
                reborn: false,
                ..someone
            }
            .can_wear(sword)
        );
    }
}
