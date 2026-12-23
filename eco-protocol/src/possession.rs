//! Players who sit in something that another player wears, or in an item of their own on the ground.
//!
//! From eco.exe: asking `0x86cbb0`, leaving `0x86caf0`, results `0x86c2b0` and `0x86c700`, the catalogue `0x86be30`, `0x86bd90` and
//! `0x801030`, one item of it `0x86c200` and `0x86c030`, the time of the preparation `0x86cca0`.

use crate::DecodeError;
use crate::item::{Item, parse_item};
use crate::login::{Body, put_text};

/// In whom somebody sits, and in which place: right hand, left hand, necklace, armor. The own number is an item of one's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    pub host: u32,
    pub place: u8,
}

/// 0x1792: an item in the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// Its number on the ground.
    pub ground: u32,
    pub item: u32,
    pub level: u8,
    /// HP, MP and SP at most.
    pub most: [u32; 3],
    pub values: [i16; 14],
    pub cell: (u8, u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Possession {
    /// 0x120C: somebody who appears sits there already, or nowhere.
    Is {
        guest: u32,
        seat: Option<Seat>,
    },
    /// 0x177B
    Begins {
        guest: u32,
        seat: Seat,
    },
    /// The same with a negative result.
    Refused(i8),
    /// 0x1780: with the cell and the direction where the guest is then. Either one may be unknown.
    Ends {
        guest: u32,
        seat: Seat,
        cell: (u8, u8),
        direction: u8,
    },
    /// 0x178F: an item of the catalogue, by its number on the ground.
    Row {
        ground: u32,
        comment: String,
        item: Box<Item>,
    },
    /// 0x1790: the page is complete.
    Page(u16),
    About(Box<About>),
    /// 0x1792 with a negative result.
    Unknown(i8),
    /// 0x1784: so many milliseconds until it begins.
    Prepares(u32),
}

/// None for the number that stands for nobody.
pub(crate) fn seat(b: &mut Body) -> Result<Option<Seat>, DecodeError> {
    let (host, place) = (b.uint(4)?, b.uint(1)? as u8);
    Ok((host as i32 > -1).then_some(Seat { host, place }))
}

impl Possession {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x177B => {
                let (guest, host) = (b.uint(4)?, b.uint(4)?);
                match b.uint(1)? as i8 {
                    result @ ..0 => Self::Refused(result),
                    place => Self::Begins {
                        guest,
                        seat: Seat {
                            host,
                            place: place as u8,
                        },
                    },
                }
            }
            0x1780 => Self::Ends {
                guest: b.uint(4)?,
                seat: Seat {
                    host: b.uint(4)?,
                    place: b.uint(1)? as u8,
                },
                cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                direction: b.uint(1)? as u8,
            },
            0x178F => Self::Row {
                ground: b.uint(4)?,
                comment: b.text(512)?,
                item: {
                    // Lumeris writes two too few; the item goes on to the end.
                    b.count(512)?;
                    Box::new(parse_item(b.0)?)
                },
            },
            0x1790 => Self::Page(b.uint(2)? as u16),
            0x1792 => match b.uint(1)? as i8 {
                result @ ..0 => Self::Unknown(result),
                _ => {
                    let (ground, item) = (b.uint(4)?, b.uint(4)?);
                    let level = b.uint(1)? as u8;
                    let (most, values) = (b.array(4, 3)?, b.array(2, 14)?);
                    let most = most.try_into().map_err(|_| DecodeError::BadContentLen)?;
                    let values: [u32; 14] =
                        values.try_into().map_err(|_| DecodeError::BadContentLen)?;
                    Self::About(Box::new(About {
                        ground,
                        item,
                        level,
                        most,
                        values: values.map(|n| n as i16),
                        cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                    }))
                }
            },
            0x1784 => Self::Prepares(b.uint(4)?),
            _ => return Ok(None),
        }))
    }
}

/// 0x177A: into this place of `host`. A comment of more than 512 bytes is not sent.
pub fn possess(host: u32, place: u8, comment: &str) -> Option<Vec<u8>> {
    if comment.len() + 1 > 512 {
        return None;
    }
    let mut p = vec![0x17, 0x7A];
    p.extend(host.to_be_bytes());
    p.push(place);
    // Lumeris reads the form for long ones wrong, and cuts the comment then.
    put_text(&mut p, comment);
    Some(p)
}

/// 0x177F: leaves, or throws out whoever sits in this place of the own character.
pub fn release(place: Option<u8>) -> Vec<u8> {
    vec![0x17, 0x7F, place.unwrap_or(0xFF)]
}

