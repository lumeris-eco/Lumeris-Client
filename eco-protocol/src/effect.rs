//! Effects that the map server starts. From eco.exe: on someone or a cell `0x848240` and `0x885780`, stopping them
//! `0x848200`, zones `0x868d00` and `0x868d70`, levels `0x85ce70`.

use crate::DecodeError;
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// 0x0600
    Show {
        /// None: on the cell.
        actor: Option<u32>,
        effect: u32,
        /// To stop it with, if it starts over at its end.
        key: Option<u32>,
        cell: Option<(u8, u8)>,
        height: i16,
        /// 10 is normal.
        speed: u32,
        loud: bool,
        /// None: as its file says.
        looped: Option<bool>,
        /// It waits for the script.
        waits: bool,
    },
    /// 0x0620. None is any.
    Hide {
        effect: Option<u32>,
        key: Option<u32>,
        waits: bool,
    },
    /// 0x2292: in the middle between two cells, again and again.
    Zone {
        id: u16,
        corners: [(u8, u8); 2],
        effect: u32,
    },
    /// 0x2293: no zones any more.
    NoZones,
    /// 0x023F: someone has reached a level, of the character itself or of its job.
    Level { actor: u32, job: bool },
}

impl Effect {
    /// Nothing for packets that are about something else.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let known = |n: u32| i32::try_from(n).is_ok().then_some(n);
        Ok(Some(match opcode {
            0x0600 => {
                let actor = known(b.uint(4)?).filter(|&n| n > 0);
                let (effect, key) = (b.uint(4)?, known(b.uint(4)?));
                let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
                Self::Show {
                    actor,
                    effect,
                    key,
                    cell: Some(cell).filter(|&(x, y)| actor.is_none() || x != 0xFF && y != 0xFF),
                    height: b.uint(2)? as i16,
                    speed: known(b.uint(4)?).filter(|&n| n > 0).unwrap_or(10),
                    loud: b.uint(1)? != 0,
                    looped: match b.uint(1)? {
                        0 => Some(false),
                        1..0x80 => Some(true),
                        _ => None,
                    },
                    waits: b.uint(1)? != 0,
                }
            }
            0x0620 => Self::Hide {
                effect: known(b.uint(4)?),
                key: known(b.uint(4)?),
                waits: b.uint(1)? != 0,
            },
            0x2292 => {
                let id = b.uint(2)? as u16;
                let mut corner = || Ok::<_, DecodeError>((b.uint(1)? as u8, b.uint(1)? as u8));
                Self::Zone {
                    id,
                    corners: [corner()?, corner()?],
                    effect: b.uint(4)?,
                }
            }
            0x2293 => Self::NoZones,
            0x023F => {
                let actor = b.uint(4)?;
                b.bytes(36)?;
                match b.uint(1)? {
                    kind @ (1 | 2) => Self::Level {
                        actor,
                        job: kind == 2,
                    },
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Whether it comes in its turn when a script runs.
    pub fn waits(&self) -> bool {
        match self {
            Self::Show { waits, .. } | Self::Hide { waits, .. } => *waits,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(text: &str) -> Vec<u8> {
        let digits = text.split_whitespace();
        digits.map(|d| u8::from_str_radix(d, 16).unwrap()).collect()
    }

    /// As the server writes them (`show_effect`).
    #[test]
    fn effects_on_someone_and_on_a_cell() {
        let mut p =
            bytes("06 00 00 00 12 34 00 00 10 23 FF FF FF FF FF FF FF FF FF FF FF FF FF FF 01");
        let mut expected = Effect::Show {
            actor: Some(0x1234),
            effect: 4131,
            key: None,
            cell: None,
            height: -1,
            speed: 10,
            loud: true,
            looped: None,
            waits: true,
        };
        assert_eq!(Effect::parse(0x0600, &p), Ok(Some(expected.clone())));
        assert!(Effect::parse(0x0600, &p[..24]).is_err());
        p[2..6].fill(0xFF);
        p[14..16].copy_from_slice(&[10, 20]);
        if let Effect::Show { actor, cell, .. } = &mut expected {
            (*actor, *cell) = (None, Some((10, 20)));
        }
        assert_eq!(Effect::parse(0x0600, &p), Ok(Some(expected)));
    }

    #[test]
    fn stops_zones_and_levels() {
        let p = bytes("06 20 00 00 23 2D FF FF FF FF 00");
        let stop = Effect::Hide {
            effect: Some(9005),
            key: None,
            waits: false,
        };
        assert_eq!(Effect::parse(0x0620, &p), Ok(Some(stop)));
        let p = bytes("22 92 00 07 01 02 03 04 00 00 23 2D");
        let zone = Effect::Zone {
            id: 7,
            corners: [(1, 2), (3, 4)],
            effect: 9005,
        };
        assert_eq!(Effect::parse(0x2292, &p), Ok(Some(zone)));
        let mut p = vec![0; 43];
        (p[5], p[42]) = (9, 2);
        let level = Effect::Level {
            actor: 9,
            job: true,
        };
        assert_eq!(Effect::parse(0x023F, &p), Ok(Some(level)));
        p[42] = 0;
        assert_eq!(Effect::parse(0x023F, &p), Ok(None));
    }
}
