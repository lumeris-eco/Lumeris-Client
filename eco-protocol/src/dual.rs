//! The dual job: the window to learn or change it, and its skills.
//!
//! From eco.exe: the window `0x8480c0`, the choice `0x847f40`, `0x848010` and `0x847f00`, the levels `0x821870`.

use crate::DecodeError;
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dual {
    /// 0x22CE: the window opens.
    Opens {
        /// To learn a new one instead of changing to another.
        learns: bool,
        /// Level of each series.
        levels: Vec<(u16, u8)>,
        now: u16,
        skills: Vec<u16>,
    },
    /// 0x22D1: what became of the choice. The number of the text, if something is wrong.
    Chosen { kind: i8, result: i8 },
    /// 0x22D4: level of each series.
    Levels(Vec<(u16, u8)>),
}

/// 0x22D0
pub fn choose(series: u16, skills: &[u16]) -> Vec<u8> {
    let mut packet = vec![0x22, 0xD0];
    packet.extend(series.to_be_bytes());
    packet.push(skills.len() as u8);
    packet.extend(skills.iter().flat_map(|s| s.to_be_bytes()));
    packet
}

/// 0x22CF: closed without a choice.
pub const CLOSE: [u8; 2] = [0x22, 0xCF];

fn levels(b: &mut Body) -> Result<Vec<(u16, u8)>, DecodeError> {
    let (series, levels) = (b.array(2, 12)?, b.array(1, 12)?);
    let both = series.into_iter().zip(levels);
    Ok(both.map(|(id, level)| (id as u16, level as u8)).collect())
}

impl Dual {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x22CE => Self::Opens {
                learns: b.uint(1)? == 0,
                levels: levels(&mut b)?,
                now: b.uint(2)? as u16,
                skills: b.array(2, 10)?.into_iter().map(|s| s as u16).collect(),
            },
            0x22D1 => Self::Chosen {
                kind: b.uint(1)? as i8,
                result: b.uint(1)? as i8,
            },
            0x22D4 => Self::Levels(levels(&mut b)?),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens() {
        let mut packet = vec![0x22, 0xCE, 1, 2, 0, 1, 0, 5, 2, 30, 0, 0, 1, 2];
        packet.extend([8, 0x43, 0, 100]);
        // Lumeris puts zeros behind.
        packet.extend([0; 40]);
        let opens = Dual::Opens {
            learns: false,
            levels: vec![(1, 30), (5, 0)],
            now: 1,
            skills: vec![2115, 100],
        };
        assert_eq!(Dual::parse(0x22CE, &packet), Ok(Some(opens)));
        assert!(Dual::parse(0x22CE, &packet[..12]).is_err());
        assert_eq!(choose(5, &[100]), [0x22, 0xD0, 0, 5, 1, 0, 100]);
        let refused = Dual::Chosen {
            kind: 0,
            result: -2,
        };
        let parsed = Dual::parse(0x22D1, &[0x22, 0xD1, 0, 0xFE]);
        assert_eq!(parsed, Ok(Some(refused)));
    }
}
