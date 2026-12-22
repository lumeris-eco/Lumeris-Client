//! ECO client. For now two separate pieces: a terminal login that prints the account's characters, and a window that
//! shows a character model.
//!
//! `eco-client <host:port>` prints the server list; `eco-client <host:port> <user>` also logs in, asking for the
//! password. `eco-client model <data folder>` opens the window.

mod character;
mod net;
mod viewer;

use eco_protocol::login::{self, Character};
use net::{Connection, invalid};
use std::io::{Error, Result, Write};
use std::path::Path;
use std::process::{Command, ExitCode};

/// Opens a connection and trades versions; returns the two numbers for the password proof.
fn connect(addr: &str) -> Result<(Connection, (u32, u32))> {
    let mut c = Connection::open(addr)?;
    c.send(&login::SEND_VERSION)?;
    loop {
        let (op, p) = c.recv()?;
        if op == login::S_LOGIN_ALLOWED {
            return Ok((c, login::parse_login_allowed(&p).map_err(invalid)?));
        }
    }
}

fn send_login(
    c: &mut Connection,
    (user, password): (&str, &str),
    challenge: (u32, u32),
) -> Result<()> {
    let p = login::login(user, password, challenge)
        .ok_or_else(|| Error::other("nama akun tidak sah"))?;
    c.send(&p)
}

fn check_ack(packet: &[u8]) -> Result<()> {
    let reason = match login::parse_login_ack(packet).map_err(invalid)? {
        0 => return Ok(()),
        -3 => "nama akun atau password salah".to_owned(),
        -4 => "akun diblokir".to_owned(),
        -5 => "akun sedang dipakai login; sesi lama diputus server, coba lagi".to_owned(),
        -6 => "server sedang maintenance".to_owned(),
        -11 => "versi client ditolak".to_owned(),
        n => format!("kode {n}"),
    };
    Err(Error::other(format!("login ditolak: {reason}")))
}

/// Server names and login server addresses from the validation server.
fn server_list(addr: &str, account: Option<(&str, &str)>) -> Result<Vec<(String, String)>> {
    let (mut c, challenge) = connect(addr)?;
    if let Some(account) = account {
        send_login(&mut c, account, challenge)?;
    }
    // This server first accepts every login, then sends a second ack if it refuses, so an accepted login is only
    // certain once the list arrives.
    c.send(&login::ASK_SERVER_LIST)?;
    let mut servers = Vec::new();
    loop {
        let (op, p) = c.recv()?;
        match op {
            login::S_LOGIN_ACK => check_ack(&p)?,
            login::S_SERVER_ENTRY => {
                servers.push(login::parse_server_entry(&p).map_err(invalid)?);
            }
            login::S_SERVER_LIST_END => return Ok(servers),
            _ => {}
        }
    }
}

fn characters(addr: &str, account: (&str, &str)) -> Result<Vec<Character>> {
    let (mut c, challenge) = connect(addr)?;
    send_login(&mut c, account, challenge)?;
    loop {
        let (op, p) = c.recv()?;
        match op {
            login::S_LOGIN_ACK => check_ack(&p)?,
            login::S_CHAR_LIST => return login::parse_char_list(&p).map_err(invalid),
            _ => {}
        }
    }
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

fn run(addr: &str, user: Option<&str>) -> Result<()> {
    let password = user.map(|_| read_password()).transpose()?;
    let account = user.zip(password.as_deref());
    let servers = server_list(addr, account)?;
    for (name, login_addr) in &servers {
        println!("Server {name} ({login_addr})");
    }
    let (Some(account), Some((_, login_addr))) = (account, servers.first()) else {
        return Ok(());
    };
    let chars = characters(login_addr, account)?;
    println!("{} karakter:", chars.len());
    for c in chars {
        println!(
            "  [{}] {}  level {}  job {}  ras {}  gender {}  map {}",
            c.slot, c.name, c.level, c.job, c.race, c.gender, c.map_id
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [word, data] if word == "model" => viewer::run(Path::new(data)),
        [addr] => run(addr, None),
        [addr, user] => run(addr, Some(user)),
        _ => {
            eprintln!(
                "Pemakaian: eco-client <host:port> [akun]\n           eco-client model <folder data>"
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
