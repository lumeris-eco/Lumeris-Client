//! Partners, pets and what is ridden.
//!
//! From eco.exe: dispatcher `0x8230e4`..`0x8446c0`; the address of the reader or sender stands at each packet.
//! `slot` is the number of the partner's item in the bag, never that of its actor.

use crate::DecodeError;
use crate::login::Body;

/// Weapon and armour, as 0x218A and 0x218B number them.
pub const WEAPON: u8 = 0;
pub const ARMOUR: u8 = 1;

/// 0x217A: what stays of the own partner.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Basic {
    pub slot: u32,
    pub level: u8,
    /// Thousandths of the level.
    pub experience: u32,
    pub reborn: bool,
    pub rank: u8,
    /// Colour of its trust, 0 to 9.
    pub trust: u8,
    /// Hundredths that its values are multiplied by.
    pub rate: u16,
    /// Seconds to the next meal.
    pub meal: u32,
    /// 0 attack, 1 protect the master, 2 follow, 3 and 4 custom.
    pub mode: u8,
    /// Seconds left of what the last meal does; not above 0 is none.
    pub effect: i32,
    /// Whether the second custom sheet can be used, and how many lines each has.
    pub second: bool,
    pub lines: [u8; 2],
    pub points: u16,
    pub growth: [u8; 6],
    /// Item ids of its weapon and armour.
    pub gear: [u32; 2],
}

/// Its values as they are, or as they would be.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Values {
    /// Most HP, MP, SP.
    pub most: [u32; 3],
    /// Speed; attack from and to by blow, slash and thrust; magic attack from and to; defence and magic defence, each in
    /// % and added; hit near and far; avoid near and far; attack and cast speed.
    pub rest: Vec<u32>,
}

/// One sheet of the custom AI. 0 is no cube.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub conditions: [u16; 10],
    pub percent: [u8; 10],
    pub target: [u8; 10],
    pub actions: [u16; 10],
    pub delays: [u16; 10],
    /// A bit for each line.
    pub on: u16,
    pub basic: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Partner {
    /// 0x122F, together with [`crate::map::News::Appear`]: whose it is (`0x8da2a0`).
    Comes {
        actor: u32,
        /// 0x17 is a partner, other numbers are pets.
        union: u8,
        owner: u32,
    },
    /// 0x218E (`0x860bd0`): what an actor has left of HP, MP and SP, and can have.
    Points {
        actor: u32,
        left: [u32; 3],
        most: [u32; 3],
    },
    /// 0x12C0 (`0x856100`)
    Grown {
        pet: u32,
        owner: u32,
        kind: u32,
        amount: u32,
    },
    /// 0x217A (`0x860370`)
    Basic(Box<Basic>),
    /// 0x217B (`0x860710`)
    Values(u32, Values),
    /// 0x217D (`0x863650`): the client uses nothing else of it (`0x5bd5f0`).
    Preview(Values),
    /// 0x217F (`0x8612d0`)
    Raised {
        result: u8,
        points: u16,
        values: Values,
    },
    /// 0x2181 (`0x864150`); result 0 is well.
    Mode { mode: u8, result: u8 },
    /// 0x2183 (`0x860830`)
    Custom {
        result: i8,
        sheets: Box<[Sheet; 2]>,
        /// Known cubes: conditions, actions, active and passive skills.
        cubes: [Vec<u32>; 4],
    },
    /// 0x2185: 0 is well.
    CustomSaved(u8),
    /// 0x218B (`0x860c30`); result 0 put on, 1 taken off, others the reason why not.
    Gear { item: u32, place: u8, result: i8 },
    /// 0x2190 (`0x860e60`) and 0x2191 without a level (`0x863e40`)
    Experience {
        slot: u32,
        level: Option<u8>,
        experience: u32,
    },
    /// 0x2192 (`0x863fc0`)
    Rank { slot: u32, rank: u8, points: u16 },
    /// 0x2193 (`0x863dc0`): [`Basic::effect`].
    MealEffect(u32, i32),
    /// 0x2194 (`0x861270`): the second sheet can be used.
    Second(u32),
    /// 0x2195 (`0x863d60`)
    Lines(u32, [u8; 2]),
    /// 0x218F (`0x864110`)
    Trust(u32, u8),
    /// 0x2198 (`0x860a00`)
    Snacks(Vec<u32>),
    /// 0x219A (`0x863e80`); a negative result is the reason why not.
    Snack { result: i8, add: bool, item: u32 },
    /// 0x219C (`0x864280`); positive is hungry, negative the reason why it does not eat.
    Meal {
        result: i8,
        slot: u32,
        rate: u16,
        meal: u32,
        rank: u8,
    },
    /// 0x219F (`0x5d02e0`): it may say something of the owner's own now; answered with [`talk`].
    Talk { item: u32, event: u32 },
    /// 0x21A2: a joint motion is refused.
    MotionRefused(i8),
    /// 0x09EF (`0x822310`): the god soul with the own character; item 0 is none.
    Soul { item: u32, seconds: u32 },
    /// 0x09F0 (`0x86dee0`)
    SoulOf { actor: u32, item: u32 },
    /// 0x17A3 (`0x8637a0`); a negative place is the reason why not.
    Possesses { slot: u32, place: i8, costume: u32 },
    /// 0x17A5; negative is refused.
    Released(i8),
}

