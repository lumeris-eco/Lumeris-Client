//! Packets from the first connection up to the character list. The client talks to two servers in turn: the validation
//! server checks the account and lists servers, then a login server checks it again and lists the characters.
//!
//! From eco.exe: senders `0x879380`, `0x8792a0`, `0x87a4d0`, `0x87a090` (validation) and `0x86fd70`, `0x86fa50` (login
//! server); receivers `0x879990` and `0x871ef0`; array lengths `0x40d899`; character list `0x871cb0`.

use crate::DecodeError;
use md5::Md5;
use sha1::{Digest, Sha1};

// Server -> client.
pub const S_CREATE_ACK: u16 = 0x00A1;
pub const S_DELETE_ACK: u16 = 0x00A6;
pub const S_VERSION: u16 = 0x0002;
pub const S_LOGIN_ALLOWED: u16 = 0x001E;
pub const S_LOGIN_ACK: u16 = 0x0020;
pub const S_CHAR_LIST: u16 = 0x0028;
pub const S_CHAR_EQUIP: u16 = 0x0029;
/// The login server is done with the character chosen for the map server.
pub const S_CHAR_STATUS: u16 = 0x002B;
pub const S_LIST_READY: u16 = 0x0030;
pub const S_SERVER_LIST_START: u16 = 0x0032;
pub const S_SERVER_ENTRY: u16 = 0x0033;
pub const S_SERVER_LIST_END: u16 = 0x0034;
/// The same number as [`S_SERVER_ENTRY`], but from the login server.
pub const S_MAP_SERVER: u16 = 0x0033;
pub const S_MAP_ID: u16 = 0x00A8;

/// Sent right after an accepted login on the validation server, and again while [`S_LIST_READY`] is not 0.
pub const ASK_LIST_READY: [u8; 2] = [0x00, 0x2F];
/// Asks for the server list once [`S_LIST_READY`] is 0.
pub const ASK_SERVER_LIST: [u8; 2] = [0x00, 0x31];
/// Keep-alive, every 20 seconds.
pub const PING: [u8; 6] = [0x00, 0x0A, 0, 0, 0, 0];

/// Which of the two servers a connection goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Server {
    Validation,
    Login,
}

impl Server {
    /// Protocol and build number.
    const fn version(self) -> (u32, u32) {
        match self {
            Self::Validation => (1000, 0x015F_3771),
            Self::Login => (1018, 0x172E_9371),
        }
    }

    /// 0x0001, the first packet on a connection.
    pub fn send_version(self) -> Vec<u8> {
        let (protocol, build) = self.version();
        let mut p = vec![0x00, 0x01];
        p.extend_from_slice(&protocol.to_be_bytes());
        p.extend_from_slice(&build.to_be_bytes());
        p
    }

    /// 0x0002: whether the server speaks this client's protocol. The client ignores the build number.
    pub fn accepts_version(self, packet: &[u8]) -> Result<bool, DecodeError> {
        let mut b = Body::new(packet)?;
        let protocol = b.uint(4)?;
        b.uint(4)?;
        Ok(protocol == self.version().0)
    }

    /// 0x0020: 0 is accepted, anything else is the reason for refusing.
    pub fn parse_login_ack(self, packet: &[u8]) -> Result<i32, DecodeError> {
        let mut b = Body::new(packet)?;
        let result = b.uint(4)? as i32;
        // Account id, seconds left, expiry date, and on the validation server a flag. Not used yet, but like the
        // client this refuses a packet without them.
        b.bytes(match self {
            Self::Validation => 13,
            Self::Login => 12,
        })?;
        Ok(result)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 0x001F, the same for both servers. The password itself is never sent: only `sha1(front + md5(password) + back)`,
/// with the two numbers from [`parse_login_allowed`]. `None` if the name or password is empty, longer than the
/// client's input boxes allow, or not plain ASCII (the client would send those in the system's own code page).
pub fn login(
    user: &str,
    password: &str,
    (front, back): (i32, i32),
    mac: [u8; 6],
) -> Option<Vec<u8>> {
    let fits = |s: &str, max| (1..=max).contains(&s.len()) && s.is_ascii() && !s.contains('\0');
    if !fits(user, 60) || !fits(password, 40) {
        return None;
    }
    let stored = hex(&Md5::digest(password));
    let proof = hex(&Sha1::digest(format!("{front}{stored}{back}")));
    let mut p = vec![0x00, 0x1F];
    for s in [user, &proof] {
        p.push(u8::try_from(s.len() + 1).ok()?); // counts the NUL
        p.extend_from_slice(s.as_bytes());
        p.push(0);
    }
    p.push(6);
    p.extend_from_slice(&mac);
    // 1 for single sign-on, which this client does not have.
    p.extend_from_slice(&0u32.to_be_bytes());
    Some(p)
}

/// A text with its closing NUL, behind its length, which takes five bytes from 0xFD on (`0x40db9e`, `0x40d7a6`).
pub(crate) fn put_text(p: &mut Vec<u8>, text: &str) {
    let length = text.len() + 1;
    match length {
        ..0xFD => p.push(length as u8),
        _ => {
            p.push(0xFD);
            p.extend((length as u32).to_be_bytes());
        }
    }
    p.extend(text.bytes().chain([0]));
}

/// Reads a packet body in order. The packet is already complete, so running out of bytes is a bad packet.
pub(crate) struct Body<'a>(pub(crate) &'a [u8]);

impl<'a> Body<'a> {
    pub(crate) fn new(packet: &'a [u8]) -> Result<Self, DecodeError> {
        packet.get(2..).map(Body).ok_or(DecodeError::BadContentLen)
    }

