//! Other players: signs, party, friends, whispering, ring, asking for a trade and looking at what they wear. Friends and whispering go
//! over the connection to the login server, all else over that to the map server. Players have two numbers: that of the
//! actor, and that of the character, which stays the same; every packet says which one is meant.
//!
//! From eco.exe: signs `0x86ab40`, `0x868fe0` and `0x869680`, party `0x90e810`, `0x910b70`, `0x910c20` and `0x910d70`, requests `0x68fe00` and
//! `0x68f990`, ring `0x867060` and `0x90db80`, friends `0x871ef0`, a person by name `0x8760b0`, trade `0x86ba80` and `0x7fb660`, what others wear
//! `0x8175b0` and `0x8219f0`, emotions `0x81aac0` and `0x8672b0`, refusals of the system `0x86b030`.

use crate::DecodeError;
use crate::item::{Item, parse_item};
use crate::login::Body;

/// Who asks for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Party,
    Ring,
    Trade,
    Friend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Social {
    /// 0x03F2: number of a line from the system.
    System(u16),
    /// 0x041F: from everywhere, with its sender.
    Shout { name: String, text: String },
    /// 0x041B: empty takes it down.
    Sign { actor: u32, text: String },
    /// 0x1902, and 0x1903 without a button.
    Shop {
        actor: u32,
        button: u8,
        title: String,
    },
    /// 0x1217
    Emotion { actor: u32, emotion: u32 },
    /// 0x1A5F: what others may do to the own character, one bit each.
    Allows(u32),

    /// 0x19CA, 0x1AAF, 0x0A0C, 0x00D3. `group` is the party or ring; a trade has no number.
    Asked {
        what: Request,
        person: u32,
        name: String,
        group: String,
    },
    /// 0x19D0: the party does not ask any more.
    NotAsked(u32),
    /// A number from an answer, and what was asked by its opcode.
    Answer(u16, i32),

    /// 0x19DC: it exists now. `how`: 0 founded, 1 joined.
    Party { name: String, how: u32 },
    /// 0x19DD: 1 it is dissolved, 2 left, 3 kicked.
    PartyOver { name: String, how: u32 },
    /// 0x19D9: name of the party of an actor.
    PartyOf { actor: u32, name: String },
    /// 0x1AD1: the same for its ring.
    RingOf { actor: u32, name: String },
    /// 0x1A00: who gets what monsters drop.
    PartyRule(u8),
    /// 0x19E1: number 0 leads; below 0 the person is gone.
    Member {
        index: i32,
        person: u32,
        name: String,
    },
    /// 0x19E6
    Online { person: u32, online: bool },
    /// 0x19EB: what is left of HP, MP and SP, and the most.
    Health {
        person: u32,
        points: [u32; 3],
        most: [u32; 3],
    },
    /// 0x19FA: the states of a member, words as in 0x157C.
    States { person: u32, words: [u32; 11] },
    /// 0x19F0
    At {
        person: u32,
        map: u32,
        cell: (i32, i32),
    },
    /// 0x19F5
    Job {
        person: u32,
        form: u8,
        job: u32,
        level: u32,
        job_level: u32,
    },

    /// 0x1ACC: 0 founded, 1 joined.
    Ring {
        id: u32,
        name: String,
        how: u32,
        members: u32,
        most: u32,
    },
    /// 0x1ACD, as for a party.
    RingOver { name: String, how: u32 },
    /// 0x1ACE: below 0 the person is gone.
    RingMember {
        index: i32,
        person: u32,
        name: String,
        race: u8,
        gender: u8,
        rights: u32,
    },
    /// 0x1AD7
    RingRights { person: u32, rights: u32 },
    /// 0x1AD8
    RingSize { members: u32, most: u32 },

    /// 0x0263: 0 and 1 are well.
    Worn(i8),
    /// 0x0264
    WornBy(String),
    /// 0x0265
    WornItem(Box<Item>),
    /// 0x0266, of a DEM.
    WornPart(Box<Item>),
    /// 0x0267
    WornEnd,

    /// 0x00D5, 0x00D8
    Friend { person: u32, gone: bool },
    /// 0x00DC
    FriendInfo {
        person: u32,
        name: String,
        job: u32,
        level: u32,
        job_level: u32,
        map: u32,
        state: u8,
        comment: String,
    },
    /// 0x00DD: my own.
    FriendMe { state: u8, comment: String },
    /// 0x00E3
    FriendJob {
        person: u32,
        job: u32,
        level: u32,
        job_level: u32,
    },
    /// 0x00E8
    FriendMap { person: u32, map: u32 },
    /// 0x00ED: 0 is offline.
    FriendState { person: u32, state: u8 },
    /// 0x00F2
    FriendComment { person: u32, comment: String },
    /// 0x00CE
    Whisper { name: String, text: String },
    /// 0x00CA: nobody of this name is there.
    Unheard(String),
    /// 0x0035: who has the name that [`find`] asked for; anything but 0 is an error.
    Found { result: i32, person: u32 },
}

