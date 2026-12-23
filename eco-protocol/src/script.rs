//! What an NPC's script tells the client to show, and the answers.
//!
//! From eco.exe: texts `0x86a540`, choice `0x820fb0` and `0x8174b0`, input `0x857ff0` and `0x857f30`, fade `0x8498f0`, the box at the bottom
//! `0x608740`, start and end `0x85f2d0`,
//! `0x85f800` and `0x815a30`, NPC that walks `0x85f8a0`.

use crate::DecodeError;
use crate::login::Body;

/// One thing that somebody says, in one or more pieces.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Speech {
    pub npc: u32,
    pub texts: Vec<String>,
    /// What the speaker does meanwhile and afterwards; negative is nothing special.
    pub motion: i16,
    pub end_motion: i16,
    pub name: String,
    /// Whose picture shows beside it in the box at the bottom.
    pub face: u32,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub title: String,
    /// What to answer for each row, less one.
    pub order: Vec<u8>,
    pub rows: Vec<String>,
    /// Asked once more before the answer is sent, if there is any.
    pub confirm: String,
    pub can_cancel: bool,
    /// In seconds; 0 for ever.
    pub timeout: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Script {
    /// 0x05DC: from now on the player only watches.
    Begin,
    /// 0x05E7: the server has heard of the click.
    Heard,
    /// 0x05DD
    End,
    /// 0x05EA: whose large picture to show instead of the speaker's.
    Portrait(Option<u32>),
    /// 0x03F7
    Clear,
    /// 0x03F8, 0x03F9
    Speak(Speech),
    /// 0x03FA: shows what was said since [`Script::Clear`].
    Show,
    /// 0x05F6
    Choose(Choice),
    /// 0x05F4
    Ask {
        title: String,
        kind: u32,
    },
    /// 0x05EB, in milliseconds.
    Wait(u32),
    /// 0x05FE
    Fade {
        cover: bool,
        white: bool,
        /// 0 is plain, and others come in from a side.
        wipe: u8,
        milliseconds: i32,
        /// What a script does around the next map change: 0 nothing, 1 it shows the map itself, 2 the same out of white.
        way: u8,
    },
    /// 0x05EF, and 0x05F1 for one that plays already. The volume counts to 100, and 50 is in the middle.
    Sound {
        id: u32,
        repeat: bool,
        volume: i32,
        pan: u8,
    },
    ChangeSound {
        id: u32,
        volume: i32,
        pan: u8,
    },
    /// 0x05F0
    StopSound(u32),
    /// 0x05F2: the music waits until it is over.
    Jingle(u32),
    /// 0x05F3
    StopJingle,
    /// 0x05ED, 0x05EE
    StopMusic,
    /// 0x05EE, to 100.
    MusicVolume(i32),
    /// 0x0606 of type 0: what is said shows in a box at the bottom.
    Bottom {
        on: bool,
        waits: bool,
    },
    /// 0x067C: a picture from `data/sprite`, with its size in parts of a hundred of the window, or 0 for its own.
    Picture {
        file: String,
        size: [i32; 2],
        title: String,
        waits: bool,
    },
    /// 0x067D
    ClosePicture,
    /// 0x0622 (`0x849010`): one that does not `stay` ends when the next one begins.
    Voice {
        id: u32,
        stay: bool,
    },
    /// 0x0623 (`0x849040`)
    StopVoice(u32),
    /// 0x121C with its last byte set.
    Motion {
        actor: u32,
        motion: u16,
        repeat: bool,
        speed: u32,
    },
    /// 0x05FF: the player cannot be seen, and with `pet` its pet neither (`0x81fbf0`, `0x884660`).
    Hide {
        pet: bool,
        on: bool,
    },
    /// 0x05E8: another look.
    Dress {
        npc: u32,
        pict: u32,
    },
    /// 0x05E9: without a cell it only turns, without a direction it does not.
    Walk {
        npc: u32,
        cell: Option<(u8, u8)>,
        speed: u16,
        direction: Option<u8>,
        motion: u16,
    },
}

