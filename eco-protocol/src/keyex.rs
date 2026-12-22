//! Session key derivation for the game-server key exchange.
//!
//! Reversed from eco.exe (`FUN_0041798b` handler + `FUN_0041ecd0` BN_mod_exp)
//! and confirmed against the live Lumeris hello capture (2026-12-22):
//!
//! The server's keyex message (the 529 B "hello") is:
//! `[u32 BE type=0][u32 BE len1][str1][u32 BE len2][str2][u32 BE len3][str3]`
//! with str1 = "2" (DH base g), str2 = A (1024-bit static modulus — the same
//! value baked into eco.exe as `s_f488fd58...`), str3 = B (server ephemeral
//! public value, per connection).
//!
//! Client side (our port): pick a random exponent e (hex string), then
//! - R1 = g^e mod p → sent back as `[u32 BE len][R1 uppercase hex]` (260 B)
//! - R2 = B^e mod p → AES-128 session key = first 16 bytes of R2 (keylen 0x10
//!   from `FUN_00405254`) with every nibble above 9 lowered by 9 (`FUN_0041a7e4`,
//!   run by both the encoder and the decoder before the AES key schedule).
//!
//! String ↔ bignum conversion mirrors the binary: hex parse that
//! stops at the first non-hex char (`FUN_004200c7`), uppercase-hex output with two digits per
//! byte and no leading zero bytes (`FUN_0041ff70`, table "0123456789ABCDEF").

use crate::DecodeError;
use num_bigint::BigUint;

/// Client key-exchange first message (`keyex_start_client`, FUN_00417e79):
/// 8 bytes. Live capture (2026-12-22, real eco.exe via CrossOver): constant
/// `00 00 00 00 00 00 00 10` = u64 BE 16 (type 0x10, matching the TLV types
/// that follow). Not a random nonce as previously assumed from decompilation.
pub const KEYEX_START: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 0x10];

/// Key-exchange message expected by the client's recv handler (FUN_0041798b),
/// confirmed from the live hello (2026-12-22 — the 529 B "hello" IS this
/// message): `[u32 BE type=0][u32 BE len1][str1][u32 BE len2][str2]
/// [u32 BE len3][str3]`, strings parsed as bignums (OpenSSL BN,
/// `c:\vce\vce_branch_4\lib\ssl\bn_*.c`). Live values: str1 = "2" (DH base),
/// str2 = A (1024-bit static modulus), str3 = B (ephemeral). The client
/// derives R1/R2 via modular exponentiation and sends R1 back; see `keyex`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyExchangeMsg {
    /// Leading type field — 0 for key-exchange messages.
    pub typ: u32,
    pub field1: String, // <= 0x3e chars (live: "2")
    pub field2: String, // <= 0x3fe chars (live: 256-char modulus A)
    pub field3: String, // <= 0x3fe chars (live: 256-char ephemeral B)
}

impl KeyExchangeMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.typ.to_be_bytes().to_vec();
        for s in [&self.field1, &self.field2, &self.field3] {
            out.extend_from_slice(&(s.len() as u32).to_be_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        out
    }

    pub fn parse(buf: &[u8]) -> Result<Self, DecodeError> {
        if buf.len() < 8 {
            return Err(DecodeError::Short);
        }
        let typ = u32::from_be_bytes(buf[0..4].try_into().unwrap());
        let mut off = 4;
        let mut fields = Vec::with_capacity(3);
        for max in [0x3eusize, 0x3fe, 0x3fe] {
            if buf.len() < off + 4 {
                return Err(DecodeError::Short);
            }
            let len = u32::from_be_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
            off += 4;
            if len > max {
                return Err(DecodeError::BadContentLen);
            }
            if buf.len() < off + len {
                return Err(DecodeError::Short);
            }
            // Digits, padded with NULs. Anything else is not a key, and would encode to another length.
            let text = std::str::from_utf8(&buf[off..off + len]).ok();
            let text = text.filter(|t| t.is_ascii());
            fields.push(text.ok_or(DecodeError::BadContentLen)?.to_owned());
            off += len;
        }
        Ok(KeyExchangeMsg {
            typ,
            field1: fields[0].clone(),
            field2: fields[1].clone(),
            field3: fields[2].clone(),
        })
    }
}

