//! Everything that talks to the servers, on a thread of its own: orders go in, events come out.
//!
//! From eco.exe: the steps `0x75bd50`, answers of the validation server `0x879990` and of the login server `0x871ef0`,
//! reasons for a refusal `0x878e90` and `0x86f520`, lost connections `0x8793a0` and `0x86ff40`.

use crate::net::{self, Connection};
use eco_protocol::DecodeError;
use eco_protocol::login::{self, Character, Server, ServerEntry};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Error;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

/// A character and the item ids it wears.
pub type Dressed = (Character, Vec<u32>);

pub enum Order {
    /// To the validation server; if it knows only one world, on to that one.
    Login {
        addresses: Vec<String>,
        user: String,
        password: String,
    },
    /// Log in to this world, with the same account.
    World(usize),
    /// Away from the characters.
    Leave,
    /// A packet for the login server.
    Send(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No address, or the connection broke while something was being asked.
    Connect,
    Timeout,
    Version,
    Refused(i32),
    /// The connection broke while nothing was being asked.
    Lost,
}

pub enum Event {
    /// The account is right; now choose one of these.
    Worlds(Vec<ServerEntry>),
    /// The world let the account in; its characters follow. `local`: it runs on this computer.
    LoggedIn { local: bool },
    /// The characters as they are now.
    Characters(Vec<Dressed>),
    /// Answer to a deletion, see [`login::parse_delete_ack`].
    Deleted(i32),
    /// Both connections are closed.
    Failed(Failure),
}

pub struct Online {
    pub orders: Sender<Order>,
    pub events: Receiver<Event>,
}

/// How long to sleep without a connection to look after.
const IDLE: Duration = Duration::from_millis(50);

pub fn start() -> Online {
    let (orders, inbox) = channel();
    let (tell, events) = channel();
    let session = Session {
        tell,
        validation: None,
        server: None,
        worlds: Vec::new(),
        account: Default::default(),
        characters: Vec::new(),
    };
    std::thread::spawn(move || session.run(&inbox));
    Online { orders, events }
}

struct Session {
    tell: Sender<Event>,
    /// Stays open next to the other one, as in the client.
    validation: Option<Connection>,
    server: Option<Connection>,
    worlds: Vec<ServerEntry>,
    /// Name and password, which both servers ask for. Never written anywhere.
    account: (String, String),
    characters: Vec<Character>,
}

/// Like the client, a packet that cannot be read is dropped and the connection goes on.
fn readable<T>(parsed: Result<T, DecodeError>) -> Option<T> {
    parsed
        .inspect_err(|e| eprintln!("Paket rusak dilewati: {e}"))
        .ok()
}

fn broken(e: Error) -> Failure {
    eprintln!("Koneksi: {e}");
    Failure::Connect
}

/// A random address, and if that fails another random one, which may be the same (`0x75c476`, `0x75c90b`).
fn connect(addresses: &[String]) -> Result<TcpStream, Failure> {
    let attempt = || {
        let random = RandomState::new().build_hasher().finish() as usize;
        let i = random.checked_rem(addresses.len());
        let address = &addresses[i.ok_or_else(|| Error::other("server tanpa alamat"))?];
        // Servers of this game know only IPv4.
        let found = address.to_socket_addrs()?.find(SocketAddr::is_ipv4);
        let found = found.ok_or_else(|| Error::other("alamat tidak dikenal"))?;
        TcpStream::connect_timeout(&found, net::KEYEX_TIMEOUT)
    };
    let again = |e| {
        if addresses.len() > 1 {
            attempt()
        } else {
            Err(e)
        }
    };
    attempt().or_else(again).map_err(broken)
}

fn dressed(characters: &[Character], equipment: &[Vec<u32>]) -> Vec<Dressed> {
    let with_items = characters.iter().map(|c| {
        let worn = equipment.get(c.slot).cloned().unwrap_or_default();
        (c.clone(), worn)
    });
    with_items.collect()
}

fn check_ack(server: Server, packet: &[u8]) -> Result<bool, Failure> {
    match readable(server.parse_login_ack(packet)) {
        None => Ok(false),
        Some(0) => Ok(true),
        Some(code) => Err(Failure::Refused(code)),
    }
}

impl Session {
    /// Until the window is gone.
    fn run(mut self, orders: &Receiver<Order>) {
        loop {
            let connected = self.validation.is_some() || self.server.is_some();
            let order = if connected {
                orders.try_recv()
            } else {
                orders.recv_timeout(IDLE).map_err(|e| match e {
                    RecvTimeoutError::Timeout => TryRecvError::Empty,
                    RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                })
            };
            let done = match order {
                Ok(order) => self.obey(order),
                Err(TryRecvError::Empty) => self.listen().map_err(|failure| match failure {
                    Failure::Connect => Failure::Lost,
                    other => other,
                }),
                Err(TryRecvError::Disconnected) => return,
            };
            if let Err(failure) = done {
                self.validation = None;
                self.server = None;
                self.tell(Event::Failed(failure));
            }
        }
    }

    /// Nobody listens any more once the window is closed.
    fn tell(&self, event: Event) {
        let _ = self.tell.send(event);
    }

