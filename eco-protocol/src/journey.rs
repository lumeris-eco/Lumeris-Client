//! Navigation through events, gifts, advertisements and the Traveler's Note.
//!
//! From eco.exe: navigation `0x85ead0`, `0x85e640` and `0x85eee0`, gifts `0x871ef0`, `0x86e580` and `0x86e650`, advertisements `0x85dc00`,
//! `0x7ba2a0` and `0x85d840`, the note `0x86cd80`, `0x86cdc0` and `0x86ce20`.

use crate::DecodeError;
use crate::login::{Body, put_text};

/// Steps of an event that show, and that are done, one bit each.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Steps {
    pub shown: u64,
    pub done: u64,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Gift {
    pub id: u32,
    /// Seconds since 1970.
    pub time: u32,
    pub sender: String,
    pub text: String,
    /// Item and how many.
    pub items: Vec<(u32, u16)>,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Advert {
    pub person: u32,
    pub map: u32,
    pub members: u8,
    pub name: String,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Journey {
    /// 0x1EAD: a category, and each of its events: 1 it can be started, 2 done, 4 its reward waits.
    Events(u32, Vec<(u8, Steps)>),
    /// 0x1EB0: a step, and how far its event is.
    Step(u32, Steps),
    /// 0x1EB2
    EventOver(u32, Steps),
    /// 0x1EAF: not 0 refuses the event.
    Started(u32),
    /// 0x1EB4: 0 is paid.
    Rewarded(u32),
    /// 0x01F4, from the login server.
    Gift(Gift),
    /// 0x0691: what came of it, and the gift.
    GiftDone(i32, u32),
    /// 0x1B9F
    Adverts {
        kind: u8,
        page: i32,
        pages: i32,
        rows: Vec<Advert>,
    },
    /// 0x1B8B, and 0x1B95 for one that is taken away.
    Posted(i32),
    Unposted(i32),
    /// 0x1BA9
    Joined(i32),
    /// 0x1BAD: somebody wants to join.
    WantsToJoin(u32, String),
    /// 0x2288: numbers of the monsters that are known.
    Known(Vec<u32>),
    /// 0x2289
    Learnt(u32),
    /// 0x228A: 1 a monster, 2 an item.
    LookUp(u8, u32),
}

fn steps(b: &mut Body) -> Result<Steps, DecodeError> {
    let mut two = || Ok(u64::from(b.uint(4)?) | u64::from(b.uint(4)?) << 32);
    let (shown, done) = (two()?, two()?);
    Ok(Steps { shown, done })
}

fn step(b: &mut Body) -> Result<(u32, Steps), DecodeError> {
    let id = b.uint(4)?;
    b.count(4)?;
    Ok((id, steps(b)?))
}

fn texts(b: &mut Body, max: usize) -> Result<Vec<String>, DecodeError> {
    (0..b.count(255)?).map(|_| b.text(max)).collect()
}

impl Journey {
    /// Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x1EAD => {
                let category = b.uint(4)?;
                let states = b.array(1, 18)?;
                b.count(4 * 18)?;
                let events = states.into_iter().map(|s| Ok((s as u8, steps(&mut b)?)));
                Self::Events(category, events.collect::<Result<_, _>>()?)
            }
            0x1EB0 => {
                let (id, steps) = step(&mut b)?;
                Self::Step(id, steps)
            }
            0x1EB2 => {
                let (id, steps) = step(&mut b)?;
                Self::EventOver(id, steps)
            }
            0x1EAF => Self::Started(b.uint(4)?),
            0x1EB4 => Self::Rewarded(b.uint(4)?),
            0x0691 => Self::GiftDone(b.uint(4)? as i32, b.uint(4)?),
            0x1B9F => {
                let (kind, page, pages) = (b.uint(1)? as u8, b.uint(4)?, b.uint(4)?);
                let (people, maps, members) =
                    (b.array(4, 255)?, b.array(4, 255)?, b.array(1, 255)?);
                let names = texts(&mut b, 48)?;
                let (titles, bodies) = (texts(&mut b, 256)?, texts(&mut b, 256)?);
                let get = |list: &[String], i| list.get(i).cloned().unwrap_or_default();
                let number = |list: &[u32], i| list.get(i).copied().unwrap_or(0);
                let rows = people.iter().enumerate().map(|(i, &person)| Advert {
                    person,
                    map: number(&maps, i),
                    members: number(&members, i) as u8,
                    name: get(&names, i),
                    title: get(&titles, i),
                    text: get(&bodies, i),
                });
                Self::Adverts {
                    kind,
                    page: page as i32,
                    pages: pages as i32,
                    rows: rows.collect(),
                }
            }
            0x1B8B => Self::Posted(b.uint(4)? as i32),
            0x1B95 => Self::Unposted(b.uint(4)? as i32),
            0x1BA9 => Self::Joined(b.uint(4)? as i32),
            0x1BAD => Self::WantsToJoin(b.uint(4)?, b.text(48)?),
            0x2288 => Self::Known(b.array(4, 130)?),
            0x2289 => Self::Learnt(b.uint(4)?),
            0x228A => Self::LookUp(b.uint(1)? as u8, b.uint(4)?),
            _ => return Ok(None),
        }))
    }

    /// From the login server. Nothing for other packets.
    pub fn parse_login(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        if opcode != 0x01F4 {
            return Ok(None);
        }
        let mut b = Body::new(packet)?;
        let (id, time) = (b.uint(4)?, b.uint(4)?);
        let (sender, text) = (b.text(0x20)?, b.text(0x200)?);
        let (items, counts) = (b.array(4, 10)?, b.array(2, 10)?);
        let items = items.into_iter().zip(counts);
        Ok(Some(Self::Gift(Gift {
            id,
            time,
            sender,
            text,
            items: items
                .filter(|(kind, _)| *kind != 0)
                .map(|(kind, count)| (kind, count as u16))
                .collect(),
        })))
    }
}

