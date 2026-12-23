//! Packets about skills: which ones the character has, learning them, casting them and what they did.
//!
//! From eco.exe: senders `0x81ad20` (cast), `0x822810` and `0x8229d0` (learn); readers `0x822a90` and `0x53d100` (lists),
//! `0x824c90` and `0x8228d0` (learnt), `0x868600`, `0x867f10` (casting), `0x8682e0`, `0x868170`, `0x868450` and
//! `0x866570` (results).

use crate::DecodeError;
use crate::fight::{Hit, hits, lows};
use crate::login::Body;

/// Instead of a target, for a skill on the ground.
pub const NOBODY: u32 = u32::MAX;
/// Instead of a cell.
pub const NOWHERE: (u8, u8) = (0xFF, 0xFF);

/// 0x1387. The server refuses the same random number twice in a row.
pub fn cast(skill: u16, level: u8, target: u32, (x, y): (u8, u8), random: u16) -> Vec<u8> {
    let (skill, target) = (skill.to_be_bytes(), target.to_be_bytes());
    let head = [&[0x13, 0x87], &skill[..], &target].concat();
    [&head[..], &[x, y, level], &random.to_be_bytes()].concat()
}

/// 0x0227
pub fn learn(skill: u16) -> Vec<u8> {
    [&[0x02, 0x27], &skill.to_be_bytes()[..]].concat()
}

/// 0x022B: one level more.
pub fn raise(skill: u16) -> Vec<u8> {
    [&[0x02, 0x2B], &skill.to_be_bytes()[..]].concat()
}