fn item(b: &mut Body) -> Result<Box<Item>, DecodeError> {
    let length = b.count(512)?;
    Ok(Box::new(parse_item(b.bytes(length)?)?))
}

fn three(b: &mut Body) -> Result<([u32; 3], [u32; 3]), DecodeError> {
    let (mut now, mut most) = ([0; 3], [0; 3]);
    for (now, most) in now.iter_mut().zip(&mut most) {
        (*now, *most) = (b.uint(4)?, b.uint(4)?);
    }
    Ok((now, most))
}

impl Social {
    /// From the map server. Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x03F2 => Self::System(b.uint(2)? as u16),
            0x041F => Self::Shout {
                name: b.text(48)?,
                text: b.text(256)?,
            },
            0x041B => Self::Sign {
                actor: b.uint(4)?,
                text: b.text(256)?,
            },
            0x1902 => Self::Shop {
                actor: b.uint(4)?,
                button: b.uint(1)? as u8,
                title: b.text(512)?,
            },
            0x1903 => Self::Shop {
                actor: b.uint(4)?,
                button: 0,
                title: String::new(),
            },
            0x1217 => Self::Emotion {
                actor: b.uint(4)?,
                emotion: b.uint(4)?,
            },
            0x1A5F => Self::Allows(b.uint(4)?),
            0x19CA | 0x1AAF => Self::Asked {
                what: match opcode {
                    0x19CA => Request::Party,
                    _ => Request::Ring,
                },
                person: b.uint(4)?,
                name: b.text(48)?,
                group: b.text(64)?,
            },
            0x0A0C => Self::Asked {
                what: Request::Trade,
                person: 0,
                name: b.text(48)?,
                group: String::new(),
            },
            0x19D0 => Self::NotAsked(b.uint(4)?),
            0x19CC | 0x19CE | 0x19D1 | 0x19D3 | 0x1AB3 | 0x1AB9 | 0x1ABA | 0x1ABE | 0x1ADC => {
                Self::Answer(opcode, b.uint(4)? as i32)
            }
            0x0A0B => Self::Answer(opcode, i32::from(b.uint(1)? as i8)),
            0x19DC => {
                b.uint(4)?;
                let name = b.text(64)?;
                b.bytes(2)?;
                // The rule for what is dropped follows, which Lumeris leaves out.
                Self::Party {
                    name,
                    how: b.uint(4)?,
                }
            }
            0x19DD => {
                b.uint(4)?;
                Self::PartyOver {
                    name: b.text(64)?,
                    how: b.uint(4)?,
                }
            }
            0x19D9 => Self::PartyOf {
                actor: b.uint(4)?,
                name: b.text(64)?,
            },
            // The number of the ring comes first, and at the end whether the actor leads it.
            0x1AD1 => {
                let (actor, _) = (b.uint(4)?, b.uint(4)?);
                let name = b.text(64)?;
                b.uint(1)?;
                Self::RingOf { actor, name }
            }
            0x1A00 => {
                b.uint(4)?;
                Self::PartyRule(b.uint(1)? as u8)
            }
            0x19E1 => Self::Member {
                index: b.uint(4)? as i32,
                person: b.uint(4)?,
                name: b.text(48)?,
            },
            0x19E6 => {
                b.uint(4)?;
                Self::Online {
                    person: b.uint(4)?,
                    online: b.uint(4)? != 0,
                }
            }
            0x19EB => {
                b.uint(4)?;
                let person = b.uint(4)?;
                let (points, most) = three(&mut b)?;
                Self::Health {
                    person,
                    points,
                    most,
                }
            }
            0x19FA => {
                b.uint(4)?;
                let person = b.uint(4)?;
                let mut words = [0; 11];
                for word in &mut words {
                    *word = b.uint(4)?;
                }
                Self::States { person, words }
            }
            0x19F0 => {
                b.uint(4)?;
                Self::At {
                    person: b.uint(4)?,
                    map: b.uint(4)?,
                    cell: (b.uint(4)? as i32, b.uint(4)? as i32),
                }
            }
            0x19F5 => {
                b.uint(4)?;
                Self::Job {
                    person: b.uint(4)?,
                    form: b.uint(1)? as u8,
                    job: b.uint(4)?,
                    level: b.uint(4)?,
                    job_level: b.uint(4)?,
                }
            }
            0x1ACC => {
                let (id, name) = (b.uint(4)?, b.text(64)?);
                b.uint(1)?;
                let how = b.uint(4)?;
                b.bytes(8)?;
                Self::Ring {
                    id,
                    name,
                    how,
                    members: b.uint(4)?,
                    most: b.uint(4)?,
                }
            }
            0x1ACD => {
                b.uint(4)?;
                Self::RingOver {
                    name: b.text(64)?,
                    how: b.uint(4)?,
                }
            }
            0x1ACE => Self::RingMember {
                index: b.uint(4)? as i32,
                person: b.uint(4)?,
                name: b.text(48)?,
                race: b.uint(1)? as u8,
                gender: b.uint(1)? as u8,
                rights: b.uint(4)?,
            },
            0x1AD7 => {
                b.uint(4)?;
                Self::RingRights {
                    person: b.uint(4)?,
                    rights: b.uint(4)?,
                }
            }
            0x1AD8 => {
                b.bytes(8)?;
                Self::RingSize {
                    members: b.uint(1)?,
                    most: b.uint(1)?,
                }
            }
            0x0263 => Self::Worn(b.uint(1)? as i8),
            0x0264 => Self::WornBy(b.text(48)?),
            0x0265 => Self::WornItem(item(&mut b)?),
            0x0266 => Self::WornPart(item(&mut b)?),
            0x0267 => Self::WornEnd,
            _ => return Ok(None),
        }))
    }

    /// From the login server while a map is on. Nothing for other packets.
    pub fn parse_login(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x00D3 => Self::Asked {
                what: Request::Friend,
                person: b.uint(4)?,
                name: b.text(48)?,
                group: String::new(),
            },
            0x00D5 | 0x00D8 => Self::Friend {
                person: b.uint(4)?,
                gone: opcode == 0x00D8,
            },
            0x00D6 | 0x00D9 => Self::Answer(opcode, b.uint(4)? as i32),
            0x00DC => {
                let (person, name) = (b.uint(4)?, b.text(48)?);
                b.uint(1)?;
                Self::FriendInfo {
                    person,
                    name,
                    job: b.uint(2)?,
                    level: b.uint(2)?,
                    job_level: b.uint(2)?,
                    map: b.uint(4)?,
                    state: b.uint(1)? as u8,
                    comment: b.text(256)?,
                }
            }
            0x00DD => Self::FriendMe {
                state: b.uint(1)? as u8,
                comment: b.text(256)?,
            },
            0x00E3 => Self::FriendJob {
                person: b.uint(4)?,
                job: b.uint(2)?,
                level: b.uint(2)?,
                job_level: b.uint(2)?,
            },
            0x00E8 => Self::FriendMap {
                person: b.uint(4)?,
                map: b.uint(4)?,
            },
            0x00ED => Self::FriendState {
                person: b.uint(4)?,
                state: b.uint(1)? as u8,
            },
            0x00F2 => Self::FriendComment {
                person: b.uint(4)?,
                comment: b.text(256)?,
            },
            0x00CE => Self::Whisper {
                name: b.text(48)?,
                text: b.text(256)?,
            },
            0x00CA => {
                b.uint(4)?;
                Self::Unheard(b.text(48)?)
            }
            0x0035 => Self::Found {
                result: b.uint(4)? as i32,
                person: b.uint(4)?,
            },
            _ => return Ok(None),
        }))
    }
}

