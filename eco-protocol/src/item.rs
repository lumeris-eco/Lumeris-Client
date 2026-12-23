//! What the character carries.
//!
//! From eco.exe: the record of an item `0x87a640`, items that come, change and go `0x859920`, `0x859550`, `0x85a0d0`, `0x85b140`, `0x85b210`,
//! `0x85b340`, `0x85b2d0` and `0x85b310`, moving `0x85a1a0` and `0x85a2a0`, putting on `0x859b10` and `0x859e60`, using `0x85b3f0` and `0x85b600`,
//! dropping `0x847bc0` and `0x847e50`, picking up `0x8654e0`, the order `0x859640`, weight `0x86dbc0`, gold `0x85e240`.

use crate::DecodeError;
use crate::login::Body;

/// Where an item is: the bag, and the first of the 14 worn places.
pub const BODY: u8 = 2;
pub const WORN: u8 = 6;

/// Bits of [`Item::flags`].
pub const IDENTIFIED: u32 = 1;
pub const BROKEN: u32 = 2;
pub const EXCHANGEABLE: u32 = 0x40;
/// It is something else for now, and cannot be touched.
pub const TRANSFORMED: u32 = 0x80;
/// A partner that has learnt something.
pub const TRAINED: u32 = 0x800;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Of this very item, whatever it is.
    pub id: u32,
    /// Row of the item tables.
    pub kind: u32,
    /// The item it looks like, or 0.
    pub look: u32,
    pub place: u8,
    pub flags: u32,
    pub durability: u16,
    pub most_durability: u16,
    pub refined: u16,
    pub slots: u16,
    pub cards: Vec<u32>,
    pub dye: u8,
    pub count: u16,
    pub price: u64,
    /// How many a shop of a player has.
    pub shop_count: u16,
    /// Price and number in the two other shops: what the own golem buys, and the shop of a player.
    pub bought: (u64, u16),
    pub stall: (u64, u16),
    /// How much more weight and volume the character can carry with it. The English texts have the two words the wrong
    /// way round, the Japanese ones have not.
    pub carry: [i16; 2],
    /// str mag vit dex agi int luk cha, hp sp mp speed, blow slash thrust matk, def mdef, hit melee ranged magic, avoid melee ranged
    /// magic, critical, critical avoid, recovery of hp mp sp.
    pub values: [i16; 29],
    /// Neutral fire water wind earth light dark.
    pub elements: [i16; 7],
    /// Poison stone paralysis sleep silence slow confusion freeze stun.
    pub states: [i16; 9],
    /// Of attacks and of casting.
    pub speeds: [i16; 2],
    pub name: String,
    pub rental: bool,
    /// Seconds, negative for ever.
    pub left: i32,
    /// Whether they pass.
    pub running: bool,
    pub partner_level: u8,
    pub partner_rebirth: u8,
}

