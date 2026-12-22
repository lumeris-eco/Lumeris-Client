//! ECO client. For now a terminal login that prints the account's characters, and a window that shows them.
//!
//! `eco-client <host:port>` prints the server list; `eco-client <host:port> <user>` also logs in, asking for the
//! password; with the game's data folder after that, the window shows the characters. `eco-client model <data folder>`
//! shows a character without logging in.

mod character;
mod info;
mod look;
mod net;
mod online;
mod select;
mod select_ui;
mod text;
mod ui;
mod viewer;

use eco_protocol::DecodeError;
use eco_protocol::login::{self, Character, Server, ServerEntry};
use net::{Connection, mac_address};
use online::Dressed;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Error, Result, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Sets up a new connection and trades versions; returns the two numbers for the password proof.
fn greet(server: Server, sock: TcpStream) -> Result<(Connection, (i32, i32))> {
    let mut c = Connection::open(sock)?;
    c.send(&server.send_version())?;
    loop {
        let (op, p) = c.recv()?;
        match op {
            login::S_VERSION if readable(server.accepts_version(&p)) == Some(false) => {
                return Err(Error::other("versi client tidak cocok dengan server"));
            }
            login::S_LOGIN_ALLOWED => {
                if let Some(challenge) = readable(login::parse_login_allowed(&p)) {
                    return Ok((c, challenge));
                }
            }
            _ => {}
        }
    }
}

/// Like the client, a packet that cannot be read is dropped and the connection goes on.
fn readable<T>(parsed: std::result::Result<T, DecodeError>) -> Option<T> {
    parsed
        .inspect_err(|e| eprintln!("Paket rusak dilewati: {e}"))
        .ok()
}

fn send_login(
    c: &mut Connection,
    (user, password): (&str, &str),
    challenge: (i32, i32),
) -> Result<()> {
    let p = login::login(user, password, challenge, mac_address()).ok_or_else(|| {
        Error::other(
            "nama akun (maks. 60) dan password (maks. 40) harus diisi, tanpa huruf beraksen",
        )
    })?;
    c.send(&p)
}

/// Reasons as in the client's own message table (`0x878e90`, `0x86f520`).
fn refusal(code: i32) -> String {
    match code {
        -2 | -3 | -20 => "nama akun atau password salah".into(),
        -4 => "akun dikunci: password salah 5 kali, atau diblokir server Lumeris".into(),
        -5 => "akun sedang dipakai login; sesi lama diputus server, coba lagi".into(),
        -6 => "server sedang maintenance".into(),
        -7 => "akun diblokir, hubungi GM".into(),
        -11 => "masa berlaku akun habis, atau versi client ditolak server Lumeris".into(),
        -14..=-12 => "akun belum terdaftar atau diblokir".into(),
        -30 => "password sekali pakai dari web sudah kedaluwarsa".into(),
        n => format!("kode {n}"),
    }
}

fn check_ack(server: Server, packet: &[u8]) -> Result<bool> {
    match readable(server.parse_login_ack(packet)) {
        None => Ok(false),
        Some(0) => Ok(true),
        Some(n) => Err(Error::other(format!("login ditolak: {}", refusal(n)))),
    }
}

/// Server names and login server addresses. The connection stays open next to the login server's, as in the client.
/// Without an account this only looks at the list, which the client never does.
fn server_list(
    addr: &str,
    account: Option<(&str, &str)>,
) -> Result<(Connection, Vec<ServerEntry>)> {
    let (mut c, challenge) = greet(Server::Validation, TcpStream::connect(addr)?)?;
    match account {
        Some(account) => send_login(&mut c, account, challenge)?,
        None => c.send(&login::ASK_SERVER_LIST)?,
    }
    let mut servers = Vec::new();
    loop {
        let (op, p) = c.recv()?;
        match op {
            // Lumeris accepts every login first and refuses with a second ack.
            login::S_LOGIN_ACK if check_ack(Server::Validation, &p)? => {
                c.send(&login::ASK_LIST_READY)?;
            }
            login::S_LIST_READY => match readable(login::parse_list_ready(&p)) {
                Some(true) => c.send(&login::ASK_SERVER_LIST)?,
                Some(false) => c.send(&login::ASK_LIST_READY)?,
                None => {}
            },
            login::S_SERVER_LIST_START => servers.clear(),
            login::S_SERVER_ENTRY => servers.extend(readable(login::parse_server_entry(&p))),
            login::S_SERVER_LIST_END => return Ok((c, servers)),
            _ => {}
        }
    }
}