fn packet(opcode: u16, body: &[&[u8]]) -> Vec<u8> {
    [&opcode.to_be_bytes()[..], &body.concat()].concat()
}

/// As the client writes a text: its length with the closing NUL. None if it is too long.
fn text(text: &str) -> Option<Vec<u8>> {
    let length = u8::try_from(text.len() + 1).ok().filter(|&n| n < 0xFD)?;
    Some([&[length], text.as_bytes(), &[0]].concat())
}

/// A packet that only has a number.
fn number(opcode: u16, n: u32) -> Vec<u8> {
    packet(opcode, &[&n.to_be_bytes()])
}

/// 0x13BA: sits down or gets up.
pub const SIT: [u8; 2] = [0x13, 0xBA];
/// 0x19CD: out of the party, which ends if its leader goes.
pub const LEAVE_PARTY: [u8; 2] = [0x19, 0xCD];
/// 0x1ABD
pub const LEAVE_RING: [u8; 2] = [0x1A, 0xBD];
/// 0x1216
pub fn show_emotion(emotion: u32) -> Vec<u8> {
    number(0x1216, emotion)
}

/// 0x041A: empty takes the sign down.
pub fn put_sign(sign: &str) -> Option<Vec<u8>> {
    Some(packet(0x041A, &[&text(sign)?]))
}