/// 0x1EAB: the list of events is closed.
pub const CLOSE_EVENTS: [u8; 2] = [0x1E, 0xAB];
/// 0x1EB1: the navigation is given up.
pub const STOP_EVENT: [u8; 2] = [0x1E, 0xB1];
/// 0x1B94: takes the own advertisement away.
pub const UNPOST: [u8; 2] = [0x1B, 0x94];

fn number(opcode: u16, n: u32) -> Vec<u8> {
    [opcode.to_be_bytes().as_slice(), &n.to_be_bytes()].concat()
}

/// 0x1EAA, and 0x1EAC while the list is open: a category, from 1.
pub fn events(category: u32, open: bool) -> Vec<u8> {
    number(if open { 0x1EAC } else { 0x1EAA }, category)
}

/// 0x1EAE: any step of the event stands for it.
pub fn start_event(step: u32) -> Vec<u8> {
    number(0x1EAE, step)
}

/// 0x1EB3
pub fn take_reward(step: u32) -> Vec<u8> {
    number(0x1EB3, step)
}

/// 0x0690: takes the items, or throws all of it away.
pub fn open_gift(gift: u32, delete: bool) -> Vec<u8> {
    [number(0x0690, gift), vec![u8::from(delete)]].concat()
}

/// 0x1B9E: `kind` from 1, `page` from 0.
pub fn adverts(kind: u8, page: i32) -> Vec<u8> {
    [&[0x1B, 0x9E, kind], page.to_be_bytes().as_slice()].concat()
}

/// 0x1B8A. Nothing if one of them is too long with its closing NUL (`0x85da30`).
pub fn post(kind: u8, title: &str, body: &str) -> Option<Vec<u8>> {
    if title.len() + 1 > 0x40 || body.len() + 1 > 0x100 {
        return None;
    }
    let mut p = vec![0x1B, 0x8A, kind];
    put_text(&mut p, title);
    put_text(&mut p, body);
    Some(p)
}

/// 0x1BA8
pub fn join(person: u32) -> Vec<u8> {
    number(0x1BA8, person)
}

/// 0x1BAE
pub fn let_join(yes: bool, person: u32, name: &str) -> Vec<u8> {
    let mut p = number(0x1BAE, yes.into());
    p.extend(person.to_be_bytes());
    put_text(&mut p, name);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    /// A packet is read, and every shorter one is refused.
    fn news(hex: &str, wanted: Journey) {
        let p = bytes(hex);
        let opcode = u16::from_be_bytes([p[0], p[1]]);
        let parse = match opcode {
            0x01F4 => Journey::parse_login,
            _ => Journey::parse,
        };
        assert_eq!(parse(opcode, &p), Ok(Some(wanted)));
        for n in 2..p.len() {
            assert!(parse(opcode, &p[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn events_and_gifts() {
        let row = |shown, done| Steps { shown, done };
        news(
            "1EAD 00000001 02 01 02 08 00000001 00000000 00000000 00000000 00000003 00000000 00000001 00000000",
            Journey::Events(1, vec![(1, row(1, 0)), (2, row(3, 1))]),
        );
        news(
            "1EB0 00989842 04 00000003 00000001 00000001 00000000",
            Journey::Step(10_000_450, row(3 | 1 << 32, 1)),
        );
        let gift = Gift {
            id: 5,
            time: 0x6600_0000,
            sender: "A".into(),
            text: "T".into(),
            items: vec![(10_000_001, 3)],
        };
        news(
            "01F4 00000005 66000000 02 4100 02 5400 02 00989681 00000000 02 0003 0000",
            Journey::Gift(gift),
        );
        assert_eq!(open_gift(5, true), bytes("0690 00000005 01"));
    }

    #[test]
    fn advertisements() {
        let advert = Advert {
            person: 7,
            map: 10_023_000,
            members: 2,
            name: "N".into(),
            title: "T".into(),
            text: "B".into(),
        };
        news(
            "1B9F 01 00000000 00000001 01 00000007 01 0098F058 01 02 01 02 4E00 01 02 5400 01 02 4200",
            Journey::Adverts {
                kind: 1,
                page: 0,
                pages: 1,
                rows: vec![advert],
            },
        );
        assert_eq!(adverts(2, 1), bytes("1B9E 02 00000001"));
        assert_eq!(post(1, "T", ""), Some(bytes("1B8A 01 02 5400 01 00")));
        assert_eq!(
            let_join(true, 7, "N"),
            bytes("1BAE 00000001 00000007 02 4E00")
        );
        assert_eq!(post(1, "T", &"b".repeat(256)), None);
    }
}
