//! Small things about characters: whose way to stand somebody has, and what helps the own character for a while.
//!
//! From eco.exe: waiting motions `0x867850` and `0x867910`, what is allowed `0x844146` and `0x81ff30`, boosts `0x86f2f0`.

use crate::DecodeError;
use crate::login::Body;

/// The bit of the flags in 0x01FF and 0x2712 behind [`Own::Special`].
pub const SPECIAL: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Own {
    /// 0x121E: this actor stands and moves by a row of `motion_wait.csv` from now on.
    Waits { actor: u32, row: u16 },
    /// 0x2712: whether the motions of the secure login may be used.
    Special(bool),
    /// 0x065E: an item that helps for so many seconds from now on, one for each slot. None: that is over.
    Boost {
        slot: u32,
        item: u32,
        seconds: Option<u32>,
    },
}

impl Own {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x121E => Self::Waits {
                actor: b.uint(4)?,
                row: b.uint(2)? as u16,
            },
            0x2712 => Self::Special(b.uint(4)? & SPECIAL != 0),
            // A text follows, which nobody uses.
            0x065E => {
                let (slot, item) = (b.uint(4)?, b.uint(4)?);
                let (gone, all) = (b.uint(4)?, b.uint(4)?);
                let seconds = ((gone, all) != (0, 0)).then_some(all.saturating_sub(gone));
                Self::Boost {
                    slot,
                    item,
                    seconds,
                }
            }
            _ => return Ok(None),
        }))
    }
}

/// 0x121D: asks for a row of `motion_wait.csv`. Everybody near is told, see [`Own::Waits`].
pub fn wait(row: u16) -> Vec<u8> {
    [[0x12, 0x1D], row.to_be_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_ones() {
        let parse = |p: &[u8]| Own::parse(u16::from_be_bytes([p[0], p[1]]), p);
        let waits = Own::Waits { actor: 16, row: 4 };
        assert_eq!(parse(&[0x12, 0x1E, 0, 0, 0, 16, 0, 4]), Ok(Some(waits)));
        assert!(parse(&[0x12, 0x1E, 0, 0, 0, 16, 0]).is_err());
        assert_eq!(
            parse(&[0x27, 0x12, 0, 0, 0, 13]),
            Ok(Some(Own::Special(false)))
        );
        assert_eq!(wait(4), [0x12, 0x1D, 0, 4]);
        let boost = |gone, all| {
            let p = [0x065E_0000u32 >> 16, 2, 7, gone, all].map(u32::to_be_bytes);
            parse(&[&p.concat()[2..], &[0, 1]].concat())
        };
        let left = |seconds| {
            Ok(Some(Own::Boost {
                slot: 2,
                item: 7,
                seconds,
            }))
        };
        assert_eq!((boost(5, 30), boost(9, 3)), (left(Some(25)), left(Some(0))));
        assert_eq!(boost(0, 0), left(None));
    }
}
