//! Buying and selling at an NPC, the warehouse, and handing items over.
//!
//! From eco.exe: shops `0x8280bf`, `0x867bd0`, `0x867ce0`, `0x867a00`, `0x867d60` and `0x867b20`, warehouse `0x86efe0`, `0x86efb0`,
//! `0x86ef90`, `0x86f010`, `0x86ebc0` and `0x810870`, trade `0x7fcee0`, `0x7fd670`, `0x7fcfe0`, `0x7fd170` and `0x7fc5f0`.

use crate::DecodeError;
use crate::item::{Item, parse_item};
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goods {
    /// 0x0601: these kinds of items are sold, for `rate` thousandths of their price.
    Buy {
        rate: u32,
        kinds: Vec<u32>,
        /// What the character has of what is paid with, unless that is gold.
        money: u64,
        bank: u64,
        /// Gold, CP, ecoin or abyss matter.
        currency: u8,
    },
    /// 0x0603: the shop takes what costs `limit` at most.
    Sell {
        rate: u32,
        limit: u32,
        bank: u64,
    },
    /// 0x09F6: a warehouse opens; its items follow.
    Store {
        place: u32,
        /// How many kinds fit, and from which place on nothing can be used.
        limit: u32,
        most: u32,
        /// A bit for each of its pages that can be used.
        pages: u32,
        bank: u64,
    },
    /// 0x09F8
    Stored(Box<Item>),
    /// 0x09F9
    AllStored,
    /// 0x09FB, 0x09FD: 0 is well.
    TakenOut(i32),
    PutIn(i32),
    /// 0x0A00, 0x0A02
    Bank(u64),
    /// 0x0A0F: a trade with a player or an NPC.
    Trade {
        name: String,
        npc: bool,
    },
    /// 0x0A19: whether it can be agreed to, and carried out.
    TradeState {
        agree: bool,
        exchange: bool,
    },
    /// 0x0A20: the other one offers something else, which follows.
    TradeClear,
    /// 0x0A1E
    TradeItem(Box<Item>),
    /// 0x0A1F
    TradeGold(u64),
    /// 0x0A17
    TradeRefused(i8),
    /// 0x0A1C
    TradeOver,
}

fn item(b: &mut Body) -> Result<Box<Item>, DecodeError> {
    let length = b.count(512)?;
    Ok(Box::new(parse_item(b.bytes(length)?)?))
}

impl Goods {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0601 => Self::Buy {
                rate: b.uint(4)?,
                // The client does not open a shop with more.
                kinds: b.array(4, 13)?,
                money: b.long()?,
                bank: b.long()?,
                currency: b.uint(1)? as u8,
            },
            0x0603 => Self::Sell {
                rate: b.uint(4)?,
                limit: b.uint(4)?,
                bank: b.long()?,
            },
            0x09F6 => {
                let place = b.uint(4)?;
                b.uint(4)?;
                Self::Store {
                    place,
                    limit: b.uint(4)?,
                    most: b.uint(4)?,
                    pages: b.uint(4)?,
                    bank: b.long()?,
                }
            }
            0x09F8 => Self::Stored(item(&mut b)?),
            0x09F9 => Self::AllStored,
            0x09FB => Self::TakenOut(b.uint(4)? as i32),
            0x09FD => Self::PutIn(b.uint(4)? as i32),
            0x0A00 | 0x0A02 => Self::Bank(b.long()?),
            0x0A0F => Self::Trade {
                name: b.text(64)?,
                npc: b.uint(4)? != 0,
            },
            0x0A19 => {
                let mut allowed = || Ok(b.array(1, 2)?.first() == Some(&0));
                Self::TradeState {
                    agree: allowed()?,
                    exchange: allowed()?,
                }
            }
            0x0A20 => Self::TradeClear,
            0x0A1E => Self::TradeItem(item(&mut b)?),
            0x0A1F => Self::TradeGold(b.long()?),
            0x0A17 => Self::TradeRefused(b.uint(1)? as i8),
            0x0A1C => Self::TradeOver,
            _ => return Ok(None),
        }))
    }
}

/// Item ids or numbers, and how many of each.
fn list(opcode: u16, rows: &[(u32, u32)], width: usize) -> Vec<u8> {
    let count = rows.len().min(100);
    let rows = &rows[..count];
    let mut p = opcode.to_be_bytes().to_vec();
    p.push(count as u8);
    p.extend(rows.iter().flat_map(|(id, _)| id.to_be_bytes()));
    p.push(count as u8);
    p.extend(
        rows.iter()
            .flat_map(|(_, n)| n.to_be_bytes().into_iter().skip(4 - width)),
    );
    p
}

