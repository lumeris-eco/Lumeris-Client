//! Making items: synthesis, recipes, items for other items, more slots for cards, and better cards.
//!
//! From eco.exe: synthesis `0x8598e0`, `0x8597d0` and `0x859720`, recipes `0x85a580`, `0x85a5d0` and `0x85a570`, exchange `0x859fc0`,
//! `0x859fe0`, `0x8198e0` and `0x8198c0`, slots `0x868a70`, `0x868ab0` and `0x868a90`, cards `0x81f2f0`, `0x81f330`, `0x81f310`
//! and `0x81f240`.

use crate::DecodeError;
use crate::login::Body;

/// What can go into the slots or the card: numbers of items, what it costs, and the rate of the experience.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub items: Vec<u32>,
    pub price: u32,
    /// Whether a backpack gives experience for it.
    pub bonus: bool,
    pub rate: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Craft {
    /// 0x13B5: whether it costs gold, and whether a backpack gives experience for it.
    Synthesis {
        skill: u16,
        level: u8,
        paid: bool,
        bonus: bool,
    },
    /// 0x13EC: a bit for each recipe that was made once.
    Made(Vec<u64>),
    /// 0x13ED: these too now.
    MadeNow(Vec<u32>),
    /// 0x13EE
    Catalogue,
    /// 0x060E
    Exchange(u32),
    /// 0x0610
    Exchanged,
    /// 0x13E2, 0x140A
    Slots(Offer),
    Cards(Offer),
    /// 0x13E4, 0x140C: 1 is well, and the rate as it is now.
    SlotAdded(i8, u16),
    CardMade(i8, u16),
}

fn offer(b: &mut Body) -> Result<Offer, DecodeError> {
    Ok(Offer {
        items: b.array(4, 255)?,
        price: b.uint(4)?,
        bonus: b.uint(1)? != 0,
        rate: b.uint(2)? as u16,
    })
}

impl Craft {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x13B5 => Self::Synthesis {
                skill: b.uint(2)? as u16,
                level: b.uint(1)? as u8,
                paid: b.uint(1)? != 0,
                bonus: b.uint(1)? != 0,
            },
            0x13EC => {
                let count = b.count(255)?;
                Self::Made((0..count).map(|_| b.long()).collect::<Result<_, _>>()?)
            }
            0x13ED => Self::MadeNow(b.array(4, 255)?),
            0x13EE => Self::Catalogue,
            0x060E => Self::Exchange(b.uint(4)?),
            0x0610 => Self::Exchanged,
            0x13E2 => Self::Slots(offer(&mut b)?),
            0x140A => Self::Cards(offer(&mut b)?),
            0x13E4 => Self::SlotAdded(b.uint(1)? as i8, b.uint(2)? as u16),
            0x140C => Self::CardMade(b.uint(1)? as i8, b.uint(2)? as u16),
            _ => return Ok(None),
        }))
    }
}

/// 0x13B6: recipes, which look of the material, and how often each.
pub fn synthesize(rows: &[(u32, u32, u16)]) -> Vec<u8> {
    let rows = &rows[..rows.len().min(100)];
    let n = [rows.len() as u8];
    let mut p = vec![0x13, 0xB6];
    p.extend(n);
    p.extend(rows.iter().flat_map(|r| r.0.to_be_bytes()));
    p.extend(n);
    p.extend(rows.iter().flat_map(|r| r.1.to_be_bytes()));
    p.extend(n);
    p.extend(rows.iter().flat_map(|r| r.2.to_be_bytes()));
    p
}

/// 0x13B9, 0x0611, 0x13E5, 0x140D
pub const SYNTHESIS_CLOSED: [u8; 2] = [0x13, 0xB9];
pub const EXCHANGE_CLOSED: [u8; 2] = [0x06, 0x11];
pub const SLOTS_CLOSED: [u8; 2] = [0x13, 0xE5];
pub const CARDS_CLOSED: [u8; 2] = [0x14, 0x0D];