/// A skill of a job, known or not.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub id: u16,
    /// 0: not learnt.
    pub level: u8,
    /// Levels of the character and of the job that are needed to learn it.
    pub needs: [u8; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skill {
    /// 0x0226, 0x022D, 0x022E, 0x022F, 0x22D2: all skills of a category; 0 first job, 1 and 2 second ones, 3 reserve, 4 joint,
    /// 5 heart, 6 third job, 7 dual job.
    List {
        category: u8,
        skills: Vec<Known>,
        /// How many there are of it.
        count: u8,
    },
    /// 0x0228, or with `more` 0x022C. The points are for the skills of the first job, both second ones and the third.
    Learnt {
        skill: u16,
        points: [Option<u32>; 4],
        more: bool,
        result: i8,
    },
    /// 0x1389: casting starts if `result` is 0.
    Casts {
        skill: u16,
        level: u8,
        result: i8,
        actor: u32,
        /// Milliseconds.
        time: u32,
        target: u32,
        cell: (u8, u8),
    },
    /// 0x138A
    Stops(u32),
    /// 0x1392 on somebody; 0x138D and 0x1397 on the ground, without `target`.
    Works {
        skill: u16,
        level: u8,
        caster: u32,
        target: Option<u32>,
        cell: (u8, u8),
        hits: Vec<Hit>,
    },
    /// 0x13B0: something that stands on the ground hits.
    UnitHits { unit: u32, hits: Vec<Hit> },
}

const MOST: usize = 32;

fn cell(b: &mut Body) -> Result<(u8, u8), DecodeError> {
    Ok((b.uint(1)? as u8, b.uint(1)? as u8))
}

fn three(b: &mut Body) -> Result<[Vec<i32>; 3], DecodeError> {
    Ok([lows(b, MOST)?, lows(b, MOST)?, lows(b, MOST)?])
}

/// Skills from lists that belong together.
fn known(lists: [&[u32]; 4]) -> Vec<Known> {
    let one = |i: usize| {
        let get = |list: usize| lists[list].get(i).map_or(0, |&n| n as u8);
        Known {
            id: lists[0][i] as u16,
            level: get(1),
            needs: [get(2), get(3)],
        }
    };
    (0..lists[0].len()).map(one).collect()
}

impl Skill {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0226 => {
                let (ids, levels) = (b.array(2, 100)?, b.array(1, 100)?);
                let needs = [b.array(1, 100)?, b.array(1, 100)?];
                let category = match b.uint(1)? {
                    3 => 6,
                    n => n as u8,
                };
                Self::List {
                    category,
                    skills: known([&ids, &levels, &needs[0], &needs[1]]),
                    count: b.uint(1)? as u8,
                }
            }
            0x022D | 0x022F => {
                let heart = opcode == 0x022D;
                let ids = b.array(2, if heart { 5 } else { 15 })?;
                let levels = vec![1; ids.len()];
                Self::List {
                    category: if heart { 5 } else { 4 },
                    skills: known([&ids, &levels, &[], &[]]),
                    count: 0,
                }
            }
            // Lumeris has zeros behind it.
            0x22D2 => Self::List {
                category: 7,
                skills: known([&b.array(2, 100)?, &b.array(1, 100)?, &[], &[]]),
                count: 0,
            },
            0x022E => Self::List {
                category: 3,
                skills: known([&b.array(2, 10)?, &b.array(1, 10)?, &[], &[]]),
                count: 0,
            },
            0x0228 | 0x022C => {
                let more = opcode == 0x022C;
                let skill = b.uint(2)? as u16;
                // The client wants four numbers. Lumeris sends two, with which the client passes the packet over.
                let sent = if packet.len() < 13 { 2 } else { 4 };
                let mut points = [None; 4];
                for points in &mut points[..sent] {
                    *points = Some(b.uint(2)?);
                }
                if more {
                    b.uint(1)?;
                }
                Self::Learnt {
                    skill,
                    points,
                    more,
                    result: b.uint(1)? as i8,
                }
            }
            0x1389 => {
                let (skill, result) = (b.uint(2)? as u16, b.uint(1)? as i8);
                let (actor, time) = (b.uint(4)?, b.uint(4)?);
                let (target, cell) = (b.uint(4)?, cell(&mut b)?);
                let level = b.uint(1)? as u8;
                b.uint(1)?;
                Self::Casts {
                    skill,
                    level,
                    result,
                    actor,
                    time,
                    target,
                    cell,
                }
            }
            0x138A => {
                let actor = b.uint(4)?;
                b.uint(1)?;
                Self::Stops(actor)
            }
            0x1392 | 0x138D | 0x1397 => {
                let skill = b.uint(2)? as u16;
                let skipped = b.array(1, MOST)?;
                let caster = b.uint(4)?;
                let target = match opcode {
                    0x1392 => Some(b.uint(4)?),
                    _ => None,
                };
                let targets = b.array(4, MOST)?;
                // With a target the client reads the cell and forgets it (`0x868390`).
                let cell = Some(cell(&mut b)?).filter(|_| target.is_none());
                let points = three(&mut b)?;
                let hits = hits(&targets, points, &b.array(4, MOST)?);
                let mut skipped = skipped.into_iter().chain(std::iter::repeat(0));
                Self::Works {
                    skill,
                    level: b.uint(1)? as u8,
                    caster,
                    target,
                    cell: cell.unwrap_or(NOWHERE),
                    hits: hits
                        .into_iter()
                        .filter(|_| skipped.next() == Some(0))
                        .collect(),
                }
            }
            0x13B0 => {
                let unit = b.uint(4)?;
                let targets = b.array(4, MOST)?;
                let points = three(&mut b)?;
                Self::UnitHits {
                    unit,
                    hits: hits(&targets, points, &b.array(4, MOST)?),
                }
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(hex: &str) -> Skill {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        let packet: Vec<u8> = digits.chunks(2).map(pair).collect();
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(Skill::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        Skill::parse(opcode, &packet).unwrap().unwrap()
    }

    #[test]
    fn lists() {
        let skill = |id, level, needs| Known { id, level, needs };
        let list = Skill::List {
            category: 0,
            skills: vec![skill(3001, 1, [0, 0]), skill(3006, 0, [0, 5])],
            count: 0,
        };
        let packet = "0226 02 0BB9 0BBE 02 01 00 02 00 00 02 00 05 00 00";
        assert_eq!(parse(packet), list);
        let reserve = Skill::List {
            category: 3,
            skills: vec![skill(7, 2, [0, 0])],
            count: 0,
        };
        assert_eq!(parse("022E 01 0007 01 02"), reserve);
    }

    #[test]
    fn learning() {
        let learnt = |points, more, result| Skill::Learnt {
            skill: 3001,
            points,
            more,
            result,
        };
        let four = [Some(1), Some(2), Some(3), Some(4)];
        let whole = [0x02, 0x28, 0x0B, 0xB9, 0, 1, 0, 2, 0, 3, 0, 4, 0xFF];
        let parsed = Skill::parse(0x0228, &whole);
        assert_eq!(parsed, Ok(Some(learnt(four, false, -1))));
        let two = [Some(1), Some(2), None, None];
        let short = [0x02, 0x2C, 0x0B, 0xB9, 0, 1, 0, 2, 5, 0];
        let parsed = Skill::parse(0x022C, &short);
        assert_eq!(parsed, Ok(Some(learnt(two, true, 0))));
        assert_eq!(learn(3001), [0x02, 0x27, 0x0B, 0xB9]);
    }

    #[test]
    fn casting() {
        let casts = Skill::Casts {
            skill: 3001,
            level: 1,
            result: 0,
            actor: 1,
            time: 1000,
            target: 10000,
            cell: NOWHERE,
        };
        let packet = "1389 0BB9 00 00000001 000003E8 00002710 FF FF 01 00";
        assert_eq!(parse(packet), casts);
        let works = Skill::Works {
            skill: 3001,
            level: 1,
            caster: 1,
            target: Some(10000),
            cell: NOWHERE,
            hits: vec![Hit {
                target: 10000,
                points: [100, 0, 0],
                flags: 1,
            }],
        };
        let packet = "1392 0BB9 01 00 00000001 00002710 01 00002710 0A 14 01 0000000000000064
            01 0000000000000000 01 0000000000000000 01 00000001 01";
        assert_eq!(parse(packet), works);
        let sent = cast(3012, 1, NOBODY, (127, 128), 0x1A2B);
        let ground = [
            0x13, 0x87, 0x0B, 0xC4, 255, 255, 255, 255, 127, 128, 1, 0x1A, 0x2B,
        ];
        assert_eq!(sent, ground);
    }
}
