//! Shops of players and of golems, and what a golem brings home.
//!
//! From eco.exe: players `0x868d80`, `0x869280`, `0x8699b0`, `0x869740`, `0x869710`, `0x869100`, `0x869350` and `0x8696f0`, golems `0x81d5d0`, `0x8525e0`,
//! `0x704af0`, `0x705160`, `0x853180`, `0x852eb0`, `0x852d30`, `0x6fed60`, `0x6ffb00`, `0x70a570`, `0x6f96a0` and `0x853030`; what is sent `0x7e7050`,
//! `0x7e6ea0`, `0x70a680`, `0x70a760`, `0x6fe7b0`, `0x6febb0` and `0x70dff0`.

use crate::DecodeError;
use crate::item::{BODY, Item, parse_item};
use crate::login::{Body, put_text};
use crate::map::Spot;

/// The most kinds of goods in a shop, and the most of one kind.
pub const KINDS: usize = 100;
pub const MOST: u16 = 999;

/// Number of an item, how many, and the price of one; below 0 it is only shown.
pub type Row = (u32, u16, i64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stall {
    /// An answer that is only a number, with the opcode it came with.
    Answer(u16, i32),

    /// 0x1914: the shop of this actor opens; its goods follow, up to 0x1919.
    Opens(u32),
    /// 0x1918
    Goods(Box<Item>),
    /// 0x1919
    Ready,
    /// 0x1916: the shop closes.
    Closes(i32),
    /// 0x191C: so many of this item are left. 0x191D: none.
    Left(u32, u16),
    /// 0x190B: the own shop can be set up.
    SetUp { result: i32, title: String },
    /// 0x190F: number and price of an own item in the own shop.
    Own(Row),

    /// 0x17D4
    Golem(Box<Golem>),
    /// 0x17FE: what the golem sells follows.
    GolemOpens(u32),
    /// 0x1801
    GolemGoods(Box<Item>),
    /// 0x1824: what the golem buys follows.
    GolemBuys(u32),
    /// 0x1826: kinds of items instead of their numbers, and what the golem can spend.
    Wanted(Vec<Row>, u64),
    /// 0x1829: so many of this kind are still wanted.
    StillWanted(u32, u16),
    /// 0x1805, and 0x182E for a golem that buys: gold, and kinds of items with their numbers.
    Results {
        bought: bool,
        gold: u64,
        rows: Vec<(u32, u16)>,
    },
    /// 0x17DF: what the own golem is to do.
    Order { result: i8, job: u8 },
    /// 0x17E9, and 0x181B with a limit for one that buys. `golem` is the number of its item.
    GolemSetUp {
        buys: bool,
        result: i8,
        golem: u32,
        limit: u64,
        title: String,
    },
    /// 0x181F: what the own golem buys, by the numbers of samples.
    GolemWants(Vec<Row>),
    /// 0x17F3: what the golem has gathered follows, up to 0x17F7.
    Home { result: i8, title: String },
    /// 0x17F6
    HomeItem(Box<Item>),
    /// 0x17F7
    HomeReady,
}

/// A golem that stands or walks while its owner is away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Golem {
    pub pict: u32,
    pub actor: u32,
    pub spot: Spot,
    pub speed: i16,
    /// 0 sells, 1 buys, the others gather.
    pub job: u8,
    pub name: String,
    pub title: String,
}

fn item(b: &mut Body) -> Result<Box<Item>, DecodeError> {
    let length = b.count(512)?;
    Ok(Box::new(parse_item(b.bytes(length)?)?))
}

/// Numbers, how many of each, and their prices.
fn rows(b: &mut Body) -> Result<Vec<Row>, DecodeError> {
    let (ids, counts) = (b.array(4, KINDS)?, b.array(2, KINDS)?);
    let prices = (0..b.count(KINDS)?).map(|_| b.long());
    let prices = prices.collect::<Result<Vec<_>, _>>()?;
    let rows = ids.into_iter().zip(counts).zip(prices);
    Ok(rows
        .map(|((id, n), price)| (id, n as u16, price as i64))
        .collect())
}

