//! Changing the iris cards of an item.
//!
//! From eco.exe: opening `0x858da0` and `0x858cd0`, putting in `0x858c10` and `0x858b80`, taking out `0x858ad0` and `0x858a60`,
//! exchanging `0x8587dd`, taking out all `0x8589cd`, locking `0x858fd0` to `0x859080`, what the cards do `0x858580`.

use crate::DecodeError;
use crate::login::Body;

/// The number of the bag that the window shows: the one on the body.
const BODY: u8 = 2;

/// What cards do together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Power {
    /// Ability vectors: id, value and level.
    pub vectors: Vec<(u32, i32, i32)>,
    /// Ability and value.
    pub released: Vec<(u32, i32)>,
    /// Neutral, fire, water, wind, earth, light and dark.
    pub attack: Vec<u32>,
    pub defence: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Iris {
    /// 0x1DB1. This and the next ones: 0 is done.
    Opened(i32),
    /// 0x1DB7
    Put(i32),
    /// 0x1DBC
    Taken(i32),
    /// 0x1DC1
    Exchanged(i32),
    /// 0x1DBE
    Cleared(i32),
    /// 0x1DCA
    Locked(i32),
    /// 0x1DCC
    Unlocked(i32),
    /// 0x1DC5: of the item, of all that is worn, or the most.
    Power(u8, Power),
}

impl Iris {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let mut result = |bytes| Ok::<_, DecodeError>(b.uint(bytes)? as i32);
        Ok(Some(match opcode {
            0x1DB1 => Self::Opened(result(4)?),
            0x1DB7 => Self::Put(result(4)?),
            0x1DBC => Self::Taken(result(4)?),
            0x1DC1 => Self::Exchanged(result(4)?),
            0x1DBE => Self::Cleared((result(1)? as i8).into()),
            0x1DCA => Self::Locked(result(4)?),
            0x1DCC => Self::Unlocked(result(4)?),
            0x1DC5 => {
                let kind = b.uint(1)? as u8;
                let ids = b.array(4, 255)?;
                let values = b.array(2, 255)?.into_iter().map(|n| (n as i16).into());
                let levels = b.array(1, 255)?.into_iter().map(|n| n as i32);
                let released = b.array(4, 255)?;
                let amounts = b.array(4, 255)?.into_iter().map(|n| n as i32);
                // Combinations of cards, of which the server has none.
                b.array(2, 255)?;
                let both = ids.into_iter().zip(values).zip(levels);
                Self::Power(
                    kind,
                    Power {
                        vectors: both
                            .map(|((id, value), level)| (id, value, level))
                            .collect(),
                        released: released.into_iter().zip(amounts).collect(),
                        attack: b.array(2, 7)?,
                        defence: b.array(2, 7)?,
                    },
                )
            }
            _ => return Ok(None),
        }))
    }
}

/// 0x1DB0
pub fn open(item: u32) -> Vec<u8> {
    [&[0x1D, 0xB0], &item.to_be_bytes()[..]].concat()
}

/// 0x1DB2
pub fn closed() -> Vec<u8> {
    vec![0x1D, 0xB2]
}

/// 0x1DB6: a card of the bag.
pub fn put(card: u32) -> Vec<u8> {
    [&[0x1D, 0xB6], &card.to_be_bytes()[..]].concat()
}

/// 0x1DBB
pub fn take(place: u16) -> Vec<u8> {
    [&[0x1D, 0xBB], &place.to_be_bytes()[..], &[BODY]].concat()
}

/// 0x1DC0: a card of the bag for the one in this place.
pub fn exchange(card: u32, place: u16) -> Vec<u8> {
    let (card, place) = (card.to_be_bytes(), place.to_be_bytes());
    [&[0x1D, 0xC0], &card[..], &place, &[BODY]].concat()
}

/// 0x1DBD
pub fn clear() -> Vec<u8> {
    vec![0x1D, 0xBD, BODY]
}

/// 0x1DC9
pub fn lock() -> Vec<u8> {
    vec![0x1D, 0xC9]
}

/// 0x1DCB
pub fn unlock() -> Vec<u8> {
    vec![0x1D, 0xCB]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cards_do() {
        let lists = "02 01 00000005 01 001E 01 02 01 00000031 01 00000064 00";
        let elements =
            "07 0000 0001 0002 0003 0004 0005 0006 07 0009 0000 0000 0000 0000 0000 0000";
        // The server sends more than it has to say.
        let hex: String = format!("1DC5{lists}{elements}0000")
            .split_whitespace()
            .collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        let packet: Vec<u8> = (0..hex.len()).step_by(2).map(byte).collect();
        let power = Power {
            vectors: vec![(5, 30, 2)],
            released: vec![(0x31, 100)],
            attack: (0..7).collect(),
            defence: vec![9, 0, 0, 0, 0, 0, 0],
        };
        assert_eq!(
            Iris::parse(0x1DC5, &packet),
            Ok(Some(Iris::Power(2, power)))
        );
        assert!(Iris::parse(0x1DC5, &packet[..20]).is_err());
        let refused = [0x1D, 0xB7, 0xFF, 0xFF, 0xFF, 0xFD];
        assert_eq!(Iris::parse(0x1DB7, &refused), Ok(Some(Iris::Put(-3))));
        // Lumeris writes this one in two bytes and fills it up.
        let refused = [0x1D, 0xCC, 0, 1, 0, 0];
        assert_ne!(Iris::parse(0x1DCC, &refused), Ok(Some(Iris::Unlocked(0))));
        assert_eq!(take(3), [0x1D, 0xBB, 0, 3, 2]);
        assert_eq!(exchange(7, 3), [0x1D, 0xC0, 0, 0, 0, 7, 0, 3, 2]);
    }
}
