//! Minimal live key-exchange probe against a real ECO server.
//!
//! Usage: cargo run --example probe -- [host:port]
//! Default: 127.0.0.1:12000.
//!
//! Flow (confirmed from capture + RE):
//!   C->S KEYEX_START (8 B)  ->  S->C hello 529 B = KeyExchangeMsg
//!   C->S ClientKeyEx (u32 BE 256 + R1 hex)
//!   then encrypted frames [u32 BE ct_len][u32 BE pt_len][AES-128-ECB ct]
//!   holding packets [u16 BE len][u16 BE opcode][body].

#![allow(clippy::disallowed_types)] // the one place in this crate that opens a socket

use eco_protocol::DecodeError;
use eco_protocol::aes;
use eco_protocol::frame::{EncryptedFrame, PacketStream};
use eco_protocol::keyex::{self, ClientKeyEx, KEYEX_START, KeyExchangeMsg};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<String>()
}

fn main() {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:12000".into());
    println!("connecting to {addr}");
    let mut s = TcpStream::connect(&addr).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");

    // 1. keyex start
    s.write_all(&KEYEX_START).expect("send KEYEX_START");

    // 2. server hello (529 B)
    let mut hello = vec![0u8; 529];
    s.read_exact(&mut hello).expect("read hello");
    let msg = KeyExchangeMsg::parse(&hello).expect("parse hello");
    println!(
        "hello: typ={} str1={:?} |A|={} |B|={}",
        msg.typ,
        msg.field1,
        msg.field2.len(),
        msg.field3.len()
    );
    println!("A[:32]={}", &msg.field2[..32.min(msg.field2.len())]);
    println!("B[:32]={}", &msg.field3[..32.min(msg.field3.len())]);

    // 3. derive session key with our own random exponent
    //    (about 1 in 256 gives an R1 shorter than the 256 digits Lumeris reads: draw again)
    let (r1, key) = (0..16)
        .map(|_| {
            let e = keyex::random_exponent();
            keyex::derive_session_key(&msg.field1, &msg.field2, &msg.field3, &e)
                .expect("usable modulus")
        })
        .find(|(r1, _)| r1.len() == 256)
        .expect("256-digit public key");
    println!("R1[:32]={}... len={}", &r1[..32], r1.len());
    println!(
        "key={}",
        key.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );

    // 4. send R1
    let ck = ClientKeyEx { hex: r1 };
    s.write_all(&ck.encode()).expect("send ClientKeyEx");

    // 5. first packet: SendVersion (opcode 0x0001, 2 unknown bytes, 6 version bytes),
    //    the 12-byte frame seen in the capture. The version bytes here are zeros.
    let aes = aes::Aes::new(&key);
    let first =
        EncryptedFrame::encrypt_packet(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0], &aes).expect("packet fits");
    s.write_all(&first).expect("send first frame");

    // 6. read + decrypt frames. Print raw bytes too, so a non-frame reply is
    //    still visible.
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let mut frames = 0;
    let mut stream = PacketStream::default();
    let mut reads = 0;
    loop {
        reads += 1;
        if reads > 4 {
            break; // don't spin forever on a silent server
        }
        match s.read(&mut tmp) {
            Ok(0) => {
                println!("server closed connection");
                break;
            }
            Ok(n) => {
                println!("recv {} raw bytes: {}", n, hex_of(&tmp[..n.min(64)]));
                buf.extend_from_slice(&tmp[..n]);
                let mut off = 0;
                while off < buf.len() {
                    match EncryptedFrame::parse(&buf[off..]) {
                        Ok((f, used)) => {
                            let pt = f.decrypt(&aes);
                            println!(
                                "frame#{} pt_len={} hex={}",
                                frames,
                                f.pt_len,
                                pt.iter().map(|b| format!("{b:02x}")).collect::<String>()
                            );
                            stream.push(&pt);
                            while let Some(p) = stream.next_packet() {
                                println!("        packet {}", hex_of(&p));
                            }
                            frames += 1;
                            off += used;
                        }
                        Err(DecodeError::Short) => break,
                        Err(err) => {
                            eprintln!("frame parse error: {err:?} (raw so far: {})", hex_of(&buf));
                            return;
                        }
                    }
                }
                buf.drain(..off);
            }
            Err(err) => {
                eprintln!("read error after {reads} read(s): {err}");
                break;
            }
        }
    }
    println!("done, {frames} frames decrypted");
}
