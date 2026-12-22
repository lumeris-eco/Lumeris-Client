//! The connections while a window is open, on a thread of their own.

use crate::net::Connection;
use eco_protocol::login::{self, Character};
use std::io::{Error, Result};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// A character and the item ids it wears.
pub type Dressed = (Character, Vec<u32>);

pub enum Event {
    /// The characters as they are now.
    Characters(Vec<Dressed>),
    /// Answer to a deletion, see [`login::parse_delete_ack`].
    Deleted(i32),
    /// The connection is gone, and nothing comes after this.
    Lost(Error),
}

pub struct Online {
    /// Packets for the login server.
    pub send: Sender<Vec<u8>>,
    pub events: Receiver<Event>,
    /// The server runs on this computer.
    pub local: bool,
}

pub fn dressed(characters: Vec<Character>, equipment: &[Vec<u32>]) -> Vec<Dressed> {
    let with_items = characters.into_iter().map(|c| {
        let worn = equipment.get(c.slot).cloned().unwrap_or_default();
        (c, worn)
    });
    with_items.collect()
}

/// Both connections stay open during this screen, as in the client.
/// `characters` are those from the login.
pub fn start(validation: Connection, server: Connection, characters: Vec<Character>) -> Online {
    let (send, packets) = channel();
    let (tell, events) = channel();
    let local = server.is_local();
    std::thread::spawn(move || {
        if let Err(e) = run(validation, server, characters, &packets, &tell) {
            // Nobody listens any more once the window is closed.
            let _ = tell.send(Event::Lost(e));
        }
    });
    Online {
        send,
        events,
        local,
    }
}

fn run(
    validation: Connection,
    mut server: Connection,
    mut characters: Vec<Character>,
    packets: &Receiver<Vec<u8>>,
    tell: &Sender<Event>,
) -> Result<()> {
    let mut validation = Some(validation);
    loop {
        match packets.try_recv() {
            Ok(packet) => server.send(&packet)?,
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Ok(()),
        }
        let Some((op, p)) = server.poll()? else {
            // Nothing on this screen needs it, so the screen can do without.
            if validation.as_mut().is_some_and(|v| v.poll().is_err()) {
                validation = None;
            }
            continue;
        };
        let event = match op {
            login::S_CHAR_LIST => {
                characters = login::parse_char_list(&p).unwrap_or(characters);
                continue;
            }
            login::S_CHAR_EQUIP => login::parse_char_equip(&p)
                .map(|equipment| Event::Characters(dressed(characters.clone(), &equipment))),
            login::S_DELETE_ACK => login::parse_delete_ack(&p).map(Event::Deleted),
            _ => continue,
        };
        match event {
            Ok(event) => {
                if tell.send(event).is_err() {
                    return Ok(());
                }
            }
            // Like the client, a packet that cannot be read is dropped.
            Err(e) => eprintln!("Paket rusak dilewati: {e}"),
        }
    }
}