impl Stall {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x1901 | 0x191B | 0x190E | 0x17F9 => Self::Answer(opcode, b.uint(4)? as i32),
            0x17FD | 0x1804 | 0x1828 | 0x17EC | 0x181E => {
                Self::Answer(opcode, i32::from(b.uint(1)? as i8))
            }
            0x1914 => Self::Opens(b.uint(4)?),
            0x1918 => Self::Goods(item(&mut b)?),
            0x1919 => Self::Ready,
            0x1916 => Self::Closes(b.uint(4)? as i32),
            0x191C => Self::Left(b.uint(4)?, b.uint(2)? as u16),
            0x191D => Self::Left(b.uint(4)?, 0),
            0x190B => Self::SetUp {
                result: b.uint(4)? as i32,
                title: b.text(512)?,
            },
            0x190F => Self::Own((b.uint(4)?, b.uint(2)? as u16, b.long()? as i64)),
            0x17D4 => {
                let (pict, actor) = (b.uint(4)?, b.uint(4)?);
                let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
                let speed = b.uint(2)? as i16;
                let direction = b.uint(1)? as u8;
                b.uint(4)?;
                Self::Golem(Box::new(Golem {
                    pict,
                    actor,
                    spot: Spot { cell, direction },
                    speed,
                    job: b.uint(1)? as u8,
                    name: b.text(32)?,
                    title: b.text(512)?,
                }))
            }
            0x17FE => Self::GolemOpens(b.uint(4)?),
            0x1801 => Self::GolemGoods(item(&mut b)?),
            0x1824 => Self::GolemBuys(b.uint(4)?),
            0x1826 => Self::Wanted(rows(&mut b)?, b.long()?),
            0x1829 => Self::StillWanted(b.uint(4)?, b.uint(2)? as u16),
            0x1805 | 0x182E => {
                b.uint(4)?;
                let gold = b.long()?;
                let (kinds, counts) = (b.array(4, KINDS)?, b.array(2, KINDS)?);
                let counts = counts.into_iter().map(|n| n as u16);
                Self::Results {
                    bought: opcode == 0x182E,
                    gold,
                    rows: kinds.into_iter().zip(counts).collect(),
                }
            }
            0x17DF => Self::Order {
                result: b.uint(1)? as i8,
                job: b.uint(1)? as u8,
            },
            0x17E9 | 0x181B => {
                let buys = opcode == 0x181B;
                Self::GolemSetUp {
                    buys,
                    result: b.uint(1)? as i8,
                    golem: b.uint(4)?,
                    limit: if buys { b.long()? } else { 0 },
                    title: b.text(512)?,
                }
            }
            0x181F => Self::GolemWants(rows(&mut b)?),
            0x17F3 => {
                let result = b.uint(1)? as i8;
                b.uint(4)?;
                Self::Home {
                    result,
                    title: b.text(256)?,
                }
            }
            0x17F6 => Self::HomeItem(item(&mut b)?),
            0x17F7 => Self::HomeReady,
            _ => return Ok(None),
        }))
    }
}

fn asks(opcode: u16, number: u32) -> Vec<u8> {
    [&opcode.to_be_bytes()[..], &number.to_be_bytes()].concat()
}

/// 0x1900: opens the shop of a player.
pub fn visit(actor: u32) -> Vec<u8> {
    asks(0x1900, actor)
}

/// 0x17FC: the same for a golem.
pub fn visit_golem(actor: u32) -> Vec<u8> {
    asks(0x17FC, actor)
}

/// 0x1915
pub const LEFT: [u8; 2] = [0x19, 0x15];
/// 0x17FF
pub const LEFT_GOLEM: [u8; 2] = [0x17, 0xFF];
/// 0x1825
pub const LEFT_BUYER: [u8; 2] = [0x18, 0x25];
/// 0x190A: asks to set up the own shop.
pub const SET_UP: [u8; 2] = [0x19, 0x0A];
/// 0x190C, 0x17EA and 0x181C: the window for that is closed.
pub const SET_UP_CLOSED: [u8; 2] = [0x19, 0x0C];
pub const SELLING_CLOSED: [u8; 2] = [0x17, 0xEA];
pub const BUYING_CLOSED: [u8; 2] = [0x18, 0x1C];
/// 0x17E8, 0x181A and 0x17F2: what the own golem sells, buys and has gathered.
pub const GOLEM_SELLS: [u8; 2] = [0x17, 0xE8];
pub const GOLEM_BUYS: [u8; 2] = [0x18, 0x1A];
pub const GOLEM_HOME: [u8; 2] = [0x17, 0xF2];