    pub(crate) fn bytes(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let (head, rest) = self
            .0
            .split_at_checked(n)
            .ok_or(DecodeError::BadContentLen)?;
        self.0 = rest;
        Ok(head)
    }

    /// Big-endian unsigned number of `width` (at most 4) bytes.
    pub(crate) fn uint(&mut self, width: usize) -> Result<u32, DecodeError> {
        Ok(self
            .bytes(width)?
            .iter()
            .fold(0, |n, &b| n << 8 | u32::from(b)))
    }

    /// Big-endian unsigned number of eight bytes.
    pub(crate) fn long(&mut self) -> Result<u64, DecodeError> {
        let (high, low) = (self.uint(4)?, self.uint(4)?);
        Ok(u64::from(high) << 32 | u64::from(low))
    }

    /// Length of an array of at most `max` elements.
    pub(crate) fn count(&mut self, max: usize) -> Result<usize, DecodeError> {
        let n = match self.uint(1)? {
            0xFD => self.uint(4)?,
            // A 64-bit length, of which the client only takes small ones.
            0xFE if self.uint(4)? == 0 => self.uint(4)?,
            0xFE | 0xFF => return Err(DecodeError::BadContentLen),
            n => n,
        };
        let n = n as usize;
        (n <= max).then_some(n).ok_or(DecodeError::BadContentLen)
    }

    /// UTF-8 text of at most `max` bytes, up to the first NUL if there is one (`0x9b4720`).
    pub(crate) fn text(&mut self, max: usize) -> Result<String, DecodeError> {
        let len = self.count(max)?;
        let bytes = self.bytes(len)?;
        let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
        // The client swaps the wave dash for the full-width tilde its fonts have.
        Ok(String::from_utf8_lossy(bytes).replace('\u{301C}', "\u{FF5E}"))
    }

    /// Numbers of `width` bytes each.
    pub(crate) fn array(&mut self, width: usize, max: usize) -> Result<Vec<u32>, DecodeError> {
        (0..self.count(max)?).map(|_| self.uint(width)).collect()
    }
}

/// 0x001E: the two numbers for [`login`].
pub fn parse_login_allowed(packet: &[u8]) -> Result<(i32, i32), DecodeError> {
    let mut b = Body::new(packet)?;
    Ok((b.uint(4)? as i32, b.uint(4)? as i32))
}

/// 0x0030: whether the server list may be asked for now.
pub fn parse_list_ready(packet: &[u8]) -> Result<bool, DecodeError> {
    Ok(Body::new(packet)?.uint(4)? == 0)
}

/// One game server in the validation server's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    /// `host:port` of its login server; any of them will do.
    pub addresses: Vec<String>,
}

/// 0x0033 from the validation server.
pub fn parse_server_entry(packet: &[u8]) -> Result<ServerEntry, DecodeError> {
    let mut b = Body::new(packet)?;
    let name = b.text(0x40)?;
    // The Lumeris server writes "T<addr>,<addr>,...". The client keeps that T and fails to connect to the first one.
    let addresses = b.text(0x200)?;
    let addresses = addresses.strip_prefix('T').unwrap_or(&addresses);
    let each = addresses.split(',');
    let each = each.filter(|a| !a.is_empty()).map(str::to_owned);
    Ok(ServerEntry {
        name,
        addresses: each.collect(),
    })
}

