//! Packets of the map server: entering a map, walking, and who else is there. Its keep-alive and version packets have
//! other numbers than those of the two servers before it.
//!
//! From eco.exe: dispatcher `0x823090`; senders `0x8172e0` (version), `0x81ded0` (login), `0x85ca40`, `0x85d2b0`,
//! `0x85e460`, `0x85f2f0`, `0x8522c0`, `0x85cc70`, `0x85cdd0`. What is not needed yet is skipped.

use crate::DecodeError;
use crate::login::{self, Body, Character};

// Server -> client, while entering.
pub const S_VERSION: u16 = 0x000B;
pub const S_LOGIN_ALLOWED: u16 = 0x000F;
pub const S_LOGIN_ACK: u16 = 0x0011;
/// The server has stored the character; it closes the connection next.
pub const S_LEFT: u16 = 0x001D;

const PROTOCOL: u32 = 1057;
/// 0x000A, the first packet on the connection: [`PROTOCOL`] and the build number.
pub const VERSION: [u8; 10] = [0x00, 0x0A, 0, 0, 0x04, 0x21, 0x09, 0xAA, 0x1B, 0x31];
/// Keep-alive, every 20 seconds.
pub const PING: [u8; 2] = [0x00, 0x32];
/// The map is on the screen. The server takes no steps before this.
pub const MAP_LOADED: [u8; 2] = [0x11, 0xFE];
/// Asks to stop playing; the answer is [`News::MayLeave`].
pub const LEAVE: [u8; 3] = [0x00, 0x1F, 0];
/// Goes on playing after all.
pub const STAY: [u8; 3] = [0x00, 0x1F, 0xFF];
/// Stops playing.
pub const LEAVE_NOW: [u8; 2] = [0x00, 0x1C];

/// How a character moves, in [`step`] and [`News::Move`].
pub const STAND: u16 = 1;
pub const WALK: u16 = 6;
pub const RUN: u16 = 7;

/// 0x000B: whether the server speaks this client's protocol.
pub fn accepts_version(packet: &[u8]) -> Result<bool, DecodeError> {
    let mut b = Body::new(packet)?;
    let protocol = b.uint(4)?;
    b.uint(4)?;
    Ok(protocol == PROTOCOL)
}

/// 0x0010: like [`login::login`], under another number.
pub fn login(user: &str, password: &str, seeds: (i32, i32), mac: [u8; 6]) -> Option<Vec<u8>> {
    let mut packet = login::login(user, password, seeds, mac)?;
    packet[1] = 0x10;
    Some(packet)
}

/// 0x0011: 0 is accepted, anything else the reason for refusing.
pub fn parse_login_ack(packet: &[u8]) -> Result<i32, DecodeError> {
    let mut b = Body::new(packet)?;
    let result = b.uint(4)? as i32;
    let n = b.count(64)?;
    b.bytes(n + 4)?;
    Ok(result)
}

/// 0x01FD: enters with the character in `slot`. The server answers with [`News::Me`], or not at all.
pub fn enter(slot: u8) -> Vec<u8> {
    vec![0x01, 0xFD, 0, 0, 0, 0, slot, 0]
}

/// 0x11F8: where the own character is, in world units, and which way it looks in degrees.
pub fn step(x: i16, z: i16, degrees: u16, kind: u16) -> Vec<u8> {
    let mut p = vec![0x11, 0xF8];
    for n in [x as u16, z as u16, degrees, kind] {
        p.extend(n.to_be_bytes());
    }
    p
}

/// 0x121B: does a motion, which everyone sees once the server has told them (`0x8675d0`).
pub fn act(motion: u16, repeat: bool) -> Vec<u8> {
    [&[0x12, 0x1B], &motion.to_be_bytes()[..], &[repeat.into()]].concat()
}

/// 0x05E6: the character stepped on a cell with this event, such as a way to another map.
pub fn touch(event: u32) -> Vec<u8> {
    [&[0x05, 0xE6], &event.to_be_bytes()[..], &[0, 0]].concat()
}

/// 0x020C: what does this actor look like?
pub fn ask_actor(actor: u32) -> Vec<u8> {
    [&[0x02, 0x0C], &actor.to_be_bytes()[..]].concat()
}

/// Where an actor stands: its cell, and its direction in steps of 45 degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub cell: (u8, u8),
    pub direction: u8,
}