/// The length of a list and what is in it.
fn list(p: &mut Vec<u8>, count: usize, values: impl Iterator<Item = u64>, width: usize) {
    p.push(count as u8);
    p.extend(values.flat_map(|n| n.to_be_bytes().into_iter().skip(8 - width)));
}

/// None if there is too much of something, as in the client.
fn listed(p: &mut Vec<u8>, rows: &[Row], priced: bool) -> Option<()> {
    if rows.len() > KINDS {
        return None;
    }
    list(p, rows.len(), rows.iter().map(|r| r.0.into()), 4);
    list(p, rows.len(), rows.iter().map(|r| r.1.into()), 2);
    if priced {
        list(p, rows.len(), rows.iter().map(|r| r.2 as u64), 8);
    }
    Some(())
}

/// A title. The client gives it so many bytes, and one that does not fit comes out empty, without even its NUL (`0x9b46f0`).
fn put_title(p: &mut Vec<u8>, title: &str, room: usize) {
    match title.len() < room {
        true => put_text(p, title),
        false => p.push(0),
    }
}

/// 0x191A to a player and 0x1803 to a golem: items of the shop and how many. The last number is the page they are on.
pub fn buy(golem: bool, seller: u32, rows: &[Row]) -> Option<Vec<u8>> {
    let mut p = asks(if golem { 0x1803 } else { 0x191A }, seller);
    listed(&mut p, rows, false)?;
    p.push(BODY);
    Some(p)
}

/// 0x190D for the own shop and 0x17EB for a golem that sells: a number of 0 takes an item out. The last two are the kind of the
/// shop and whether it is in the catalogue.
/// TODO: always 0, add them with the catalogue, which Lumeris has not got.
pub fn set_up(golem: bool, rows: &[Row], title: &str) -> Option<Vec<u8>> {
    // `0x818d10` and `0x81ae60`
    let (mut p, room) = match golem {
        true => (vec![0x17, 0xEB], 0x100),
        false => (vec![0x19, 0x0D], 0x200),
    };
    listed(&mut p, rows, true)?;
    put_title(&mut p, title, room);
    p.extend([0, 0]);
    Some(p)
}

/// 0x181D: what a golem buys, and for how much at most.
pub fn set_up_buying(rows: &[Row], limit: u64, title: &str) -> Option<Vec<u8>> {
    let mut p = vec![0x18, 0x1D];
    listed(&mut p, rows, true)?;
    p.extend(limit.to_be_bytes());
    // `0x818c70`
    put_title(&mut p, title, 0x100);
    p.extend([0, 0]);
    Some(p)
}

/// 0x1827: to a golem that buys. Each row comes with the kind of its item.
pub fn sell(golem: u32, rows: &[(u32, Row)]) -> Option<Vec<u8>> {
    let mut p = asks(0x1827, golem);
    list(&mut p, rows.len(), rows.iter().map(|r| r.0.into()), 4);
    let rows: Vec<_> = rows.iter().map(|r| r.1).collect();
    listed(&mut p, &rows, true)?;
    Some(p)
}

/// 0x17F8: takes something out of what the golem has gathered, to the first page of the bag. The pages count from 0 here only.
pub fn take_home(item: u32, count: u16) -> Vec<u8> {
    let mut p = asks(0x17F8, item);
    p.extend(count.to_be_bytes());
    p.push(0);
    p
}

