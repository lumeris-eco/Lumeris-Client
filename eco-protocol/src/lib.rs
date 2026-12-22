//! ECO game protocol: bytes <-> packets. No sockets here; the caller moves the bytes.
//!
//! In connection order:
//! 1. [`keyex`]: key exchange messages and the session key
//! 2. [`frame`]: `[u32 BE ct_len][u32 BE pt_len][AES-128-ECB ct]`, and inside the decrypted stream
//!    `[u16 BE len][u16 BE opcode][body]`
//! 3. [`login`]: the packets up to the character list, and on to the map server
//! 4. [`map`]: the packets of the map server
//!
//! [`circuit`] and [`vce`] document parts of the original library that the game does not use.

pub mod aes;
pub mod circuit;
pub mod frame;
pub mod keyex;
pub mod login;
pub mod map;
pub mod vce;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    BadProtocol,
    BadVersion,
    BadContentLen,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            DecodeError::Short => "message incomplete",
            DecodeError::BadProtocol => "wrong protocol magic",
            DecodeError::BadVersion => "wrong protocol version",
            DecodeError::BadContentLen => "invalid length",
        })
    }
}

impl std::error::Error for DecodeError {}
