//! Dungeons, the captures of the Ancient Ark and the fields of the main story: which pieces there are and what is to do.
//!
//! From eco.exe: change of map `0x85d360`, a member's piece `0x8594f0`, captures `0x81c2a0`, `0x81c370`, `0x81c670`, `0x81c630`,
//! `0x81c570`, `0x81c160`, `0x81c8c0` and `0x81c540`, fields `0x869f30`, `0x869ff0`, `0x86a240` and `0x86a0a0`, fighters of the captures
//! `0x81d520` and `0x8479e0`.

use crate::DecodeError;
use crate::login::Body;
use crate::map::{News, Spot};

/// A goal, by its row in `aa_gimmick.csv`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Goal {
    pub id: u32,
    pub done: bool,
    /// How many are done, and of how many.
    pub count: Option<[u32; 2]>,
    pub seconds: Option<u32>,
}

/// A fighter or a monster on the small map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub monster: bool,
    /// Which of those in the row of the capture.
    pub slot: u8,
    pub actor: u32,
    pub variant: u8,
    pub shown: bool,
    pub cell: (u8, u8),
    /// How much of the HP is left.
    pub percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Depths {
    /// The rest of 0x11FD.
    Entered {
        map: u32,
        /// Which way the piece of a dungeon is turned: 0, 2, 4 or 6. Also 4 where there is no dungeon.
        turned: u8,
        /// Where it is in the dungeon.
        grid: Option<(u8, u8)>,
        /// The camera looks where the character does, by this direction.
        look: Option<u8>,
    },
    /// 0x1C84: the piece that a member of the party is in.
    Member {
        person: u32,
        map: u32,
        grid: (u8, u8),
        turned: u8,
    },
    /// The same with nothing in it: no piece is known any more.
    Forgotten,
    /// 0x1FAB for the Ark and 0x1CBD for the story, by the row of the capture.
    Start {
        story: bool,
        capture: u32,
        seconds: u32,
    },
    /// 0x1FAC: the main goals, and nothing else is left.
    Floor(Vec<Goal>),
    /// 0x1FAD: place in the 5 x 5 pieces from 1, music if it is another, goals and what goes on.
    Room {
        page: u8,
        map: u32,
        music: u32,
        goals: Vec<Goal>,
        events: Vec<Goal>,
    },
    /// 0x1FB0: seconds that are left.
    Time(u32),
    /// 0x1FB1 and 0x1CC2, and which of the lists.
    Goal { story: bool, list: u8, goal: Goal },
    /// 0x1FB2: to the room with the reward, for so many seconds.
    End(u32),
    /// 0x1FB3 and 0x1CC3
    Mark { story: bool, mark: Mark },
    /// 0x1FB4 and 0x1CC5: a talk, by its rows in the table.
    Talk { story: bool, id: u32 },
}

/// Goals that are listed without their numbers.
fn goals(b: &mut Body, max: usize) -> Result<Vec<Goal>, DecodeError> {
    let (ids, done) = (b.array(4, max)?, b.array(1, max)?);
    let done = done.into_iter().map(|d| d != 0);
    let all = ids.into_iter().zip(done.chain(std::iter::repeat(false)));
    let one = |(id, done)| Goal {
        id,
        done,
        ..Default::default()
    };
    Ok(all.map(one).collect())
}

fn goal(b: &mut Body) -> Result<Goal, DecodeError> {
    let (id, done, flags) = (b.uint(4)?, b.uint(1)? != 0, b.uint(4)?);
    let values = b.array(4, 3)?;
    let value = |i: usize| values.get(i).copied().unwrap_or(0);
    let both = flags & 1 != 0;
    Ok(Goal {
        id,
        done,
        count: both.then(|| [value(0), value(1)]),
        seconds: (flags & 2 != 0).then(|| value(if both { 2 } else { 0 })),
    })
}

impl Depths {
    /// Nothing for packets that are not about these.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        let story = opcode < 0x1F00;
        Ok(Some(match opcode {
            0x11FD => {
                let map = b.uint(4)?;
                b.uint(2)?;
                let direction = b.uint(1)? as u8;
                let turned = b.uint(1)? as u8;
                let grid = (b.uint(1)? as u8, b.uint(1)? as u8);
                Self::Entered {
                    map,
                    turned,
                    grid: (grid != (0xFF, 0xFF)).then_some(grid),
                    look: (b.uint(1)? != 0).then_some(direction),
                }
            }
            0x1C84 if packet.get(2..13).is_some_and(|b| b == [0xFF; 11]) => Self::Forgotten,
            0x1C84 => Self::Member {
                person: b.uint(4)?,
                map: b.uint(4)?,
                grid: (b.uint(1)? as u8, b.uint(1)? as u8),
                turned: b.uint(1)? as u8,
            },
            // The rest of 0x1CBD is about units that fight along, which no server uses.
            0x1FAB | 0x1CBD => Self::Start {
                story,
                capture: b.uint(4)?,
                seconds: b.uint(4)?,
            },
            0x1FAC => {
                b.uint(1)?;
                Self::Floor(goals(&mut b, 35)?)
            }
            0x1FAD => Self::Room {
                page: b.uint(1)? as u8,
                map: b.uint(4)?,
                music: b.uint(4)?,
                goals: goals(&mut b, 30)?,
                events: {
                    let one = |id| Goal {
                        id,
                        ..Default::default()
                    };
                    b.array(4, 65)?.into_iter().map(one).collect()
                },
            },
            0x1FB0 => Self::Time(b.uint(4)?),
            0x1FB1 | 0x1CC2 => Self::Goal {
                story,
                list: b.uint(1)? as u8,
                goal: goal(&mut b)?,
            },
            0x1FB2 => Self::End(b.uint(4)?),
            0x1FB3 | 0x1CC3 => {
                let mark = Mark {
                    monster: b.uint(1)? != 0,
                    slot: b.uint(1)? as u8,
                    actor: b.uint(4)?,
                    variant: b.uint(1)? as u8,
                    shown: b.uint(1)? != 0,
                    cell: (b.uint(1)? as u8, b.uint(1)? as u8),
                    percent: b.uint(1)? as u8,
                };
                Self::Mark { story, mark }
            }
            0x1FB4 | 0x1CC5 => Self::Talk {
                story,
                id: b.uint(2)?,
            },
            _ => return Ok(None),
        }))
    }
}

