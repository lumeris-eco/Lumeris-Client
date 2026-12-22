//! What the own character is worth, and the points it can spend.
//!
//! From eco.exe: `0x821790`, `0x821800`, `0x81f190`, `0x86f2b0`, `0x822230`, `0x821960`, `0x8217d0`, `0x85ce70`, `0x86ddc0`; senders `0x822260`
//! and `0x8216e0`.

use crate::DecodeError;
use crate::login::Body;

/// Walking; least attack with blow, slash and thrust, and most; least and most magic attack; defence in percent and added, the same
/// against magic; hits near and far, avoiding near and far; speeds of attacks and of casting.
pub type Fighting = [i16; 19];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stats {
    /// 0x0212: STR DEX INT VIT AGI MAG.
    Values {
        base: [i32; 6],
        added: [i32; 6],
        /// What one more costs.
        cost: [i32; 6],
    },
    /// 0x0217
    Fighting(Fighting),
    /// 0x0259: what would be, with HP, MP and SP, and volume and weight.
    Preview {
        fighting: Fighting,
        most: [u32; 3],
        load: [u32; 2],
    },
    /// 0x025D: a bit for each value that can go to 120.
    Higher(u8),
    /// 0x0695: points that were got as items, and all that are left.
    Extra { got: u32, left: u32 },
    /// 0x0209
    Left(u32),
    /// 0x0223: of attacks and of the defence, neutral fire water wind earth light dark.
    Elements([[i16; 7]; 2]),
    /// 0x0235, after the experience.
    Wrp(u32),
    /// 0x0FBF: blow, slash or thrust.
    Attack { actor: u32, kind: u8 },
}

/// The first of an array; zeros where it is shorter.
fn some<const N: usize>(b: &mut Body, max: usize) -> Result<[i16; N], DecodeError> {
    let mut all = [0; N];
    for (n, value) in all.iter_mut().zip(b.array(2, max)?) {
        *n = value as i16;
    }
    Ok(all)
}

impl Stats {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0212 => Self::Values {
                base: some(&mut b, 8)?.map(|n| i32::from(n as u16)),
                added: some(&mut b, 8)?.map(i32::from),
                cost: some(&mut b, 8)?.map(|n| i32::from(n as u16)),
            },
            0x0217 => Self::Fighting(some(&mut b, 19)?),
            0x0259 => {
                let fighting = some(&mut b, 19)?;
                let mut most = [0; 3];
                for (n, value) in most.iter_mut().zip(b.array(4, 3)?) {
                    *n = value;
                }
                Self::Preview {
                    fighting,
                    most,
                    load: [b.uint(4)?, b.uint(4)?],
                }
            }
            0x025D => Self::Higher(b.uint(1)? as u8),
            0x0695 => Self::Extra {
                got: b.uint(2)?,
                left: b.uint(2)?,
            },
            0x0209 => {
                b.uint(1)?;
                b.array(2, 8)?;
                Self::Left(b.uint(2)?)
            }
            0x0223 => Self::Elements([some(&mut b, 7)?, some(&mut b, 7)?]),
            0x0235 => {
                b.bytes(9)?;
                Self::Wrp(b.uint(4)?)
            }
            0x0FBF => Self::Attack {
                actor: b.uint(4)?,
                kind: b.uint(1)? as u8,
            },
            _ => return Ok(None),
        }))
    }
}

fn six(opcode: u8, values: [i32; 6]) -> Vec<u8> {
    let mut p = vec![0x02, opcode, 6];
    p.extend(values.iter().flat_map(|&n| (n as u16).to_be_bytes()));
    p
}

/// 0x0208: so many points more for each value.
pub fn spend(added: [i32; 6]) -> Vec<u8> {
    six(0x08, added)
}

/// 0x0258: what would be with these values?
pub fn preview(totals: [i32; 6]) -> Vec<u8> {
    six(0x58, totals)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    #[track_caller]
    fn parse(hex: &str, wanted: Stats) {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 2..packet.len() {
            assert!(Stats::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        assert_eq!(Stats::parse(opcode, &packet), Ok(Some(wanted)));
    }

    #[test]
    fn values_and_points() {
        parse(
            "0212 08 000A000B000C000D000E000F00000000 08 0001FFFF000000000000000000000000 08 00020002000200030003000300000000",
            Stats::Values {
                base: [10, 11, 12, 13, 14, 15],
                added: [1, -1, 0, 0, 0, 0],
                cost: [2, 2, 2, 3, 3, 3],
            },
        );
        parse("0695 0002 0005", Stats::Extra { got: 2, left: 5 });
        let mut fighting = [0; 19];
        fighting[1] = 7;
        let packet = format!(
            "0259 13 0000 0007 {} 03 00000001 00000002 00000003 00000004 00000005",
            "0000".repeat(17)
        );
        let preview = Stats::Preview {
            fighting,
            most: [1, 2, 3],
            load: [4, 5],
        };
        parse(&packet, preview);
        assert_eq!(
            spend([1, 0, 0, 2, 0, 0]),
            bytes("0208 06 0001 0000 0000 0002 0000 0000")
        );
        assert_eq!(
            super::preview([11, 10, 10, 10, 10, 10]),
            bytes("0258 06 000B 000A 000A 000A 000A 000A")
        );
    }
}