impl Script {
    /// Nothing for packets that are not for scripts.
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x05DC => Self::Begin,
            0x05E7 => Self::Heard,
            0x05DD => Self::End,
            0x05EA => Self::Portrait(Some(b.uint(4)?).filter(|&n| n != u32::MAX)),
            0x03F7 => Self::Clear,
            0x03F8 | 0x03F9 => {
                let npc = b.uint(4)?;
                b.uint(2)?;
                let many = opcode == 0x03F9;
                let count = if many { b.count(48)? } else { 1 };
                let texts = (0..count).map(|_| b.text(255));
                let texts = texts.collect::<Result<_, _>>()?;
                let motion = b.uint(2)? as i16;
                let name = b.text(48)?;
                let face = b.uint(4)?;
                Self::Speak(Speech {
                    npc,
                    texts,
                    motion,
                    end_motion: if many { b.uint(2)? as i16 } else { 0 },
                    name,
                    face,
                })
            }
            0x03FA => Self::Show,
            0x05F6 => {
                let title = b.text(255)?;
                let count = b.count(255)?;
                let order = b.bytes(count)?.to_vec();
                let rows = (0..b.count(255)?).map(|_| b.text(255));
                let rows = rows.map(|row| Ok(row?.chars().take(64).collect()));
                Self::Choose(Choice {
                    title,
                    order,
                    rows: rows.collect::<Result<_, _>>()?,
                    // Lumeris leaves out what is zero at the end.
                    confirm: b.text(255).unwrap_or_default(),
                    can_cancel: b.uint(1).unwrap_or(0) != 0,
                    timeout: b.uint(4).unwrap_or(0),
                })
            }
            0x05F4 => Self::Ask {
                title: b.text(255)?.chars().take(32).collect(),
                kind: b.uint(4)?,
            },
            0x05EB => Self::Wait(b.uint(4)?),
            0x05FE => {
                let (cover, white) = (b.uint(1)? != 0, b.uint(1)? == 1);
                Self::Fade {
                    cover,
                    white,
                    wipe: b.uint(1)? as u8,
                    milliseconds: b.uint(4)? as i32,
                    way: match b.uint(1)? {
                        0 => 0,
                        n => (n + u32::from(white)).min(3) as u8,
                    },
                }
            }
            0x05EF => Self::Sound {
                id: b.uint(4)?,
                repeat: b.uint(2)? >> 8 == 1,
                volume: b.uint(4)? as i32,
                pan: b.uint(1)? as u8,
            },
            0x05F1 => Self::ChangeSound {
                id: b.uint(4)?,
                volume: b.uint(4)? as i32,
                pan: b.uint(1)? as u8,
            },
            0x05F0 => Self::StopSound(b.uint(4)?),
            0x05F2 => Self::Jingle(b.uint(4)?),
            0x05F3 => Self::StopJingle,
            0x05ED => Self::StopMusic,
            0x05EE => match b.uint(4)? {
                0 => Self::StopMusic,
                volume => Self::MusicVolume(volume as i32),
            },
            0x0606 => {
                let (on, kind) = (b.uint(4)?, b.uint(4)?);
                b.bytes(8)?;
                let waits = b.uint(1)? != 0;
                // The other kinds are in `world`.
                if kind != 0 {
                    return Ok(None);
                }
                Self::Bottom { on: on != 0, waits }
            }
            0x067C => Self::Picture {
                file: b.text(255)?,
                size: [b.uint(4)? as i32, b.uint(4)? as i32],
                title: b.text(255)?,
                waits: b.uint(1)? != 0,
            },
            0x067D => Self::ClosePicture,
            0x05FF => match (b.uint(1)?, b.uint(1)? != 0) {
                (which @ (0 | 1), on) => Self::Hide {
                    pet: which == 1,
                    on,
                },
                _ => return Ok(None),
            },
            0x0622 => Self::Voice {
                id: b.uint(4)?,
                stay: b.uint(1)? != 0,
            },
            0x0623 => Self::StopVoice(b.uint(4)?),
            0x05E8 => Self::Dress {
                npc: b.uint(4)?,
                pict: b.uint(4)?,
            },
            0x05E9 => {
                let npc = b.uint(4)?;
                let cell = (b.uint(1)? as u8, b.uint(1)? as u8);
                let speed = b.uint(2)? as u16;
                let direction = Some(b.uint(1)? as u8).filter(|&d| d != 0xFF);
                b.uint(2)?;
                Self::Walk {
                    npc,
                    cell: (cell != (0xFF, 0xFF)).then_some(cell),
                    speed,
                    direction,
                    motion: b.uint(2)? as u16,
                }
            }
            _ => return Ok(None),
        }))
    }
}

