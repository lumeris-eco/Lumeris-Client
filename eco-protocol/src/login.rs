//! Packets from the first connection up to the character list. The validation server and the login server share the
//! version and login packets; only the validation server lists servers, only the login server lists characters.
//!
//! Sources: the version value is pushed at `0x879381` in eco.exe; everything else is the layout the Lumeris server
//! reads and writes.

use crate::DecodeError;
use md5::Md5;
use sha1::{Digest, Sha1};

// Server -> client.
pub const S_LOGIN_ALLOWED: u16 = 0x001E;
pub const S_LOGIN_ACK: u16 = 0x0020;
pub const S_CHAR_LIST: u16 = 0x0028;
pub const S_SERVER_ENTRY: u16 = 0x0033;
pub const S_SERVER_LIST_END: u16 = 0x0034;

/// First packet on both servers: opcode 0x0001, 2 bytes the server ignores, then the client version.
pub const SEND_VERSION: [u8; 10] = [0, 1, 0, 0, 0x03, 0xE8, 0x01, 0x5F, 0x37, 0x71];
/// Asks the validation server for its server list.
pub const ASK_SERVER_LIST: [u8; 2] = [0x00, 0x31];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 0x001F. The password itself is never sent: only `sha1(front + md5(password) + back)`, with the two numbers from
/// [`parse_login_allowed`]. `None` if the name does not fit its length byte or holds a NUL.
pub fn login(user: &str, password: &str, (front, back): (u32, u32)) -> Option<Vec<u8>> {
    let stored = hex(&Md5::digest(password));
    let proof = hex(&Sha1::digest(format!("{front}{stored}{back}")));
    if user.contains('\0') {
        return None;
    }
    let mut p = vec![0x00, 0x1F];
    for s in [user, &proof] {
        p.push(u8::try_from(s.len() + 1).ok()?); // counts the NUL
        p.extend_from_slice(s.as_bytes());
        p.push(0);
    }
    // One byte the server skips, then the MAC address (6 bytes), which this client does not report.
    p.extend_from_slice(&[0; 7]);
    Some(p)
}

/// Reads a packet body in order. The packet is already complete, so running out of bytes is a bad packet.
struct Body<'a>(&'a [u8]);

impl<'a> Body<'a> {
    fn new(packet: &'a [u8]) -> Result<Self, DecodeError> {
        packet.get(2..).map(Body).ok_or(DecodeError::BadContentLen)
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let (head, rest) = self
            .0
            .split_at_checked(n)
            .ok_or(DecodeError::BadContentLen)?;
        self.0 = rest;
        Ok(head)
    }

    /// Big-endian unsigned number of `width` (at most 4) bytes.
    fn uint(&mut self, width: usize) -> Result<u32, DecodeError> {
        Ok(self
            .bytes(width)?
            .iter()
            .fold(0, |n, &b| n << 8 | u32::from(b)))
    }

    /// `[u8 length][bytes]`, with or without a trailing NUL.
    fn text(&mut self) -> Result<String, DecodeError> {
        let len = self.uint(1)? as usize;
        let text = String::from_utf8_lossy(self.bytes(len)?);
        Ok(text.trim_end_matches('\0').to_owned())
    }

    /// `[u8 count][count numbers]`.
    fn array(&mut self, width: usize) -> Result<Vec<u32>, DecodeError> {
        (0..self.uint(1)?).map(|_| self.uint(width)).collect()
    }
}

/// 0x001E: the two numbers for [`login`].
pub fn parse_login_allowed(packet: &[u8]) -> Result<(u32, u32), DecodeError> {
    let mut b = Body::new(packet)?;
    Ok((b.uint(4)?, b.uint(4)?))
}

/// 0x0020: 0 is accepted; -3 wrong name or password, -4 banned, -5 already logged in, -6 maintenance, -11 client
/// version refused.
pub fn parse_login_ack(packet: &[u8]) -> Result<i32, DecodeError> {
    Ok(Body::new(packet)?.uint(4)? as i32)
}

/// 0x0033 from the validation server: server name and the `host:port` of its login server.
pub fn parse_server_entry(packet: &[u8]) -> Result<(String, String), DecodeError> {
    let mut b = Body::new(packet)?;
    let name = b.text()?;
    // "T<addr>,<addr>,<addr>,<addr>"
    let addresses = b.text()?;
    let first = addresses.split(',').next().unwrap_or_default();
    Ok((name, first.trim_start_matches('T').to_owned()))
}