fn small<const N: usize>(b: &mut Body) -> Result<[u8; N], DecodeError> {
    let list = b.array(1, N)?;
    Ok(std::array::from_fn(|i| list.get(i).map_or(0, |&n| n as u8)))
}

fn three(b: &mut Body) -> Result<[u32; 3], DecodeError> {
    let list = b.array(4, 3)?;
    Ok(std::array::from_fn(|i| list.get(i).copied().unwrap_or(0)))
}

/// Ids of cubes, where the server fills up with 0xFFFF.
fn cubes(b: &mut Body) -> Result<[u16; 10], DecodeError> {
    let list = b.array(2, 10)?;
    let one = |i| list.get(i).map_or(0, |&n: &u32| n as u16);
    Ok(std::array::from_fn(one).map(|n| if n == 0xFFFF { 0 } else { n }))
}

fn values(b: &mut Body) -> Result<Values, DecodeError> {
    Ok(Values {
        most: three(b)?,
        rest: b.array(2, 19)?,
    })
}

fn sheet(b: &mut Body) -> Result<Sheet, DecodeError> {
    Ok(Sheet {
        conditions: cubes(b)?,
        percent: small(b)?,
        target: small(b)?,
        actions: cubes(b)?,
        delays: cubes(b)?,
        on: b.uint(2)? as u16,
        basic: b.uint(1)? as u8,
    })
}