/// Client's key-exchange reply (live capture): `u32 BE len (256) + 256-char
/// uppercase hex` — the modular-exponentiation result (bignum, OpenSSL BN).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientKeyEx {
    pub hex: String,
}

impl ClientKeyEx {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = (self.hex.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(self.hex.as_bytes());
        out
    }

    pub fn parse(buf: &[u8]) -> Result<Self, DecodeError> {
        if buf.len() < 4 {
            return Err(DecodeError::Short);
        }
        let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        if buf.len() < 4 + len {
            return Err(DecodeError::Short);
        }
        Ok(ClientKeyEx {
            hex: String::from_utf8_lossy(&buf[4..4 + len]).into_owned(),
        })
    }
}

/// Parse the leading hex digits of `s`, mirroring `FUN_004200c7`: the server pads a short public key
/// with NULs, and the client stops there.
fn parse_hex_prefix(s: &str) -> BigUint {
    let end = s.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(s.len());
    BigUint::parse_bytes(&s.as_bytes()[..end], 16).unwrap_or_default()
}

/// `base^exp mod modulus` on hex strings. Returns uppercase hex, two digits per
/// byte (a leading zero nibble is kept: dropping it would shift the session key; mirrors `FUN_0041ecd0`: parse → BN_mod_exp → format). None if the modulus is zero.
pub fn modexp_hex(base: &str, exp: &str, modulus: &str) -> Option<String> {
    let m = parse_hex_prefix(modulus);
    if m == BigUint::ZERO {
        return None;
    }
    let n = parse_hex_prefix(base).modpow(&parse_hex_prefix(exp), &m);
    Some(n.to_bytes_be().iter().map(|b| format!("{b:02X}")).collect())
}

/// Hex digit A..F becomes 1..6: the client masks the ASCII character with 0xF.
fn fold(nibble: u8) -> u8 {
    if nibble > 9 { nibble - 9 } else { nibble }
}

/// Client-side key derivation. Returns (R1 uppercase hex for the wire,
/// 16-byte AES-128 session key), or None if the server sent an unusable modulus.
/// `rand_hex` = our random exponent as hex.
pub fn derive_session_key(
    str1: &str,
    str2: &str,
    str3: &str,
    rand_hex: &str,
) -> Option<(String, Vec<u8>)> {
    let r1 = modexp_hex(str1, rand_hex, str2)?;
    let r2 = modexp_hex(str3, rand_hex, str2)?;
    // key = first keylen (16) bytes of R2 (FUN_0040a240), nibbles folded (FUN_0041a7e4).
    // (The binary leaves the rest uninitialized when R2 is short; we zero-pad.)
    let mut key = vec![0u8; 16];
    for (slot, b) in key.iter_mut().zip(hex_decode(&r2)) {
        *slot = fold(b >> 4) << 4 | fold(b & 0xF);
    }
    Some((r1, key))
}

/// Random exponent as 128 hex chars (64 random bytes). The original uses a
/// SHA-1-seeded generator (`FUN_00413516`); any random exponent works — the
/// server only ever sees R1 = g^e mod p.
///
/// TODO: /dev/urandom is Unix-only; switch to the `getrandom` crate when
/// building for Windows.
pub fn random_exponent() -> String {
    use std::io::Read;
    let mut buf = [0u8; 64];
    std::fs::File::open("/dev/urandom")
        .expect("open /dev/urandom")
        .read_exact(&mut buf)
        .expect("read /dev/urandom");
    buf.iter().map(|b| format!("{:02X}", b)).collect()
}