/// Connects to a random address, and if that fails to another random one, which may be the same (`0x75c8a8`).
fn connect_any(addresses: &[String]) -> Result<TcpStream> {
    let pick = || {
        let random = RandomState::new().build_hasher().finish() as usize;
        let i = random.checked_rem(addresses.len());
        i.map(|i| &addresses[i])
            .ok_or_else(|| Error::other("server login tidak punya alamat"))
    };
    let first = TcpStream::connect(pick()?);
    if first.is_err() && addresses.len() > 1 {
        return TcpStream::connect(pick()?);
    }
    first
}

/// The connection, the characters, and the items worn in each slot.
fn characters(
    addresses: &[String],
    account: (&str, &str),
) -> Result<(Connection, Vec<Character>, [Vec<u32>; 4])> {
    let (mut c, challenge) = greet(Server::Login, connect_any(addresses)?)?;
    send_login(&mut c, account, challenge)?;
    let mut characters = Vec::new();
    loop {
        let (op, p) = c.recv()?;
        match op {
            login::S_LOGIN_ACK => {
                check_ack(Server::Login, &p)?;
            }
            login::S_CHAR_LIST => {
                characters = readable(login::parse_char_list(&p)).unwrap_or(characters);
            }
            login::S_CHAR_EQUIP => {
                if let Some(equipment) = readable(login::parse_char_equip(&p)) {
                    return Ok((c, characters, equipment));
                }
            }
            _ => {}
        }
    }
}

/// The only server, or the one the user picks.
fn choose(count: usize) -> Result<usize> {
    if count == 1 {
        return Ok(0);
    }
    eprint!("Pilih server (1-{count}): ");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let choice = line
        .trim()
        .parse()
        .ok()
        .and_then(|n: usize| n.checked_sub(1));
    choice
        .filter(|&i| i < count)
        .ok_or_else(|| Error::other("pilihan server tidak ada"))
}

/// Reads one line without showing it. `stty` fails harmlessly when stdin is not a terminal.
fn read_password() -> Result<String> {
    let echo = |mode| {
        Command::new("stty")
            .arg(mode)
            .stderr(std::process::Stdio::null())
            .status()
    };
    eprint!("Password: ");
    std::io::stderr().flush()?;
    let _ = echo("-echo");
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    let _ = echo("echo");
    eprintln!();
    read?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// An account that is logged in: both connections and its characters.
type Session = (Connection, Connection, Vec<Dressed>);

/// Logs in and prints what it finds. None without an account.
fn run(addr: &str, user: Option<&str>) -> Result<Option<Session>> {
    let password = user.map(|_| read_password()).transpose()?;
    let account = user.zip(password.as_deref());
    let (validation, servers) = server_list(addr, account)?;
    for (i, s) in servers.iter().enumerate() {
        println!("Server {}: {} ({})", i + 1, s.name, s.addresses.join(", "));
    }
    let Some(account) = account.filter(|_| !servers.is_empty()) else {
        return Ok(None);
    };
    let server = &servers[choose(servers.len())?];
    let (connection, chars, equipment) = characters(&server.addresses, account)?;
    println!("{} karakter:", chars.len());
    let dressed = online::dressed(chars, &equipment);
    for (c, worn) in &dressed {
        println!(
            "  [{}] {}  level {}  job {}  ras {}  gender {}  map {}",
            c.slot, c.name, c.level, c.job, c.race, c.gender, c.map_id
        );
        println!(
            "      bentuk {}  rambut {} warna {}  rambut palsu {}  wajah {}  ekor {}  sayap {} warna {}",
            c.form, c.hair_style, c.hair_color, c.wig, c.face, c.tail, c.wing, c.wing_color
        );
        let ids: Vec<_> = worn.iter().map(u32::to_string).collect();
        println!("      perlengkapan: {}", ids.join(" "));
    }
    Ok(Some((validation, connection, dressed)))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [word, data] if word == "model" => viewer::run(Path::new(data), None, None),
        [addr] => run(addr, None).map(drop),
        [addr, user] => run(addr, Some(user)).map(drop),
        [addr, user, data] => run(addr, Some(user)).and_then(|session| {
            let Some((validation, server, characters)) = session else {
                return Ok(());
            };
            let known = characters.iter().map(|(c, _)| c.clone()).collect();
            let online = online::start(validation, server, known);
            viewer::run(Path::new(data), Some(characters), Some(online))
        }),
        _ => {
            eprintln!(
                "Pemakaian: eco-client <host:port> [akun [folder data]]\n           eco-client model <folder data>"
            );
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = result {
        eprintln!("Gagal: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
