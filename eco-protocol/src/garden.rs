//! The flying garden: going on board, its parts, furniture, its storage, and flights.
//!
//! From eco.exe: going on board `0x851850`, another map `0x85d360`, furniture `0x84fea0`, `0x850010`, `0x850130` and `0x850240`, sitting
//! `0x850600` and `0x8505c0`, parts to craft `0x850710`, places with events `0x853a10`, the storage `0x851a30`, things that start
//! an event `0x81d6c0`.

use crate::DecodeError;
use crate::item::{Item, parse_item};
use crate::login::Body;
use crate::map::Spot;

/// Something that somebody has put down.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub actor: u32,
    pub item: u32,
    pub pict: u32,
    pub color: u8,
    pub at: [i16; 3],
    /// Degrees around X, Y and Z.
    pub turn: [i16; 3],
    pub motion: u16,
    pub name: String,
}

/// A thing on a cell that starts an event: a tent, or the rope of an airship.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub actor: u32,
    pub model: String,
    pub spot: Spot,
    pub event: u32,
    pub title: String,
    /// The number of the character who put it there.
    pub person: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Garden {
    /// 0x0BB8
    Object(Object),
    /// 0x1BE4: on a garden map; item and colour of each part, and whether it is the own garden.
    Enter {
        map: u32,
        spot: Spot,
        parts: [(u32, u8); 8],
        own: bool,
    },
    /// 0x11FD with 1 or 2 at its end: to another map, but first the airship takes off or lands.
    Flight {
        map: u32,
        spot: Spot,
    },
    /// 0x1BEF, and 0x1C03 for one that was put down just now.
    Pieces(Vec<Piece>),
    /// 0x1C0D, and 0x0BB9 for an object
    Gone(u32),
    /// 0x1C08: a motion and the one after it, and an effect.
    Does {
        actor: u32,
        motion: u16,
        then: u16,
        effect: i32,
    },
    /// 0x1C12
    Moved {
        actor: u32,
        at: [i16; 3],
        turn: [i16; 3],
    },
    /// 0x205E: a piece of furniture was not taken away.
    Stays(i32),
    /// 0x1C20: the storage opens; so many kinds fit.
    Store(u32),
    Stored(Box<Item>),
    AllStored,
    /// 0x1C2B, 0x1C30: 0 is well.
    Carried(i32),
    /// 0x1C36, 0x2065: whether the player sits down there, or gets up with a seat below 0.
    Sit {
        result: i32,
        piece: u32,
        seat: i32,
    },
    /// 0x1C37, 0x2066: the same of somebody, by the number of the character.
    Sits {
        person: u32,
        piece: u32,
        seat: i32,
    },
    /// 0x1C34: a bit for each part of an airship that is there.
    Craft(u32),
    /// 0x0C80: from one cell to another, 0 for no event any more.
    Area {
        event: u32,
        from: (u32, u32),
        to: (u32, u32),
        effect: u32,
    },
}

fn three(b: &mut Body) -> Result<[i16; 3], DecodeError> {
    Ok([b.uint(2)? as i16, b.uint(2)? as i16, b.uint(2)? as i16])
}

fn pieces(b: &mut Body) -> Result<Vec<Piece>, DecodeError> {
    b.uint(4)?;
    let numbers = [b.array(4, 200)?, b.array(4, 200)?, b.array(4, 200)?];
    let colors = b.array(1, 200)?;
    let mut places = Vec::new();
    for _ in 0..7 {
        places.push(b.array(2, 200)?);
    }
    let names = (0..b.count(200)?).map(|_| b.text(72));
    let names = names.collect::<Result<Vec<_>, _>>()?;
    let get = |list: &[u32], i: usize| list.get(i).copied().unwrap_or(0);
    let piece = |i: usize| Piece {
        actor: numbers[0][i],
        item: get(&numbers[1], i),
        pict: get(&numbers[2], i),
        color: get(&colors, i) as u8,
        at: [0, 1, 2].map(|axis| get(&places[axis], i) as i16),
        turn: [3, 4, 5].map(|axis| get(&places[axis], i) as i16),
        motion: get(&places[6], i) as u16,
        name: names.get(i).cloned().unwrap_or_default(),
    };
    Ok((0..numbers[0].len()).map(piece).collect())
}

