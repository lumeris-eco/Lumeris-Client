//! Packets about the map itself: weather and sky, what skills leave on the ground, items that somebody used, windows that
//! a script opens, and the boards in some of them.
//!
//! From eco.exe: weather `0x86f200`, sky `0x856550`, things on the ground `0x81d560`, `0x85e550` and `0x847a00`, used items
//! `0x85ac50`, `0x85ae00` and `0x85afa0`, windows `0x858380`, stamps `0x692f40`, garden `0x84fa40` and `0x84fb20`, ranks
//! `0x870280` and `0x876160`, what is hidden `0x8f1c30`.

use crate::DecodeError;
use crate::fight::{Hit, hits, lows};
use crate::login::Body;

/// 0x0172, for the login server: the rank board. The answer opens it.
pub const ASK_RANKS: [u8; 2] = [0x01, 0x72];

/// 0x1BF8: a part of the airship; None takes off what is there.
pub fn equip_garden(item: Option<u32>, place: u8) -> Vec<u8> {
    let item = item.unwrap_or(u32::MAX).to_be_bytes();
    [&[0x1B, 0xF8], &item[..], &u32::from(place).to_be_bytes()].concat()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rank {
    pub rank: i32,
    pub name: String,
    pub race: u8,
    pub level: u8,
    pub job_level: u8,
    pub job: u8,
    pub points: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum World {
    /// The end of 0x0011: seconds of the server at login.
    Clock(u32),
    /// 0x13BC and 0x13BD, 0 is that of the map.
    Weather(u8),
    Sky(u8),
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
    UnitMoves {
        id: u32,
        to: (i16, i16),
    },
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
    /// 0x0606 of all types but 0; -1 leaves a window where it is.
    Window {
        on: bool,
        kind: u32,
        at: [i32; 2],
        waits: bool,
    },
    /// 0x1BBC: the stamps of a page, in rows.
    Stamps {
        page: u32,
        rows: Vec<u16>,
    },
    /// 0x1BC1: a new one.
    Stamped {
        page: u32,
        row: u8,
        column: u8,
    },
    /// 0x1BF9: item 0 is none.
    GardenPart {
        item: u32,
        place: u32,
        color: u8,
    },
    /// 0x0615: kinds of actors that cannot be seen, see [`Self::mask`].
    Mask {
        what: u32,
        bits: u32,
        waits: bool,
    },
    /// 0x0173, from the login server.
    Ranks(Vec<Rank>),
    /// 0x0236: how good somebody is, 0 for not among the best.
    Ranked {
        actor: u32,
        rank: i32,
    },
}

impl World {
    /// What is hidden after [`Self::Mask`], where `now` was before.
    pub fn mask(now: u32, what: u32, bits: u32) -> u32 {
        match what {
            0 => 0,
            1 => now & !bits,
            2 => now | bits,
            _ => now,
        }
    }

    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0011 => {
                b.uint(4)?;
                let n = b.count(64)?;
                b.bytes(n)?;
                Self::Clock(b.uint(4)?)
            }
            0x13BC => Self::Weather(b.uint(1)? as u8),
            0x13BD => Self::Sky(b.uint(1)? as u8),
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
            0x0606 => {
                let (on, kind) = (b.uint(4)? != 0, b.uint(4)?);
                let at = [b.uint(4)? as i32, b.uint(4)? as i32];
                let waits = b.uint(1)? != 0;
                // That one is for what is said.
                if kind == 0 {
                    return Ok(None);
                }
                Self::Window {
                    on,
                    kind,
                    at,
                    waits,
                }
            }
            0x1BBC => Self::Stamps {
                page: b.uint(4)?,
                rows: b.array(2, 11)?.iter().map(|&row| row as u16).collect(),
            },
            0x1BC1 => Self::Stamped {
                page: b.uint(4)?,
                row: b.uint(1)? as u8,
                column: b.uint(1)? as u8,
            },
            0x1BF9 => Self::GardenPart {
                item: b.uint(4)?,
                place: b.uint(4)?,
                color: b.uint(1)? as u8,
            },
            0x0236 => Self::Ranked {
                actor: b.uint(4)?,
                rank: b.uint(4)? as i32,
            },
            0x0615 => Self::Mask {
                what: b.uint(4)?,
                bits: b.uint(4)?,
                waits: b.uint(1)? != 0,
            },
            _ => return Ok(None),
        }))
    }

    /// The same from the login server.
    pub fn parse_login(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        const MOST: usize = 10;
        if opcode != 0x0173 {
            return Ok(None);
        }
        let mut b = Body::new(packet)?;
        let ranks = b.array(4, MOST)?;
        let names = (0..b.count(MOST)?).map(|_| b.text(48));
        let names = names.collect::<Result<Vec<_>, _>>()?;
        let mut small = || b.array(1, MOST);
        let (races, levels, job_levels, jobs) = (small()?, small()?, small()?, small()?);
        let points = b.array(4, MOST)?;
        let get = |list: &[u32], i: usize| list.get(i).copied().unwrap_or(0);
        let ranks = names.into_iter().enumerate().map(|(i, name)| Rank {
            rank: get(&ranks, i) as i32,
            name,
            race: get(&races, i) as u8,
            level: get(&levels, i) as u8,
            job_level: get(&job_levels, i) as u8,
            job: get(&jobs, i) as u8,
            points: get(&points, i) as i32,
        });
        Ok(Some(Self::Ranks(ranks.collect())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        digits.chunks(2).map(pair).collect()
    }

    fn parse(hex: &str) -> Option<World> {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(World::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        World::parse(opcode, &packet).unwrap()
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
        assert_eq!(parse("13A1 0001D4C1 0906 3232 0258 05 03"), Some(unit));
        let moves = World::UnitMoves {
            id: 120_001,
            to: (-1250, 350),
        };
        assert_eq!(parse("13AB 0001D4C1 FB1E 015E"), Some(moves));
        assert_eq!(parse("13A6 0001D4C1"), Some(World::UnitGone(120_001)));
        assert_eq!(parse("13BC 02"), Some(World::Weather(2)));
        assert_eq!(
            parse("0011 00000000 01 06 12345678"),
            Some(World::Clock(0x1234_5678))
        );
    }

    #[test]
    fn used_items() {
        let longs = "01 0000006400000064 01 0000000000000000 01 0000000000000000 01 00000011";
        let hit = Hit {
            target: 11001,
            points: [100, 0, 0],
            flags: 0x11,
        };
        let used = |hits, own, cell| World::Used {
            item: 10_000_001,
            user: 11001,
            hits,
            own,
            cell,
        };
        let packet = format!("09C8 00989681 01 00 00002AF9 01 00002AF9 {longs}");
        assert_eq!(parse(&packet), Some(used(vec![hit], true, None)));
        // One that is to be passed over.
        let packet = format!("09C7 00989681 01 01 00002AF9 01 00002AF9 {longs}");
        assert_eq!(parse(&packet), Some(used(vec![], false, None)));
        let packet = "09C6 00989681 00 00002AF9 00 0509 00 00 00 00";
        assert_eq!(parse(packet), Some(used(vec![], false, Some((5, 9)))));
        let nowhere = packet.replace("0509", "FFFF");
        assert_eq!(parse(&nowhere), Some(used(vec![], false, None)));
        // As this server writes it with a target, which is not what the client reads.
        let short =
            "09C6 00989681 01 00 00002AF9 01 00002AF9 0509 01 0064 01 0000 01 0000 01 00000011";
        assert!(World::parse(0x09C6, &bytes(short)).is_err());
    }

    #[test]
    fn windows_and_boards() {
        let window = World::Window {
            on: true,
            kind: 0x15,
            at: [-1; 2],
            waits: false,
        };
        let packet = "0606 00000001 00000015 FFFFFFFF FFFFFFFF 00";
        assert_eq!(parse(packet), Some(window));
        assert_eq!(parse("0606 00000001 00000000 FFFFFFFF FFFFFFFF 00"), None);
        let ranks = bytes(
            "0173 01 00000001 01 04 41426162 01 03 01 63 01 32 01 05 01 00000BB8 01 0000000A",
        );
        let Ok(Some(World::Ranks(ranks))) = World::parse_login(0x0173, &ranks) else {
            panic!("ranks");
        };
        let one = Rank {
            rank: 1,
            name: "ABab".into(),
            race: 3,
            level: 99,
            job_level: 50,
            job: 5,
            points: 3000,
        };
        assert_eq!(ranks, [one]);
        assert_eq!(equip_garden(None, 3), bytes("1BF8 FFFFFFFF 00000003"));
        assert_eq!(World::mask(3, 1, 1), 2);
        assert_eq!((World::mask(3, 2, 8), World::mask(3, 0, 8)), (11, 0));
    }
}