/// All of these at once. 0x2328: somebody of a capture appears, who is otherwise like a monster. And 0x2329: he goes.
pub(crate) fn news(opcode: u16, packet: &[u8]) -> Result<Option<Vec<News>>, DecodeError> {
    let mut b = Body::new(packet)?;
    Ok(Some(match opcode {
        0x2328 => {
            let (actor, kind) = (b.uint(4)?, b.uint(4)?);
            // His side in the fight: the server decides whom he hits.
            b.uint(4)?;
            let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
            let speed = b.uint(2)? as i16;
            let direction = b.uint(1)? as u8;
            let [now, most] = [b.long()?, b.long()?];
            let points = |most, hp| News::Points {
                actor,
                most,
                points: [hp, 0, 0, 0],
            };
            let appears = News::Monster {
                actor,
                kind,
                spot: Spot { cell, direction },
                speed,
            };
            vec![appears, points(true, most), points(false, now)]
        }
        0x2329 => vec![News::Vanish(b.uint(4)?)],
        _ => return Ok(Depths::parse(opcode, packet)?.map(|told| vec![News::Depths(told)])),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear(hex: &str) -> Vec<News> {
        let digits: Vec<u8> = hex.bytes().filter(|b| *b != b' ').collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        let packet: Vec<u8> = digits.chunks(2).map(pair).collect();
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        // None of these packets is good when it is shorter.
        for n in 0..packet.len() {
            assert!(News::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        News::parse(opcode, &packet).unwrap()
    }

    fn told(hex: &str) -> Depths {
        match hear(hex).pop() {
            Some(News::Depths(told)) => told,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn pieces_of_a_dungeon() {
        let piece = told("11FD 03938701 8080 02 06 0A0B 01 00000000");
        let expected = Depths::Entered {
            map: 60_000_001,
            turned: 6,
            grid: Some((10, 11)),
            look: Some(2),
        };
        assert_eq!(piece, expected);
        let field = told("11FD 0098F058 8080 02 04 FFFF 00 00000000");
        let expected = Depths::Entered {
            map: 10_023_000,
            turned: 4,
            grid: None,
            look: None,
        };
        assert_eq!(field, expected);
        let member = Depths::Member {
            person: 7,
            map: 60_000_001,
            grid: (3, 4),
            turned: 2,
        };
        assert_eq!(told("1C84 00000007 03938701 03 04 02"), member);
        let all = "1C84 FFFFFFFF FFFFFFFF FF FF FF";
        assert_eq!(told(all), Depths::Forgotten);
    }

    #[test]
    fn goals_of_a_capture() {
        // The examples of the server's own tests.
        let start = Depths::Start {
            story: false,
            capture: 200_014,
            seconds: 3600,
        };
        assert_eq!(told("1FAB 00030D4E 00000E10"), start);
        let killed = Goal {
            id: 50_000_002,
            done: false,
            count: Some([1, 5]),
            seconds: None,
        };
        let goal = Depths::Goal {
            story: false,
            list: 0,
            goal: killed.clone(),
        };
        let hex = "1FB1 00 02FAF082 00 00000001 02 00000001 00000005";
        assert_eq!(told(hex), goal);
        let story = hex.replace("1FB1", "1CC2").replace("01 02", "03 03") + "0000002D";
        let timed = Goal {
            seconds: Some(45),
            ..killed.clone()
        };
        let goal = Depths::Goal {
            story: true,
            list: 0,
            goal: timed,
        };
        assert_eq!(told(&story), goal);
        let floor = Depths::Floor(vec![Goal {
            id: 50_000_002,
            done: true,
            ..Default::default()
        }]);
        assert_eq!(told("1FAC 01 01 02FAF082 01 01"), floor);
        assert_eq!(
            told("1CC5 2AFC"),
            Depths::Talk {
                story: true,
                id: 11_004
            }
        );
        assert_eq!(told("1FB2 0000003C"), Depths::End(60));
        let mark = Mark {
            monster: false,
            slot: 1,
            actor: 256,
            variant: 2,
            shown: true,
            cell: (3, 4),
            percent: 49,
        };
        let mark = Depths::Mark { story: false, mark };
        assert_eq!(told("1FB3 00 01 00000100 02 01 03 04 31"), mark);
        let empty = "1CBD 000F4241 00001C20";
        let story = Depths::Start {
            story: true,
            capture: 1_000_001,
            seconds: 7200,
        };
        assert_eq!(told(empty), story);
    }

    #[test]
    fn fighters_are_seen_like_monsters() {
        let hex = "2328 00000100 0098AE74 00000002 0A0B 0190 02 0000000000000032 0000000000000064";
        let news = hear(hex);
        assert!(matches!(
            news[0],
            News::Monster {
                actor: 256,
                kind: 10_006_132,
                speed: 400,
                ..
            }
        ));
        let points = News::Points {
            actor: 256,
            most: false,
            points: [50, 0, 0, 0],
        };
        assert_eq!(news[2], points);
        assert_eq!(hear("2329 00000100"), [News::Vanish(256)]);
    }
}