/// What an actor wears.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Outfit {
    /// Ids in the picture tables, not item ids. Same places as on the select screen.
    pub pictures: Vec<u32>,
    /// First and second list of three: motion set, the same for machine form, kind of weapon.
    pub hands: [Vec<u32>; 2],
}

/// 0x01FF: the own character as it enters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Me {
    pub actor: u32,
    /// Only the look, the name and the map are filled in.
    pub character: Character,
    pub spot: Spot,
    pub speed: i16,
    pub outfit: Outfit,
}

/// 0x020D: look of an actor that has appeared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub actor: u32,
    /// Only the look and the name are filled in. Race 0xFF is a creature, with its picture first in the outfit.
    pub character: Character,
    pub outfit: Outfit,
    /// Name of its party, if any.
    pub party: String,
    /// 1000 is normal.
    pub size: u32,
    /// Number of the motion it does, 0 for none.
    pub motion: u16,
    /// 1 or 2 while it rests.
    pub rest: u8,
}

/// What the map server tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Me(Box<Me>),
    /// 0x0020: the character may go in a few seconds, if this is 0.
    MayLeave(i8),
    /// 0x0217, first value: speed of the own character.
    MySpeed(i16),
    /// 0x023A, first value: level of the own character (`0x86ddc0`).
    MyLevel(u32),
    /// 0x11FD: to another place, mostly on another map.
    ChangeMap {
        map: u32,
        spot: Spot,
    },
    /// 0x11FA: the own character is put back.
    PutBack {
        x: i16,
        z: i16,
    },
    /// 0x11F9. No direction: the way it goes.
    Move {
        actor: u32,
        x: i16,
        z: i16,
        degrees: Option<u16>,
        kind: u16,
    },
    /// 0x1239
    Speed {
        actor: u32,
        speed: i16,
    },
    /// 0x120C, 0x122F (no speed there): someone whose look has to be asked for.
    Appear {
        actor: u32,
        spot: Spot,
        speed: Option<i16>,
    },
    /// 0x1220
    Monster {
        actor: u32,
        kind: u32,
        spot: Spot,
        speed: i16,
    },
    Info(Box<Info>),
    /// 0x09E9
    Dress {
        actor: u32,
        outfit: Outfit,
    },
    /// 0x121C: does a motion; 10 is normal speed.
    Motion {
        actor: u32,
        motion: u16,
        repeat: bool,
        speed: u32,
    },
    /// 0x1211, 0x1225, 0x1234
    Vanish(u32),
    /// 0x05DF, 0x05E0, 0x05E2, 0x05E3: these NPCs of the map appear. Cell 0,0 is their own place; without any,
    /// those who are there already stay where they are.
    ShowNpc {
        npc: u32,
        at: Option<Spot>,
        motion: Option<u16>,
    },
    HideNpc(u32),
    /// 0x05EC: other music than that of the map.
    Music {
        song: u32,
        volume: u32,
    },
}