impl Partner {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x122F => Self::Comes {
                actor: b.uint(4)?,
                union: b.uint(1)? as u8,
                owner: b.uint(4)?,
            },
            0x218E => Self::Points {
                actor: b.uint(4)?,
                left: three(&mut b)?,
                most: three(&mut b)?,
            },
            0x12C0 => Self::Grown {
                pet: b.uint(4)?,
                owner: b.uint(4)?,
                kind: b.uint(4)?,
                amount: b.uint(4)?,
            },
            0x217A => Self::Basic(Box::new(Basic {
                slot: b.uint(4)?,
                level: b.uint(1)? as u8,
                experience: b.uint(4)?,
                reborn: b.uint(1)? != 0,
                rank: b.uint(1)? as u8,
                trust: b.uint(1)? as u8,
                rate: b.uint(2)? as u16,
                meal: b.uint(4)?,
                mode: b.uint(1)? as u8,
                effect: b.uint(4)? as i32,
                second: b.uint(1)? != 0,
                lines: [b.uint(1)? as u8, b.uint(1)? as u8],
                points: b.uint(2)? as u16,
                growth: small(&mut b)?,
                gear: [b.uint(4)?, b.uint(4)?],
            })),
            0x217B => Self::Values(b.uint(4)?, values(&mut b)?),
            0x217D => {
                b.uint(4)?;
                let most = three(&mut b)?;
                b.uint(2)?;
                small::<6>(&mut b)?;
                let rest = b.array(2, 19)?;
                Self::Preview(Values { most, rest })
            }
            0x217F => {
                let result = b.uint(1)? as u8;
                b.uint(4)?;
                let points = b.uint(2)? as u16;
                let most = three(&mut b)?;
                small::<6>(&mut b)?;
                let rest = b.array(2, 19)?;
                Self::Raised {
                    result,
                    points,
                    values: Values { most, rest },
                }
            }
            0x2181 => {
                b.uint(4)?;
                Self::Mode {
                    mode: b.uint(1)? as u8,
                    result: b.uint(1)? as u8,
                }
            }
            0x2183 => {
                let result = b.uint(1)? as i8;
                b.uint(4)?;
                Self::Custom {
                    result,
                    sheets: Box::new([sheet(&mut b)?, sheet(&mut b)?]),
                    cubes: [
                        b.array(2, 30)?,
                        b.array(2, 20)?,
                        b.array(2, 20)?,
                        b.array(2, 5)?,
                    ],
                }
            }
            0x2185 => Self::CustomSaved(b.uint(1)? as u8),
            0x218B => {
                b.uint(4)?;
                Self::Gear {
                    item: b.uint(4)?,
                    place: b.uint(1)? as u8,
                    result: b.uint(1)? as i8,
                }
            }
            0x218F => Self::Trust(b.uint(4)?, b.uint(1)? as u8),
            0x2190 => Self::Experience {
                slot: b.uint(4)?,
                level: Some(b.uint(1)? as u8),
                experience: b.uint(4)?,
            },
            0x2191 => Self::Experience {
                slot: b.uint(4)?,
                level: None,
                experience: b.uint(4)?,
            },
            0x2192 => Self::Rank {
                slot: b.uint(4)?,
                rank: b.uint(1)? as u8,
                points: b.uint(2)? as u16,
            },
            0x2193 => Self::MealEffect(b.uint(4)?, b.uint(4)? as i32),
            0x2194 => Self::Second(b.uint(4)?),
            0x2195 => Self::Lines(b.uint(4)?, [b.uint(1)? as u8, b.uint(1)? as u8]),
            0x2198 => Self::Snacks(b.array(4, 20)?),
            0x219A => Self::Snack {
                result: b.uint(1)? as i8,
                add: b.uint(1)? != 0,
                item: b.uint(4)?,
            },
            0x219C => {
                let (result, slot) = (b.uint(1)? as i8, b.uint(4)?);
                b.uint(4)?;
                Self::Meal {
                    result,
                    slot,
                    rate: b.uint(2)? as u16,
                    meal: b.uint(4)?,
                    rank: b.uint(1)? as u8,
                }
            }
            0x219F => Self::Talk {
                item: b.uint(4)?,
                event: b.uint(4)?,
            },
            0x21A2 => Self::MotionRefused(b.uint(1)? as i8),
            0x09EF => Self::Soul {
                item: b.uint(4)?,
                seconds: b.uint(4)?,
            },
            0x09F0 => Self::SoulOf {
                actor: b.uint(4)?,
                item: b.uint(4)?,
            },
            0x17A3 => Self::Possesses {
                slot: b.uint(4)?,
                place: b.uint(1)? as i8,
                costume: b.uint(4)?,
            },
            0x17A5 => Self::Released(b.uint(1)? as i8),
            _ => return Ok(None),
        }))
    }
}

fn head(opcode: u16, slot: u32) -> Vec<u8> {
    [&opcode.to_be_bytes()[..], &slot.to_be_bytes()].concat()
}

fn with(mut packet: Vec<u8>, rest: &[u8]) -> Vec<u8> {
    packet.extend(rest);
    packet
}

/// 0x217C: what would these growth values give? Answered with [`Partner::Preview`].
pub fn preview(slot: u32, growth: [u8; 6]) -> Vec<u8> {
    with(with(head(0x217C, slot), &[6]), &growth)
}

/// 0x217E: only the added points.
pub fn raise(slot: u32, reborn: bool, added: [u8; 6]) -> Vec<u8> {
    with(with(head(0x217E, slot), &[reborn.into(), 6]), &added)
}

/// 0x2180
pub fn set_mode(slot: u32, mode: u8) -> Vec<u8> {
    with(head(0x2180, slot), &[mode])
}

/// 0x2182: opens the custom AI. Answered with [`Partner::Custom`].
pub fn open_custom(slot: u32) -> Vec<u8> {
    head(0x2182, slot)
}