/// Character slots of an account.
const SLOTS: usize = 4;

/// One character on the select screen.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub slot: usize,
    pub name: String,
    /// 0 Emil, 1 Titania, 2 Dominion, 3 DEM.
    pub race: u32,
    pub form: u32,
    /// 0 male, 1 female.
    pub gender: u32,
    pub hair_style: u32,
    pub hair_color: u32,
    /// 0xFFFF for none.
    pub wig: u32,
    pub face: u32,
    pub rebirth: bool,
    pub tail: u32,
    pub wing: u32,
    pub wing_color: u32,
    /// -100 for DEM, as the client sets it.
    pub job: i32,
    pub map_id: u32,
    pub level: u32,
    /// First job, both second jobs, third job.
    pub job_levels: [u32; 4],
    pub quests_left: u32,
    /// Row of `motion_wait.csv`: whose way to stand and move it has. 0 its own.
    pub wait: u16,
}

/// 0x0028: the account's characters; empty slots are left out.
pub fn parse_char_list(packet: &[u8]) -> Result<Vec<Character>, DecodeError> {
    /// Element width of each per-slot array after the names.
    const WIDTHS: [usize; 20] = [1, 1, 1, 2, 1, 2, 1, 2, 1, 1, 1, 1, 1, 4, 1, 1, 2, 1, 1, 1];
    const REBIRTH: usize = 8;

    let mut b = Body::new(packet)?;
    let names: Vec<String> = (0..b.count(SLOTS)?)
        .map(|_| b.text(31))
        .collect::<Result<_, _>>()?;
    let arrays: Vec<Vec<u32>> = WIDTHS
        .iter()
        .map(|&w| b.array(w, SLOTS))
        .collect::<Result<_, _>>()?;
    names
        .into_iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(slot, name)| {
            let get = |field: usize| {
                let value = arrays[field].get(slot).copied();
                value.ok_or(DecodeError::BadContentLen)
            };
            let race = get(0)?;
            Ok(Character {
                wait: 0,
                slot,
                name,
                race,
                form: get(1)?,
                gender: get(2)?,
                hair_style: get(3)?,
                hair_color: get(4)?,
                wig: get(5)?,
                // Array 6 changes nothing on the select screen.
                face: get(7)?,
                // Lumeris leaves this array empty.
                rebirth: arrays[REBIRTH].get(slot).is_some_and(|&v| v > 0),
                tail: get(9)?,
                wing: get(10)?,
                wing_color: get(11)?,
                job: match race {
                    3 => -100,
                    _ => get(12)? as i32,
                },
                map_id: get(13)?,
                level: get(14)?,
                job_levels: [get(15)?, get(17)?, get(18)?, get(19)?],
                quests_left: get(16)?,
            })
        })
        .collect()
}

/// 0x0029: item ids worn by the character in each slot, 0 for none. The select screen waits for this packet.
pub fn parse_char_equip(packet: &[u8]) -> Result<[Vec<u32>; SLOTS], DecodeError> {
    let mut b = Body::new(packet)?;
    let mut slots = <[Vec<u32>; SLOTS]>::default();
    for items in &mut slots {
        *items = b.array(4, 16)?;
    }
    Ok(slots)
}

/// 0x00A0: a new character in its slot, with the name and the look of `c` (`0x86fd90`, `0x871870`). None if the name
/// does not fit. Lumeris bans accounts that send hair which does not go with race and gender.
pub fn create_character(c: &Character) -> Option<Vec<u8>> {
    let length = c.name.len() + 1;
    if length > 32 || c.name.contains('\0') {
        return None;
    }
    let mut p = vec![0x00, 0xA0, u8::try_from(c.slot).ok()?, length as u8];
    p.extend_from_slice(c.name.as_bytes());
    p.extend([0, c.race as u8, c.gender as u8]);
    p.extend((c.hair_style as u16).to_be_bytes());
    p.push(c.hair_color as u8);
    p.extend((c.face as u16).to_be_bytes());
    Some(p)
}

/// 0x00A1: 0 if the character is there now. The server then sends the characters again.
pub fn parse_create_ack(packet: &[u8]) -> Result<i32, DecodeError> {
    Ok(Body::new(packet)?.uint(4)? as i32)
}

/// 0x00A5: deletes the character in `slot` for good (`0x86fe00`). The server checks `key`, and in any case sends the
/// characters again.
pub fn delete_character(slot: u8, key: &str) -> Vec<u8> {
    let mut p = vec![0x00, 0xA5, slot, 33];
    p.extend_from_slice(hex(&Md5::digest(key)).as_bytes());
    p.push(0);
    p
}