impl Garden {
    /// Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0BB8 => Self::Object(Object {
                actor: b.uint(4)?,
                model: b.text(32)?,
                spot: Spot {
                    cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                    direction: b.uint(1)? as u8,
                },
                event: b.uint(4)?,
                title: b.text(256)?,
                person: b.uint(4)?,
            }),
            0x1BE4 => {
                let map = b.uint(4)?;
                let (cell, direction) = ((b.uint(1)? as u8, b.uint(1)? as u8), b.uint(1)? as u8);
                let (items, colors) = (b.array(4, 255)?, b.array(1, 255)?);
                let get = |list: &[u32], i: usize| list.get(i).copied().unwrap_or(0);
                Self::Enter {
                    map,
                    spot: Spot { cell, direction },
                    parts: std::array::from_fn(|i| (get(&items, i), get(&colors, i) as u8)),
                    own: b.uint(1)? != 0,
                }
            }
            0x1BEF => Self::Pieces(pieces(&mut b)?),
            0x1C03 => Self::Pieces(vec![Piece {
                actor: b.uint(4)?,
                item: b.uint(4)?,
                pict: b.uint(4)?,
                color: b.uint(1)? as u8,
                at: three(&mut b)?,
                turn: three(&mut b)?,
                motion: b.uint(2)? as u16,
                name: b.text(73)?,
            }]),
            0x0BB9 | 0x1C0D => Self::Gone(b.uint(4)?),
            0x1C08 => Self::Does {
                actor: b.uint(4)?,
                motion: b.uint(2)? as u16,
                then: b.uint(2)? as u16,
                effect: b.uint(4)? as i32,
            },
            0x1C12 => Self::Moved {
                actor: b.uint(4)?,
                at: three(&mut b)?,
                turn: three(&mut b)?,
            },
            0x205E => Self::Stays(b.uint(4)? as i32),
            0x1C20 => Self::Store(b.uint(4)?),
            0x1C26 => {
                let length = b.count(512)?;
                Self::Stored(Box::new(parse_item(b.bytes(length)?)?))
            }
            0x1C27 => Self::AllStored,
            0x1C2B | 0x1C30 => Self::Carried(b.uint(4)? as i32),
            0x1C36 | 0x2065 => Self::Sit {
                result: b.uint(4)? as i32,
                piece: b.uint(4)?,
                seat: b.uint(4)? as i32,
            },
            0x1C37 | 0x2066 => Self::Sits {
                person: b.uint(4)?,
                piece: b.uint(4)?,
                seat: b.uint(4)? as i32,
            },
            0x1C34 => Self::Craft(b.uint(4)?),
            // The short form takes the event away.
            0x0C80 => {
                let sets = packet.len() > 18;
                let event = if sets { b.uint(4)? } else { 0 };
                let (from, to) = ((b.uint(4)?, b.uint(4)?), (b.uint(4)?, b.uint(4)?));
                let effect = if sets { b.uint(4)? } else { 0 };
                Self::Area {
                    event,
                    from,
                    to,
                    effect,
                }
            }
            _ => return Ok(None),
        }))
    }
}

/// 0x1C21
pub const STORE_CLOSED: [u8; 2] = [0x1C, 0x21];

fn numbers(opcode: u16, numbers: &[u32]) -> Vec<u8> {
    let numbers = numbers.iter().flat_map(|n| n.to_be_bytes());
    opcode.to_be_bytes().into_iter().chain(numbers).collect()
}

