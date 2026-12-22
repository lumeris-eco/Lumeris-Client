//! Packets of a fight: orders to attack, what a blow did, and the states that somebody is in.
//!
//! From eco.exe: senders `0x81dcd0`, `0x81e0e0`, `0x81dba0`, `0x81bcc0`, `0x81bb10`, `0x8665a0`, `0x859400`; readers
//! `0x81dc90` and `0x81dc50` (blows), `0x81e0b0` (ready to fight), `0x81bbc0` and `0x81bac0` (aiming), `0x86d660`
//! (states).

use crate::DecodeError;
use crate::login::Body;

/// 0x0F96: no more blows.
pub const STOP: [u8; 2] = [0x0F, 0x96];
/// 0x0FAF: no longer aims.
pub const LOWER: [u8; 2] = [0x0F, 0xAF];
/// 0x0FA3: back to the save point, after death.
pub const RETURN: [u8; 2] = [0x0F, 0xA3];
/// 0x0FD2: sent once when the own character has died. What for is not known; Lumeris ignores it.
pub const DIED: [u8; 2] = [0x0F, 0xD2];

/// 0x0F9F
pub fn attack(target: u32, random: u16) -> Vec<u8> {
    let (target, random) = (target.to_be_bytes(), random.to_be_bytes());
    [&[0x0F, 0x9F], &target[..], &random].concat()
}

/// 0x0FA5: whether the own character is ready to fight.
pub fn ready(on: bool) -> Vec<u8> {
    vec![0x0F, 0xA5, on.into()]
}

/// 0x0FAA: aims at somebody with a bow or a gun.
pub fn aim(target: u32) -> Vec<u8> {
    [&[0x0F, 0xAA], &target.to_be_bytes()[..]].concat()
}

/// What happened to one target.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub target: u32,
    /// HP, MP and SP, lost or gained. The client only looks at the low halves.
    pub points: [i32; 3],
    /// See `eco_client::fight`.
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fight {
    /// 0x0FA1, and 0x0FA2 for several blows in a row.
    Blows {
        attacker: u32,
        /// 0 blow, 1 slash, 2 stab; -1 is an attack that failed.
        kind: i8,
        hits: Vec<Hit>,
        /// Milliseconds for all of them together.
        delay: i32,
    },
    /// 0x0FA6
    Ready { actor: u32, on: bool },
    /// 0x0FAB: aims now.
    Aims,
    /// 0x0FB0
    Lowers,
    /// 0x157C: twelve words with one bit for each state.
    States { actor: u32, words: [u32; 12] },
}

/// Low halves of numbers of eight bytes.
pub(crate) fn lows(b: &mut Body, max: usize) -> Result<Vec<i32>, DecodeError> {
    let longs = (0..b.count(max)?).map(|_| Ok(b.long()? as i32));
    longs.collect()
}

/// The hits of lists that belong together. A list that is too short counts as zeros.
pub(crate) fn hits(targets: &[u32], points: [Vec<i32>; 3], flags: &[u32]) -> Vec<Hit> {
    let hit = |(i, &target)| Hit {
        target,
        points: points.each_ref().map(|p| p.get(i).copied().unwrap_or(0)),
        flags: flags.get(i).copied().unwrap_or(0),
    };
    targets.iter().enumerate().map(hit).collect()
}

impl Fight {
    pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<Self>, DecodeError> {
        let mut b = Body::new(packet)?;
        Ok(Some(match opcode {
            0x0FA1 => {
                let (attacker, target) = (b.uint(4)?, b.uint(4)?);
                let kind = b.uint(1)? as i8;
                let points = [b.long()? as i32, b.long()? as i32, b.long()? as i32];
                let hit = Hit {
                    target,
                    points,
                    flags: b.uint(4)?,
                };
                let delay = b.uint(4)? as i32;
                b.uint(4)?;
                Self::Blows {
                    attacker,
                    kind,
                    hits: vec![hit],
                    delay,
                }
            }
            0x0FA2 => {
                let (attacker, targets) = (b.uint(4)?, b.array(4, 10)?);
                let kind = b.uint(1)? as i8;
                let points = [lows(&mut b, 10)?, lows(&mut b, 10)?, lows(&mut b, 10)?];
                let flags = b.array(4, 10)?;
                b.array(1, 10)?;
                let delay = b.uint(4)? as i32;
                // The same again, and the skill that the attack comes from.
                b.bytes(4 + 4 + 1)?;
                Self::Blows {
                    attacker,
                    kind,
                    hits: hits(&targets, points, &flags),
                    delay,
                }
            }
            0x0FA6 => Self::Ready {
                actor: b.uint(4)?,
                on: b.uint(1)? != 0,
            },
            0x0FAB => {
                b.bytes(4 + 4)?;
                Self::Aims
            }
            0x0FB0 => Self::Lowers,
            0x157C => {
                let actor = b.uint(4)?;
                let mut words = [0; 12];
                for word in &mut words {
                    *word = b.uint(4)?;
                }
                Self::States { actor, words }
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let pair = |p: &[u8]| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap();
        digits.chunks(2).map(pair).collect()
    }

    fn parse(hex: &str) -> Fight {
        let packet = bytes(hex);
        let opcode = u16::from_be_bytes([packet[0], packet[1]]);
        for n in 0..packet.len() {
            assert!(Fight::parse(opcode, &packet[..n]).is_err(), "{n}");
        }
        Fight::parse(opcode, &packet).unwrap().unwrap()
    }

    #[test]
    fn blows() {
        let zero = "0000000000000000";
        let one = parse(&format!(
            "0FA1 00002711 00000001 00 0000000C0000000C {zero} {zero} 00002001 00000BB8 00000BB8"
        ));
        let hit = Hit {
            target: 1,
            points: [12, 0, 0],
            flags: 0x2001,
        };
        let expected = Fight::Blows {
            attacker: 10001,
            kind: 0,
            hits: vec![hit],
            delay: 3000,
        };
        assert_eq!(one, expected);
        let two = parse(&format!(
            "0FA2 00002711 02 00000001 00000002 FF 02 {zero} 0000000000000007 02 {zero} {zero} 02 {zero} {zero}
             02 00000001 00000200 02 00 00 00000BB8 00000BB8 00000000 00"
        ));
        let Fight::Blows { kind, hits, .. } = two else {
            panic!()
        };
        assert_eq!((kind, hits[1].points[0], hits[1].flags), (-1, 7, 0x200));
    }

    #[test]
    fn small_ones() {
        let on = Fight::Ready { actor: 1, on: true };
        assert_eq!(parse("0FA6 00000001 01"), on);
        let states = parse(&format!("157C 00000001 00000200 {}", "00".repeat(44)));
        let Fight::States { actor: 1, words } = states else {
            panic!()
        };
        assert_eq!(words[..2], [0x200, 0]);
        assert_eq!(attack(10001, 0x1A2B), bytes("0F9F 00002711 1A2B"));
        assert_eq!(ready(true), bytes("0FA5 01"));
        assert_eq!(aim(10001), bytes("0FAA 00002711"));
        assert_eq!(Fight::parse(0x1234, &[0x12, 0x34]), Ok(None));
    }
}
