//! `effect/effect.ssp`: all skills, one record for each level. Read by eco.exe in `0x97c3e0` and looked up in `0x97c500`.

use crate::read::{array, u16_at, u32_at};
use std::collections::HashMap;

/// How many numbers there can be, in this file and in `effect.spp`.
const NUMBERS: usize = 0x8000;
const RECORD: usize = 728;

/// Whom or what a skill is for.
pub const SELF: u8 = 1;
pub const ACTOR: u8 = 2;
/// Oneself, or an actor if the player prefers to choose.
pub const EITHER: u8 = 3;
pub const GROUND: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub id: u16,
    pub level: u8,
    /// Number of its picture.
    pub icon: u16,
    pub name: String,
    pub text: String,
    /// Can be used, and does not only help by being known.
    pub active: bool,
    pub most: u8,
    /// MP, SP and EP.
    pub costs: [u16; 3],
    /// In cells. Negative for oneself.
    pub range: i8,
    pub target: u8,
    /// Shape and size of what is hit.
    pub area: (u8, u8),
    /// Kinds of weapons it needs, or 0.
    pub weapons: u32,
    pub flags: u32,
    /// Who may not use it in a knights' war, as itself and transformed. 0 is no limit.
    pub wars: [u32; 2],
    /// Which of the effects start where, see [`Skill::casting`] and [`Skill::results`].
    pub kind: u16,
    /// While casting: on the caster, on the target. Then: on the caster, from there to the target, on the target, and four
    /// more. 0 is none.
    pub effects: [u32; 9],
    /// Motions to start casting, to go on, and to use it. 0 is the usual one, -1 none.
    pub motions: [i16; 3],
}

/// Where an effect of a skill starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    User,
    Target,
    /// From the user to the target.
    Flight,
    /// The cell, as a cell.
    Cell,
    /// The middle of the area around the cell, see [`Skill::shifted`].
    Place,
    /// Each of those it hits.
    Each,
    FlightEach,
}

impl Skill {
    /// Whether casting is seen on the caster at all, as a motion too (`0x8bf1a0`).
    pub fn starts(&self) -> bool {
        matches!(self.kind, 0..=2 | 4 | 6 | 7 | 10..=13 | 15 | 16)
    }

    /// While it is cast (`0x8bf1a0`), with flags 0xC.
    pub fn casting(&self) -> Vec<(On, u32)> {
        let kind = self.kind;
        let to = [On::User, On::Flight, On::Cell];
        let bit = (0..3).find(|bit| self.target & 1 << bit != 0);
        let to = bit.map(|bit| to[bit]);
        self.some([
            (self.starts(), Some(On::User), 0),
            (matches!(kind, 7 | 10..=13 | 16), to, 1),
        ])
    }

    /// Once it is done, in this order (`0x8bec20`), with flags 4: those on a cell only if there is one, and those on
    /// the target only if there is one. Two exceptions are up to the caller: skill 2230 shows nothing on the user itself
    /// among [`On::Each`], and of skill 3250 of others an option hides those on a cell.
    pub fn results(&self) -> Vec<(On, u32)> {
        let kind = self.kind;
        self.some([
            (
                matches!(kind, 0 | 2 | 4 | 7 | 9 | 10 | 13 | 15 | 16),
                Some(On::User),
                2,
            ),
            (matches!(kind, 10 | 11 | 13), Some(On::Place), 4),
            (kind == 11, Some(On::Cell), 5),
            (kind == 12, Some(On::Cell), 6),
            (kind == 12, Some(On::Cell), 3),
            (kind == 16, Some(On::Flight), 3),
            (kind == 16, Some(On::Target), 8),
            (kind == 10, Some(On::Target), 4),
            (
                matches!(kind, 1 | 2 | 7 | 8 | 12 | 15 | 16),
                Some(On::Each),
                4,
            ),
            (kind == 7, Some(On::FlightEach), 3),
            (kind == 14, Some(On::Each), 6),
        ])
    }

    /// Whether [`On::Place`] is half a cell away, at +50 and -50, as the area has no cell in its middle.
    pub fn shifted(&self) -> bool {
        self.target == ACTOR && self.area.0 == 2 && self.area.1.is_multiple_of(2)
    }

    fn some<const N: usize>(&self, all: [(bool, Option<On>, usize); N]) -> Vec<(On, u32)> {
        let all = all.into_iter().filter(|(meant, ..)| *meant);
        let all = all.filter_map(|(_, on, index)| Some((on?, self.effects[index])));
        all.filter(|(_, effect)| *effect != 0).collect()
    }
}

