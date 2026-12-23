//! The shops that open from the menu: for shop points (the mall), for NC points and for gold.
//!
//! From eco.exe: mall `0x86ea90`, `0x86ea70`, `0x86ea50`, `0x86e980`, `0x86e380`, `0x86e990` and `0x86e3b0`, the others `0x820dd0`,
//! `0x820db0`, `0x820d90`, `0x820cc0`, `0x820ab0`, `0x820cd0` and `0x820b10`.

use crate::DecodeError;
use crate::login::Body;

/// Places in the cart, and so the most that is bought at once.
pub const CART: usize = 10;

/// What is paid with. The mall has packets of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Money {
    Shop,
    Nc,
    Gold,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mall {
    /// 0x0640, 0x062C: a shop with its categories.
    Open {
        money: Money,
        purse: u64,
        bank: u64,
        categories: Vec<(u32, String)>,
    },
    /// 0x064F, 0x062F: articles of this category follow.
    Page(u32),
    /// 0x0650, 0x0630
    Article {
        price: u32,
        item: u32,
        about: String,
    },
    /// 0x0655
    Points(u32),
    /// 0x0633
    Bought(i32),
}

impl Mall {
    /// Nothing for packets that are not about this. The end of a page (0x0651, 0x0631) says nothing new.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let names = |b: &mut Body| -> Result<Vec<String>, DecodeError> {
            (0..b.count(255)?).map(|_| b.text(255)).collect()
        };
        Ok(Some(match opcode {
            0x0640 => {
                let purse = b.uint(4)?.into();
                let names = names(&mut b)?;
                Self::Open {
                    money: Money::Shop,
                    purse,
                    bank: 0,
                    categories: b.array(4, 255)?.into_iter().zip(names).collect(),
                }
            }
            0x062C => {
                b.uint(4)?;
                let money = match b.uint(1)? {
                    0 => Money::Gold,
                    _ => Money::Nc,
                };
                let (purse, bank) = (b.long()?, b.long()?);
                let ids = b.array(4, 255)?;
                Self::Open {
                    money,
                    purse,
                    bank,
                    categories: ids.into_iter().zip(names(&mut b)?).collect(),
                }
            }
            0x064F | 0x062F => Self::Page(b.uint(4)?),
            0x0650 | 0x0630 => Self::Article {
                price: b.uint(4)?,
                item: b.uint(4)?,
                about: b.text(0xFFFF)?.replace("$R", "\n").replace("$r", "\n"),
            },
            0x0655 => {
                b.uint(4)?;
                Self::Points(b.uint(4)?)
            }
            0x0633 => Self::Bought(b.uint(4)? as i32),
            _ => return Ok(None),
        }))
    }
}

/// 0x064A, 0x062E
pub fn ask(money: Money, category: u32) -> Vec<u8> {
    let opcode = if money == Money::Shop { 0x4A } else { 0x2E };
    [&[0x06, opcode], &category.to_be_bytes()[..]].concat()
}

/// 0x0641, 0x062D. The server opens no other one before it.
pub fn closed(money: Money) -> Vec<u8> {
    vec![0x06, if money == Money::Shop { 0x41 } else { 0x2D }]
}

/// 0x0654, 0x0632: item, count and price of each. `purse`: the shop points that the character has.
pub fn buy(money: Money, rows: &[(u32, u32, u32)], purse: u64, from_bank: bool) -> Vec<u8> {
    let rows = &rows[..rows.len().min(CART)];
    let mut p = vec![0x06, if money == Money::Shop { 0x54 } else { 0x32 }];
    let mut list = |numbers: &mut dyn Iterator<Item = u32>| {
        p.push(rows.len() as u8);
        p.extend(numbers.flat_map(u32::to_be_bytes));
    };
    list(&mut rows.iter().map(|r| r.0));
    list(&mut rows.iter().map(|r| r.1));
    if money == Money::Shop {
        list(&mut rows.iter().map(|r| r.2));
        p.extend((purse as u32).to_be_bytes());
    } else {
        p.push(from_bank.into());
    }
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

    #[test]
    fn shops_open_with_their_categories() {
        let open = |money, bank| Mall::Open {
            money,
            purse: 500,
            bank,
            categories: vec![(1, "A".into()), (2, "Bc".into())],
        };
        let lists = ("02 02 4100 03 426300", "02 00000001 00000002");
        for (packet, wanted) in [
            (
                format!("0640 000001F4 {} {}", lists.0, lists.1),
                open(Money::Shop, 0),
            ),
            (
                format!(
                    "062C 00000000 01 00000000000001F4 0000000000000009 {} {}",
                    lists.1, "02 01 41 02 4263"
                ),
                open(Money::Nc, 9),
            ),
        ] {
            let packet = bytes(&packet);
            let opcode = u16::from_be_bytes([packet[0], packet[1]]);
            assert_eq!(Mall::parse(opcode, &packet), Ok(Some(wanted)));
            for n in 2..packet.len() {
                assert!(Mall::parse(opcode, &packet[..n]).is_err(), "{n}");
            }
        }
        let article = Mall::Article {
            price: 100,
            item: 10_000_103,
            about: "x\ny".into(),
        };
        let packet = bytes("0650 00000064 009896E7 04 78245279");
        assert_eq!(Mall::parse(0x0650, &packet), Ok(Some(article)));
        assert_eq!(Mall::parse(0x0651, &[6, 0x51]), Ok(None));
    }

    #[test]
    fn what_the_client_sends() {
        let rows = [(10_000_103, 5, 100)];
        assert_eq!(
            buy(Money::Shop, &rows, 900, false),
            bytes("0654 01 009896E7 01 00000005 01 00000064 00000384")
        );
        assert_eq!(
            buy(Money::Gold, &rows, 900, true),
            bytes("0632 01 009896E7 01 00000005 01")
        );
        assert_eq!(ask(Money::Shop, 3), bytes("064A 00000003"));
        assert_eq!(ask(Money::Nc, 0), bytes("062E 00000000"));
        assert_eq!(closed(Money::Gold), bytes("062D"));
        assert_eq!(closed(Money::Shop), bytes("0641"));
    }
}