/// 0x05F7: the row that was chosen, or none.
pub fn choose(choice: &Choice, row: Option<usize>) -> Vec<u8> {
    let answer = row.map_or(0xFF, |row| {
        let row = choice.order.get(row).copied().unwrap_or(row as u8);
        row.wrapping_add(1)
    });
    vec![0x05, 0xF7, answer]
}

/// 0x05F5: what was typed; nothing if it was called off. None if it is too long to send.
pub fn answer(text: &str) -> Option<Vec<u8>> {
    let length = u8::try_from(text.len() + 1).ok().filter(|&n| n < 0xFD)?;
    Some([&[0x05, 0xF5, length], text.as_bytes(), &[0]].concat())
}

/// 0x0FA5: no more attacks (`0x81e0e0`).
pub const PEACE: [u8; 3] = [0x0F, 0xA5, 0];

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    #[track_caller]
    fn parse(hex: &str, wanted: Script) {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        assert_eq!(Script::parse(opcode, &packet), Ok(Some(wanted)));
        for n in 2..packet.len() {
            let _ = Script::parse(opcode, &packet[..n]);
        }
    }

    #[test]
    fn scripts_talk_and_ask() {
        let speech = Speech {
            npc: 11_000_001,
            texts: vec!["Hi".into()],
            motion: 131,
            end_motion: 0,
            name: "N".into(),
            face: 0,
        };
        parse(
            "03F9 00A7D8C1 0000 01 02 4869 0083 02 4E00 00000000 0000",
            Script::Speak(speech),
        );
        let mut choice = Choice {
            title: "Q".into(),
            order: vec![0, 1],
            rows: vec!["A".into(), "B".into()],
            can_cancel: true,
            ..Default::default()
        };
        let whole = "05F6 02 5100 02 0001 02 02 4100 02 4200 01 00 01 00000000";
        parse(whole, Script::Choose(choice.clone()));
        assert_eq!(choose(&choice, Some(0)), [0x05, 0xF7, 1]);
        assert_eq!(choose(&choice, None), [0x05, 0xF7, 0xFF]);
        choice.can_cancel = false;
        parse(
            "05F6 02 5100 02 0001 02 02 4100 02 4200 01 00",
            Script::Choose(choice),
        );
        let amount = Script::Ask {
            title: "Amount".into(),
            kind: 2,
        };
        parse("05F4 07 416D6F756E7400 00000002", amount);
        assert_eq!(answer("12"), Some(bytes("05F5 03 313200")));
        assert_eq!(answer(""), Some(bytes("05F5 01 00")));
        parse("05EB 000003E8", Script::Wait(1000));
        let dark = Script::Fade {
            cover: true,
            white: false,
            wipe: 0,
            milliseconds: 0,
            way: 0,
        };
        parse("05FE 01 00 00 00000000 00", dark);
        let white = Script::Fade {
            cover: true,
            white: true,
            wipe: 9,
            milliseconds: 500,
            way: 2,
        };
        parse("05FE 01 01 09 000001F4 01", white);
        let sound = Script::Sound {
            id: 2040,
            repeat: true,
            volume: 100,
            pan: 50,
        };
        parse("05EF 000007F8 01 00 00000064 32", sound);
        let change = Script::ChangeSound {
            id: 2040,
            volume: 50,
            pan: 0,
        };
        parse("05F1 000007F8 00000032 00", change);
        parse("05F2 000007F8 00 00 00000064 32", Script::Jingle(2040));
        parse("05EE 00000000", Script::StopMusic);
        parse("05EE 00000032", Script::MusicVolume(50));
        let bottom = Script::Bottom {
            on: true,
            waits: true,
        };
        parse("0606 00000001 00000000 00000000 00000000 01", bottom);
        let picture = Script::Picture {
            file: "a.bmp".into(),
            size: [0; 2],
            title: "T".into(),
            waits: false,
        };
        parse("067C 06 612E626D7000 00000000 00000000 02 5400 00", picture);
        parse(
            "05FF 00 01",
            Script::Hide {
                pet: false,
                on: true,
            },
        );
        let voice = Script::Voice {
            id: 100,
            stay: true,
        };
        parse("0622 00000064 01", voice);
        parse("0623 00000064", Script::StopVoice(100));
        let turn = Script::Walk {
            npc: 7,
            cell: None,
            speed: 0,
            direction: Some(4),
            motion: 0x6F,
        };
        parse("05E9 00000007 FF FF 0000 04 0000 006F 000A 00 0000", turn);
    }
}