pub(crate) fn blob(bytes: &[u8], number: usize) -> Option<&[u8]> {
    let size = u16_at(bytes, NUMBERS * 4 + number * 2).filter(|&n| n > 0)?;
    let start = u32_at(bytes, number * 4)? as usize;
    bytes.get(start..)?.get(..size.into())
}

/// By number and level.
pub type Skills = HashMap<(u16, u8), Skill>;

fn text(r: &[u8], at: usize, length: usize) -> Option<String> {
    let units = r.get(at..at + length)?.chunks_exact(2);
    let units = units.map(|u| u16::from_le_bytes([u[0], u[1]]));
    let units: Vec<u16> = units.take_while(|&u| u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn skill(r: &[u8]) -> Option<Skill> {
    let signed = |at| Some(u16_at(r, at)? as i16);
    let id = u16_at(r, 0)?;
    let mut effects = [0; 9];
    for (i, effect) in effects.iter_mut().enumerate() {
        *effect = u32::try_from(u32_at(r, 686 + 4 * i)? as i32).unwrap_or(0);
    }
    Some(Skill {
        id,
        level: r[646],
        icon: signed(2)?.max(0) as u16,
        name: text(r, 4, 116)?,
        text: text(r, 132, 512)?,
        active: r[644] == 1,
        most: r[645],
        costs: [u16_at(r, 648)?, u16_at(r, 650)?, u16_at(r, 652)?],
        range: r[654] as i8,
        target: r[655],
        area: (r[656], r[657]),
        weapons: u32_at(r, 658)?,
        flags: u32_at(r, 666)?,
        wars: [u32_at(r, 670)?, u32_at(r, 674)?],
        kind: u16_at(r, 678)?,
        effects,
        motions: [signed(722)?, signed(724)?, signed(726)?],
    })
}

pub fn parse_skills(bytes: &[u8]) -> Skills {
    let blobs = (0..NUMBERS).filter_map(|n| blob(bytes, n));
    let records = blobs.filter_map(|b| skill(&array::<RECORD>(b, 0)?));
    let mut skills = Skills::new();
    for skill in records {
        // The first one counts.
        skills.entry((skill.id, skill.level)).or_insert(skill);
    }
    skills
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_skills() {
        let bytes = std::fs::read("../../data/effect/effect.ssp").unwrap();
        let skills = parse_skills(&bytes);
        assert_eq!(skills.len(), 10_177);
        let bolt = &skills[&(3001, 1)];
        assert_eq!(
            (bolt.name.as_str(), bolt.costs),
            ("Energy Bolt", [10, 0, 0])
        );
        assert_eq!((bolt.range, bolt.target, bolt.area.0), (6, ACTOR, 1));
        assert_eq!((bolt.flags, bolt.kind, bolt.active), (0x32, 7, true));
        let limited = skills.values().filter(|s| s.wars[0] == 7).count();
        assert_eq!((bolt.wars, limited), ([0, 0], 197));
        assert_eq!(bolt.effects[..5], [1001, 2008, 4038, 3047, 5059]);
        assert_eq!(skills[&(3054, 1)].motions[2], 206);
        assert!(!skills[&(100, 1)].active);
        assert!(parse_skills(&bytes[..NUMBERS]).is_empty());
        let of = |kind| skills.values().filter(|s| s.kind == kind).count();
        assert_eq!(
            [0, 1, 2, 3, 7, 16].map(of),
            [2794, 1703, 76, 1214, 1024, 13]
        );
        assert_eq!(skills.values().filter(|s| s.shifted()).count(), 49);
    }

    #[test]
    fn effects_of_a_skill() {
        let bytes = std::fs::read("../../data/effect/effect.ssp").unwrap();
        let mut skill = parse_skills(&bytes)[&(3001, 1)].clone();
        (skill.target, skill.kind) = (6, 16);
        skill.effects = [10, 11, 12, 13, 14, 15, 16, 17, 18];
        assert_eq!(skill.casting(), [(On::User, 10), (On::Flight, 11)]);
        let all = [
            (On::User, 12),
            (On::Flight, 13),
            (On::Target, 18),
            (On::Each, 14),
        ];
        assert_eq!(skill.results(), all);
        (skill.kind, skill.effects[6]) = (12, 0);
        assert_eq!(skill.results(), [(On::Cell, 13), (On::Each, 14)]);
        skill.kind = 11;
        assert_eq!(skill.results(), [(On::Place, 14), (On::Cell, 15)]);
        skill.kind = 3;
        assert!(skill.casting().is_empty() && skill.results().is_empty());
    }
}
