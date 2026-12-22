//! Quests, missions, and what the server marks on the small map.
//!
//! From eco.exe: offers `0x865940`, the quest `0x865a50`, its progress `0x865b90` and time `0x865b20`, points `0x865b50`, the choice `0x865970`,
//! missions `0x832dfa` and `0x85e000`, searches `0x848360` and `0x81f110`, leader of a war `0x85bd30`.

use crate::DecodeError;
use crate::login::Body;

/// Of [`Task::state`].
pub const NONE: u8 = 0;
pub const RUNNING: u8 = 1;
pub const DONE: u8 = 2;
pub const FAILED: u8 = 3;

/// The quest that the character is on.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: u32,
    pub state: u8,
    /// Who gives it, and between whom something is carried.
    pub npcs: [u32; 3],
    pub maps: [u32; 3],
    /// Monsters or items, how many are needed, at most, and there already.
    pub things: [u32; 3],
    pub need: [u32; 3],
    pub most: [u32; 3],
    pub progress: [u32; 3],
    /// Negative is for ever.
    pub minutes: i32,
    pub experience: u32,
    pub job_experience: u32,
    pub gold: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quest {
    /// 0x1964: to choose from.
    Offers(Vec<u32>),
    /// 0x1969
    Task(Box<Task>),
    /// 0x196A
    Open,
    /// 0x196E: points, and hours to the next one.
    Points(u32, u32),
    /// 0x197D
    Hours(u32),
    /// 0x1973
    Progress([u32; 3]),
    /// 0x1978: minutes that are left.
    Minutes(i32),
    /// 0x1987
    State(u8),
    /// 0x198C
    Over,
    /// 0x1A04: the item that pays, and what there is to choose from.
    Missions(u32, Vec<u32>),
    /// 0x1A06
    CloseMissions,
    /// 0x1A07
    Mission {
        id: u32,
        step: u32,
        state: u8,
        progress: Vec<u32>,
        seconds: u32,
    },
    /// 0x1A08
    MissionStep {
        id: u32,
        step: u32,
        progress: Vec<u32>,
    },
    /// 0x1A09
    MissionState(u32, u8),
    /// 0x0696: monsters that can be searched for.
    Monsters(Vec<u32>),
    /// 0x0698, 0x069A, 0x069B: cells where monsters or bosses are.
    Marks { bosses: bool, cells: Vec<(u8, u8)> },
    /// 0x1B68
    Leader(Option<(u8, u8)>),
    /// 0x0F3D: a place that flashes for a while.
    Ping((u8, u8)),
}

fn three(b: &mut Body) -> Result<[u32; 3], DecodeError> {
    let list = b.array(4, 3)?;
    let mut all = [0; 3];
    all.iter_mut().zip(list).for_each(|(to, n)| *to = n);
    Ok(all)
}

impl Quest {
    /// Nothing for other packets.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            // Lumeris sends more than the numbers; the client has the rest in its own tables.
            0x1964 => Self::Offers(b.array(4, 100)?),
            0x1969 => {
                let id = b.uint(4)?;
                let npcs = three(&mut b)?;
                let state = b.uint(1)? as u8;
                let (maps, things, need) = (three(&mut b)?, three(&mut b)?, three(&mut b)?);
                let minutes = b.uint(4)? as i32;
                // The client keeps the lower half.
                let (experience, job_experience) = (b.long()? as u32, b.long()? as u32);
                Self::Task(Box::new(Task {
                    id,
                    state,
                    npcs,
                    maps,
                    things,
                    need,
                    most: need,
                    progress: [0; 3],
                    minutes,
                    experience,
                    job_experience,
                    gold: b.uint(4)?,
                }))
            }
            0x196A => Self::Open,
            0x196E => {
                let (points, hours) = (b.uint(2)?, b.uint(4)?);
                b.uint(4)?;
                Self::Points(points, hours)
            }
            0x197D => Self::Hours(b.uint(4)?),
            0x1973 => Self::Progress(three(&mut b)?),
            0x1978 => Self::Minutes(b.uint(4)? as i32),
            0x1987 => Self::State(b.uint(1)? as u8),
            0x198C => Self::Over,
            0x1A04 => {
                // Lumeris leaves out the item, which makes a list of its own in front.
                let count = packet.get(2).copied().unwrap_or(0);
                if packet.len() == 3 + 4 * usize::from(count) {
                    return Ok(Some(Self::Missions(0, b.array(4, 252)?)));
                }
                Self::Missions(b.uint(4)?, b.array(4, 252)?)
            }
            0x1A06 => Self::CloseMissions,
            0x1A07 => Self::Mission {
                id: b.uint(4)?,
                step: b.uint(2)?,
                state: b.uint(1)? as u8,
                progress: b.array(2, 252)?,
                seconds: b.uint(4)?,
            },
            0x1A08 => Self::MissionStep {
                id: b.uint(4)?,
                step: b.uint(2)?,
                progress: b.array(2, 252)?,
            },
            0x1A09 => Self::MissionState(b.uint(4)?, b.uint(1)? as u8),
            0x0696 => Self::Monsters(b.array(4, 40)?),
            0x0698 | 0x069A => {
                let most = if opcode == 0x0698 { 30 } else { 10 };
                let (x, y) = (b.array(1, most)?, b.array(1, most)?);
                let cells = x.into_iter().zip(y).map(|(x, y)| (x as u8, y as u8));
                Self::Marks {
                    bosses: opcode == 0x069A,
                    cells: cells.collect(),
                }
            }
            0x069B => Self::Marks {
                bosses: true,
                cells: Vec::new(),
            },
            0x1B68 => {
                let kind = b.uint(1)?;
                let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
                Self::Leader((kind == 1).then_some(cell))
            }
            0x0F3D => Self::Ping((b.uint(1)? as u8, b.uint(1)? as u8)),
            _ => return Ok(None),
        }))
    }
}