    fn obey(&mut self, order: Order) -> Result<(), Failure> {
        match order {
            Order::Login {
                addresses,
                user,
                password,
            } => {
                self.account = (user, password);
                self.validation = None;
                self.server = None;
                let c = self.greet(Server::Validation, &addresses)?;
                self.list_worlds(c)
            }
            Order::World(i) => self.enter(i),
            Order::Leave => {
                self.server = None;
                // Only needed to choose another world.
                if self.worlds.len() == 1 {
                    self.validation = None;
                }
                Ok(())
            }
            Order::Send(packet) => match &mut self.server {
                Some(server) => server.send(&packet).map_err(|_| Failure::Lost),
                None => Ok(()),
            },
        }
    }

    /// The next packet. Meanwhile the validation server is kept company, unless `c` is that one.
    fn next(&mut self, c: &mut Connection) -> Result<(u16, Vec<u8>), Failure> {
        loop {
            if let Some(packet) = c.poll().map_err(broken)? {
                return Ok(packet);
            }
            self.watch_validation()?;
        }
    }

    /// Lumeris accepts every account at first and refuses a wrong one with a second answer a little later.
    fn watch_validation(&mut self) -> Result<(), Failure> {
        if let Some(v) = &mut self.validation {
            while let Some((op, p)) = v.poll().map_err(broken)? {
                if op == login::S_LOGIN_ACK {
                    check_ack(Server::Validation, &p)?;
                }
            }
        }
        Ok(())
    }

    /// Connects, trades versions, and sends the account.
    fn greet(&mut self, server: Server, addresses: &[String]) -> Result<Connection, Failure> {
        let sock = connect(addresses)?;
        // The client waits its ten seconds out even if the server hangs up before that.
        let mut c = Connection::open(sock).map_err(|e| {
            eprintln!("Koneksi: {e}");
            Failure::Timeout
        })?;
        c.send(&server.send_version()).map_err(broken)?;
        loop {
            let (op, p) = self.next(&mut c)?;
            match op {
                login::S_VERSION if readable(server.accepts_version(&p)) == Some(false) => {
                    return Err(Failure::Version);
                }
                login::S_LOGIN_ALLOWED => {
                    let Some(challenge) = readable(login::parse_login_allowed(&p)) else {
                        continue;
                    };
                    let (user, password) = &self.account;
                    // The window takes nothing that cannot be sent.
                    let packet = login::login(user, password, challenge, net::mac_address())
                        .ok_or(Failure::Connect)?;
                    c.send(&packet).map_err(broken)?;
                    return Ok(c);
                }
                _ => {}
            }
        }
    }

    /// Reads the list and goes on by itself if there is nothing to choose.
    fn list_worlds(&mut self, mut c: Connection) -> Result<(), Failure> {
        let mut worlds = Vec::new();
        loop {
            let (op, p) = self.next(&mut c)?;
            match op {
                login::S_LOGIN_ACK if check_ack(Server::Validation, &p)? => {
                    c.send(&login::ASK_LIST_READY).map_err(broken)?;
                }
                login::S_LIST_READY => {
                    let answer = match readable(login::parse_list_ready(&p)) {
                        Some(true) => login::ASK_SERVER_LIST,
                        Some(false) => login::ASK_LIST_READY,
                        None => continue,
                    };
                    c.send(&answer).map_err(broken)?;
                }
                login::S_SERVER_LIST_START => worlds.clear(),
                login::S_SERVER_ENTRY => worlds.extend(readable(login::parse_server_entry(&p))),
                login::S_SERVER_LIST_END => break,
                _ => {}
            }
        }
        self.validation = Some(c);
        self.worlds = worlds;
        if self.worlds.len() == 1 {
            return self.enter(0);
        }
        self.tell(Event::Worlds(self.worlds.clone()));
        Ok(())
    }

    fn enter(&mut self, world: usize) -> Result<(), Failure> {
        self.log_in(world).map_err(|failure| {
            // While connecting nobody listened to the validation server, which may know better why.
            match self.watch_validation() {
                Err(refused @ Failure::Refused(_)) => refused,
                _ => failure,
            }
        })
    }

    fn log_in(&mut self, world: usize) -> Result<(), Failure> {
        let addresses = self.worlds.get(world).map(|w| w.addresses.clone());
        let mut c = self.greet(Server::Login, &addresses.unwrap_or_default())?;
        loop {
            let (op, p) = self.next(&mut c)?;
            if op == login::S_LOGIN_ACK && check_ack(Server::Login, &p)? {
                self.tell(Event::LoggedIn {
                    local: c.is_local(),
                });
                self.characters.clear();
                self.server = Some(c);
                return Ok(());
            }
        }
    }

    /// Handles what comes in while nothing is being asked.
    fn listen(&mut self) -> Result<(), Failure> {
        let Some(server) = &mut self.server else {
            return self.watch_validation();
        };
        let Some((op, p)) = server.poll().map_err(broken)? else {
            return self.watch_validation();
        };
        match op {
            login::S_CHAR_LIST => {
                if let Some(characters) = readable(login::parse_char_list(&p)) {
                    self.characters = characters;
                }
            }
            login::S_CHAR_EQUIP => {
                if let Some(equipment) = readable(login::parse_char_equip(&p)) {
                    self.tell(Event::Characters(dressed(&self.characters, &equipment)));
                }
            }
            login::S_LOGIN_ACK => {
                check_ack(Server::Login, &p)?;
            }
            login::S_DELETE_ACK => {
                if let Some(code) = readable(login::parse_delete_ack(&p)) {
                    self.tell(Event::Deleted(code));
                }
            }
            _ => {}
        }
        Ok(())
    }
}
