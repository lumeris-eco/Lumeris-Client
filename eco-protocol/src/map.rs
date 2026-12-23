//! Packets of the map server: entering a map, walking, and who else is there. Its keep-alive and version packets have
//! other numbers than those of the two servers before it.
//!
//! From eco.exe: dispatcher `0x823090`; senders `0x8172e0` (version), `0x81ded0` (login), `0x85ca40`, `0x85d2b0`,
//! `0x85e460`, `0x85f2f0`, `0x8522c0`, `0x85cc70`, `0x85cdd0`. What is not needed yet is skipped.

use crate::DecodeError;
use crate::bond::Bond;
use crate::craft::Craft;
use crate::dem::Dem;
use crate::depths::{self, Depths};
use crate::dual::Dual;
use crate::effect::Effect;
use crate::fight::Fight;
use crate::garden::Garden;
use crate::goods::Goods;
use crate::ground::Ground;
use crate::iris::Iris;
use crate::item::Carried;
use crate::journey::Journey;
use crate::login::{self, Body, Character};
use crate::mall::Mall;
use crate::own::{self, Own};
use crate::partner::Partner;
use crate::possession::{self, Possession, Seat};
use crate::quest::Quest;
use crate::recycle::Recycle;
use crate::script::Script;
use crate::skill::Skill;
use crate::social::Social;
use crate::stall::Stall;
use crate::stats::Stats;
use crate::war::{Camp, War};
use crate::world::World;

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

/// 0x05E6: the character stepped on a cell with this event, such as a way to another map, or clicked this NPC.
pub fn touch(event: u32) -> Vec<u8> {
    [&[0x05, 0xE6], &event.to_be_bytes()[..], &[0, 0]].concat()
}

/// A text as the chat packets carry it, with its closing NUL. None if it is too long, which is then not sent.
fn chat_text(text: &str) -> Option<Vec<u8>> {
    let length = u8::try_from(text.len() + 1).ok().filter(|&n| n < 0xFD)?;
    Some([&[length], text.as_bytes(), &[0]].concat())
}

/// Whom a line of chat is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everyone near by; the own line comes back too.
    Near,
    Party,
    Ring,
}

/// 0x03E8, and with an empty sender 0x0406 and 0x0410 (`0x86a8e0`, `0x86aa60`).
/// TODO: texts over 251 bytes are not sent, the client takes 255; add the long form of the length if one is missed.
pub fn say(audience: Audience, text: &str) -> Option<Vec<u8>> {
    let head: &[u8] = match audience {
        Audience::Near => &[0x03, 0xE8],
        Audience::Party => &[0x04, 0x06, 1, 0],
        Audience::Ring => &[0x04, 0x10, 1, 0],
    };
    Some([head, &chat_text(text)?].concat())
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
    pub mount: Mount,
}

/// What an actor rides, which has no packet of its own.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mount {
    /// Item id of the animal, 0 for none.
    pub item: u32,
    pub color: u8,
    /// Motion set of the rider.
    pub set: u32,
}

/// 0x01FF: the own character as it enters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Me {
    pub actor: u32,
    /// Of the character, whatever map it is on.
    pub person: u32,
    /// Only the look, the name and the map are filled in.
    pub character: Character,
    pub spot: Spot,
    pub speed: i16,
    pub outfit: Outfit,
    /// In whom the character sits.
    pub seat: Option<Seat>,
    /// How far the own attack reaches.
    pub range: u8,
    /// The dungeon of the day is still to be had.
    pub daily: bool,
    /// See [`Own::Special`].
    pub special: bool,
    pub camp: Camp,
}

/// 0x020D: look of an actor that has appeared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub actor: u32,
    /// Of the character, whatever map it is on.
    pub person: u32,
    /// Only the look and the name are filled in. Race 0xFF is a creature, with its picture first in the outfit.
    pub character: Character,
    pub outfit: Outfit,
    /// Name of its party, if any.
    pub party: String,
    pub ring: String,
    pub sign: String,
    /// Button and title of its shop; 0 is no shop.
    pub shop: (u8, String),
    /// 1000 is normal.
    pub size: u32,
    /// Number of the motion it does, 0 for none.
    pub motion: u16,
    /// 1 or 2 while it rests.
    pub rest: u8,
    /// Item id of the god soul that follows it, 0 for none.
    pub soul: u32,
    /// Partners in its right hand, left hand, neck and chest: id, picture, item of the costume.
    pub partners: [[u32; 3]; 4],
    /// Job and level, and what it is in a bond: 0 nothing, 1 a master, from 2 on a pupil.
    pub standing: (u32, u32),
    pub bond: i8,
    pub camp: Camp,
}