impl News {
    /// Nothing for packets this client has no use for yet. A bad packet is an error, which the client passes over.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Vec<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let one = match opcode {
            0x0020 => Self::MayLeave(b.uint(1)? as i8),
            0x01FF => Self::Me(Box::new(me(&mut b)?)),
            0x0217 => {
                let speeds = b.array(2, 19)?;
                let speed = speeds.first().ok_or(DecodeError::BadContentLen)?;
                Self::MySpeed(*speed as i16)
            }
            0x023A => {
                let level = b.uint(1)?;
                b.bytes(6 + 10)?;
                Self::MyLevel(level)
            }
            0x11FD => {
                let news = Self::ChangeMap {
                    map: b.uint(4)?,
                    spot: spot(&mut b)?,
                };
                b.bytes(8)?;
                news
            }
            0x11FA => {
                b.bytes(5)?;
                Self::PutBack {
                    x: b.uint(2)? as i16,
                    z: b.uint(2)? as i16,
                }
            }
            0x11F9 => Self::Move {
                actor: b.uint(4)?,
                x: b.uint(2)? as i16,
                z: b.uint(2)? as i16,
                degrees: Some(b.uint(2)? as u16).filter(|&d| d != 0xFFFF),
                kind: b.uint(2)? as u16,
            },
            0x1239 => Self::Speed {
                actor: b.uint(4)?,
                speed: b.uint(2)? as i16,
            },
            0x120C => {
                let (actor, cell) = (b.uint(4)?, cell(&mut b)?);
                let speed = b.uint(2)? as i16;
                let direction = b.uint(1)? as u8;
                b.bytes(13)?;
                Self::Appear {
                    actor,
                    spot: Spot { cell, direction },
                    speed: Some(speed),
                }
            }
            0x122F => {
                let actor = b.uint(4)?;
                b.bytes(15)?;
                let cell = cell(&mut b)?;
                // The client does not use the speed in here (`0x8da2a0`).
                b.uint(2)?;
                let direction = b.uint(1)? as u8;
                b.bytes(16)?;
                Self::Appear {
                    actor,
                    spot: Spot { cell, direction },
                    speed: None,
                }
            }
            0x1220 => {
                let (actor, kind, cell) = (b.uint(4)?, b.uint(4)?, cell(&mut b)?);
                let speed = b.uint(2)? as i16;
                let direction = b.uint(1)? as u8;
                b.bytes(16)?;
                Self::Monster {
                    actor,
                    kind,
                    spot: Spot { cell, direction },
                    speed,
                }
            }
            0x020D => Self::Info(Box::new(info(&mut b)?)),
            0x09E9 => {
                let actor = b.uint(4)?;
                let outfit = outfit(&mut b)?;
                b.bytes(6)?;
                Self::Dress { actor, outfit }
            }
            0x121C => {
                let news = Self::Motion {
                    actor: b.uint(4)?,
                    motion: b.uint(2)? as u16,
                    repeat: b.uint(1)? != 0,
                    speed: b.uint(4)?,
                };
                // TODO: a motion for the running event plays at once, queue it when events are ported.
                b.uint(1)?;
                news
            }
            0x1211 | 0x1225 | 0x1234 => Self::Vanish(b.uint(4)?),
            0x05DF => Self::ShowNpc {
                npc: b.uint(4)?,
                at: None,
                motion: None,
            },
            0x05E0 => {
                let npc = b.uint(4)?;
                Self::ShowNpc {
                    npc,
                    at: Some(spot(&mut b)?),
                    motion: None,
                }
            }
            0x05E1 => Self::HideNpc(b.uint(4)?),
            0x05E2 | 0x05E3 => return npcs(&mut b, opcode == 0x05E3),
            0x05EC => {
                let song = b.uint(4)?;
                b.bytes(2)?;
                Self::Music {
                    song,
                    volume: b.uint(4)?,
                }
            }
            _ => return Ok(Vec::new()),
        };
        Ok(vec![one])
    }
}

fn cell(b: &mut Body) -> Result<(u8, u8), DecodeError> {
    Ok((b.uint(1)? as u8, b.uint(1)? as u8))
}

fn spot(b: &mut Body) -> Result<Spot, DecodeError> {
    Ok(Spot {
        cell: cell(b)?,
        direction: b.uint(1)? as u8,
    })
}

/// Many NPCs at once, each shown (1) or hidden.
fn npcs(b: &mut Body, placed: bool) -> Result<Vec<News>, DecodeError> {
    let (ids, states) = (b.array(4, 100)?, b.array(1, 100)?);
    let mut places = [const { Vec::new() }; 3];
    let mut motions = Vec::new();
    if placed {
        for list in &mut places {
            *list = b.array(1, 100)?;
        }
        motions = b.array(2, 100)?;
    }
    if ids.len() != states.len() {
        return Ok(Vec::new());
    }
    let one = |(i, (&npc, &state)): (usize, (&u32, &u32))| {
        let get = |list: &Vec<u32>| list.get(i).map(|&n| n as u8);
        let at = match places.each_ref().map(get) {
            [Some(x), Some(y), Some(direction)] => Some(Spot {
                cell: (x, y),
                direction,
            }),
            _ => None,
        };
        let motion = motions.get(i).map(|&m| m as u16).filter(|&m| m != 0xFFFF);
        match state {
            1 => News::ShowNpc { npc, at, motion },
            _ => News::HideNpc(npc),
        }
    };
    Ok(ids.iter().zip(&states).enumerate().map(one).collect())
}