/// 0x1D4C, to an actor.
pub fn greet(actor: u32) -> Vec<u8> {
    number(0x1D4C, actor)
}

/// 0x1A5E: see [`Social::Allows`].
pub fn allow(bits: u32) -> Vec<u8> {
    number(0x1A5E, bits)
}

/// 0x0262: what does this person wear?
pub fn ask_worn(person: u32) -> Vec<u8> {
    number(0x0262, person)
}

/// 0x0268: no longer looks at it.
pub fn looked(person: u32) -> Vec<u8> {
    number(0x0268, person)
}

/// Asks somebody; a trade goes by actor, all others by person. Friends over the login server.
pub fn ask(what: Request, who: u32) -> Vec<u8> {
    match what {
        Request::Party => packet(0x19C9, &[&who.to_be_bytes(), &[1, 0]]),
        Request::Ring => number(0x1AAE, who),
        Request::Trade => number(0x0A0A, who),
        Request::Friend => number(0x00D2, who),
    }
}

/// Yes or no to a request.
pub fn reply(what: Request, person: u32, yes: bool) -> Vec<u8> {
    match what {
        Request::Party => number(if yes { 0x19CB } else { 0x19CF }, person),
        Request::Ring => number(if yes { 0x1AB8 } else { 0x1AB7 }, person),
        Request::Trade => vec![0x0A, 0x0D, yes.into()],
        Request::Friend => {
            let yes = u32::from(yes).to_be_bytes();
            packet(0x00D4, &[&yes, &person.to_be_bytes()])
        }
    }
}

/// 0x19D2, 0x1AC2
pub fn kick(from: Request, person: u32) -> Vec<u8> {
    number(
        if from == Request::Ring {
            0x1AC2
        } else {
            0x19D2
        },
        person,
    )
}

/// 0x19D7
pub fn name_party(name: &str) -> Option<Vec<u8>> {
    Some(packet(0x19D7, &[&text(name)?]))
}

/// 0x00D7
pub fn end_friendship(person: u32) -> Vec<u8> {
    number(0x00D7, person)
}

/// 0x00EB
pub fn my_state(state: u8) -> Vec<u8> {
    vec![0x00, 0xEB, state]
}

/// 0x00F0
pub fn my_comment(comment: &str) -> Option<Vec<u8>> {
    Some(packet(0x00F0, &[&text(comment)?]))
}