/// Levels of the own character, and what it can still spend.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels {
    pub level: u32,
    /// First job, both second ones, third, joint and dual job.
    pub jobs: [u32; 6],
    /// Points for the values, and for the skills of the first job, both second ones and the third.
    pub points: [u32; 5],
}

impl Levels {
    /// The level of the job that the character has now (`0x8fd5a0`).
    pub fn job(&self, job: u32, joint: u32) -> u32 {
        let [first, second, technical, third, joint_level, _] = self.jobs;
        match job {
            _ if joint > 0 => joint_level,
            120 => third,
            _ => match job % 10 {
                3 => second,
                5 => technical,
                7 => third,
                _ => first,
            },
        }
    }
}

/// What the map server tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Me(Box<Me>),
    /// 0x0020: the character may go in a few seconds, if this is 0.
    MayLeave(i8),
    /// 0x0217, first value: speed of the own character.
    MySpeed(i16),
    /// 0x023A: levels of the own character (`0x86ddc0`).
    MyLevels(Levels),
    /// 0x026A: whether the dungeon of the day is still to be had (`0x86dc60`).
    Daily(bool),
    /// 0x0244: main job, joint job and dual job of the own character (`0x86dc80`).
    MyJob {
        job: u32,
        joint: u32,
        /// Series of the dual job, or 0.
        dual: u32,
    },
    /// 0x021C and 0x0221: what an actor has left of HP, MP, SP and EP, or can have at most.
    Points {
        actor: u32,
        most: bool,
        points: [u64; 4],
    },
    /// 0x0235: experience in the level and in that of the job, in thousandths.
    Experience([u32; 2]),
    /// About what the character carries.
    Carried(Carried),
    Effect(Effect),
    /// About blows and states.
    Fight(Fight),
    /// About skills.
    Skill(Skill),
    /// About items on the ground.
    Ground(Ground),
    /// About shops, the warehouse and trades.
    Goods(Goods),
    Craft(Craft),
    /// About the shops of the menu.
    Mall(Mall),
    Iris(Iris),
    /// Whether an item may change the face: 0 if so.
    Face(i8),
    /// About the values of the own character.
    Stats(Stats),
    /// From the script of an NPC.
    Script(Script),
    /// About other players, also from the login server.
    Social(Social),
    /// About the map itself, also from the login server.
    World(World),
    Quest(Quest),
    /// About who sits in whom.
    Possession(Possession),
    /// About partners and pets.
    Partner(Partner),
    /// Shops of players and golems.
    Stall(Stall),
    Bond(Bond),
    Journey(Journey),
    /// About the dual job.
    Dual(Dual),
    /// About the body, the parts and the chips of a DEM.
    Dem(Dem),
    Own(Own),
    Garden(Garden),
    /// Dungeons, captures and the main story.
    Depths(Depths),
    War(War),
    Recycle(Recycle),
    /// 0x03E9. Actor 0 and the negative ones are the system.
    Say {
        actor: i32,
        text: String,
    },
    /// 0x0407 and 0x0411: from the party or the ring.
    Group {
        audience: Audience,
        name: String,
        text: String,
    },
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
    /// 0x1211, 0x1225, 0x1234, and 0x17D5 for a golem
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
            0x026A => Self::Daily(b.long()? & 1 == 0),
            0x0217 => {
                let speeds = b.array(2, 19)?;
                let speed = speeds.first().ok_or(DecodeError::BadContentLen)?;
                Self::MySpeed(*speed as i16)
            }
            0x023A => {
                let mut levels = Levels {
                    level: b.uint(1)?,
                    ..Default::default()
                };
                for level in &mut levels.jobs {
                    *level = b.uint(1)?;
                }
                for points in &mut levels.points {
                    *points = b.uint(2)?;
                }
                Self::MyLevels(levels)
            }
            0x0244 => {
                let (job, joint) = (b.uint(4)?, b.uint(4)?);
                let dual = b.uint(2)?;
                Self::MyJob { job, joint, dual }
            }
            0x021C | 0x0221 => {
                let actor = b.uint(4)?;
                let mut points = [0; 4];
                let count = b.count(3)?;
                for points in &mut points[..count] {
                    *points = u64::from(b.uint(4)?) << 32 | u64::from(b.uint(4)?);
                }
                points[3] = b.uint(4)?.into();
                Self::Points {
                    actor,
                    most: opcode == 0x0221,
                    points,
                }
            }
            0x0235 => {
                let shares = [b.uint(4)?, b.uint(4)?];
                // Without this they are plain numbers, which only a DEM has.
                if b.uint(1)? != 1 {
                    return Ok(vec![Self::Dem(Dem::Experience(shares))]);
                }
                Self::Experience(shares)
            }
            // From the system.
            0x03ED => Self::Say {
                actor: 0,
                text: b.text(256)?,
            },
            0x03E9 => Self::Say {
                actor: b.uint(4)? as i32,
                text: b.text(256)?,
            },
            0x0407 | 0x0411 => Self::Group {
                audience: match opcode {
                    0x0407 => Audience::Party,
                    _ => Audience::Ring,
                },
                name: b.text(48)?,
                text: b.text(256)?,
            },
            0x11FD => {
                let (map, spot) = (b.uint(4)?, spot(&mut b)?);
                b.bytes(4)?;
                match b.uint(4)? {
                    1 | 2 => Self::Garden(Garden::Flight { map, spot }),
                    _ => Self::ChangeMap { map, spot },
                }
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
                let seat = possession::seat(&mut b)?;
                b.bytes(8)?;
                let appear = Self::Appear {
                    actor,
                    spot: Spot { cell, direction },
                    speed: Some(speed),
                };
                let is = Possession::Is { guest: actor, seat };
                return Ok(vec![appear, Self::Possession(is)]);
            }
            0x122F => {
                let actor = b.uint(4)?;
                b.bytes(15)?;
                let cell = cell(&mut b)?;
                // The client does not use the speed in here (`0x8da2a0`).
                b.uint(2)?;
                let direction = b.uint(1)? as u8;
                // Of two numbers of eight bytes the client keeps the low half.
                let (left, most) = (b.long()? as u32, b.long()? as u32);
                let points = |most, hp: u32| Self::Points {
                    actor,
                    most,
                    points: [hp.into(), 0, 0, 0],
                };
                let mut news = vec![
                    Self::Appear {
                        actor,
                        spot: Spot { cell, direction },
                        speed: None,
                    },
                    points(true, most),
                    points(false, left),
                ];
                news.extend(Partner::parse(opcode, packet)?.map(Self::Partner));
                return Ok(news);
            }
            0x1220 => {
                let (actor, kind, cell) = (b.uint(4)?, b.uint(4)?, cell(&mut b)?);
                let speed = b.uint(2)? as i16;
                let direction = b.uint(1)? as u8;
                // The client takes these for two numbers of eight bytes, which makes its bar full until the next change.
                let (left, most) = (b.uint(4)?, b.uint(4)?);
                b.bytes(8)?;
                let points = |most, hp: u32| Self::Points {
                    actor,
                    most,
                    points: [hp.into(), 0, 0, 0],
                };
                let monster = Self::Monster {
                    actor,
                    kind,
                    spot: Spot { cell, direction },
                    speed,
                };
                return Ok(vec![monster, points(true, most), points(false, left)]);
            }
            0x020D => Self::Info(Box::new(info(&mut b)?)),
            0x09E9 => {
                let actor = b.uint(4)?;
                let outfit = outfit(&mut b)?;
                b.bytes(1)?;
                Self::Dress { actor, outfit }
            }
            0x121C => {
                let (actor, motion) = (b.uint(4)?, b.uint(2)? as u16);
                let (repeat, speed) = (b.uint(1)? != 0, b.uint(4)?);
                // One for the script waits for its turn.
                match b.uint(1)? {
                    0 => Self::Motion {
                        actor,
                        motion,
                        repeat,
                        speed,
                    },
                    _ => Self::Script(Script::Motion {
                        actor,
                        motion,
                        repeat,
                        speed,
                    }),
                }
            }
            0x1211 | 0x1225 | 0x1234 | 0x17D5 => Self::Vanish(b.uint(4)?),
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
            _ => {
                if let Some(carried) = Carried::parse(opcode, packet)? {
                    return Ok(vec![Self::Carried(carried)]);
                }
                if let Some(effect) = Effect::parse(opcode, packet)? {
                    return Ok(vec![Self::Effect(effect)]);
                }
                if let Some(fight) = Fight::parse(opcode, packet)? {
                    return Ok(vec![Self::Fight(fight)]);
                }
                if let Some(skill) = Skill::parse(opcode, packet)? {
                    return Ok(vec![Self::Skill(skill)]);
                }
                if let Some(ground) = Ground::parse(opcode, packet)? {
                    return Ok(vec![Self::Ground(ground)]);
                }
                if let Some(craft) = Craft::parse(opcode, packet)? {
                    return Ok(vec![Self::Craft(craft)]);
                }
                if let Some(goods) = Goods::parse(opcode, packet)? {
                    return Ok(vec![Self::Goods(goods)]);
                }
                if let Some(mall) = Mall::parse(opcode, packet)? {
                    return Ok(vec![Self::Mall(mall)]);
                }
                if let Some(answer) = crate::face::parse(opcode, packet)? {
                    return Ok(vec![Self::Face(answer)]);
                }
                if let Some(iris) = Iris::parse(opcode, packet)? {
                    return Ok(vec![Self::Iris(iris)]);
                }
                if let Some(stats) = Stats::parse(opcode, packet)? {
                    return Ok(vec![Self::Stats(stats)]);
                }
                if let Some(social) = Social::parse(opcode, packet)? {
                    return Ok(vec![Self::Social(social)]);
                }
                if let Some(quest) = Quest::parse(opcode, packet)? {
                    return Ok(vec![Self::Quest(quest)]);
                }
                if let Some(world) = World::parse(opcode, packet)? {
                    return Ok(vec![Self::World(world)]);
                }
                if let Some(possession) = Possession::parse(opcode, packet)? {
                    return Ok(vec![Self::Possession(possession)]);
                }
                if let Some(partner) = Partner::parse(opcode, packet)? {
                    return Ok(vec![Self::Partner(partner)]);
                }
                if let Some(stall) = Stall::parse(opcode, packet)? {
                    return Ok(vec![Self::Stall(stall)]);
                }
                if let Some(bond) = Bond::parse(opcode, packet)? {
                    return Ok(vec![Self::Bond(bond)]);
                }
                if let Some(journey) = Journey::parse(opcode, packet)? {
                    return Ok(vec![Self::Journey(journey)]);
                }
                if let Some(dual) = Dual::parse(opcode, packet)? {
                    return Ok(vec![Self::Dual(dual)]);
                }
                if let Some(dem) = Dem::parse(opcode, packet)? {
                    return Ok(vec![Self::Dem(dem)]);
                }
                if let Some(own) = Own::parse(opcode, packet)? {
                    return Ok(vec![Self::Own(own)]);
                }
                if let Some(garden) = Garden::parse(opcode, packet)? {
                    return Ok(vec![Self::Garden(garden)]);
                }
                if let Some(news) = depths::news(opcode, packet)? {
                    return Ok(news);
                }
                if let Some(war) = War::parse(opcode, packet)? {
                    return Ok(vec![Self::War(war)]);
                }
                if let Some(recycle) = Recycle::parse(opcode, packet)? {
                    return Ok(vec![Self::Recycle(recycle)]);
                }
                let script = Script::parse(opcode, packet)?;
                return Ok(script.map(Self::Script).into_iter().collect());
            }
        };
        // Two of them also have something for the window with the values.
        let more = Stats::parse(opcode, packet)?.map(Self::Stats);
        // And one something for dungeons.
        let deep = Depths::parse(opcode, packet)?.map(Self::Depths);
        Ok([Some(one), more, deep].into_iter().flatten().collect())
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
    let animal = b.array(2, 3)?;
    let mount = Mount {
        item: b.uint(4)?,
        color: b.uint(1)? as u8,
        set: animal.first().copied().unwrap_or(0),
    };
    Ok(Outfit {
        pictures,
        hands,
        mount,
    })
}

