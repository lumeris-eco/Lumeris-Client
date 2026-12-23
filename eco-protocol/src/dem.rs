//! DEM: change of form, parts, cost limit, the panel for chips, and the shop for chips.
//!
//! From eco.exe: form `0x817970` and `0x846b70`, parts `0x846ed0`, cost limit `0x846920` and `0x8469d0`, chips `0x846f90`, `0x847020`,
//! `0x847060` and `0x8471d0`, shop `0x820570`, `0x820550`, `0x820450` and `0x820230`.

use crate::DecodeError;
use crate::login::Body;

/// Cells of a page of the panel.
pub const CELLS: usize = 81;
/// The most categories of the shop (`0x69dca0`).
const CATEGORIES: usize = 33;

/// A line of the shop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Experience and job experience that it costs.
    pub costs: [u32; 2],
    pub item: u32,
    pub about: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dem {
    /// 0x1E7E: the result, below 0 if it failed. None: Lumeris sends the form that it is now instead.
    Form(Option<i8>),
    /// 0x1E82
    Parts,
    /// 0x1E5A: EP that are in, and that are still needed.
    CostLimit([i32; 2]),
    /// 0x1E5D, which comes with everything about the character too.
    CostLimitIs { result: i8, ep: [i32; 2], cl: i32 },
    /// 0x1E46: a new panel. The two pages that are paid for.
    Panel { cl: i32, paid: [bool; 2] },
    /// 0x1E4A: chip and number of each cell.
    Page { page: u8, cells: Vec<(u16, u16)> },
    /// 0x1E4B
    PanelOpens,
    /// 0x1E4D: `engaged` are the cells of the new tasks.
    Edits {
        page: u8,
        result: i8,
        engaged: Vec<u8>,
    },
    /// 0x1E4F
    Fixed { page: u8, result: i8 },
    /// 0x0636
    Shop(Vec<(u32, String)>),
    /// 0x0639
    Category(u32),
    /// 0x063A
    Offer(Offer),
    /// 0x063B
    Offered,
    /// 0x063D
    Refused(i32),
    /// 0x0235 with whole numbers: own experience, and that of the job.
    Experience([u32; 2]),
}

/// 0x1E7D: 0 is a person, 1 a machine.
pub fn change_form(form: u8) -> Vec<u8> {
    vec![0x1E, 0x7D, form]
}

/// 0x1E87 and 0x1E88: an item as a part of the body.
pub fn part(item: u32, on: bool) -> Vec<u8> {
    let opcode = [0x1E, if on { 0x87 } else { 0x88 }];
    [&opcode, &item.to_be_bytes()[..]].concat()
}

/// 0x1E83, 0x1E5B, 0x1E47, 0x0637: a window was closed.
pub const PARTS_CLOSED: [u8; 2] = [0x1E, 0x83];
pub const COST_LIMIT_CLOSED: [u8; 2] = [0x1E, 0x5B];
pub const PANEL_CLOSED: [u8; 2] = [0x1E, 0x47];
pub const SHOP_CLOSED: [u8; 2] = [0x06, 0x37];

/// 0x1E5C: EP for the cost limit.
pub fn raise_cost_limit(ep: u16) -> Vec<u8> {
    [&[0x1E, 0x5C], &ep.to_be_bytes()[..]].concat()
}

/// 0x1E4C: changes a page of the panel, of 0..=7. The original writes 100 and 101 for the last two, which Lumeris does
/// not know.
pub fn edit_page(page: u8) -> Vec<u8> {
    vec![0x1E, 0x4C, page]
}

/// 0x1E4E: how a page is now. Chip and number of each cell.
pub fn fix_page(page: u8, cells: &[(u16, u16); CELLS]) -> Vec<u8> {
    let mut packet = vec![0x1E, 0x4E, page, CELLS as u8];
    packet.extend(cells.iter().flat_map(|(chip, _)| chip.to_be_bytes()));
    packet.push(CELLS as u8);
    packet.extend(cells.iter().flat_map(|(_, count)| count.to_be_bytes()));
    packet
}

/// 0x0638: what there is of a category.
pub fn ask_category(category: u32) -> Vec<u8> {
    [&[0x06, 0x38], &category.to_be_bytes()[..]].concat()
}

/// 0x063C: item and number.
pub fn buy(items: &[(u32, u32)]) -> Vec<u8> {
    let mut packet = vec![0x06, 0x3C, items.len() as u8];
    packet.extend(items.iter().flat_map(|(item, _)| item.to_be_bytes()));
    packet.push(items.len() as u8);
    packet.extend(items.iter().flat_map(|(_, count)| count.to_be_bytes()));
    packet
}