/// 0x2184 (`0x863b60`). Always ten lines (`0x81a550`).
pub fn save_custom(slot: u32, page: u8, sheet: &Sheet) -> Vec<u8> {
    let mut p = with(head(0x2184, slot), &[page]);
    let wide = |p: &mut Vec<u8>, list: &[u16; 10]| {
        p.push(10);
        p.extend(list.iter().flat_map(|n| n.to_be_bytes()));
    };
    wide(&mut p, &sheet.conditions);
    for list in [&sheet.percent, &sheet.target] {
        p.push(10);
        p.extend(list);
    }
    wide(&mut p, &sheet.actions);
    wide(&mut p, &sheet.delays);
    p.extend(sheet.on.to_be_bytes());
    p.push(sheet.basic);
    p
}

/// 0x2186: the custom AI is closed (`0x860780`).
pub const CLOSE_CUSTOM: [u8; 2] = [0x21, 0x86];

/// 0x2188
pub fn forget(slot: u32, cube: u16) -> Vec<u8> {
    with(head(0x2188, slot), &cube.to_be_bytes())
}

/// 0x218A: puts this item of the bag on the partner; none takes off what is there.
pub fn wear(slot: u32, item: Option<u32>, place: u8) -> Vec<u8> {
    let item = item.unwrap_or(u32::MAX).to_be_bytes();
    with(with(head(0x218A, slot), &item), &[place])
}

/// 0x2199: this kind of item is a snack for the automatic meal, or no more.
pub fn snack(add: bool, item: u32) -> Vec<u8> {
    with(vec![0x21, 0x99, add.into()], &item.to_be_bytes())
}

/// 0x219B: eats this item of the bag.
pub fn eat(slot: u32, item: u32) -> Vec<u8> {
    with(head(0x219B, slot), &item.to_be_bytes())
}

/// 0x219D (`0x867680`): how often it says each of the owner's own texts.
pub fn talks(item: u32, chances: &[(u32, u8)]) -> Vec<u8> {
    let chances = &chances[..chances.len().min(0x44)];
    let mut p = with(head(0x219D, item), &[chances.len() as u8]);
    p.extend(chances.iter().flat_map(|c| c.0.to_be_bytes()));
    p.push(chances.len() as u8);
    p.extend(chances.iter().map(|c| c.1));
    p
}

/// 0x21A0 (`0x81a450`): what it says now; without a text the server picks one.
pub fn talk(item: u32, event: u32, text: Option<&str>) -> Vec<u8> {
    let mut p = with(head(0x21A0, item), &event.to_be_bytes());
    p.push(text.is_some().into());
    match text.filter(|t| !t.is_empty() && t.len() < 0xFD) {
        // The length counts the closing NUL.
        Some(text) => {
            p.push(text.len() as u8 + 1);
            p.extend(text.as_bytes());
            p.push(0);
        }
        None => p.push(0),
    }
    p
}

/// 0x21A1: a motion together with the partner.
pub fn motion(number: u32) -> Vec<u8> {
    head(0x21A1, number)
}

/// 0x17A2 (`0x863a70`): the partner of this item goes into the equipment: right hand, left hand, neck, chest.
pub fn possess(slot: u32, place: u8) -> Vec<u8> {
    with(head(0x17A2, slot), &[place])
}