/// Hex decode for the AES key material (`FUN_0040a240`).
pub(crate) fn hex_decode(s: &str) -> Vec<u8> {
    s.as_bytes()
        .chunks_exact(2)
        .map(|p| {
            let digits = std::str::from_utf8(p).unwrap_or("0");
            u8::from_str_radix(digits, 16).unwrap_or(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real static modulus A from the live hello (golden, 2026-12-22).
    const A: &str = "f488fd584e49dbcd20b49de49107366b336c380d451d0f7c88b31c7c5b2d8ef6f3c923c043f0a55b188d8ebb558cb85d38d334fd7c175743a31d186cde33212cb52aff3ce1b1294018118d7c84a70a72d686c40319c807297aca950cd9969fabd00a509b0246d3083d66a45d419f9c7cbd894b221926baaba25ec355e92f78c7";

    #[test]
    fn modexp_small_known_values() {
        // g=2, p=23 (0x17), e=5: 2^5 mod 23 = 9; B=16: 16^5 mod 23 = 6.
        assert_eq!(modexp_hex("2", "5", "17").unwrap(), "09");
        assert_eq!(modexp_hex("10", "5", "17").unwrap(), "06");
    }

    #[test]
    fn parsing_stops_at_the_first_nonhex_char() {
        // e=1, p=2^28, so the result is the parsed base.
        assert_eq!(modexp_hex("EVP lib", "1", "10000000").unwrap(), "0E");
        assert_eq!(modexp_hex("2", "1", "zz17"), None); // unusable modulus from the server
        assert_eq!(modexp_hex("0ABC\0\0", "1", "10000000").unwrap(), "0ABC"); // NUL-padded server key
    }

    #[test]
    fn modexp_golden_against_real_modulus() {
        assert_eq!(A.len(), 256); // constant sanity
        // Cross-checked with Python pow(): 2^e mod A, e = C0FFEE0123456789ABCDEF.
        let r1 = modexp_hex("2", "C0FFEE0123456789ABCDEF", A).unwrap();
        assert_eq!(
            r1,
            "E6CDD5C3293C5ABDB823400919F003522FE214B4ECB0DDB65BAFC5BD86D3CD4\
             7BDAD2DEA7A46CD9AAD2049F33B87CF20D4F3E8CBA632C0A8994494437FF85519\
             E73E3595F6CAAF823072EA22D5A2634C8ED62E18AB2CD30C0DD297157B6C2\
             F9DF6010B22508A182B38D94E3CD3913CFFC33B7812AD2E92D411E013AF74\
             13B0F8"
        );
        assert_eq!(r1.len(), 256);
    }

    #[test]
    fn derive_session_key_golden() {
        // B = the 40-char fragment repeated, truncated to 256 chars (matches
        // the Python cross-check that produced KEY16 below).
        let b: String = "A8C8978D15F83CFC4BCDFC2A2D761BB74EF90".repeat(7)[..256].to_owned();
        let (r1, key) = derive_session_key("2", A, &b, "C0FFEE0123456789ABCDEF").unwrap();
        assert!(r1.starts_with("E6CDD5C3293C5ABD")); // same as the golden above
        // First 16 bytes of R2 are 404b2166 3699473d e4514d5f d30e4837 (Python-verified), then folded.
        assert_eq!(
            key,
            vec![
                0x40, 0x42, 0x21, 0x66, 0x36, 0x99, 0x47, 0x34, 0x54, 0x51, 0x44, 0x56, 0x43, 0x05,
                0x48, 0x37
            ]
        );
    }

    #[test]
    fn leading_zero_nibble_does_not_shift_the_key() {
        // base^1 mod A = base, so R2 is chosen directly: 0D A0 FA .. (31 digits after the zero).
        let secret = "0DA0FA09CBE333823988256243617823";
        let (_, key) = derive_session_key("2", A, secret, "1").unwrap();
        assert_eq!(key[..4], [0x04, 0x10, 0x61, 0x09]);
    }

    #[test]
    fn hex_decode_survives_garbled_text() {
        assert_eq!(hex_decode("\u{FFFD}A1"), [0, 0]);
    }

    #[test]
    fn random_exponent_is_hex() {
        let e = random_exponent();
        assert_eq!(e.len(), 128);
        assert!(e.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn client_reply_matches_live_capture() {
        // C->S 260B keyex reply: u32 BE 256 + 256 hex chars (uppercase observed).
        let hex = "87AE55CD7732B7D3853C5DFC2EA30BA250823C17CD6C2728ECBA75414B2D39AAC631400A2A851B6C6F59314038D0D9E45A2ADB0F4E1E4CCA9F80561774BEDF3C780CBA3C064923AD932A923D124EF89354BE86004BD0687633B15A3C07975E3C754BCFA3E888F3BFF88C1F622984BC92D8B57F91365A950EF0F4BA025B9EC0AD";
        assert_eq!(hex.len(), 256);
        let mut buf = (256u32).to_be_bytes().to_vec();
        buf.extend_from_slice(hex.as_bytes());
        let k = ClientKeyEx::parse(&buf).unwrap();
        assert_eq!(k.hex, hex);
        assert_eq!(k.encode(), buf);

        // First client packet is the constant KEYEX_START (u64 BE 16).
        assert_eq!(KEYEX_START, [0, 0, 0, 0, 0, 0, 0, 0x10]);
    }

    #[test]
    fn key_exchange_msg_roundtrip() {
        let m = KeyExchangeMsg {
            typ: 0,
            field1: "A93C".into(),
            field2: "f488fd58".into(),
            field3: "0123456789ABCDEF".into(),
        };
        assert_eq!(KeyExchangeMsg::parse(&m.encode()).unwrap(), m);
        // a partial read means "wait for more"
        assert_eq!(
            KeyExchangeMsg::parse(&m.encode()[..20]),
            Err(DecodeError::Short)
        );
        // over-long field1 rejected
        let mut bad = m.clone();
        bad.field1 = "x".repeat(0x3f);
        assert!(KeyExchangeMsg::parse(&bad.encode()).is_err());
        let mut binary = m.encode();
        *binary.last_mut().unwrap() = 0xFF;
        assert_eq!(
            KeyExchangeMsg::parse(&binary),
            Err(DecodeError::BadContentLen)
        );
    }

    #[test]
    fn keyex_msg_parses_live_hello() {
        // The 529 B hello IS the keyex message (verified against the real
        // capture 2026-12-22): [u32 0][u32 1]["2"][u32 256][A][u32 256][B].
        let mut buf = vec![0u8; 529];
        buf[4..8].copy_from_slice(&1u32.to_be_bytes()); // len1 = 1
        buf[8] = b'2'; // str1 = "2"
        buf[9..13].copy_from_slice(&256u32.to_be_bytes()); // len2 = 256
        buf[13..13 + 256].copy_from_slice(
            b"f488fd584e49dbcd20b49de49107366b336c380d451d0f7c88b31c7c5b2d8ef6f3c923c043f0a55b\
              188d8ebb558cb85d38d334fd7c175743a31d186cde33212cb52aff3ce1b1294018118d7c84a70a72\
              d686c40319c807297aca950cd9969fabd00a509b0246d3083d66a45d419f9c7cbd894b221926baab\
              a25ec355e92f78c7",
        );
        buf[269..273].copy_from_slice(&256u32.to_be_bytes()); // len3 = 256
        for (i, byte) in buf[273..529].iter_mut().enumerate() {
            *byte = b"0123456789ABCDEF"[(i * 7) % 16]; // synthetic B
        }
        let msg = KeyExchangeMsg::parse(&buf).unwrap();
        assert_eq!(msg.typ, 0);
        assert_eq!(msg.field1, "2");
        assert_eq!(msg.field2.len(), 256);
        assert_eq!(msg.field3.len(), 256);
    }
}