/// Lumeris writes two bytes more than the client reads, before the speeds, and leaves elements and states out for items
/// that it does not know itself; all forms are taken.
pub fn parse_item(bytes: &[u8]) -> Result<Item, DecodeError> {
    let ends = |at: usize| {
        bytes
            .get(at)
            .is_some_and(|&n| bytes.len() == at + 9 + usize::from(n))
    };
    let (extra, whole) = match () {
        _ if ends(202) => (0, true),
        _ if ends(204) => (2, true),
        _ if ends(172) => (2, false),
        _ => return Err(DecodeError::BadContentLen),
    };
    fn numbers<const N: usize>(b: &mut Body) -> Result<[i16; N], DecodeError> {
        let mut all = [0; N];
        for n in &mut all {
            *n = b.uint(2)? as i16;
        }
        Ok(all)
    }
    let mut b = Body(bytes);
    let mut item = Item {
        id: b.uint(4)?,
        kind: b.uint(4)?,
        look: b.uint(4)?,
        place: b.uint(1)? as u8,
        ..Default::default()
    };
    b.uint(4)?;
    item.flags = b.uint(4)?;
    item.durability = b.uint(2)? as u16;
    item.most_durability = b.uint(2)? as u16;
    item.refined = b.uint(2)? as u16;
    item.slots = b.uint(2)? as u16;
    item.cards = (0..10).map(|_| b.uint(4)).collect::<Result<_, _>>()?;
    item.dye = b.uint(1)? as u8;
    item.count = b.uint(2)? as u16;
    item.price = b.long()?;
    item.shop_count = b.uint(2)? as u16;
    item.carry = numbers(&mut b)?;
    item.values = numbers(&mut b)?;
    if whole {
        item.elements = numbers(&mut b)?;
        item.states = numbers(&mut b)?;
    }
    b.bytes(extra)?;
    item.speeds = numbers(&mut b)?;
    item.bought = (b.long()?, b.uint(2)? as u16);
    item.stall = (b.long()?, b.uint(2)? as u16);
    b.bytes(2)?;
    item.name = b.text(64)?;
    item.rental = b.uint(1)? != 0;
    item.left = b.uint(4)? as i32;
    item.running = b.uint(1)? != 0;
    item.partner_level = b.uint(1)? as u8;
    item.partner_rebirth = b.uint(1)? as u8;
    Ok(item)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Carried {
    /// 0x0203, 0x09D4: a new item, or another state of one that is there.
    Add(Box<Item>),
    /// 0x09CE
    Remove(u32),
    /// 0x09CF: so many are left.
    Count(u32, u16),
    /// 0x09D1
    Flags(u32, u32),
    /// 0x09D2
    Name(u32, String),
    /// 0x09D5
    Cards(u32, Vec<u32>, u16),
    /// 0x09D6
    Partner(u32, u8, u8),
    /// 0x09E3: where it is now, whatever the result.
    Moved { item: u32, result: i8, place: u8 },
    /// 0x09E8: result and range of the attack.
    PutOn {
        item: u32,
        place: u8,
        result: i8,
        range: u32,
    },
    /// 0x09EC
    Gold(u64),
    /// 0x0230, in tenths: volume and weight, now and at most.
    Load { now: [u32; 2], most: [u32; 2] },
    /// 0x07D1
    Dropped(u32, i8),
    /// 0x07E6: the item on the ground.
    PickedUp(u32, i8),
    /// 0x09C5
    Used {
        kind: u32,
        result: i16,
        user: u32,
        milliseconds: u32,
        target: u32,
        cell: (u8, u8),
        skill: u16,
        level: u8,
    },
    /// 0x09EB: 0 is well.
    Ordered(u32),
    /// 0x1EBF, and 0x1EC1 for the way back: 0 is well.
    Changed { back: bool, result: i32 },
}

impl Carried {
    /// Nothing for packets that are not about items.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0203 | 0x09D4 => {
                if opcode == 0x0203 && b.uint(1)? == 2 {
                    return Ok(None);
                }
                let length = b.count(512)?;
                Self::Add(Box::new(parse_item(b.bytes(length)?)?))
            }
            0x09CE => Self::Remove(b.uint(4)?),
            0x09CF => Self::Count(b.uint(4)?, b.uint(2)? as u16),
            0x09D1 => Self::Flags(b.uint(4)?, b.uint(4)?),
            0x09D2 => Self::Name(b.uint(4)?, b.text(64)?),
            0x09D5 => Self::Cards(b.uint(4)?, b.array(4, 10)?, b.uint(2)? as u16),
            0x09D6 => Self::Partner(b.uint(4)?, b.uint(1)? as u8, b.uint(1)? as u8),
            0x09E3 => Self::Moved {
                item: b.uint(4)?,
                result: b.uint(1)? as i8,
                place: b.uint(1)? as u8,
            },
            0x09E8 => Self::PutOn {
                item: b.uint(4)?,
                place: b.uint(1)? as u8,
                result: b.uint(1)? as i8,
                range: b.uint(4)?,
            },
            0x09EC => Self::Gold(b.long()?),
            0x0230 => {
                let mut four = [0; 4];
                for n in &mut four {
                    *n = b.uint(4)?;
                }
                let [volume, weight, most_volume, most_weight] = four;
                Self::Load {
                    now: [volume, weight],
                    most: [most_volume, most_weight],
                }
            }
            0x07D1 => Self::Dropped(b.uint(4)?, b.uint(1)? as i8),
            0x07E6 => Self::PickedUp(b.uint(4)?, b.uint(1)? as i8),
            0x09C5 => Self::Used {
                kind: b.uint(4)?,
                result: b.uint(2)? as i16,
                user: b.uint(4)?,
                milliseconds: b.uint(4)?,
                target: b.uint(4)?,
                cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                skill: b.uint(2)? as u16,
                level: b.uint(1)? as u8,
            },
            0x09EB => Self::Ordered(b.uint(4)?),
            0x1EBF | 0x1EC1 => Self::Changed {
                back: opcode == 0x1EC1,
                result: b.uint(4)? as i32,
            },
            _ => return Ok(None),
        }))
    }
}

