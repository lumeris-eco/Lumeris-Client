//! Party, ring and friends of the character, and what the player reads about them. The windows are in `social_ui`.
//!
//! From eco.exe: party `0x90e810`, `0x90e530`, `0x90de90`, `0x910190`, `0x910b70`, `0x910c20` and `0x864730`, ring `0x90e850`, `0x90db80` and `0x867060`,
//! friends `0x871ef0`, refusals of the system `0x86b030`, answers to a trade `0x86ba80`.

use crate::bonds::Bonds;
use crate::field::Row;
use crate::info::Texts;
use crate::values::Own;
use eco_protocol::social::{Request, Social};

/// `0x86b030`; 27 and 28 are empty lines there.
#[rustfmt::skip]
const SYSTEM: [&str; 39] = [
    "SAVEPOINT", "SHORTOFMONEY", "SHORTOFDEPOSIT", "WAREHOUSECROWDED", "POSTUREBLOW", "POSTURESLASH", "POSTURESTAB", "POSTURETHROW",
    "POSTUREERROR", "SKILLLEARN_SUCCESS", "SKILLLEARN_FAILED", "SKILLLEARN_SKILLNOTFOUND", "SKILLLEARN_SLOT", "SKILLLEARN_LEVEL",
    "SKILLLEARN_RACE", "SKILLLEARN_SEX", "SKILLLEARN_JOBLV", "SKILLLEARN_MASTERY", "SKILLLEARN_ELEMENT", "SKILLLEARN_NEEDSKILL",
    "SKILLLEARN_NOTLEARNSKILL", "SKILLLEARN_ALREADY_LEARNED", "SKILLLEARN_JOB", "SHOP_CARDNOTFOUND", "SHOP_SHORTOFMONEY",
    "SHOP_SHORTOFDEPOSIT", "SHOP_SHORTOFCP", "", "", "BANK_DEPOSITMAX", "BANK_MONEY_MAX", "WAREHOUSE_FULL", "PLACE_NOT_USE",
    "CAPACITY_OVER", "PAYLOAD_OVER", "TRANCER_CAPACITY_OVER", "TRANCER_PAYLOAD_OVER", "IDENTIFY_BY_STACK", "SHOP_ITEMMAX",
];

/// How many a party can have.
const PARTY_MOST: usize = 8;
/// Of [`Person::rights`]: the master, and whoever may invite or kick.
const MASTER: u32 = 1;
const INVITES: u32 = 4;
const KICKS: u32 = 8;

/// Someone of the party, of the ring or of the friends.
#[derive(Default, Clone)]
pub struct Person {
    pub id: u32,
    /// 0 leads the party.
    pub index: i32,
    pub name: String,
    /// Of a friend also what it does; 0 is offline.
    pub state: u8,
    pub points: [u32; 3],
    pub most: [u32; 3],
    /// Its states, as in [`Fight::States`](eco_protocol::fight::Fight::States).
    pub words: [u32; 11],
    pub map: u32,
    pub cell: (i32, i32),
    pub job: i32,
    pub level: u32,
    pub job_level: u32,
    pub rights: u32,
    pub comment: String,
}

/// Somebody asks for something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub what: Request,
    pub person: u32,
    pub name: String,
    pub group: String,
}

/// What has to be done elsewhere.
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    /// From the system.
    Line(String),
    /// Something else than what the system says, with its number in the chat.
    Said(i32, String, String),
    Ask(Asked),
    NotAsked(u32),
    /// A line for the window of a whisper: from whom, and whether it is an error.
    Whisper(String, String, bool),
}

/// What the player changes with the windows, before the server knows.
pub enum Change {
    Trading(bool),
    Allows(u32),
    Blocks(String),
    Comment(String),
}

#[derive(Default)]
pub struct Circle {
    /// Number of the own character.
    pub me: u32,
    pub party: Option<String>,
    pub members: Vec<Person>,
    pub ring: Option<String>,
    /// How many are in the ring, and how many can be.
    pub ring_size: (u32, u32),
    pub ring_members: Vec<Person>,
    pub friends: Vec<Person>,
    pub my_state: u8,
    pub my_comment: String,
    /// What others may do to the own character.
    pub allows: u32,
    /// A trade was asked for or goes on.
    pub trading: bool,
    pub bonds: Bonds,
    pub stance: Stance,
}