impl Dem {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let signed = |b: &mut Body| Ok(i32::from(b.uint(2)? as i16));
        Ok(Some(match opcode {
            0x1E7E => {
                let result = b.uint(1)? as i8;
                Self::Form((packet.len() > 3).then_some(result))
            }
            0x1E82 => Self::Parts,
            0x1E5A => Self::CostLimit([signed(&mut b)?, signed(&mut b)?]),
            0x1E5D => Self::CostLimitIs {
                result: b.uint(1)? as i8,
                ep: [signed(&mut b)?, signed(&mut b)?],
                cl: signed(&mut b)?,
            },
            0x1E46 => Self::Panel {
                cl: signed(&mut b)?,
                paid: [b.uint(1)? != 0, b.uint(1)? != 0],
            },
            0x1E4A => {
                let page = match b.uint(1)? as u8 {
                    page @ (100 | 101) => page - 94,
                    page => page,
                };
                let chips = b.array(2, CELLS)?;
                // The original wants the numbers too, which Lumeris does not send.
                let counts = b.array(2, CELLS).unwrap_or_default();
                let count = |i: usize| counts.get(i).map_or(1, |n| *n as u16);
                let cells = chips.iter().enumerate();
                Self::Page {
                    page,
                    cells: cells.map(|(i, chip)| (*chip as u16, count(i))).collect(),
                }
            }
            0x1E4B => Self::PanelOpens,
            0x1E4D => {
                let (page, result) = (b.uint(1)? as u8, b.uint(1)? as i8);
                // The original does not read these, so that it only knows the new cells the next time.
                let engaged = b.bytes(2).unwrap_or_default().iter();
                Self::Edits {
                    page,
                    result,
                    engaged: engaged.filter_map(|cell| cell.checked_sub(1)).collect(),
                }
            }
            0x1E4F => Self::Fixed {
                page: b.uint(1)? as u8,
                result: b.uint(1)? as i8,
            },
            0x0636 => {
                let ids = b.array(4, 64)?;
                let names = (0..b.count(64)?).map(|_| b.text(127));
                let names: Vec<_> = names.collect::<Result<_, _>>()?;
                Self::Shop(ids.into_iter().zip(names).take(CATEGORIES).collect())
            }
            0x0639 => Self::Category(b.uint(4)?),
            0x063A => Self::Offer(Offer {
                costs: [b.uint(4)?, b.uint(4)?],
                item: b.uint(4)?,
                about: b.text(256)?,
            }),
            0x063B => Self::Offered,
            0x063D => Self::Refused(b.uint(4)? as i32),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_packets_of_lumeris() {
        assert_eq!(
            Dem::parse(0x1E7E, &[0x1E, 0x7E, 1]),
            Ok(Some(Dem::Form(None)))
        );
        let failed = Dem::parse(0x1E7E, &[0x1E, 0x7E, 0xFE, 0]);
        assert_eq!(failed, Ok(Some(Dem::Form(Some(-2)))));

        let mut page = vec![0x1E, 0x4A, 101, 81];
        page.extend([0; 162]);
        page[4 + 2 * 10..][..2].copy_from_slice(&10_000_u16.to_be_bytes());
        let Ok(Some(Dem::Page { page: 7, cells })) = Dem::parse(0x1E4A, &page) else {
            panic!("no page");
        };
        assert_eq!(
            (cells.len(), cells[10], cells[11]),
            (81, (10_000, 1), (0, 1))
        );
        page.push(81);
        page.extend([0, 3].repeat(81));
        let Ok(Some(Dem::Page { cells, .. })) = Dem::parse(0x1E4A, &page) else {
            panic!("no page");
        };
        assert_eq!(cells[10], (10_000, 3));

        let edits = |rest: &[u8]| Dem::parse(0x1E4D, &[&[0x1E, 0x4D, 2, 0], rest].concat());
        let engaged = |cells: &[u8]| {
            Ok(Some(Dem::Edits {
                page: 2,
                result: 0,
                engaged: cells.to_vec(),
            }))
        };
        assert_eq!(edits(&[]), engaged(&[]));
        assert_eq!(edits(&[0, 41]), engaged(&[40]));
    }

    #[test]
    fn what_is_sent() {
        let mut cells = [(0, 0); CELLS];
        cells[80] = (0x1234, 2);
        let packet = fix_page(6, &cells);
        assert_eq!(
            (packet.len(), &packet[..4]),
            (329, &[0x1E, 0x4E, 6, 81][..])
        );
        assert_eq!((&packet[164..167], packet[328]), (&[0x12, 0x34, 81][..], 2));
        let bought = [0x06, 0x3C, 1, 0, 0, 0, 7, 1, 0, 0, 0, 9];
        assert_eq!(buy(&[(7, 9)]), bought);
        assert_eq!(part(1, true), [0x1E, 0x87, 0, 0, 0, 1]);
    }

    #[test]
    fn the_shop() {
        let mut packet = vec![0x06, 0x3A];
        for n in [100_u32, 0, 24_050_000] {
            packet.extend(n.to_be_bytes());
        }
        packet.extend(b"\x02Hi");
        let offer = Offer {
            costs: [100, 0],
            item: 24_050_000,
            about: "Hi".into(),
        };
        assert_eq!(Dem::parse(0x063A, &packet), Ok(Some(Dem::Offer(offer))));
        let categories = [0x06, 0x36, 1, 0, 0, 0, 9, 1, 1, b'A'];
        let shop = Dem::Shop(vec![(9, "A".into())]);
        assert_eq!(Dem::parse(0x0636, &categories), Ok(Some(shop)));
    }
}
