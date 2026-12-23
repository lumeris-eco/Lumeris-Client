//! Fights between players, the power of the factions and the defence of the cities.
//!
//! From eco.exe: the mode `0x86b3a0`, `0x85bfb0` and `0x851c60`, factions `0x81da30`, the war `0x85fb00` to `0x8602b0`.

use crate::DecodeError;
use crate::login::Body;

/// Who fights whom.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Camp {
    /// What the character may do, and in what it takes part: 1 arena, 2 war of the knights, 3 groups, 4 champions.
    pub modes: [u32; 2],
    /// Bits.
    pub side: u8,
    pub group: u8,
}

/// The power of the factions.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Power {
    /// East, west, south, north.
    pub power: Vec<u32>,
    pub points: u32,
    pub most: u32,
    pub faction: u8,
    /// Bits of what the army and the drills bring next, and what they bring now.
    pub next: [u32; 2],
    pub now: [u32; 2],
    /// The world of the week, and the one that gets the bonus.
    pub worlds: [i32; 2],
    /// In hundredths: now and next.
    pub bonus: [Vec<u16>; 2],
}

/// What an army has to do, with what is told about its three conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub number: i8,
    pub id: u32,
    /// 0 open, more is met, less is as before.
    pub met: [i8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// 1 defence, 2 recapture, 3 offence.
    pub kind: u8,
    pub won: u8,
    pub exp: i32,
    pub job_exp: i32,
    pub cp: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum War {
    /// 0x0FA7
    Mode(u32, [u32; 2]),
    /// 0x1B81
    Power(Power),
    /// 0x1BCA: how much of a map is held. Map 0: it is over.
    Held { map: u32, percent: i8 },
    /// 0x1BCD: seconds.
    Left(i32),
    /// 0x1BD0, each with a value for every condition.
    Orders(Vec<(Order, [i32; 3])>),
    /// 0x1BD1
    Order { map: u32, order: Order },
    /// 0x1BD2: order, value and condition.
    Counts(Vec<(u32, u16, u8)>),
    /// 0x1BC6
    Over(Outcome),
}

/// 0x1B80
pub const ASK_POWER: [u8; 2] = [0x1B, 0x80];

/// 0x1BD3: stands in an area of an order. `group`: 0 where it appears, 1 of a condition.
pub fn in_area(order: u32, group: u8, number: u8) -> Vec<u8> {
    let mut p = 0x1BD3_u16.to_be_bytes().to_vec();
    p.extend(order.to_be_bytes());
    p.extend([group, number]);
    p
}

fn two(b: &mut Body) -> Result<[u32; 2], DecodeError> {
    Ok([b.uint(4)?, b.uint(4)?])
}

impl War {
    /// Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0FA7 => Self::Mode(b.uint(4)?, two(&mut b)?),
            0x1B81 => {
                let power = b.array(4, 4)?;
                let (points, most) = (b.uint(4)?, b.uint(4)?);
                let faction = b.uint(1)? as u8;
                let (next, now, worlds) = (two(&mut b)?, two(&mut b)?, two(&mut b)?);
                let mut rates = || {
                    let rates = b.array(2, 2)?;
                    Ok(rates.into_iter().map(|r| r as u16).collect())
                };
                Self::Power(Power {
                    power,
                    points,
                    most,
                    faction,
                    next,
                    now,
                    worlds: worlds.map(|w| w as i32),
                    bonus: [rates()?, rates()?],
                })
            }
            0x1BCA => Self::Held {
                map: b.uint(4)?,
                percent: b.uint(1)? as i8,
            },
            0x1BCD => Self::Left(b.uint(4)? as i32),
            0x1BD0 => {
                let (numbers, ids) = (b.array(1, 255)?, b.array(4, 255)?);
                let met = [b.array(1, 255)?, b.array(1, 255)?, b.array(1, 255)?];
                // An empty list of Lumeris ends before the last counts.
                let mut values = || {
                    if ids.is_empty() {
                        return Ok(Vec::new());
                    }
                    b.array(4, 255)
                };
                let values = [values()?, values()?, values()?];
                let get = |list: &[u32], i: usize| list.get(i).copied().unwrap_or(0);
                let one = |(i, &id): (usize, &u32)| {
                    let order = Order {
                        number: get(&numbers, i) as i8,
                        id,
                        met: met.each_ref().map(|m| get(m, i) as i8),
                    };
                    (order, values.each_ref().map(|v| get(v, i) as i32))
                };
                Self::Orders(ids.iter().enumerate().map(one).collect())
            }
            0x1BD1 => {
                let order = Order {
                    number: b.uint(1)? as i8,
                    id: b.uint(4)?,
                    met: [b.uint(1)? as i8, b.uint(1)? as i8, b.uint(1)? as i8],
                };
                Self::Order {
                    map: b.uint(4)?,
                    order,
                }
            }
            0x1BD2 => {
                let one = |_| Ok((b.uint(4)?, b.uint(2)? as u16, b.uint(1)? as u8));
                Self::Counts((0..5).map(one).collect::<Result<_, DecodeError>>()?)
            }
            0x1BC6 => Self::Over(Outcome {
                kind: b.uint(1)? as u8,
                won: b.uint(1)? as u8,
                exp: b.uint(4)? as i32,
                job_exp: b.uint(4)? as i32,
                cp: b.uint(4)? as i32,
            }),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a packet of hex digits says, which nothing shorter does.
    fn war(hex: &str) -> War {
        let hex: String = hex.split_whitespace().collect();
        let digits = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        let packet: Vec<u8> = (0..hex.len()).step_by(2).map(digits).collect();
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(War::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        War::parse(opcode, &packet).unwrap().unwrap()
    }

    #[test]
    fn modes_and_factions() {
        let arena = War::Mode(5, [0x42, 1]);
        assert_eq!(war("0FA7 00000005 00000042 00000001"), arena);
        assert_eq!(War::parse(0x0FA8, &[0x0F, 0xA8]), Ok(None));
        let War::Power(p) = war(
            "1B81 04 00000001 00000002 00000003 00000004 00000005 00000006
             02 00000007 00000008 00000009 0000000A 00000000 FFFFFFFF 02 0064 0065 02 0066 0067",
        ) else {
            panic!()
        };
        assert_eq!((p.power, p.points, p.most), (vec![1, 2, 3, 4], 5, 6));
        assert_eq!((p.faction, p.next, p.now), (2, [7, 8], [9, 10]));
        assert_eq!(
            (p.worlds, p.bonus),
            ([0, -1], [vec![100, 101], vec![102, 103]])
        );
    }

    #[test]
    fn the_orders_of_a_war() {
        let order = |met| Order {
            number: 1,
            id: 10_000_015,
            met,
        };
        let list = "1BD0 01 01 01 0098968F 01 00 01 FF 01 00 01 00000258 01 FFFFFFFF 01 00000000";
        let values = [600, -1, 0];
        assert_eq!(war(list), War::Orders(vec![(order([0, -1, 0]), values)]));
        let empty = War::parse(0x1BD0, &[[0x1B, 0xD0].as_slice(), &[0; 14]].concat());
        assert_eq!(empty, Ok(Some(War::Orders(Vec::new()))));
        let told = War::Order {
            map: 12_021_001,
            order: order([1, 0, 0]),
        };
        assert_eq!(war("1BD1 01 0098968F 01 00 00 00B76D09"), told);
        let over = Outcome {
            kind: 1,
            won: 1,
            exp: 10,
            job_exp: 11,
            cp: 12,
        };
        assert_eq!(
            war("1BC6 01 01 0000000A 0000000B 0000000C"),
            War::Over(over)
        );
        assert_eq!(in_area(1, 0, 2), [0x1B, 0xD3, 0, 0, 0, 1, 0, 2]);
    }
}