/// What possession has to do with whoever a menu is for.
#[derive(Default)]
pub struct Stance {
    pub rows: Vec<(&'static str, Row)>,
    /// The own character possesses somebody or something, this one in the second case.
    pub inside: bool,
    pub host: bool,
}

fn find(list: &mut [Person], id: u32) -> Option<&mut Person> {
    list.iter_mut().find(|p| p.id == id)
}

/// The one with this number, new if it is not there yet.
fn known(list: &mut Vec<Person>, id: u32) -> &mut Person {
    let at = list.iter().position(|p| p.id == id).unwrap_or_else(|| {
        list.push(Person {
            id,
            ..Default::default()
        });
        list.len() - 1
    });
    &mut list[at]
}

fn refusal(opcode: u16, code: i32) -> Option<String> {
    let n = code.checked_neg().filter(|&n| n > 0)?;
    let key = match (opcode, n) {
        (0x19D1, 1) => "GAME_SMSG_PARTYINV_E_NOTFOUND".into(),
        (0x19D1, 2) => "GAME_SMSG_PARTYINV_E_SVERR".into(),
        (0x19D1, 3) => "GAME_SMSG_PARTYINV_E_DENY".into(),
        (0x19D1, 4) => "GAME_SMSG_PARTYINV_FALSE".into(),
        (0x19CC, 1..=3 | 10..=12) => format!("GAME_SMSG_PARTY_JOINERR{n}"),
        (0x19CE, 1) => "GAME_SMSG_PARTY_LEAVEERR1".into(),
        (0x19D3, 1) => "GAME_SMSG_PARTY_KICKERR1".into(),
        (0x1AB3 | 0x1AB9 | 0x1ABA | 0x1ABE | 0x1ADC, 1..=6) => format!("GAME_RING_ERR_{n}"),
        (0x0A0B, 1..=15) => format!("GAME_SMSG_TRADE_REQERR{n}"),
        (0x00D6, 1..=6) => format!("GAME_SMSG_FRIEND_REGISTERR{n}"),
        (0x00D9, 1) => "GAME_SMSG_FRIEND_DELETEERR1".into(),
        _ => return None,
    };
    Some(key)
}

impl Circle {
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Trading(on) => self.trading = on,
            Change::Allows(bits) => self.allows = bits,
            Change::Blocks(name) => self.bonds.to_block = name,
            Change::Comment(line) => self.my_comment = line,
        }
    }

    pub fn hear(&mut self, news: Social, texts: &Texts) -> Vec<Effect> {
        let line = |key: &str| vec![Effect::Line(texts.get(key).to_owned())];
        match news {
            Social::System(39) => return line("GAME_SMSG_RECV_NOT_USE_PPROTECT"),
            Social::System(n) => {
                return match SYSTEM.get(usize::from(n)) {
                    Some(name) => line(&format!("GAME_SMSG_RECV_{name}_TEXT")),
                    None => {
                        let text = format!("talk_system, error code [ {}]", n as i16);
                        vec![Effect::Said(-2, String::new(), text)]
                    }
                };
            }
            Social::Shout { name, text } if !text.is_empty() => {
                return vec![Effect::Said(-11, name, text)];
            }
            Social::Allows(bits) => self.allows = bits,
            Social::Asked {
                what,
                person,
                name,
                group,
            } => {
                self.trading |= what == Request::Trade;
                return vec![Effect::Ask(Asked {
                    what,
                    person,
                    name,
                    group,
                })];
            }
            Social::NotAsked(person) => return vec![Effect::NotAsked(person)],
            Social::Answer(opcode, code) => {
                if opcode == 0x0A0B {
                    self.trading = false;
                }
                return refusal(opcode, code).map_or(Vec::new(), |key| line(&key));
            }
            Social::Party { name, how } => {
                self.party = Some(name);
                match how {
                    0 => return line("GAME_SMSG_PARTY_CREATE"),
                    1 => return line("GAME_SMSG_PARTY_JOIN"),
                    _ => {}
                }
            }
            Social::PartyOver { how, .. } => {
                (self.party, self.members) = (None, Vec::new());
                match how {
                    1 => return line("GAME_SMSG_PARTY_DISSOLVE"),
                    2 => return line("GAME_SMSG_PARTY_LEAVE"),
                    3 => return line("GAME_SMSG_PARTY_KICK"),
                    _ => {}
                }
            }
            Social::PartyRule(rule) => {
                let rule = texts.get(&format!("GAME_SMSG_PARTY_DROP_RULE_{rule}"));
                let text = texts.get("GAME_SMSG_PARTY_DROP_RULE_CHANGED");
                return vec![Effect::Line(text.replace("%s", rule))];
            }
            Social::Member {
                index,
                person,
                name,
            } => {
                if index < 0 {
                    self.members.retain(|p| p.id != person);
                } else {
                    let member = known(&mut self.members, person);
                    (member.index, member.name) = (index, name);
                    self.members.sort_by_key(|p| p.index);
                }
            }
            Social::Online { person, online } => {
                for list in [&mut self.members, &mut self.ring_members] {
                    if let Some(p) = find(list, person) {
                        p.state = online.into();
                    }
                }
            }
            Social::Health {
                person,
                points,
                most,
            } => {
                if let Some(p) = find(&mut self.members, person) {
                    (p.points, p.most) = (points, most);
                }
            }
            Social::States { person, words } => {
                if let Some(p) = find(&mut self.members, person) {
                    p.words = words;
                }
            }
            Social::At { person, map, cell } => {
                if let Some(p) = find(&mut self.members, person) {
                    (p.map, p.cell) = (map, cell);
                }
            }
            Social::Job {
                person,
                form,
                job,
                level,
                job_level,
            } => {
                for list in [&mut self.members, &mut self.ring_members] {
                    if let Some(p) = find(list, person).filter(|p| p.state != 0) {
                        p.job = if form == 3 { -100 } else { job as i32 };
                        (p.level, p.job_level) = (level, job_level);
                    }
                }
            }
            Social::Ring {
                name,
                how,
                members,
                most,
                ..
            } => {
                (self.ring, self.ring_size) = (Some(name), (members, most));
                match how {
                    0 => return line("GAME_RING_ORGANIZE"),
                    1 => return line("GAME_RING_ENTER"),
                    _ => {}
                }
            }
            Social::RingOver { how, .. } => {
                (self.ring, self.ring_members) = (None, Vec::new());
                match how {
                    1 => return line("GAME_RING_DISSOLVE"),
                    2 => return line("GAME_RING_LEAVE"),
                    3 => return line("GAME_RING_KICK"),
                    _ => {}
                }
            }
            Social::RingMember {
                index,
                person,
                name,
                rights,
                ..
            } => {
                if index < 0 {
                    self.ring_members.retain(|p| p.id != person);
                } else {
                    let member = known(&mut self.ring_members, person);
                    (member.index, member.name, member.rights) = (index, name, rights);
                }
            }
            Social::RingRights { person, rights } => {
                if let Some(p) = find(&mut self.ring_members, person) {
                    p.rights = rights;
                }
            }
            Social::RingSize { members, most } => self.ring_size = (members, most),
            Social::Friend { person, gone: true } => {
                let at = self.friends.iter().position(|p| p.id == person);
                if let Some(friend) = at.map(|at| self.friends.remove(at)) {
                    let text = texts.get("GAME_SMSG_FRIEND_DELETE");
                    return vec![Effect::Line(text.replace("%s", &friend.name))];
                }
            }
            Social::Friend { person, .. } => {
                known(&mut self.friends, person);
            }
            Social::FriendInfo {
                person,
                name,
                job,
                level,
                job_level,
                map,
                state,
                comment,
            } => {
                *known(&mut self.friends, person) = Person {
                    id: person,
                    name,
                    job: job as i32,
                    level,
                    job_level,
                    map,
                    state,
                    comment,
                    ..Default::default()
                };
            }
            Social::FriendMe { state, comment } => {
                (self.my_state, self.my_comment) = (state, comment);
            }
            Social::FriendJob {
                person,
                job,
                level,
                job_level,
            } => {
                if let Some(p) = find(&mut self.friends, person) {
                    (p.job, p.level, p.job_level) = (job as i32, level, job_level);
                }
            }
            Social::FriendMap { person, map } => {
                if let Some(p) = find(&mut self.friends, person) {
                    p.map = map;
                }
            }
            Social::FriendState { person, state } => {
                if let Some(p) = find(&mut self.friends, person) {
                    p.state = state;
                    if state == 0 {
                        (p.level, p.job_level, p.job, p.map) = (0, 0, 0, 0);
                        p.comment.clear();
                    }
                }
            }
            Social::FriendComment { person, comment } => {
                if let Some(p) = find(&mut self.friends, person) {
                    p.comment = comment;
                }
            }
            Social::Whisper { name, text } if name.chars().count() < 20 => {
                return vec![Effect::Whisper(name, text, false)];
            }
            Social::Unheard(name) => {
                let text = texts.get("GAME_LOG_NOT_FOUND_ADDR").replace("%s", &name);
                return vec![Effect::Whisper(name, text, true)];
            }
            // The rest is not about these lists.
            _ => {}
        }
        Vec::new()
    }

    /// The own row shows what is known here (`0x910190`).
    pub fn mirror(&mut self, own: &Own, job: i32, map: u32, cell: (i32, i32)) {
        let me = self.me;
        for list in [&mut self.members, &mut self.ring_members] {
            if let Some(p) = find(list, me) {
                let small = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
                p.points = std::array::from_fn(|i| small(own.points[i]));
                p.most = std::array::from_fn(|i| small(own.most[i]));
                (p.state, p.map, p.cell, p.job) = (1, map, cell, job);
                (p.level, p.job_level) = (own.levels.level, own.job_level());
            }
        }
    }

    pub fn leads(&self) -> bool {
        self.members.iter().any(|p| p.id == self.me && p.index == 0)
    }

    /// In no party, or at the head of one that has room (`0x90d460`).
    pub fn may_invite(&self) -> bool {
        self.party.is_none() || self.leads() && self.members.len() < PARTY_MOST
    }

    fn rights(&self) -> u32 {
        let me = self.ring_members.iter().find(|p| p.id == self.me);
        me.map_or(0, |p| p.rights)
    }

    /// `0x53c540`
    pub fn may_invite_to_ring(&self) -> bool {
        let (now, most) = self.ring_size;
        self.ring.is_some() && self.rights() & (MASTER | INVITES) != 0 && now < most
    }

    pub fn may_kick_from_ring(&self) -> bool {
        self.rights() & (MASTER | KICKS) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_party_and_friends() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut c = Circle {
            me: 1,
            ..Default::default()
        };
        assert!(c.may_invite() && !c.leads());
        let lines = |c: &mut Circle, news| -> Vec<String> {
            let lines = c.hear(news, &texts).into_iter().map(|e| match e {
                Effect::Line(text) => text,
                other => format!("{other:?}"),
            });
            lines.collect()
        };
        let party = Social::Party {
            name: "P".into(),
            how: 0,
        };
        assert_eq!(lines(&mut c, party), ["Party successfully created"]);
        for (index, person) in [(1, 2), (0, 1), (2, 3)] {
            let name = format!("n{person}");
            let member = Social::Member {
                index,
                person,
                name,
            };
            lines(&mut c, member);
        }
        let order: Vec<_> = c.members.iter().map(|p| p.id).collect();
        assert!(order == [1, 2, 3] && c.leads() && c.may_invite());
        // Whoever is not there has no level.
        let job = |person| Social::Job {
            person,
            form: 0,
            job: 3,
            level: 9,
            job_level: 4,
        };
        lines(&mut c, job(2));
        assert_eq!(c.members[1].level, 0);
        let online = Social::Online {
            person: 2,
            online: true,
        };
        lines(&mut c, online);
        lines(&mut c, job(2));
        assert_eq!((c.members[1].level, c.members[1].job), (9, 3));
        let gone = Social::Member {
            index: -1,
            person: 3,
            name: String::new(),
        };
        lines(&mut c, gone);
        assert_eq!(c.members.len(), 2);
        let over = Social::PartyOver {
            name: "P".into(),
            how: 2,
        };
        assert_eq!(lines(&mut c, over), ["You have left the party"]);
        assert!(c.members.is_empty() && c.party.is_none());

        lines(
            &mut c,
            Social::Friend {
                person: 7,
                gone: false,
            },
        );
        assert_eq!(c.friends.len(), 1);
        let gone = lines(
            &mut c,
            Social::Friend {
                person: 7,
                gone: true,
            },
        );
        assert_eq!(gone.len(), 1);
    }

    #[test]
    fn every_refusal_has_a_text() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        for name in SYSTEM.iter().filter(|n| !n.is_empty()) {
            let key = format!("GAME_SMSG_RECV_{name}_TEXT");
            assert!(!texts.get(&key).is_empty(), "{key}");
        }
        let mut c = Circle::default();
        let gold = c.hear(Social::System(1), &texts);
        assert_eq!(gold, [Effect::Line("Not enough gold".into())]);
        for (opcode, most) in [
            (0x19D1, 4),
            (0x19CC, 3),
            (0x0A0B, 15),
            (0x00D6, 6),
            (0x1AB3, 6),
        ] {
            for n in 1..=most {
                let key = refusal(opcode, -n).unwrap();
                assert!(!texts.get(&key).is_empty(), "{key}");
            }
            assert_eq!(refusal(opcode, 0), None);
        }
        assert_eq!(refusal(0x19D1, i32::MIN), None);
    }
}