/// 0x17A4 (`0x8639b0`)
pub fn release(place: u8) -> Vec<u8> {
    vec![0x17, 0xA4, place]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses it; every shorter packet is refused.
    fn parse(packet: &[u8]) -> Partner {
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(Partner::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        Partner::parse(opcode, packet).unwrap().unwrap()
    }

    #[test]
    fn its_data() {
        let mut p = head(0x217A, 5);
        p.extend([12, 0, 0, 1, 0xC8, 1, 35, 4, 0, 150, 0, 0, 0x0E, 0x10, 2]);
        p.extend([0xFF, 0xFF, 0xFF, 0xFF, 1, 5, 10, 0, 7, 6, 1, 2, 3, 4, 5, 6]);
        p.extend([0, 0, 0, 8, 0, 0, 0, 9]);
        assert_eq!(p.len(), 45);
        let basic = Basic {
            slot: 5,
            level: 12,
            experience: 456,
            reborn: true,
            rank: 35,
            trust: 4,
            rate: 150,
            meal: 3600,
            mode: 2,
            effect: -1,
            second: true,
            lines: [5, 10],
            points: 7,
            growth: [1, 2, 3, 4, 5, 6],
            gear: [8, 9],
        };
        assert_eq!(parse(&p), Partner::Basic(Box::new(basic)));

        let most = [3, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3];
        let rest: Vec<u8> = (0..19).flat_map(|n| [0, n]).collect();
        let values = Values {
            most: [1, 2, 3],
            rest: (0..19).collect(),
        };
        let p = [&head(0x217B, 5)[..], &most, &[19], &rest].concat();
        assert_eq!(p.len(), 58);
        assert_eq!(parse(&p), Partner::Values(5, values.clone()));
        let growth = [6, 0, 0, 0, 0, 0, 0];
        let p = [&head(0x217D, 0)[..], &most, &[0, 0], &growth, &[19], &rest].concat();
        assert_eq!(p.len(), 67);
        assert_eq!(parse(&p), Partner::Preview(values.clone()));
        let start = [0x21, 0x7F, 0, 0, 0, 0, 5, 0, 7];
        let p = [&start[..], &most, &growth, &[19], &rest].concat();
        assert_eq!(p.len(), 68);
        let raised = Partner::Raised {
            result: 0,
            points: 7,
            values,
        };
        assert_eq!(parse(&p), raised);
    }

    #[test]
    fn small_ones() {
        let p = [0x21, 0x81, 0, 0, 0, 5, 2, 0];
        assert_eq!(parse(&p), Partner::Mode { mode: 2, result: 0 });
        let p = [0x21, 0x8B, 0, 0, 0, 5, 0, 0, 0, 7, 1, 0xF3];
        let gear = Partner::Gear {
            item: 7,
            place: 1,
            result: -13,
        };
        assert_eq!(parse(&p), gear);
        let mut p = head(0x219C, 0x0100_0000);
        p.extend([5, 0, 0, 0, 7, 0, 120, 0, 0, 0, 60, 3]);
        let meal = Partner::Meal {
            result: 1,
            slot: 5,
            rate: 120,
            meal: 60,
            rank: 3,
        };
        assert_eq!(parse(&p), meal);
        assert_eq!(Partner::parse(0x2100, &[0x21, 0]), Ok(None));
    }

    /// What is saved is what the server sent, one byte later.
    #[test]
    fn custom_ai() {
        let sheet = Sheet {
            conditions: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            percent: [30; 10],
            target: [1; 10],
            actions: [500, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            delays: [2; 10],
            on: 1,
            basic: 3,
        };
        let saved = save_custom(5, 0, &sheet);
        let one = &saved[7..];
        assert_eq!(one.len(), 88);
        let p = [
            &[0x21, 0x83, 0, 0, 0, 0, 5][..],
            one,
            one,
            &[1, 0, 1, 0, 0, 0],
        ]
        .concat();
        let Partner::Custom { sheets, cubes, .. } = parse(&p) else {
            panic!()
        };
        assert_eq!(*sheets, [sheet.clone(), sheet.clone()]);
        assert_eq!(cubes, [vec![1], vec![], vec![], vec![]]);
    }

    /// Examples of the trace.
    #[test]
    fn what_the_client_sends() {
        assert_eq!(set_mode(5, 2), [0x21, 0x80, 0, 0, 0, 5, 2]);
        let off = [0x21, 0x8A, 0, 0, 0, 5, 255, 255, 255, 255, 0];
        assert_eq!(wear(5, None, WEAPON), off);
        assert_eq!(snack(true, 0x0A0B_0C0D), [0x21, 0x99, 1, 10, 11, 12, 13]);
        assert_eq!(talk(1, 2, None)[10..], [0, 0]);
        assert_eq!(talk(1, 2, Some("Hi"))[10..], [1, 3, b'H', b'i', 0]);
        assert_eq!(talks(1, &[(2, 60)])[6..], [1, 0, 0, 0, 2, 1, 60]);
        assert_eq!(preview(5, [1; 6]).len(), 13);
        assert_eq!(raise(5, true, [1; 6]).len(), 14);
    }
}
