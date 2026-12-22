//! Items that lie on the ground of a map.
//!
//! From eco.exe: one appears `0x847db0` and `0x8ca430`, one goes `0x847b30` and `0x8ca6c0`. Asking for one and the answer
//! are in [`crate::item`].

use crate::DecodeError;
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lying {
    pub id: u32,
    /// Row of the item tables.
    pub kind: u32,
    pub cell: (u8, u8),
    pub count: u16,
    /// Who dropped it, and whether it waits until that one lies on the ground.
    pub source: u32,
    pub waits: bool,
    pub comment: String,
    pub flags: u32,
    /// It looks like something else.
    pub fused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ground {
    /// 0x07D5
    Appear(Box<Lying>),
    /// 0x07DF
    Vanish(u32),
}

impl Ground {
    /// Nothing for packets that are not about the ground.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x07D5 => Self::Appear(Box::new(Lying {
                id: b.uint(4)?,
                kind: b.uint(4)?,
                cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                count: b.uint(2)? as u16,
                source: b.uint(4)?,
                waits: b.uint(4)? != 0,
                comment: {
                    b.uint(1)?;
                    b.text(255)?
                },
                flags: b.uint(4)?,
                fused: b.uint(1)? != 0,
            })),
            0x07DF => Self::Vanish(b.uint(4)?),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_appears_and_goes() {
        let packet = [
            0x07, 0xD5, 0, 0, 0x27, 0x11, 0, 0x98, 0x96, 0x80, 0x2A, 0x1B, 0, 1, 0, 0, 0, 10, 0, 0,
            0, 0, 0, 1, 0, 0, 0, 2, 1, 0,
        ];
        let lying = Lying {
            id: 10_001,
            kind: 10_000_000,
            cell: (42, 27),
            count: 1,
            source: 10,
            waits: false,
            comment: String::new(),
            flags: 0x201,
            fused: false,
        };
        let parsed = Ground::parse(0x07D5, &packet);
        assert_eq!(parsed, Ok(Some(Ground::Appear(Box::new(lying)))));
        for n in 2..packet.len() {
            assert!(Ground::parse(0x07D5, &packet[..n]).is_err());
        }
        let gone = [7, 0xDF, 0, 0, 0x27, 0x11, 1, 0, 0, 3, 0xE9];
        assert_eq!(
            Ground::parse(0x07DF, &gone),
            Ok(Some(Ground::Vanish(10_001)))
        );
    }
}
