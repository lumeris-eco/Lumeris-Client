//! Packets about the map itself: what skills leave on the ground, and items that somebody used.
//!
//! From eco.exe: things on the ground `0x81d560`, `0x85e550` and `0x847a00`, used items `0x85ac50`, `0x85ae00` and `0x85afa0`.

use crate::DecodeError;
use crate::fight::{Hit, hits, lows};
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum World {
    /// 0x13A1: a skill leaves something on the ground.
    Unit {
        id: u32,
        skill: (u16, u8),
        cell: (u8, u8),
        speed: u16,
        /// Parts of 45 degrees.
        direction: u8,
    },
    /// 0x13AB, in units.
    UnitMoves { id: u32, to: (i16, i16) },
    /// 0x13A6
    UnitGone(u32),
    /// 0x09C6, 0x09C7 and 0x09C8: what an item did.
    Used {
        item: u32,
        user: u32,
        hits: Vec<Hit>,
        /// It shows on the user as well.
        own: bool,
        cell: Option<(u8, u8)>,
    },
}

impl World {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x13A1 => {
                let (id, skill) = (b.uint(4)?, b.uint(2)? as u16);
                let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
                let speed = b.uint(2)? as u16;
                Self::Unit {
                    id,
                    skill: (skill, b.uint(1)? as u8),
                    cell,
                    speed,
                    direction: b.uint(1)? as u8,
                }
            }
            0x13AB => Self::UnitMoves {
                id: b.uint(4)?,
                to: (b.uint(2)? as i16, b.uint(2)? as i16),
            },
            0x13A6 => Self::UnitGone(b.uint(4)?),
            0x09C6..=0x09C8 => {
                const MOST: usize = 16;
                let item = b.uint(4)?;
                let passed = b.array(1, MOST)?;
                let user = b.uint(4)?;
                let targets = b.array(4, MOST)?;
                let cell = match opcode {
                    0x09C6 => Some((b.uint(1)? as u8, b.uint(1)? as u8)),
                    _ => None,
                };
                let points = [
                    lows(&mut b, MOST)?,
                    lows(&mut b, MOST)?,
                    lows(&mut b, MOST)?,
                ];
                let hits = hits(&targets, points, &b.array(4, MOST)?);
                let counts = |i: usize| passed.get(i).is_none_or(|&skip| skip == 0);
                let hits = hits.into_iter().enumerate();
                Self::Used {
                    item,
                    user,
                    hits: hits
                        .filter_map(|(i, hit)| counts(i).then_some(hit))
                        .collect(),
                    own: opcode == 0x09C8,
                    cell: cell.filter(|&(x, y)| x != 0xFF && y != 0xFF),
                }
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(hex: &str) -> World {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        let packet: Vec<u8> = digits.chunks(2).map(pair).collect();
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(World::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        World::parse(opcode, &packet).unwrap().unwrap()
    }

    #[test]
    fn things_on_the_ground() {
        let unit = World::Unit {
            id: 120_001,
            skill: (2310, 5),
            cell: (50, 50),
            speed: 600,
            direction: 3,
        };
        assert_eq!(parse("13A1 0001D4C1 0906 32 32 0258 05 03"), unit);
        let moves = World::UnitMoves {
            id: 120_001,
            to: (-1250, 350),
        };
        assert_eq!(parse("13AB 0001D4C1 FB1E 015E"), moves);
        assert_eq!(parse("13A6 0001D4C1"), World::UnitGone(120_001));
    }

    #[test]
    fn items_that_were_used() {
        let points = "01 000000000000000A 01 0000000000000000 01 0000000000000000";
        let hit = Hit {
            target: 1,
            points: [10, 0, 0],
            flags: 0x11,
        };
        let used = |own, hits, cell| World::Used {
            item: 10_000_102,
            user: 1,
            hits,
            own,
            cell,
        };
        let packet = |head: &str, skip: &str, cell: &str| {
            format!("{head} 009896E6 {skip} 00000001 01 00000001 {cell} {points} 01 00000011")
        };
        let own = parse(&packet("09C8", "0100", ""));
        assert_eq!(own, used(true, vec![hit], None));
        assert_eq!(
            parse(&packet("09C7", "0101", "")),
            used(false, vec![], None)
        );
        let there = parse(&packet("09C6", "0100", "0503"));
        assert_eq!(there, used(false, vec![hit], Some((5, 3))));
        let nowhere = parse(&packet("09C6", "0100", "FFFF"));
        assert_eq!(nowhere, used(false, vec![hit], None));
    }
}
