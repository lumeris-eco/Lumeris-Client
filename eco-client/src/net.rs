//! One encrypted connection to an ECO server (blocking).

use eco_protocol::DecodeError;
use eco_protocol::aes::Aes;
use eco_protocol::frame::{EncryptedFrame, PacketStream};
use eco_protocol::keyex::{self, ClientKeyEx, KEYEX_START, KeyExchangeMsg};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::TcpStream;
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_secs(20);

pub struct Connection {
    sock: TcpStream,
    aes: Aes,
    /// Received bytes that do not make up a whole frame yet.
    buf: Vec<u8>,
    packets: PacketStream,
}

pub fn invalid(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::new(ErrorKind::InvalidData, e)
}

/// Reads until `parse` has a whole message at the start of `buf`.
fn read_message<T>(
    sock: &mut TcpStream,
    buf: &mut Vec<u8>,
    parse: impl Fn(&[u8]) -> std::result::Result<T, DecodeError>,
) -> Result<T> {
    loop {
        match parse(buf) {
            Ok(message) => return Ok(message),
            Err(DecodeError::Short) => {}
            Err(e) => return Err(invalid(e)),
        }
        let mut chunk = [0; 8192];
        match sock.read(&mut chunk)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

impl Connection {
    /// Connects and does the key exchange.
    pub fn open(addr: &str) -> Result<Self> {
        let mut sock = TcpStream::connect(addr)?;
        sock.set_read_timeout(Some(READ_TIMEOUT))?;
        sock.set_nodelay(true)?;
        sock.write_all(&KEYEX_START)?;
        let mut buf = Vec::new();
        let hello = read_message(&mut sock, &mut buf, KeyExchangeMsg::parse)?;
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
        })
    }

    /// Sends one packet (opcode + body).
    pub fn send(&mut self, packet: &[u8]) -> Result<()> {
        let bytes = EncryptedFrame::encrypt_packet(packet, &self.aes).map_err(invalid)?;
        self.sock.write_all(&bytes)
    }

    /// Next packet with its opcode; the packet still starts with the opcode.
    pub fn recv(&mut self) -> Result<(u16, Vec<u8>)> {
        loop {
            if let Some(packet) = self.packets.next_packet() {
                let opcode = packet
                    .first_chunk()
                    .ok_or_else(|| invalid("packet without an opcode"))?;
                return Ok((u16::from_be_bytes(*opcode), packet));
            }
            let (frame, used) = read_message(&mut self.sock, &mut self.buf, EncryptedFrame::parse)?;
            self.buf.drain(..used);
            self.packets.push(&frame.decrypt(&self.aes));
        }
    }
}