/// 0x00C9
pub fn whisper(to: &str, line: &str) -> Option<Vec<u8>> {
    Some(packet(0x00C9, &[&text(to)?, &text(line)?]))
}

/// 0x0034: which person has this name? The client takes at most 32 bytes with the NUL.
pub fn find(name: &str) -> Option<Vec<u8>> {
    (name.len() < 32).then_some(packet(0x0034, &[&text(name)?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    /// `needed`: how much of the packet the client reads.
    #[track_caller]
    fn news(hex: &str, needed: usize, wanted: Social) {
        let p = bytes(hex);
        let opcode = u16::from_be_bytes([p[0], p[1]]);
        let parse = match opcode {
            ..0x100 => Social::parse_login,
            _ => Social::parse,
        };
        assert_eq!(parse(opcode, &p), Ok(Some(wanted)));
        for n in 2..needed {
            assert!(parse(opcode, &p[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn about_groups() {
        news("03F2 0001", 4, Social::System(1));
        let sign = Social::Sign {
            actor: 1,
            text: "Hi".into(),
        };
        news("041B 00000001 03 486900", 10, sign);
        let asked = Social::Asked {
            what: Request::Party,
            person: 1,
            name: "A".into(),
            group: String::new(),
        };
        news("19CA 00000001 02 4100 0100", 11, asked);
        // As Lumeris sends it, without the last byte.
        let party = Social::Party {
            name: "P".into(),
            how: 2,
        };
        news("19DC 00000007 02 5000 01 00 00000002", 15, party);
        let member = Social::Member {
            index: 0,
            person: 1,
            name: "A".into(),
        };
        news("19E1 00000000 00000001 02 4100 01", 13, member);
        let at = Social::At {
            person: 2,
            map: 10_023_000,
            cell: (100, 200),
        };
        news("19F0 00000001 00000002 0098F058 00000064 000000C8", 22, at);
        let health = Social::Health {
            person: 2,
            points: [1, 3, 5],
            most: [2, 4, 6],
        };
        let packet = "19EB 00000001 00000002 00000001 00000002 00000003 00000004 00000005 00000006";
        news(packet, 34, health);
        news("19D1 FFFFFFFD", 6, Social::Answer(0x19D1, -3));
        let ring = Social::Ring {
            id: 3,
            name: "R".into(),
            how: 2,
            members: 1,
            most: 8,
        };
        let packet = "1ACC 00000003 02 5200 00 00000002 0000000D 00000000 00000001 00000008";
        news(packet, 30, ring);
        let of = Social::RingOf {
            actor: 7,
            name: "R".into(),
        };
        news("1AD1 00000007 00000003 02 5200 01", 14, of);
    }

    #[test]
    fn about_friends_and_trade() {
        let friend = Social::FriendInfo {
            person: 2,
            name: "B".into(),
            job: 1,
            level: 5,
            job_level: 3,
            map: 10_023_000,
            state: 1,
            comment: String::new(),
        };
        let packet = "00DC 00000002 02 4200 04 0001 0005 0003 0098F058 01 0100";
        news(packet, 23, friend);
        let found = Social::Found {
            result: 0,
            person: 2,
        };
        news("0035 00000000 00000002 02 4200", 10, found);
        news("0A0B FA", 3, Social::Answer(0x0A0B, -6));
    }

    #[test]
    fn what_the_client_sends() {
        assert_eq!(find("A"), Some(bytes("0034 02 4100")));
        assert_eq!(find(&"x".repeat(32)), None);
        assert_eq!(ask(Request::Party, 2), bytes("19C9 00000002 0100"));
        assert_eq!(reply(Request::Party, 2, false), bytes("19CF 00000002"));
        assert_eq!(reply(Request::Trade, 0, true), bytes("0A0D 01"));
        assert_eq!(
            reply(Request::Friend, 7, true),
            bytes("00D4 00000001 00000007")
        );
        assert_eq!(put_sign(""), Some(bytes("041A 0100")));
        assert_eq!(whisper("A", "Hi"), Some(bytes("00C9 02 4100 03 486900")));
    }
}