fn words(opcode: u16, words: &[u32]) -> Vec<u8> {
    let mut p = opcode.to_be_bytes().to_vec();
    p.extend(words.iter().flat_map(|w| w.to_be_bytes()));
    p
}

/// 0x060F: the number of the item, and the kind that it becomes.
pub fn exchange(choice: u32, item: u32, to: u32) -> Vec<u8> {
    words(0x060F, &[choice, item, to])
}

/// The own base and job level, then the rate of the worn backpack and the one of the [`Offer`].
pub type Levels = (u8, u8, u16, u16);

fn levels(mut p: Vec<u8>, (base, job, own, rate): Levels) -> Vec<u8> {
    p.extend([base, job]);
    p.extend([own, rate].iter().flat_map(|r| r.to_be_bytes()));
    p
}

/// 0x13E3: the number of the item, and the kinds of the material and of what raises the chance or saves the item, or 0.
pub fn add_slot(item: u32, material: u32, raise: u32, save: u32, own: Levels) -> Vec<u8> {
    levels(words(0x13E3, &[item, material, raise, save]), own)
}

/// 0x140B: kinds of items, or 0.
pub fn make_card(card: u32, raise: u32, save: u32, own: Levels) -> Vec<u8> {
    levels(words(0x140B, &[card, raise, save]), own)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(packet: &[u8]) -> Result<Option<Craft>, DecodeError> {
        Craft::parse(u16::from_be_bytes([packet[0], packet[1]]), packet)
    }

    #[test]
    fn news_about_making_things() {
        let open = [0x13, 0xB5, 0x07, 0xD9, 3, 1, 0];
        let synthesis = Craft::Synthesis {
            skill: 2009,
            level: 3,
            paid: true,
            bonus: false,
        };
        assert_eq!(read(&open), Ok(Some(synthesis)));
        assert!(read(&open[..6]).is_err());
        let made = [&[0x13, 0xEC, 2], &[0, 0, 0, 0, 0, 0, 0, 5][..], &[0; 8]].concat();
        assert_eq!(read(&made), Ok(Some(Craft::Made(vec![5, 0]))));
        assert!(read(&made[..12]).is_err());
        assert_eq!(read(&[0x13, 0xEE]), Ok(Some(Craft::Catalogue)));
        // This server fills it up with zeros.
        let done = [0x06, 0x10, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(read(&done), Ok(Some(Craft::Exchanged)));
        let offer = Offer {
            items: vec![7, 8],
            price: 5,
            bonus: true,
            rate: 100,
        };
        let body = [2, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 5, 1, 0, 100];
        let slots = [&[0x13, 0xE2], &body[..]].concat();
        assert_eq!(read(&slots), Ok(Some(Craft::Slots(offer))));
        let failed = read(&[0x14, 0x0C, 0xFD, 0, 100]);
        assert_eq!(failed, Ok(Some(Craft::CardMade(-3, 100))));
        assert_eq!(read(&[0x13, 0xB8, 1]), Ok(None));
    }

    #[test]
    fn requests_have_the_length_of_the_client() {
        let two = synthesize(&[(9, 0, 1), (0x102, 3, 500)]);
        let ids = [0x13, 0xB6, 2, 0, 0, 0, 9, 0, 0, 1, 2];
        let rest = [2, 0, 0, 0, 0, 0, 0, 0, 3, 2, 0, 1, 1, 0xF4];
        assert_eq!(two, [&ids[..], &rest].concat());
        assert_eq!(exchange(1, 2, 3).len(), 14);
        let own = (110, 50, 100, 120);
        let slot = add_slot(1, 2, 3, 4, own);
        assert_eq!(slot.len(), 24);
        assert_eq!(slot[18..], [110, 50, 0, 100, 0, 120]);
        assert_eq!(make_card(1, 2, 3, own).len(), 20);
    }
}
