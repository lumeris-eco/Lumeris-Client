//! Master and pupil, and whom the player does not want to hear.
//!
//! From eco.exe: being asked `0x81ed70` and `0x81eac0`, answers `0x81eba0`, `0x81ee50` and `0x81f020`, who belongs to whom `0x851be0`, `0x86d980` and `0x86d8e0`,
//! rows of the menus `0x9179a0`, `0x87f620`, `0x87f770` and `0x91d590`, the end `0x6901c0`, the block list `0x910050`, `0x81e7e0`, `0x90d820`, `0x87e4f0` and `0x90d450`.
//!
//! Not here: the tabs of the community window for both. Lumeris makes no bonds and keeps no block list.

use crate::info::Texts;
use crate::social_ui::Choice;
use eco_protocol::bond::{self, Bond};
use std::collections::BTreeMap;

const MOST_BLOCKED: usize = 20;

/// Third jobs, and the second ones that cannot be pupils any more.
const MASTERS: [u32; 13] = [
    0x07, 0x11, 0x1B, 0x25, 0x2F, 0x39, 0x43, 0x4D, 0x57, 0x61, 0x6B, 0x75, 0x78,
];
#[rustfmt::skip]
const SECOND: [u32; 24] = [
    0x03, 0x05, 0x0D, 0x0F, 0x17, 0x19, 0x21, 0x23, 0x2B, 0x2D, 0x35, 0x37, 0x3F, 0x41, 0x49, 0x4B, 0x53, 0x55, 0x5D, 0x5F,
    0x67, 0x69, 0x71, 0x73,
];

/// Job and level.
type Standing = (u32, u32);

fn can_teach((job, level): Standing) -> bool {
    MASTERS.contains(&job) || level >= 55
}

fn can_learn((job, level): Standing) -> bool {
    !MASTERS.contains(&job) && !SECOND.contains(&job) && level < 50
}

/// Somebody asks for a bond: the number and what is asked.
pub struct Question {
    pub text: String,
    pub yes: Vec<u8>,
    pub no: Vec<u8>,
}

#[derive(Default)]
pub struct Bonds {
    pub own: Standing,
    /// Job and level of others, and what each is: 0 nothing, 1 a master, from 2 on a pupil.
    seen: BTreeMap<u32, (Standing, i8)>,
    /// The master, and up to three pupils; 0 is nobody.
    rows: [u32; 4],
    /// The last row that can be in use.
    last: i8,
    /// For the next frame, which knows the letters.
    pub asked: Vec<Question>,
    blocked: Vec<(u32, String)>,
    /// Who is to be blocked.
    pub to_block: String,
}

impl Bonds {
    pub fn see(&mut self, person: u32, standing: Standing, value: i8) {
        self.seen.insert(person, (standing, value));
    }

    fn value(&self, person: u32) -> i8 {
        self.seen.get(&person).map_or(0, |s| s.1)
    }

    pub fn bound(&self, person: u32) -> bool {
        self.value(person) != 0
    }