/// 0x1EBE: by the number of the change. There is room for five items.
pub fn change(change: u32, items: &[u32]) -> Vec<u8> {
    let all = (0..5).flat_map(|n| items.get(n).unwrap_or(&0).to_be_bytes());
    let head = [&[0x1E, 0xBE], &change.to_be_bytes()[..], &[5]].concat();
    head.into_iter().chain(all).collect()
}

/// 0x1EC0
pub fn change_back(item: u32) -> Vec<u8> {
    [&[0x1E, 0xC0], &item.to_be_bytes()[..]].concat()
}

/// 0x09C4: on `target`, or on a cell. FF, FF is no cell.
pub fn use_on(item: u32, target: u32, (x, y): (u8, u8)) -> Vec<u8> {
    [
        &[0x09, 0xC4],
        &item.to_be_bytes()[..],
        &target.to_be_bytes(),
        &[x, y],
    ]
    .concat()
}

/// 0x09E2
pub fn move_to(item: u32, place: u8, count: u16) -> Vec<u8> {
    [
        &[0x09, 0xE2],
        &item.to_be_bytes()[..],
        &[place],
        &count.to_be_bytes(),
    ]
    .concat()
}

/// 0x09E7: place 0 leaves the choice to the server.
pub fn put_on(item: u32, place: u8) -> Vec<u8> {
    [&[0x09, 0xE7], &item.to_be_bytes()[..], &[place]].concat()
}

/// 0x07D0
pub fn drop(item: u32, count: u16) -> Vec<u8> {
    [&[0x07, 0xD0], &item.to_be_bytes()[..], &count.to_be_bytes()].concat()
}

/// 0x07E4
pub fn pick_up(actor: u32) -> Vec<u8> {
    [&[0x07, 0xE4], &actor.to_be_bytes()[..]].concat()
}