/// Name and look, as they stand in both 0x01FF and 0x020D.
fn person(b: &mut Body) -> Result<Character, DecodeError> {
    let name = b.text(48)?;
    let (race, form, gender) = (b.uint(1)?, b.uint(1)?, b.uint(1)?);
    let (hair_style, hair_color, wig) = (b.uint(2)?, b.uint(1)?, b.uint(2)?);
    b.uint(1)?; // colour of the wig
    Ok(Character {
        name,
        race,
        form,
        gender,
        hair_style,
        hair_color,
        wig,
        face: b.uint(2)?,
        rebirth: b.uint(1)? > 0,
        tail: b.uint(1)?,
        wing: b.uint(1)?,
        wing_color: b.uint(1)?,
        ..Default::default()
    })
}

fn outfit(b: &mut Body) -> Result<Outfit, DecodeError> {
    let pictures = b.array(4, 16)?;
    let hands = [b.array(2, 3)?, b.array(2, 3)?];
    b.array(2, 3)?; // the animal it rides
    Ok(Outfit { pictures, hands })
}

fn me(b: &mut Body) -> Result<Me, DecodeError> {
    let actor = b.uint(4)?;
    b.bytes(9)?;
    let mut character = person(b)?;
    character.map_id = b.uint(4)?;
    let spot = spot(b)?;
    b.bytes(32)?; // HP, MP, SP, EP
    b.uint(2)?;
    b.array(2, 8)?;
    // The first of the second list is the speed (`0x53ced0`).
    let speed = b.array(2, 20)?.first().map_or(0, |&s| s as i16);
    b.array(2, 100)?;
    b.array(1, 100)?;
    b.bytes(22)?; // whom it possesses, gold and more
    Ok(Me {
        actor,
        character,
        spot,
        speed,
        // The client does not look at the hands in here.
        outfit: Outfit {
            pictures: b.array(4, 16)?,
            ..Default::default()
        },
    })
}