fn answer(opcode: u16, choice: Option<u32>) -> Vec<u8> {
    let choice = choice.unwrap_or(u32::MAX);
    [opcode.to_be_bytes().as_slice(), &choice.to_be_bytes()].concat()
}

/// 0x1965: none closes the list without a choice.
pub fn take(quest: Option<u32>) -> Vec<u8> {
    answer(0x1965, quest)
}

/// 0x1A05
pub fn take_mission(mission: Option<u32>) -> Vec<u8> {
    answer(0x1A05, mission)
}

/// 0x0697: where are these monsters?
pub fn search(monster: u32) -> Vec<u8> {
    [&[0x06, 0x97], &monster.to_be_bytes()[..]].concat()
}

/// 0x0699: the list of monsters is closed. Lumeris answers with the bosses.
pub fn end_search() -> Vec<u8> {
    vec![0x06, 0x99]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    fn parse(hex: &str) -> Quest {
        let p = bytes(hex);
        let opcode = u16::from_be_bytes([p[0], p[1]]);
        for n in 0..p.len() {
            let _ = Quest::parse(opcode, &p[..n]);
        }
        Quest::parse(opcode, &p).unwrap().unwrap()
    }

    #[test]
    fn quests_come_and_go_on() {
        let monsters = parse("0696 02 0098BDF4 0098E4A0");
        assert_eq!(monsters, Quest::Monsters(vec![10_010_100, 10_020_000]));
        assert_eq!(search(10_010_100), bytes("0697 0098BDF4"));
        let offers = parse("1964 02 00000064 00000065 02 0101");
        assert_eq!(offers, Quest::Offers(vec![100, 101]));
        let head = "1969 00000064 03 00000001 00000002 00000003 01";
        let lists = "03 00000004 00000000 00000000 03 00000007 00000008 00000000 03 00000005 00000006 00000000";
        let packet = format!("{head} {lists} 0000001E 0000000100000009 000000000000000A 0000000B");
        assert_eq!(bytes(&packet).len(), 83);
        let Quest::Task(task) = parse(&packet) else {
            panic!()
        };
        assert_eq!((task.id, task.state, task.minutes), (100, RUNNING, 30));
        assert_eq!((task.npcs, task.maps), ([1, 2, 3], [4, 0, 0]));
        assert_eq!((task.need, task.most), ([5, 6, 0], [5, 6, 0]));
        let rewards = (task.experience, task.job_experience, task.gold);
        assert_eq!(rewards, (9, 10, 11));
        assert_eq!(parse("196E 0005 00000017 00000000"), Quest::Points(5, 23));
        let progress = parse("1973 03 00000003 00000000 00000000");
        assert_eq!(progress, Quest::Progress([3, 0, 0]));
        assert_eq!(take(Some(100)), bytes("1965 00000064"));
        assert_eq!(take(None), bytes("1965 FFFFFFFF"));
    }

    #[test]
    fn missions_come_in_both_forms() {
        let item = parse("1A04 009973A0 02 00000001 00000002");
        assert_eq!(item, Quest::Missions(10_056_608, vec![1, 2]));
        let short = parse("1A04 02 00000001 00000002");
        assert_eq!(short, Quest::Missions(0, vec![1, 2]));
        let marks = Quest::Marks {
            bosses: false,
            cells: vec![(10, 30), (20, 40)],
        };
        assert_eq!(parse("0698 02 0A14 02 1E28"), marks);
        let mission = Quest::Mission {
            id: 1,
            step: 0,
            state: 1,
            progress: vec![2, 0, 10],
            seconds: 5,
        };
        assert_eq!(
            parse("1A07 00000001 0000 01 03 0002 0000 000A 00000005"),
            mission
        );
    }
}