/// 0x09EA: the items of the bag in their order. None if there are too many.
pub fn order(items: &[u32]) -> Option<Vec<u8>> {
    let count = u8::try_from(items.len()).ok().filter(|&n| n <= 100)?;
    let mut p = vec![0x09, 0xEA, count];
    p.extend(items.iter().flat_map(|id| id.to_be_bytes()));
    p.push(count);
    p.extend((1..=u32::from(count)).flat_map(u32::to_be_bytes));
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three of item 10000103 in the bag, as the client reads it or with the two bytes more of Lumeris.
    fn record(extra: usize, name: &[u8]) -> Vec<u8> {
        let mut r = vec![0; 176 + extra + 4 + 20];
        r[..4].copy_from_slice(&5u32.to_be_bytes());
        r[4..8].copy_from_slice(&10_000_103u32.to_be_bytes());
        (r[12], r[20], r[71]) = (BODY, 1, 3);
        (r[87], r[175 + extra + 2]) = (4, 9);
        // The three shops: what a golem sells, what it buys, and the shop of a player (`0x87a640`).
        (r[79], r[81]) = (10, 1);
        (r[187 + extra], r[189 + extra]) = (20, 2);
        (r[197 + extra], r[199 + extra]) = (30, 3);
        let length = name.len() as u8;
        r.extend([0, length, length + 1]);
        r.extend(name);
        r.extend([0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 7, 0]);
        r
    }

    #[test]
    fn items_come_in_both_forms() {
        for (extra, name) in [(0, "x"), (2, "x"), (0, ""), (2, ""), (2, "Aragon")] {
            let bytes = record(extra, name.as_bytes());
            let packet = [&[0x09, 0xD4, bytes.len() as u8], &bytes[..]].concat();
            let Ok(Some(Carried::Add(item))) = Carried::parse(0x09D4, &packet) else {
                panic!("{extra} {name}");
            };
            assert_eq!((item.id, item.kind, item.count), (5, 10_000_103, 3));
            assert_eq!((item.place, item.flags, item.values[0]), (BODY, 1, 4));
            assert_eq!((item.speeds, item.name.as_str()), ([9, 0], name));
            assert_eq!((item.price, item.shop_count), (10, 1));
            assert_eq!((item.bought, item.stall), ((20, 2), (30, 3)));
            assert_eq!((item.left, item.partner_level, item.rental), (-1, 7, false));
            for n in 2..packet.len() {
                assert!(Carried::parse(0x09D4, &packet[..n]).is_err());
            }
        }
    }

    #[test]
    fn an_item_that_the_server_does_not_know_is_shorter() {
        let mut bytes = record(2, b"x");
        bytes.drain(144..176);
        let item = parse_item(&bytes).unwrap();
        assert_eq!((item.count, item.name.as_str(), item.left), (3, "x", -1));
        assert_eq!((item.elements, item.speeds), ([0; 7], [9, 0]));
    }

    #[test]
    fn packets_about_items() {
        let parse = |p: &[u8]| Carried::parse(u16::from_be_bytes([p[0], p[1]]), p);
        assert_eq!(parse(&[2, 3, 2]), Ok(None));
        assert_eq!(
            parse(&[9, 0xCF, 0, 0, 0, 5, 0, 2]),
            Ok(Some(Carried::Count(5, 2)))
        );
        let gold = [9, 0xEC, 0, 0, 0, 1, 0, 0, 3, 0xE8];
        assert_eq!(parse(&gold), Ok(Some(Carried::Gold(0x1_0000_03E8))));
        let refused = Carried::PutOn {
            item: u32::MAX,
            place: 255,
            result: -15,
            range: 1,
        };
        let packet = [9, 0xE8, 255, 255, 255, 255, 255, 0xF1, 0, 0, 0, 1];
        assert_eq!(parse(&packet), Ok(Some(refused)));
        assert_eq!(
            use_on(5, 100, (255, 255)),
            [9, 0xC4, 0, 0, 0, 5, 0, 0, 0, 100, 255, 255]
        );
        assert_eq!(move_to(5, 2, 1), [9, 0xE2, 0, 0, 0, 5, 2, 0, 1]);
        assert_eq!(put_on(5, 0), [9, 0xE7, 0, 0, 0, 5, 0]);
        assert_eq!(drop(5, 3), [7, 0xD0, 0, 0, 0, 5, 0, 3]);
        assert_eq!(pick_up(0x12345), [7, 0xE4, 0, 1, 0x23, 0x45]);
        let ordered = [
            9, 0xEA, 2, 0, 0, 0, 5, 0, 0, 0, 7, 2, 0, 0, 0, 1, 0, 0, 0, 2,
        ];
        assert_eq!(order(&[5, 7]), Some(ordered.to_vec()));
        assert_eq!(order(&[0; 101]), None);
    }
}