fn me(b: &mut Body) -> Result<Me, DecodeError> {
    let (actor, number) = (b.uint(4)?, b.uint(4)?);
    b.uint(4)?;
    // `0x95a9c90`: where it is set there is no such dungeon (`0x5de270`).
    let elsewhere = b.uint(1)? != 0;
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
    let seat = possession::seat(b)?;
    b.bytes(17)?; // gold and more
    let pictures = b.array(4, 16)?;
    for _ in 0..3 {
        b.array(2, 3)?; // the hands and the animal, which the client does not look at in here
    }
    b.bytes(4 + 1)?;
    let range = b.uint(4)? as u8;
    b.uint(4)?;
    let camp = Camp {
        modes: [b.uint(4)?, b.uint(4)?],
        ..Default::default()
    };
    // Emblem and more.
    b.bytes(2 + 4 * 2 + 1)?;
    let special = b.uint(4)? & own::SPECIAL != 0;
    character.wait = b.uint(2)? as u16;
    let daily = !elsewhere && b.long()? & 1 == 0;
    Ok(Me {
        actor,
        person: number,
        character,
        spot,
        speed,
        outfit: Outfit {
            pictures,
            ..Default::default()
        },
        seat,
        range,
        daily,
        special,
        camp,
    })
}

fn info(b: &mut Body) -> Result<Info, DecodeError> {
    let (actor, number) = (b.uint(4)?, b.uint(4)?);
    let mut character = person(b)?;
    let outfit = outfit(b)?;
    let soul = b.uint(4)?;
    // Party and ring: a flag before the party's name, name, leader, id.
    b.bytes(1)?;
    let party = b.text(64)?;
    b.bytes(1 + 4)?;
    let ring = b.text(64)?;
    b.uint(1)?;
    let (sign, title) = (b.text(256)?, b.text(512)?);
    let shop = (b.uint(1)? as u8, title);
    let size = b.uint(4)?;
    let motion = b.uint(2)? as u16;
    b.bytes(1 + 4)?;
    let camp = Camp {
        modes: [b.uint(4)?, b.uint(4)?],
        side: b.uint(4)? as u8,
        group: b.uint(1)? as u8,
    };
    let rest = b.uint(1)? as u8;
    b.bytes(2)?;
    // The order is that of `0x851c60`. Lumeris writes the level one byte too early and no job.
    let (level, job) = (b.uint(1)?, b.uint(4)?);
    b.uint(4)?; // rank
    let bond = (b.uint(1)? as i8).saturating_add(1);
    // Behind all that is needed: a server that leaves it out loses nothing else.
    let (wait, partners) = last(b).unwrap_or_default();
    character.wait = wait;
    Ok(Info {
        actor,
        person: number,
        character,
        outfit,
        party,
        ring,
        sign,
        shop,
        size,
        motion,
        rest,
        standing: (job, level),
        bond,
        camp,
        soul,
        partners,
    })
}