fn info(b: &mut Body) -> Result<Info, DecodeError> {
    let actor = b.uint(4)?;
    b.uint(4)?;
    let character = person(b)?;
    let outfit = outfit(b)?;
    b.bytes(4 + 1)?;
    // Party and ring: id, a flag before the party's name, name, leader.
    b.bytes(4 + 1)?;
    let party = b.text(64)?;
    b.bytes(1 + 4)?;
    b.text(64)?;
    b.uint(1)?;
    // Sign and shop title.
    b.text(256)?;
    b.text(512)?;
    b.uint(1)?;
    let size = b.uint(4)?;
    let motion = b.uint(2)? as u16;
    b.bytes(1 + 4 * 4 + 1)?;
    Ok(Info {
        actor,
        character,
        outfit,
        party,
        size,
        motion,
        rest: b.uint(1)? as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        digits.chunks(2).map(pair).collect()
    }

    /// The only news in a packet, which no shorter packet gives.
    fn news(hex: &str, needed: usize) -> News {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..needed {
            assert!(News::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        News::parse(opcode, &packet).unwrap().remove(0)
    }

    #[test]
    fn what_the_client_sends() {
        assert_eq!(accepts_version(&bytes("000B 00000421 09AA1B31")), Ok(true));
        assert_eq!(accepts_version(&bytes("000B FFFF0000 00000000")), Ok(false));
        assert_eq!(VERSION[2..6], PROTOCOL.to_be_bytes());
        let p = login("test", "pass", (1, 2), [0; 6]).unwrap();
        assert_eq!(p[..2], [0, 0x10]);
        assert_eq!(&p[9..49], b"3be4c63f3069b74a5a5e9ec95002d52ceee0a471");
        assert_eq!(
            parse_login_ack(&bytes("0011 FFFFFFFD 0100 12345678")),
            Ok(-3)
        );
        assert_eq!(enter(2), bytes("01FD 00000000 02 00"));
        assert_eq!(step(50, -50, 90, RUN), bytes("11F8 0032 FFCE 005A 0007"));
        assert_eq!(act(135, true), bytes("121B 0087 01"));
        assert_eq!(touch(258), bytes("05E6 00000102 0000"));
    }

    #[test]
    fn small_packets() {
        let spot = Spot {
            cell: (128, 128),
            direction: 2,
        };
        let map = 10_023_000;
        let change = "11FD 0098F058 8080 02 04 FFFF 00 00000000";
        assert_eq!(news(change, 17), News::ChangeMap { map, spot });
        let moving = News::Move {
            actor: 16,
            x: 50,
            z: -50,
            degrees: Some(90),
            kind: RUN,
        };
        assert_eq!(news("11F9 00000010 0032 FFCE 005A 0007", 14), moving);
        let back = News::PutBack { x: 50, z: -50 };
        assert_eq!(news("11FA FF 0098F058 0032 FFCE", 11), back);
        let appear = News::Appear {
            actor: 16,
            spot,
            speed: Some(410),
        };
        let packet = "120C 00000010 8080 019A 02 FFFFFFFF FF 00000064 00000078";
        assert_eq!(news(packet, 24), appear);
        let monster = News::Monster {
            actor: 10001,
            kind: 10_000_000,
            spot: Spot {
                cell: (100, 100),
                direction: 4,
            },
            speed: 100,
        };
        let packet = "1220 00002711 00989680 6464 0064 04 00000032 00000032 00000032 00000032";
        assert_eq!(news(packet, 31), monster);
        assert_eq!(news("0217 02 019A 0000", 7), News::MySpeed(410));
        let level = "023A 3C 01 02 03 04 05 06 0001 0002 0003 0004 0005";
        assert_eq!(news(level, 19), News::MyLevel(60));
        assert_eq!(News::parse(0x1B67, &[0x1B, 0x67]), Ok(Vec::new()));
    }

    #[test]
    fn npcs_come_and_go() {
        let own = News::ShowNpc {
            npc: 7,
            at: None,
            motion: None,
        };
        let at = Some(Spot {
            cell: (0, 0),
            direction: 3,
        });
        let motion = None;
        let home = News::ShowNpc { npc: 7, at, motion };
        assert_eq!(news("05E0 00000007 000003", 9), home);
        assert_eq!(news("05DF 00000007", 6), own);
        let both = bytes("05E2 02 00000007 00000008 02 01 00");
        assert_eq!(News::parse(0x05E2, &both), Ok(vec![own, News::HideNpc(8)]));
        let placed = News::ShowNpc {
            npc: 7,
            at: Some(Spot {
                cell: (5, 6),
                direction: 3,
            }),
            motion: Some(112),
        };
        let packet = "05E3 01 00000007 01 01 01 05 01 06 01 03 01 0070";
        assert_eq!(news(packet, 18), placed);
    }

    /// Sample of Lumeris' packet, 299 bytes.
    #[test]
    fn my_own_character() {
        let mut p = bytes("01FF 00000010 0000002A 00000001 00 04 41626300");
        p.extend(bytes("00 00 01 0005 07 FFFF FF 0003 00 00 00 00"));
        p.extend(bytes("0098F058 80 80 02"));
        p.extend([0; 32]);
        p.extend(bytes("0032 08 00080008000700060005000400640064 14 019A"));
        p.extend([0; 38]);
        p.extend(bytes("00 00 FFFFFFFF FF"));
        p.extend([0; 17]);
        p.extend(bytes("02 00000007 00000008"));
        let News::Me(me) = News::parse(0x01FF, &p).unwrap().remove(0) else {
            panic!()
        };
        assert_eq!((me.actor, me.speed), (16, 410));
        assert_eq!(me.spot.cell, (128, 128));
        assert_eq!(me.outfit.pictures, [7, 8]);
        let c = me.character;
        assert_eq!((c.name.as_str(), c.gender, c.hair_style), ("Abc", 1, 5));
        assert_eq!((c.face, c.map_id), (3, 10_023_000));
        for n in 0..p.len() {
            assert!(News::parse(0x01FF, &p[..n]).is_err());
        }
    }

    #[test]
    fn someone_else() {
        let mut p = bytes("020D 00000005 0000002A 02 4100");
        p.extend(bytes("01 00 01 0005 07 FFFF FF 0003 00 00 02 01"));
        p.extend(bytes("01 00000009 03 000100000002 03 000000000000 00"));
        p.extend(bytes("00000000 00 00000001 00 02 5000 01"));
        p.extend(bytes("00000000 01 00 01 01 00 01 00 00 000003E8 006F 00"));
        p.extend([0; 17]);
        p.push(1);
        let News::Info(info) = News::parse(0x020D, &p).unwrap().remove(0) else {
            panic!()
        };
        assert_eq!((info.actor, info.size), (5, 1000));
        assert_eq!((info.motion, info.rest), (111, 1));
        assert_eq!(info.party, "P");
        assert_eq!((info.character.race, info.character.wing), (1, 2));
        assert_eq!(info.outfit.hands, [vec![1, 0, 2], vec![0; 3]]);
        for n in 0..p.len() {
            assert!(News::parse(0x020D, &p[..n]).is_err());
        }
    }
}