/// 0x0602: kinds of items and how many. They go in the bag.
pub fn buy(rows: &[(u32, u32)], from_bank: bool) -> Vec<u8> {
    let mut p = list(0x0602, rows, 4);
    p.extend([from_bank.into(), crate::item::BODY]);
    p
}

/// 0x0604: own items and how many.
pub fn sell(rows: &[(u32, u32)], to_bank: bool) -> Vec<u8> {
    let mut p = list(0x0604, rows, 4);
    p.push(to_bank.into());
    p
}

/// 0x0605: the script waits for this.
pub const SHOP_CLOSED: [u8; 2] = [0x06, 0x05];
/// 0x09F7
pub const STORE_CLOSED: [u8; 2] = [0x09, 0xF7];

fn move_some(opcode: u8, item: u32, count: u16) -> Vec<u8> {
    [
        &[0x09, opcode],
        &item.to_be_bytes()[..],
        &count.to_be_bytes(),
    ]
    .concat()
}

/// 0x09FA
pub fn take_out(item: u32, count: u16) -> Vec<u8> {
    move_some(0xFA, item, count)
}

/// 0x09FC
pub fn put_in(item: u32, count: u16) -> Vec<u8> {
    move_some(0xFC, item, count)
}

/// 0x09FE
pub fn turn_to(place: u32) -> Vec<u8> {
    [&[0x09, 0xFE], &place.to_be_bytes()[..]].concat()
}

/// 0x09FF, and 0x0A01 to get it back.
pub fn deposit(gold: u64) -> Vec<u8> {
    [&[0x09, 0xFF], &gold.to_be_bytes()[..]].concat()
}

pub fn withdraw(gold: u64) -> Vec<u8> {
    [&[0x0A, 0x01], &gold.to_be_bytes()[..]].concat()
}

/// 0x0A1B: own items and how many, and gold.
pub fn offer(rows: &[(u32, u32)], gold: u64) -> Vec<u8> {
    let mut p = list(0x0A1B, rows, 2);
    p.extend(gold.to_be_bytes());
    p
}

/// 0x0A14: to what is offered now.
pub fn agree(yes: bool) -> Vec<u8> {
    vec![0x0A, 0x14, yes.into()]
}

/// 0x0A15
pub const EXCHANGE: [u8; 3] = [0x0A, 0x15, 1];
/// 0x0A16
pub const LEAVE_TRADE: [u8; 2] = [0x0A, 0x16];

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    #[track_caller]
    fn parse(hex: &str, wanted: Goods) {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 2..packet.len() {
            assert!(Goods::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        assert_eq!(Goods::parse(opcode, &packet), Ok(Some(wanted)));
    }

    #[test]
    fn shops_and_the_warehouse_open() {
        parse(
            "0601 000003E8 01 009896E7 0000000000001388 0000000000000000 00",
            Goods::Buy {
                rate: 1000,
                kinds: vec![10_000_103],
                money: 5000,
                bank: 0,
                currency: 0,
            },
        );
        parse(
            "0603 00000064 000F4240 0000000000000000",
            Goods::Sell {
                rate: 100,
                limit: 1_000_000,
                bank: 0,
            },
        );
        parse(
            "09F6 00000064 00000002 0000012C 0000012C 00000003 0000000000000007",
            Goods::Store {
                place: 100,
                limit: 300,
                most: 300,
                pages: 3,
                bank: 7,
            },
        );
        parse("09FB FFFFFFFE", Goods::TakenOut(-2));
        let trade = Goods::Trade {
            name: "B".into(),
            npc: true,
        };
        parse("0A0F 02 4200 00000001", trade);
        let state = Goods::TradeState {
            agree: true,
            exchange: false,
        };
        parse("0A19 01 00 01 FF", state);
        // Too many goods open nothing.
        let mut many = bytes("0601 000003E8 0E");
        many.extend([0; 14 * 4 + 17]);
        assert!(Goods::parse(0x0601, &many).is_err());
    }

    #[test]
    fn what_the_client_sends() {
        assert_eq!(
            buy(&[(10_000_103, 5)], false),
            bytes("0602 01 009896E7 01 00000005 00 02")
        );
        assert_eq!(
            sell(&[(7, 3)], false),
            bytes("0604 01 00000007 01 00000003 00")
        );
        assert_eq!(take_out(42, 10), bytes("09FA 0000002A 000A"));
        assert_eq!(
            offer(&[(5, 1), (6, 3)], 100),
            bytes("0A1B 02 00000005 00000006 02 0001 0003 0000000000000064")
        );
        assert_eq!(turn_to(110), bytes("09FE 0000006E"));
        assert_eq!(deposit(1), bytes("09FF 0000000000000001"));
    }
}