/// The way to stand, and the partners that possess a player, at the end of 0x020D (`0x851c60` -> `0x904c30`).
fn last(b: &mut Body) -> Result<(u16, [[u32; 3]; 4]), DecodeError> {
    let wait = b.uint(2)? as u16;
    b.bytes(2)?;
    let lists = [b.array(4, 4)?, b.array(4, 4)?, b.array(4, 4)?];
    let one = |i: usize| lists.each_ref().map(|l| l.get(i).copied().unwrap_or(0));
    Ok((wait, std::array::from_fn(one)))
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
        let hi = |audience| say(audience, "Hi").unwrap();
        assert_eq!(hi(Audience::Near), bytes("03E8 03 486900"));
        assert_eq!(hi(Audience::Party), bytes("0406 01 00 03 486900"));
        assert_eq!(say(Audience::Ring, &"a".repeat(252)), None);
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
        let flight = change.replace("00000000", "00000001");
        let flies = News::Garden(Garden::Flight { map, spot });
        assert_eq!(news(&flight, 17), flies);
        // Where it goes can be a piece of a dungeon all the same.
        let all = News::parse(0x11FD, &bytes(&flight)).unwrap();
        assert!(matches!(
            all[1..],
            [News::Depths(Depths::Entered { grid: None, .. })]
        ));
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
        let levels = Levels {
            level: 60,
            jobs: [1, 2, 3, 4, 5, 6],
            points: [1, 2, 3, 4, 5],
        };
        assert_eq!(news(level, 19), News::MyLevels(levels));
        let jobs = [(1, 0), (3, 0), (5, 0), (7, 0), (120, 0), (3, 1)];
        let jobs = jobs.map(|(job, joint)| levels.job(job, joint));
        assert_eq!(jobs, [1, 2, 3, 4, 4, 5]);
        let left = "021C 00000010 03 00000000000002BC 0000000000000032 000000000000003C 00000000";
        let points = News::Points {
            actor: 16,
            most: false,
            points: [700, 50, 60, 0],
        };
        assert_eq!(news(left, 35), points);
        let shares = "0235 000001C8 0000000A 01 00000000 0000000000000000";
        assert_eq!(news(shares, 11), News::Experience([456, 10]));
        let said = News::Say {
            actor: 16,
            text: "Hi".into(),
        };
        assert_eq!(news("03E9 00000010 03 486900", 10), said);
        let party = News::Group {
            audience: Audience::Party,
            name: "A".into(),
            text: "Hi".into(),
        };
        assert_eq!(news("0407 02 4100 03 486900", 9), party);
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
        p.extend(bytes("02 00000007 00000008 00 00 00 00000000 00 00000003"));
        p.extend([0; 22]);
        p.extend(bytes("01 0000000F 0003 0000000000020436"));
        let News::Me(me) = News::parse(0x01FF, &p).unwrap().remove(0) else {
            panic!()
        };
        assert_eq!((me.actor, me.person), (16, 42));
        assert_eq!((me.speed, me.range, me.seat), (410, 3, None));
        assert!(me.daily && me.special);
        assert_eq!(me.character.wait, 3);
        let done = bytes("026A 0000000000000001");
        assert_eq!(News::parse(0x026A, &done).unwrap(), [News::Daily(false)]);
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
        p.extend(bytes(
            "01 00000009 03 000100000002 03 000000000000 03 001900000000",
        ));
        p.extend(bytes("00000009 04 00000001 00 02 5000 01"));
        p.extend(bytes("00000000 01 00 01 01 00 01 00 00 000003E8 006F 00"));
        p.extend([0; 17]);
        // Rest, two more, level, job, rank and bond.
        p.extend(bytes("01 00 00 3C 00000007 00000000 00"));
        let News::Info(info) = News::parse(0x020D, &p).unwrap().remove(0) else {
            panic!()
        };
        assert_eq!((info.actor, info.size), (5, 1000));
        assert_eq!((info.motion, info.rest), (111, 1));
        assert_eq!((info.standing, info.bond), ((7, 60), 1));
        assert_eq!((info.person, info.party.as_str()), (42, "P"));
        assert_eq!(
            (info.ring.as_str(), info.sign.as_str(), info.shop),
            ("", "", (0, String::new()))
        );
        assert_eq!((info.character.race, info.character.wing), (1, 2));
        assert_eq!(info.outfit.hands, [vec![1, 0, 2], vec![0; 3]]);
        for n in 0..p.len() {
            assert!(News::parse(0x020D, &p[..n]).is_err());
        }
        let mount = Mount {
            item: 9,
            color: 4,
            set: 25,
        };
        assert_eq!((info.outfit.mount, info.soul), (mount, 1));
        assert_eq!(info.partners, [[0; 3]; 4]);
        p.extend([0, 2, 0, 0]);
        p.extend(bytes("01 00000007 01 00000008 01 00000009"));
        let News::Info(info) = News::parse(0x020D, &p).unwrap().remove(0) else {
            panic!()
        };
        assert_eq!((info.partners[0], info.character.wait), ([7, 8, 9], 2));
    }
}
