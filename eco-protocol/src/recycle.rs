//! Items that are given back for points that the whole world collects.
//!
//! From eco.exe: `0x866060` to `0x8663c0`.

use crate::DecodeError;
use crate::login::Body;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recycle {
    /// 0x226B: how full the gauge is, of 10000, and the own points.
    Gauge { gauge: u16, points: i32 },
    /// 0x2274: the same, and the counter opens. `rate`: percent of the points that the player gets.
    Counter { gauge: u16, points: i32, rate: i16 },
    /// 0x2277: 0 is taken.
    Done { result: i8, gauge: u16, points: i32 },
    /// 0x2278
    World(i64),
}

/// 0x226A
pub const ASK_GAUGE: [u8; 2] = [0x22, 0x6A];
/// 0x2275
pub const LEAVE: [u8; 2] = [0x22, 0x75];

/// 0x2276: slots, and how many of each. At most 100.
pub fn deliver(goods: &[(u32, u16)]) -> Vec<u8> {
    let count = goods.len() as u8;
    let mut p = vec![0x22, 0x76, count];
    p.extend(goods.iter().flat_map(|(slot, _)| slot.to_be_bytes()));
    p.push(count);
    p.extend(goods.iter().flat_map(|(_, n)| n.to_be_bytes()));
    p
}

impl Recycle {
    /// Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x226B => Self::Gauge {
                gauge: b.uint(2)? as u16,
                points: b.uint(4)? as i32,
            },
            0x2274 => {
                let (gauge, points) = (b.uint(2)? as u16, b.uint(4)? as i32);
                // The rate of the world shows nowhere.
                b.uint(2)?;
                let rate = b.uint(2)? as i16;
                Self::Counter {
                    gauge,
                    points,
                    rate,
                }
            }
            0x2277 => Self::Done {
                result: b.uint(1)? as i8,
                gauge: b.uint(2)? as u16,
                points: b.uint(4)? as i32,
            },
            0x2278 => Self::World(b.long()? as i64),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_told_of_the_recycling() {
        let parse = |p: &[u8]| Recycle::parse(u16::from_be_bytes([p[0], p[1]]), p);
        let counter = Recycle::Counter {
            gauge: 40,
            points: 7,
            rate: 100,
        };
        let packet = [0x22, 0x74, 0, 40, 0, 0, 0, 7, 0, 0, 0, 100];
        assert_eq!(parse(&packet), Ok(Some(counter)));
        assert!((2..12).all(|n| parse(&packet[..n]).is_err()));
        let done = Recycle::Done {
            result: -2,
            gauge: 1,
            points: 2,
        };
        assert_eq!(parse(&[0x22, 0x77, 0xFE, 0, 1, 0, 0, 0, 2]), Ok(Some(done)));
        assert_eq!(parse(&[0x22, 0x79]), Ok(None));
        assert_eq!(deliver(&[(5, 3)]), [0x22, 0x76, 1, 0, 0, 0, 5, 1, 0, 3]);
    }
}
