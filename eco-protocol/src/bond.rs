//! Master and pupil, and whom the player does not want to hear.
//!
//! From eco.exe: asking `0x817120` and `0x817160`, being asked `0x81ed70` and `0x81eac0`, answers `0x81eba0`, `0x81ee50` and `0x81f020`, who belongs to whom
//! `0x851be0`, `0x86d980` and `0x86d8e0`, the block list `0x81e960` and `0x81e7e0`.

use crate::DecodeError;
use crate::login::Body;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bond {
    /// 0x1FE2: this one wants to be the master of the player; 0x1FE6: the pupil.
    Asked {
        person: u32,
        name: String,
        master: bool,
    },
    /// A number from an answer, with its opcode.
    Answer(u16, i32),
    /// 0x1FEA: -1 nobody's, 0 a master, and from 1 on a pupil.
    Rank { person: u32, index: i8 },
    /// 0x1FEB: row 0 is the master; below 0 this one is gone.
    Member {
        index: i8,
        person: u32,
        name: String,
        map: u32,
        online: bool,
    },
    /// 0x1FEC: points for teaching and in all, and how many pupils there can be.
    Points { now: i32, all: i32, limit: u8 },
    /// 0x1F40
    Blocked { person: u32, name: String },
}

impl Bond {
    /// Nothing for packets that are not about this.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x1FE2 | 0x1FE6 => Self::Asked {
                person: b.uint(4)?,
                name: b.text(48)?,
                master: opcode == 0x1FE2,
            },
            0x1FE1 | 0x1FE5 | 0x1FE9 | 0x1F47 => Self::Answer(opcode, b.uint(4)? as i32),
            0x1FEA => Self::Rank {
                person: b.uint(4)?,
                index: b.uint(1)? as i8,
            },
            0x1FEB => {
                let (person, name) = (b.uint(4)?, b.text(48)?);
                Self::Member {
                    index: b.uint(1)? as i8,
                    person,
                    name,
                    map: b.uint(4)?,
                    online: b.uint(1)? != 0,
                }
            }
            0x1FEC => Self::Points {
                now: b.uint(4)? as i32,
                all: b.uint(4)? as i32,
                limit: b.uint(1)? as u8,
            },
            0x1F40 => Self::Blocked {
                person: b.uint(4)?,
                name: b.text(48)?,
            },
            _ => return Ok(None),
        }))
    }
}

fn about(opcode: u16, person: u32) -> Vec<u8> {
    [&opcode.to_be_bytes()[..], &person.to_be_bytes()].concat()
}

/// 0x1FE0 to become the master of this person, 0x1FE4 to become the pupil.
pub fn ask(master: bool, person: u32) -> Vec<u8> {
    about(if master { 0x1FE0 } else { 0x1FE4 }, person)
}

/// 0x1FE3 to somebody who wants to be the master, 0x1FE7 to one who wants to be the pupil.
pub fn reply(master: bool, person: u32, yes: bool) -> Vec<u8> {
    let mut p = about(if master { 0x1FE3 } else { 0x1FE7 }, (!yes).into());
    p.extend(person.to_be_bytes());
    p
}

/// 0x1FE8
pub fn end(person: u32) -> Vec<u8> {
    about(0x1FE8, person)
}

/// 0x1F46
pub fn block(name: &str) -> Option<Vec<u8>> {
    let length = u8::try_from(name.len() + 1).ok().filter(|&n| n <= 48)?;
    Some([&[0x1F, 0x46, length], name.as_bytes(), &[0]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bonds() {
        let packet = [0x1F, 0xEB, 0, 0, 0, 1, 2, b'A', 0, 0xFF, 0, 0, 0, 9, 1];
        let member = Bond::Member {
            index: -1,
            person: 1,
            name: "A".into(),
            map: 9,
            online: true,
        };
        assert_eq!(Bond::parse(0x1FEB, &packet), Ok(Some(member)));
        for n in 0..packet.len() {
            assert!(Bond::parse(0x1FEB, &packet[..n]).is_err());
        }
        assert_eq!(ask(true, 7), [0x1F, 0xE0, 0, 0, 0, 7]);
        // 0 is yes.
        assert_eq!(reply(true, 7, true), [0x1F, 0xE3, 0, 0, 0, 0, 0, 0, 0, 7]);
        assert_eq!(reply(false, 7, false), [0x1F, 0xE7, 0, 0, 0, 1, 0, 0, 0, 7]);
        assert_eq!(block("A"), Some(vec![0x1F, 0x46, 2, b'A', 0]));
        assert_eq!(block(&"x".repeat(48)), None);
    }
}