/// 0x00A6: 0 if the character is gone, -100 for a wrong key.
pub fn parse_delete_ack(packet: &[u8]) -> Result<i32, DecodeError> {
    Ok(i32::from(Body::new(packet)?.uint(1)? as i8))
}

/// 0x00A7: plays the character in `slot` (`0x871bf0`).
pub fn select_character(slot: u8) -> Vec<u8> {
    vec![0x00, 0xA7, slot]
}

/// 0x00A8: the map it is on; None if the server has none for it (`0x871b70`).
pub fn parse_map_id(packet: &[u8]) -> Result<Option<u32>, DecodeError> {
    let id = Body::new(packet)?.uint(4)?;
    Ok((id as i32 > 0).then_some(id))
}

/// 0x0032 to the login server: which map server has `map` (`0x875de0`).
pub fn ask_map_server(map: u32) -> Vec<u8> {
    [&[0x00, 0x32], &map.to_be_bytes()[..]].concat()
}

/// [`S_MAP_SERVER`]: its `host:port`; None if it is not running (`0x875cf0`).
pub fn parse_map_server(packet: &[u8]) -> Result<Option<String>, DecodeError> {
    let mut b = Body::new(packet)?;
    let id = b.uint(1)? as i8;
    let host = b.text(0x20)?;
    let port = b.uint(4)?;
    Ok((id >= 0).then(|| format!("{host}:{port}")))
}

