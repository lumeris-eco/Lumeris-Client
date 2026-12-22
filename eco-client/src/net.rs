//! One encrypted connection to an ECO server (blocking). Limits and keep-alive as in eco.exe: key exchange `0x75bd50`,
//! silence `0x405f64`, ping `0x609260`.

use eco_protocol::DecodeError;
use eco_protocol::aes::Aes;
use eco_protocol::frame::{EncryptedFrame, PacketStream};
use eco_protocol::keyex::{self, ClientKeyEx, KEYEX_START, KeyExchangeMsg};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::TcpStream;
use std::process::Command;
use std::time::{Duration, Instant};

pub const KEYEX_TIMEOUT: Duration = Duration::from_secs(10);
/// A connection on which nothing arrives for this long is given up.
const SILENCE: Duration = Duration::from_secs(300);
const PING_EVERY: Duration = Duration::from_secs(20);
/// How long one read waits before the limits above are looked at.
const POLL: Duration = Duration::from_millis(50);

pub struct Connection {
    sock: TcpStream,
    aes: Aes,
    /// Received bytes that do not make up a whole frame yet.
    buf: Vec<u8>,
    packets: PacketStream,
    last_received: Instant,
    /// Each connection has its own time; the client pings all of them together.
    last_ping: Instant,
    ping: &'static [u8],
}

pub fn invalid(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::new(ErrorKind::InvalidData, e)
}

/// Waits a moment for more bytes. False if none came.
fn receive(sock: &mut TcpStream, buf: &mut Vec<u8>) -> Result<bool> {
    let mut chunk = [0; 8192];
    match sock.read(&mut chunk) {
        Ok(0) => Err(Error::new(
            ErrorKind::UnexpectedEof,
            "koneksi diputus server",
        )),
        Ok(n) => {
            buf.extend_from_slice(&chunk[..n]);
            Ok(true)
        }
        Err(e) => match e.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => Ok(false),
            _ => Err(e),
        },
    }
}

/// The message at the start of `buf`, or None if it is not complete yet.
fn whole<T>(parsed: std::result::Result<T, DecodeError>) -> Result<Option<T>> {
    match parsed {
        Ok(message) => Ok(Some(message)),
        Err(DecodeError::Short) => Ok(None),
        Err(e) => Err(invalid(e)),
    }
}

/// Address of the network adapter, which the login reports. The client asks Netbios for the first adapter
/// (`0x758fa0`); like the client, this gives zeros if there is none.
/// TODO: only knows the main adapter of macOS, add Windows and Linux when the client runs there.
pub fn mac_address() -> [u8; 6] {
    let output = Command::new("ifconfig").arg("en0").output();
    let text = output.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    text.ok().and_then(|t| parse_mac(&t)).unwrap_or_default()
}

fn parse_mac(ifconfig: &str) -> Option<[u8; 6]> {
    let mut words = ifconfig.split_whitespace().skip_while(|w| *w != "ether");
    let mut bytes = words.nth(1)?.split(':');
    let mut mac = [0; 6];
    for b in &mut mac {
        *b = u8::from_str_radix(bytes.next()?, 16).ok()?;
    }
    Some(mac)
}

impl Connection {
    /// Does the key exchange on a new connection, which `ping` keeps alive.
    pub fn open(mut sock: TcpStream, ping: &'static [u8]) -> Result<Self> {
        let start = Instant::now();
        sock.set_read_timeout(Some(POLL))?;
        sock.set_nodelay(true)?;
        sock.write_all(&KEYEX_START)?;
        let mut buf = Vec::new();
        let hello = loop {
            if let Some(hello) = whole(KeyExchangeMsg::parse(&buf))? {
                break hello;
            }
            if start.elapsed() > KEYEX_TIMEOUT {
                return Err(Error::new(ErrorKind::TimedOut, "server tidak menjawab"));
            }
            receive(&mut sock, &mut buf)?;
        };
        buf.drain(..hello.encode().len());
        // About 1 in 256 public keys is shorter than the 256 digits Lumeris always reads: draw again.
        let (public, key) = (0..16)
            .filter_map(|_| {
                let e = keyex::random_exponent();
                keyex::derive_session_key(&hello.field1, &hello.field2, &hello.field3, &e)
            })
            .find(|(public, _)| public.len() == 256)
            .ok_or_else(|| invalid("server sent an unusable key"))?;
        sock.write_all(&ClientKeyEx { hex: public }.encode())?;
        Ok(Self {
            sock,
            aes: Aes::new(&key),
            buf,
            packets: PacketStream::default(),
            last_received: Instant::now(),
            last_ping: Instant::now(),
            ping,
        })
    }

    /// Sends one packet (opcode + body).
    pub fn send(&mut self, packet: &[u8]) -> Result<()> {
        let bytes = EncryptedFrame::encrypt_packet(packet, &self.aes).map_err(invalid)?;
        self.sock.write_all(&bytes)
    }

    /// How long [`Self::poll`] waits for something.
    pub fn wait(&mut self, time: Duration) -> Result<()> {
        self.sock.set_read_timeout(Some(time))
    }

    /// Whether the server runs on this computer.
    pub fn is_local(&self) -> bool {
        self.sock.peer_addr().is_ok_and(|a| a.ip().is_loopback())
    }

    /// Next packet with its opcode, or None if none came for a moment; the packet still starts with the opcode. Keeps
    /// the connection alive, so call it all the time.
    pub fn poll(&mut self) -> Result<Option<(u16, Vec<u8>)>> {
        loop {
            while let Some(packet) = self.packets.next_packet() {
                // The client skips a packet too short for an opcode (`0x8905d0`).
                if let Some(opcode) = packet.first_chunk() {
                    return Ok(Some((u16::from_be_bytes(*opcode), packet)));
                }
            }
            if let Some((frame, used)) = whole(EncryptedFrame::parse(&self.buf))? {
                self.buf.drain(..used);
                self.packets.push(&frame.decrypt(&self.aes));
                continue;
            }
            let more = receive(&mut self.sock, &mut self.buf)?;
            if more {
                self.last_received = Instant::now();
            } else if self.last_received.elapsed() > SILENCE {
                return Err(Error::new(ErrorKind::TimedOut, "server tidak menjawab"));
            }
            if self.last_ping.elapsed() > PING_EVERY {
                self.send(self.ping)?;
                self.last_ping = Instant::now();
            }
            if !more {
                return Ok(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_from_ifconfig() {
        let text = "en0: flags=8863<UP> mtu 1500\n\tether 0a:11:22:33:44:ff\n\tinet6 fe80::1\n";
        assert_eq!(parse_mac(text), Some([0x0A, 0x11, 0x22, 0x33, 0x44, 0xFF]));
        assert_eq!(parse_mac("lo0: flags=8049<UP>\n\tinet 127.0.0.1"), None);
        assert_eq!(parse_mac("ether 0a:11"), None);
    }
}