/// 0x178E: items of the catalogue for this place. Page 0 is the last one.
pub fn ask_catalogue(place: u8, page: u16) -> Vec<u8> {
    let [high, low] = page.to_be_bytes();
    vec![0x17, 0x8E, place, high, low]
}

/// 0x1791: more about one of them.
pub fn ask_about(ground: u32, item: u32) -> Vec<u8> {
    [
        &[0x17, 0x91],
        &ground.to_be_bytes()[..],
        &item.to_be_bytes(),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(packet: &[u8]) -> Possession {
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 2..packet.len() {
            let short = Possession::parse(opcode, &packet[..n]);
            assert!(short.is_err(), "{n}");
        }
        Possession::parse(opcode, packet).unwrap().unwrap()
    }

    #[test]
    fn what_the_client_sends() {
        let asks = |text: &str| possess(0x1000, 2, text);
        let short = [0x17, 0x7A, 0, 0, 0x10, 0, 2, 2, 0x41, 0];
        assert_eq!(asks("A").unwrap(), short);
        assert_eq!(asks("").unwrap(), [0x17, 0x7A, 0, 0, 0x10, 0, 2, 1, 0]);
        let long = asks(&"\u{3042}".repeat(90)).unwrap();
        assert_eq!(long[7..12], [0xFD, 0, 0, 1, 15]);
        assert_eq!(long.len(), 12 + 271);
        assert_eq!(asks(&"a".repeat(512)), None);
        assert_eq!(release(None), [0x17, 0x7F, 0xFF]);
        assert_eq!(release(Some(3)), [0x17, 0x7F, 3]);
        assert_eq!(ask_catalogue(2, 258), [0x17, 0x8E, 2, 1, 2]);
        assert_eq!(ask_about(1, 2), [0x17, 0x91, 0, 0, 0, 1, 0, 0, 0, 2]);
    }

    #[test]
    fn it_begins_and_ends() {
        let seat = Seat {
            host: 0x1005,
            place: 3,
        };
        let begins = [0x17, 0x7B, 0, 0, 0x10, 0, 0, 0, 0x10, 5, 3];
        let guest = 0x1000;
        assert_eq!(parse(&begins), Possession::Begins { guest, seat });
        let refused = [0x17, 0x7B, 0, 0, 0x10, 0, 255, 255, 255, 255, 0xEB];
        assert_eq!(parse(&refused), Possession::Refused(-21));
        let ends = [0x17, 0x80, 0, 0, 0x10, 0, 0, 0, 0x10, 5, 3, 0x2A, 0x1B, 4];
        let expected = Possession::Ends {
            guest,
            seat,
            cell: (42, 27),
            direction: 4,
        };
        assert_eq!(parse(&ends), expected);
    }

    #[test]
    fn an_item_of_the_catalogue() {
        let mut p = vec![0x17, 0x92, 0, 0, 0, 0, 7, 0, 0, 0, 8, 50, 3];
        for n in [1u32, 2, 3] {
            p.extend(n.to_be_bytes());
        }
        p.push(14);
        for n in 0..14i16 {
            p.extend((n - 1).to_be_bytes());
        }
        p.extend([5, 6]);
        assert_eq!(p.len(), 56);
        let Possession::About(about) = parse(&p) else {
            panic!()
        };
        assert_eq!((about.ground, about.item, about.level), (7, 8, 50));
        assert_eq!(
            (about.most, about.values[13], about.cell),
            ([1, 2, 3], 12, (5, 6))
        );
        let gone = Possession::parse(0x1792, &[0x17, 0x92, 0xFF]);
        assert_eq!(gone, Ok(Some(Possession::Unknown(-1))));
        assert_eq!(parse(&[0x17, 0x90, 1, 2]), Possession::Page(258));
    }

    #[test]
    fn a_row_of_the_catalogue() {
        let mut item = vec![0; 172];
        item[7] = 9;
        item.extend([0; 9]);
        let head = [0x17, 0x8F, 0x3B, 0x9A, 0xCA, 1, 3, b'H', b'i', 0];
        let mut p = head.to_vec();
        p.push(item.len() as u8 - 2);
        p.extend(&item);
        let Possession::Row {
            ground,
            comment,
            item,
        } = parse(&p)
        else {
            panic!()
        };
        assert_eq!(
            (ground, comment.as_str(), item.kind),
            (1_000_000_001, "Hi", 9)
        );
    }
}