/// 0x1C02, an item of the bag, or with `moves` 0x1C11, a piece that stands there.
pub fn put_down(id: u32, at: [i16; 3], turn: [i16; 3], moves: bool) -> Vec<u8> {
    let mut packet = numbers(if moves { 0x1C11 } else { 0x1C02 }, &[id]);
    packet.extend([at, turn].concat().into_iter().flat_map(i16::to_be_bytes));
    packet
}

/// 0x1C07
pub fn use_piece(actor: u32) -> Vec<u8> {
    numbers(0x1C07, &[actor])
}

/// 0x1C0C: back into the bag.
pub fn take_away(actor: u32) -> Vec<u8> {
    numbers(0x1C0C, &[actor])
}

/// 0x1C35: no `seat` gets up.
pub fn sit(actor: u32, seat: Option<u32>) -> Vec<u8> {
    numbers(0x1C35, &[actor, seat.unwrap_or(u32::MAX)])
}

/// 0x1C2A
pub fn take_out(id: u32, count: u32) -> Vec<u8> {
    numbers(0x1C2A, &[id, count, 0])
}

/// 0x1C2F
pub fn put_in(id: u32, count: u32) -> Vec<u8> {
    numbers(0x1C2F, &[id, count])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    /// A packet is read, and those shorter than `needed` are refused.
    fn news(hex: &str, needed: usize, wanted: Garden) {
        let p = bytes(hex);
        let opcode = u16::from_be_bytes([p[0], p[1]]);
        assert_eq!(Garden::parse(opcode, &p), Ok(Some(wanted)));
        for n in 2..needed {
            assert!(Garden::parse(opcode, &p[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn on_board() {
        let zero = "00000000".repeat(7);
        let mut parts = [(0, 0); 8];
        parts[1] = (30_059_232, 4);
        news(
            &format!(
                "1BE4 042C1D80 06 0B 04 09 00000000 01CAAAE0 {zero} 09 00 04 {} 01",
                "00".repeat(7)
            ),
            57,
            Garden::Enter {
                map: 70_000_000,
                spot: Spot {
                    cell: (6, 11),
                    direction: 4,
                },
                parts,
                own: true,
            },
        );
    }

    #[test]
    fn a_rope_hangs_down() {
        let object = Object {
            actor: 40_001,
            model: "fg_rope_01".into(),
            spot: Spot {
                cell: (144, 134),
                direction: 6,
            },
            event: 0xF000_0100,
            title: "A".into(),
            person: 1,
        };
        news(
            "0BB8 00009C41 0B 66675F726F70655F303100 90 86 06 F0000100 02 4100 00000001",
            31,
            Garden::Object(object),
        );
    }

    #[test]
    fn furniture() {
        let piece = Piece {
            actor: 7,
            item: 31_021_172,
            pict: 9,
            color: 0,
            at: [100, 0, -200],
            turn: [0, 90, 0],
            motion: 111,
            name: "B".into(),
        };
        // The zeros at the end only come from Lumeris.
        news(
            "1BEF 00000000 01 00000007 01 01D95874 01 00000009 01 00 01 0064 01 0000 01 FF38 01 0000 01 005A 01 0000 01 006F 01 02 4200 000000000000000000000000",
            48,
            Garden::Pieces(vec![piece]),
        );
        let area = Garden::Area {
            event: 10_000_315,
            from: (6, 7),
            to: (6, 7),
            effect: 0,
        };
        news(
            "0C80 009897BB 00000006 00000007 00000006 00000007 00000000 00",
            18,
            area,
        );
        assert_eq!(
            put_down(5, [1, 2, -3], [0, 90, 0], true),
            bytes("1C11 00000005 0001 0002 FFFD 0000 005A 0000")
        );
        assert_eq!(sit(5, None), bytes("1C35 00000005 FFFFFFFF"));
        assert_eq!(take_out(5, 2), bytes("1C2A 00000005 00000002 00000000"));
        assert_eq!(put_in(5, 2).len(), 10);
    }
}
