//! ECO game protocol: bytes <-> packets. No sockets here; the caller moves the bytes.
//!
//! In connection order:
//! 1. [`keyex`]: key exchange messages and the session key
//! 2. [`frame`]: `[u32 BE ct_len][u32 BE pt_len][AES-128-ECB ct]`, and inside the decrypted stream
//!    `[u16 BE len][u16 BE opcode][body]`
//! 3. [`login`]: the packets up to the character list, and on to the map server
//! 4. [`map`]: the packets of the map server, [`script`] those of its NPCs' scripts,
//!    [`item`] those about items, [`effect`] those that start effects, [`goods`] those about shops and trades,
//!    [`craft`] those about making items,
//!    [`stats`] those about the own values, [`social`] those about other players, [`quest`] those about quests,
//!    [`world`] what skills and items leave there, [`possession`] those about who sits in whom, and [`partner`] those
//!    about partners and pets
//!
//! [`circuit`] and [`vce`] document parts of the original library that the game does not use.

pub mod aes;
pub mod bond;
pub mod circuit;
pub mod craft;
pub mod dem;
pub mod depths;
pub mod dual;
pub mod effect;
pub mod face;
pub mod fight;
pub mod frame;
pub mod garden;
pub mod goods;
pub mod ground;
pub mod iris;
pub mod item;
pub mod journey;
pub mod keyex;
pub mod login;
pub mod mall;
pub mod map;
pub mod own;
pub mod partner;
pub mod possession;
pub mod quest;
pub mod recycle;
pub mod script;
pub mod skill;
pub mod social;
pub mod stall;
pub mod stats;
pub mod vce;
pub mod war;
pub mod world;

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