/// 0x002A to the login server, once the map server has accepted the account (`0x8785e0`).
pub fn char_status(slot: u8) -> Vec<u8> {
    vec![0x00, 0x2A, 0, 0, 0, slot]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_character() {
        let mut c = Character {
            name: "Ai".into(),
            race: 1,
            gender: 1,
            hair_style: 14,
            hair_color: 62,
            face: 104,
            ..Default::default()
        };
        let packet = b"\0\xA0\0\x03Ai\0\x01\x01\0\x0E\x3E\0\x68";
        assert_eq!(create_character(&c).unwrap(), packet);
        c.name = "a".repeat(32);
        assert_eq!(create_character(&c), None);
        assert_eq!(parse_create_ack(&[0, 0xA1, 255, 255, 255, 0x9E]), Ok(-98));
        assert!(parse_create_ack(&[0, 0xA1, 0]).is_err());
    }

    #[test]
    fn on_to_the_map() {
        assert_eq!(parse_map_id(&[0, 0xA8, 0, 1, 0, 0]), Ok(Some(65536)));
        assert_eq!(parse_map_id(&[0, 0xA8, 255, 255, 255, 255]), Ok(None));
        assert_eq!(ask_map_server(258), [0, 0x32, 0, 0, 1, 2]);
        let mut p = b"\0\x33\x01\x0A127.0.0.1\0\0\0\x32\xCA".to_vec();
        assert_eq!(parse_map_server(&p), Ok(Some("127.0.0.1:13002".into())));
        p[2] = 0xFF;
        assert_eq!(parse_map_server(&p), Ok(None));
        assert!(parse_map_server(&p[..15]).is_err());
    }

    #[test]
    fn deleting() {
        let p = delete_character(1, "1234");
        assert_eq!(p[..4], [0, 0xA5, 1, 0x21]);
        assert_eq!(p[4..], *b"81dc9bdb52d04dc20036dbd8313ed055\0");
        assert_eq!(parse_delete_ack(&[0, 0xA6, 0x9C]), Ok(-100));
        assert!(parse_delete_ack(&[0, 0xA6]).is_err());
    }

    const MAC: [u8; 6] = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55];

    #[test]
    fn each_server_gets_its_own_version() {
        let validation = [0, 1, 0, 0, 0x03, 0xE8, 0x01, 0x5F, 0x37, 0x71];
        let login = [0, 1, 0, 0, 0x03, 0xFA, 0x17, 0x2E, 0x93, 0x71];
        assert_eq!(Server::Validation.send_version(), validation);
        assert_eq!(Server::Login.send_version(), login);
        assert_eq!(Server::Login.accepts_version(&login), Ok(true));
        assert_eq!(Server::Login.accepts_version(&validation), Ok(false));
        assert!(Server::Login.accepts_version(&login[..9]).is_err());
    }

    #[test]
    fn login_packet_layout_and_proof() {
        // openssl: md5("pw") = 8fe4c114..., sha1("1" + that + "2")
        let p = login("ab", "pw", (1, 2), MAC).unwrap();
        assert_eq!(p[..7], [0x00, 0x1F, 3, b'a', b'b', 0, 41]);
        assert_eq!(&p[7..47], b"b79c9e52afd1523c832ba0b10d1b0f9b0dfa64ad");
        let end = [0, 6, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0, 0, 0, 0];
        assert_eq!(p[47..], end);
        // The client writes the numbers as signed.
        let p = login("ab", "pw", (-1, 2), MAC).unwrap();
        assert_eq!(&p[7..47], b"9d6e6e099f479b26302dcd431a7cfe6fbe2ea29e");

        assert!(login(&"a".repeat(60), &"p".repeat(40), (1, 2), MAC).is_some());
        let long = ["a".repeat(61), "p".repeat(41)];
        for (user, password) in [
            (long[0].as_str(), "pw"),
            ("ab", &long[1]),
            ("", "pw"),
            ("ab", ""),
            ("a\0b", "pw"),
            ("é", "pw"),
        ] {
            assert_eq!(login(user, password, (1, 2), MAC), None);
        }
    }

    #[test]
    fn small_server_packets() {
        let allowed = [0x00, 0x1E, 0xFF, 0xFF, 0xFF, 0xFE, 0x7A, 0x0B, 0x0C, 0x0D];
        assert_eq!(parse_login_allowed(&allowed), Ok((-2, 0x7A0B_0C0D)));
        let mut ack = [0; 19];
        ack[1..6].copy_from_slice(&[0x20, 0xFF, 0xFF, 0xFF, 0xFD]);
        assert_eq!(Server::Validation.parse_login_ack(&ack), Ok(-3));
        assert_eq!(Server::Login.parse_login_ack(&ack[..18]), Ok(-3));
        assert!(Server::Validation.parse_login_ack(&ack[..18]).is_err());
        assert_eq!(parse_list_ready(&[0, 0x30, 0, 0, 0, 0]), Ok(true));
        assert_eq!(parse_list_ready(&[0, 0x30, 0, 0, 0, 1]), Ok(false));
        let entry = b"\x00\x33\x04Eco\0\x11TTes:45678,h:6\0xx";
        let want = ServerEntry {
            name: "Eco".into(),
            addresses: vec!["Tes:45678".into(), "h:6".into()],
        };
        assert_eq!(parse_server_entry(entry), Ok(want));
    }

    #[test]
    fn long_lengths_and_limits() {
        // 0xFD: the length follows in 4 bytes.
        let entry = b"\x00\x33\xFD\x00\x00\x00\x03Eco\x01h";
        assert_eq!(parse_server_entry(entry).unwrap().name, "Eco");
        let entry = b"\x00\x33\xFE\0\0\0\0\0\0\0\x03Eco\x01h";
        assert_eq!(parse_server_entry(entry).unwrap().name, "Eco");
        for bad in [&b"\x00\x33\xFF"[..], b"\x00\x33\xFE\0\0\0\x01\0\0\0\x01a\0"] {
            assert!(parse_server_entry(bad).is_err());
        }
        let mut long = vec![0x00, 0x33, 0x41];
        long.extend([b'a'; 0x41]);
        long.push(0);
        assert!(parse_server_entry(&long).is_err());
        assert!(parse_char_list(&[0, 0x28, 5, 0, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn equipment_of_every_slot() {
        let mut p = vec![0, 0x29, 2, 0, 0, 0, 7, 0, 0, 1, 0];
        p.extend([0, 0, 1, 0, 0, 0, 9]);
        let want = [vec![7, 256], vec![], vec![], vec![9]];
        assert_eq!(parse_char_equip(&p), Ok(want));
        for n in 0..p.len() {
            assert!(parse_char_equip(&p[..n]).is_err());
        }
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
            form: 11,
            gender: 21,
            hair_style: 31,
            hair_color: 41,
            wig: 51,
            face: 71,
            rebirth: false,
            tail: 91,
            wing: 101,
            wing_color: 111,
            job: 121,
            map_id: 131,
            level: 141,
            job_levels: [151, 171, 181, 191],
            quests_left: 161,
            wait: 0,
        };
        assert_eq!(parse_char_list(&p), Ok(vec![emi]));
        for n in 0..p.len() {
            assert_eq!(parse_char_list(&p[..n]), Err(DecodeError::BadContentLen));
        }
    }
}