/// One character on the select screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub slot: usize,
    pub name: String,
    pub race: u32,
    pub gender: u32,
    pub job: u32,
    pub map_id: u32,
    pub level: u32,
}

/// 0x0028: the account's characters; empty slots are left out.
pub fn parse_char_list(packet: &[u8]) -> Result<Vec<Character>, DecodeError> {
    /// Element width of each per-slot array after the names.
    const WIDTHS: [usize; 20] = [1, 1, 1, 2, 1, 2, 1, 2, 1, 1, 1, 1, 1, 4, 1, 1, 2, 1, 1, 1];
    const RACE: usize = 0;
    const GENDER: usize = 2;
    const JOB: usize = 12;
    const MAP: usize = 13;
    const LEVEL: usize = 14;

    let mut b = Body::new(packet)?;
    let names: Vec<String> = (0..b.uint(1)?)
        .map(|_| b.text())
        .collect::<Result<_, _>>()?;
    let arrays: Vec<Vec<u32>> = WIDTHS
        .iter()
        .map(|&w| b.array(w))
        .collect::<Result<_, _>>()?;
    names
        .into_iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(slot, name)| {
            let get = |field: usize| {
                arrays[field]
                    .get(slot)
                    .copied()
                    .ok_or(DecodeError::BadContentLen)
            };
            Ok(Character {
                slot,
                name,
                race: get(RACE)?,
                gender: get(GENDER)?,
                job: get(JOB)?,
                map_id: get(MAP)?,
                level: get(LEVEL)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_packet_layout_and_proof() {
        // openssl: md5("pw") = 8fe4c114..., sha1("1" + that + "2")
        let p = login("ab", "pw", (1, 2)).unwrap();
        assert_eq!(p[..7], [0x00, 0x1F, 3, b'a', b'b', 0, 41]);
        assert_eq!(&p[7..47], PROOF.as_bytes());
        assert_eq!(p[47..], [0; 8]); // NUL, skipped byte, MAC
        assert_eq!(login(&"a".repeat(255), "pw", (1, 2)), None);
        assert_eq!(login("a\0b", "pw", (1, 2)), None);
    }
    const PROOF: &str = "b79c9e52afd1523c832ba0b10d1b0f9b0dfa64ad";

    #[test]
    fn small_server_packets() {
        let allowed = [0x00, 0x1E, 1, 2, 3, 4, 0x7A, 0x0B, 0x0C, 0x0D];
        assert_eq!(
            parse_login_allowed(&allowed),
            Ok((0x0102_0304, 0x7A0B_0C0D))
        );
        assert_eq!(
            parse_login_ack(&[0, 0x20, 0xFF, 0xFF, 0xFF, 0xFD, 0]),
            Ok(-3)
        );
        let entry = b"\x00\x33\x04Eco\0\x12T1.2.3.4:5,1.2.3.\0";
        let want = ("Eco".to_owned(), "1.2.3.4:5".to_owned());
        assert_eq!(parse_server_entry(entry), Ok(want));
    }

    #[test]
    fn char_list_reads_every_slot_and_survives_truncation() {
        let mut p = vec![0x00, 0x28, 4, 0, 3, b'E', b'm', b'i', 0, 0];
        for (i, w) in [1, 1, 1, 2, 1, 2, 1, 2, 0, 1, 1, 1, 1, 4, 1, 1, 2, 1, 1, 1]
            .into_iter()
            .enumerate()
        {
            p.push(if w == 0 { 0 } else { 4 }); // array 8 is always sent empty
            for slot in 0..4u8 {
                p.extend(std::iter::repeat_n(0, usize::max(w, 1) - 1));
                if w > 0 {
                    p.push(i as u8 * 10 + slot);
                }
            }
        }
        let emi = Character {
            slot: 1,
            name: "Emi".into(),
            race: 1,
            gender: 21,
            job: 121,
            map_id: 131,
            level: 141,
        };
        assert_eq!(parse_char_list(&p), Ok(vec![emi]));
        for n in 0..p.len() {
            assert_eq!(parse_char_list(&p[..n]), Err(DecodeError::BadContentLen));
        }
    }
}