/// 0x17F4: what is written on the golem. The client sends this however the window closes.
pub fn close_home(title: &str) -> Vec<u8> {
    let mut p = vec![0x17, 0xF4];
    // `0x818b70`
    put_title(&mut p, title, 0x100);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<_> = hex.chars().filter(|c| !c.is_whitespace()).collect();
        let pairs = digits.chunks(2).map(|d| d.iter().collect::<String>());
        pairs.map(|d| u8::from_str_radix(&d, 16).unwrap()).collect()
    }

    fn heard(hex: &str, wanted: Stall) {
        let p = bytes(hex);
        let opcode = u16::from_be_bytes([p[0], p[1]]);
        assert_eq!(Stall::parse(opcode, &p), Ok(Some(wanted)));
        for n in 0..p.len() {
            assert!(
                n == 2 && p.len() == 2 || Stall::parse(opcode, &p[..n]).is_err(),
                "{hex} {n}"
            );
        }
    }

    #[test]
    fn shops_of_players() {
        heard("191B FFFFFFF9", Stall::Answer(0x191B, -7));
        heard("191C 00000005 0003", Stall::Left(5, 3));
        let title = "S".to_owned();
        heard("190B 00000000 02 5300", Stall::SetUp { result: 0, title });
        heard(
            "190F 00000020 0003 00000000000001F4",
            Stall::Own((32, 3, 500)),
        );
        heard(
            "190F 00000020 0003 FFFFFFFFFFFFFFFF",
            Stall::Own((32, 3, -1)),
        );
        heard("1919", Stall::Ready);

        assert_eq!(visit(10_001), bytes("1900 00002711"));
        let rows = [(5, 1, 7), (9, 10, 7)];
        let packet = bytes("191A 00002711 02 00000005 00000009 02 0001 000A 02");
        assert_eq!(buy(false, 10_001, &rows), Some(packet));
        let packet = bytes("190D 01 00000005 01 0003 01 00000000000003E8 03 486900 00 00");
        assert_eq!(set_up(false, &[(5, 3, 1000)], "Hi"), Some(packet));
        assert_eq!(set_up(false, &[(5, 3, -1)], "").unwrap()[11..19], [255; 8]);
        assert_eq!(set_up(false, &[(5, 3, 1); 101], "Hi"), None);
        // The length takes more bytes, and what is too long for a golem is empty.
        let long = "x".repeat(270);
        assert_eq!(
            set_up(false, &[], &long).unwrap()[5..10],
            [0xFD, 0, 0, 1, 15]
        );
        assert_eq!(
            set_up(true, &[], &long),
            Some(bytes("17EB 00 00 00 00 0000"))
        );
        assert_eq!(close_home(&long), bytes("17F4 00"));
        assert_eq!(close_home(&long[..255]).len(), 2 + 5 + 256);
    }

    #[test]
    fn shops_of_golems() {
        let golem = Golem {
            pict: 7,
            actor: 0x100,
            spot: Spot {
                cell: (3, 4),
                direction: 2,
            },
            speed: 410,
            job: 1,
            name: "A".into(),
            title: "T".into(),
        };
        let packet = "17D4 00000007 00000100 03 04 019A 02 00000100 01 02 4100 02 5400";
        heard(packet, Stall::Golem(Box::new(golem)));
        let rows = vec![(100, 2, 30), (0, 0, 0)];
        let packet = "1826 02 00000064 00000000 02 0002 0000 02 000000000000001E 0000000000000000 0000000000000050";
        heard(packet, Stall::Wanted(rows, 80));
        let results = Stall::Results {
            bought: false,
            gold: 1 << 32,
            rows: vec![(100, 2)],
        };
        heard(
            "1805 00000000 0000000100000000 01 00000064 01 0002",
            results,
        );
        let set_up = Stall::GolemSetUp {
            buys: true,
            result: 0,
            golem: 9,
            limit: 80,
            title: "T".into(),
        };
        heard("181B 00 00000009 0000000000000050 02 5400", set_up);
        heard(
            "17DF 00 FF",
            Stall::Order {
                result: 0,
                job: 255,
            },
        );

        let packet = bytes("1827 00000100 01 00000064 01 00000005 01 0002 01 000000000000001E");
        assert_eq!(sell(0x100, &[(100, (5, 2, 30))]), Some(packet));
        let packet =
            bytes("181D 01 00000005 01 0002 01 000000000000001E 0000000000000050 02 5400 00 00");
        assert_eq!(set_up_buying(&[(5, 2, 30)], 80, "T"), Some(packet));
        assert_eq!(take_home(5, 2), bytes("17F8 00000005 0002 00"));
        assert_eq!(close_home("T"), bytes("17F4 02 5400"));
    }
}