    /// Gives lines from the system. `me`: number of the own character.
    pub fn hear(&mut self, news: Bond, me: u32, texts: &Texts) -> Vec<String> {
        let line = |key: &str| vec![texts.get(key).to_owned()];
        match news {
            Bond::Asked {
                person,
                name,
                master,
            } => {
                let text = texts.get("GAME_BOND_REQ_TEXT").replacen("%s", &name, 1);
                let reply = |yes| bond::reply(master, person, yes);
                let (yes, no) = (reply(true), reply(false));
                self.asked.push(Question { text, yes, no });
            }
            Bond::Answer(opcode @ (0x1FE1 | 0x1FE5), code @ -11..=0) => {
                let who = if opcode == 0x1FE1 { "PUPIL" } else { "MASTER" };
                let mut lines = line(&format!("GAME_BOND_{who}INVITATION_ERROR_{}", -code));
                if code == 0 {
                    lines.extend(line("GAME_BOND_BOND_DETAIL"));
                }
                return lines;
            }
            Bond::Answer(0x1FE9, code) if code != 0 => return line("GAME_BOND_RELEASE_ERROR_1"),
            Bond::Answer(0x1F47, 0) => {
                let text = texts.get("GAME_SMSG_BLOCKLIST_REGIST");
                return vec![text.replacen("%s", &self.to_block, 1)];
            }
            Bond::Answer(0x1F47, code @ -3..=-1) => {
                return line(&format!("GAME_SMSG_BLOCKLIST_REGISTERR{}", -code));
            }
            Bond::Answer(..) => {}
            Bond::Rank { person, index } => {
                self.seen.entry(person).or_default().1 = index.saturating_add(1);
                if person == me && index == -1 {
                    return line("GAME_BOND_RELEASE_ERROR_0");
                }
            }
            Bond::Member {
                index: -1, person, ..
            } => {
                if self.rows[0] == person {
                    self.rows = [0; 4];
                } else if let Some(at) = self.rows.iter().position(|&p| p == person) {
                    self.rows[at..].rotate_left(1);
                    self.rows[3] = 0;
                }
            }
            Bond::Member { index, person, .. } => {
                if let Some(row) = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.rows.get_mut(i))
                {
                    *row = person;
                    if person == me {
                        self.seen.entry(me).or_default().1 = index + 1;
                    }
                    if self.value(me) > 1 {
                        self.last = self.last.max(index);
                    }
                }
            }
            Bond::Points { limit, .. } => {
                let before = std::mem::replace(&mut self.last, limit as i8);
                if before < self.last {
                    return line("GAME_BOND_BONDNUM_ADD");
                }
            }
            Bond::Blocked { person, name } => {
                self.blocked.retain(|b| b.0 != person);
                if self.blocked.len() < MOST_BLOCKED {
                    self.blocked.push((person, name));
                }
            }
        }
        Vec::new()
    }

    pub fn blocks(&self, name: &str) -> bool {
        !name.is_empty() && self.blocked.iter().any(|b| b.1 == name)
    }

    pub fn may_block(&self, name: &str) -> bool {
        self.blocked.len() < MOST_BLOCKED && !self.blocks(name)
    }

    /// What an advertisement of a master sends (`0x7ba5f0`): level 50 still counts as a pupil there.
    pub fn answer_advert(&self, person: u32) -> Option<Vec<u8>> {
        let (job, level) = self.own;
        let teaches = can_teach(self.own);
        (teaches || can_learn((job, level.saturating_sub(1)))).then(|| bond::ask(teaches, person))
    }

    /// The row about a bond in the menu of somebody.
    pub fn row(&self, me: u32, person: u32, texts: &Texts) -> Option<(&'static str, Choice)> {
        let own = self.own;
        let (other, value) = self.seen.get(&person).copied().unwrap_or_default();
        let ends = |packets| {
            let text = texts.get("GAME_BOND_LISTDELETE").to_owned();
            Some(("GAME_RMENU_LEAVE_BOND", Choice::EndBond(text, packets)))
        };
        if person == me {
            if self.value(me) <= 0 {
                return None;
            }
            return ends(match self.value(me) {
                1 => {
                    let pupils = self.rows[1..].iter().take_while(|&&p| p != 0);
                    pupils.map(|&p| bond::end(p)).collect()
                }
                _ => vec![bond::end(self.rows[0])],
            });
        }
        let free = can_learn(own) && self.value(me) == 0 || can_learn(other) && value == 0;
        let fits = can_teach(own) && can_learn(other) || can_learn(own) && can_teach(other);
        if fits && free {
            let packet = bond::ask(can_teach(own), person);
            return Some(("GAME_RMENU_INVITE_BOND", Choice::Tell(packet)));
        }
        let last = self.last.clamp(0, 3) as usize;
        let known = if can_teach(own) {
            &self.rows[1..=last]
        } else {
            &self.rows[..1]
        };
        let bound = self.value(me) > 0 && value > 0 && known.contains(&person);
        bound.then(|| ends(vec![bond::end(person)])).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_can_teach_whom() {
        let texts = Texts::open(std::path::Path::new("../../data")).unwrap();
        let mut b = Bonds {
            own: (1, 60),
            ..Default::default()
        };
        let row = |b: &Bonds, person| b.row(1, person, &texts).map(|r| r.1);
        b.see(2, (1, 10), 0);
        b.see(3, (3, 10), 0);
        assert_eq!(row(&b, 2), Some(Choice::Tell(bond::ask(true, 2))));
        assert_eq!((row(&b, 3), row(&b, 1)), (None, None));
        b.own = (1, 49);
        b.see(3, (7, 10), 0);
        assert_eq!(row(&b, 3), Some(Choice::Tell(bond::ask(false, 3))));
        assert_eq!(b.answer_advert(3), Some(bond::ask(false, 3)));
        b.own = (1, 50);
        assert_eq!(b.answer_advert(3), Some(bond::ask(false, 3)));
        b.own = (1, 51);
        assert_eq!(b.answer_advert(3), None);
        // As a master of two.
        b.own = (1, 60);
        let member = |index, person| Bond::Member {
            index,
            person,
            name: String::new(),
            map: 0,
            online: true,
        };
        for (index, person) in [(0, 1), (1, 2), (2, 3)] {
            b.hear(member(index, person), 1, &texts);
        }
        let points = |limit| Bond::Points {
            now: 0,
            all: 0,
            limit,
        };
        assert_eq!(b.hear(points(2), 1, &texts).len(), 1);
        assert_eq!(b.hear(points(2), 1, &texts).len(), 0);
        b.see(2, (1, 10), 2);
        let ends = |packets| {
            Some(Choice::EndBond(
                texts.get("GAME_BOND_LISTDELETE").into(),
                packets,
            ))
        };
        assert_eq!(row(&b, 2), ends(vec![bond::end(2)]));
        assert_eq!(row(&b, 1), ends(vec![bond::end(2), bond::end(3)]));
        b.hear(member(-1, 2), 1, &texts);
        assert_eq!((row(&b, 2), b.rows), (None, [1, 3, 0, 0]));
        // A number that no list has.
        b.hear(member(100, 9), 1, &texts);
        b.hear(member(-9, 9), 1, &texts);
    }

    #[test]
    fn a_block_list() {
        let texts = Texts::open(std::path::Path::new("../../data")).unwrap();
        let mut b = Bonds::default();
        for person in 0..30 {
            b.hear(
                Bond::Blocked {
                    person,
                    name: format!("N{person}"),
                },
                1,
                &texts,
            );
        }
        assert!(b.blocks("N19") && !b.blocks("N20") && !b.blocks("") && !b.may_block("X"));
    }
}
