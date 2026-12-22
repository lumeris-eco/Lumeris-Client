//! Everything after the key exchange: encrypted frames, and the packets inside them.

use crate::{DecodeError, aes};

/// Zero-pad plaintext to the padded length used on the wire:
/// `floor(len/16)*16 + 16`. Capture-confirmed: pt 4/8/12 → 16, 21/24 → 32,
/// 66 → 80, 91 → 96.
pub fn pad_zero(pt: &[u8]) -> Vec<u8> {
    let mut v = pt.to_vec();
    v.resize(v.len() / 16 * 16 + 16, 0);
    v
}

/// Longest ciphertext the client accepts in one frame (`FUN_00408d6d`).
pub const MAX_FRAME_CT: usize = 0x1FF8;

/// Most plaintext bytes the client puts in one frame (`FUN_00409d57`).
pub const MAX_FRAME_PT: usize = 0x1FE8;

/// Encrypted message record (live capture, reinterpretation confirmed
/// 2026-12-22): `u32 BE ct_len + u32 BE pt_len + ciphertext`. The earlier
/// "TLV type" reading (0x10/0x20/0x50/0x60) was really ct_len 16/32/80/96 —
/// every observed (ct_len, pt_len) pair fits the zero-padding rule exactly.
/// Cipher: AES-128 ECB (session key = first 16 bytes of the modexp result,
/// `FUN_0041798b` + `FUN_00403a34` + `FUN_0040a240`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedFrame {
    pub pt_len: u32,
    pub ct: Vec<u8>,
}

impl EncryptedFrame {
    /// Encrypt + frame: `[u32 BE ct_len][u32 BE pt_len][zero-padded ECB ct]`.
    pub fn encrypt(pt: &[u8], aes: &aes::Aes) -> Vec<u8> {
        let padded = pad_zero(pt);
        let mut ct = Vec::with_capacity(padded.len());
        for chunk in padded.chunks(16) {
            ct.extend_from_slice(&aes.encrypt_block(chunk.try_into().unwrap()));
        }
        let mut out = Vec::with_capacity(8 + ct.len());
        out.extend_from_slice(&(ct.len() as u32).to_be_bytes());
        out.extend_from_slice(&(pt.len() as u32).to_be_bytes());
        out.extend_from_slice(&ct);
        out
    }

    /// Frames for one packet (opcode + body): adds the u16 BE length and splits like the client's
    /// encoder (`FUN_00409d57`), which puts at most `MAX_FRAME_PT` bytes in a frame.
    pub fn encrypt_packet(packet: &[u8], aes: &aes::Aes) -> Result<Vec<u8>, DecodeError> {
        let len = u16::try_from(packet.len()).map_err(|_| DecodeError::BadContentLen)?;
        let stream = [&len.to_be_bytes()[..], packet].concat();
        Ok(stream
            .chunks(MAX_FRAME_PT)
            .flat_map(|c| Self::encrypt(c, aes))
            .collect())
    }

    /// Parse one frame from a stream buffer; returns bytes consumed.
    pub fn parse(buf: &[u8]) -> Result<(Self, usize), DecodeError> {
        if buf.len() < 8 {
            return Err(DecodeError::Short);
        }
        let ct_len = u32::from_be_bytes(buf[0..4].try_into().unwrap()) as usize;
        let pt_len = u32::from_be_bytes(buf[4..8].try_into().unwrap());
        if ct_len > MAX_FRAME_CT || !ct_len.is_multiple_of(16) || pt_len as usize > ct_len {
            return Err(DecodeError::BadContentLen);
        }
        if buf.len() < 8 + ct_len {
            return Err(DecodeError::Short);
        }
        Ok((
            EncryptedFrame {
                pt_len,
                ct: buf[8..8 + ct_len].to_vec(),
            },
            8 + ct_len,
        ))
    }

    /// Parse a buffer holding consecutive frames (one TCP packet often carries
    /// several records; live capture confirms this framing).
    pub fn parse_all(buf: &[u8]) -> Result<Vec<Self>, DecodeError> {
        let mut out = Vec::new();
        let mut off = 0;
        while off < buf.len() {
            let (f, n) = Self::parse(&buf[off..])?;
            out.push(f);
            off += n;
        }
        Ok(out)
    }

    /// Decrypt back to the declared plaintext length.
    pub fn decrypt(&self, aes: &aes::Aes) -> Vec<u8> {
        let mut pt = Vec::with_capacity(self.ct.len());
        for chunk in self.ct.chunks(16) {
            pt.extend_from_slice(&aes.decrypt_block(chunk.try_into().unwrap()));
        }
        pt.truncate(self.pt_len as usize);
        pt
    }
}

/// Splits the decrypted stream into packets (client parser `0x40917e`): `[u16 BE len][packet]`.
/// A frame may carry several packets, and a packet may span frames.
#[derive(Debug, Default)]
pub struct PacketStream {
    buf: Vec<u8>,
}

impl PacketStream {
    /// Append the plaintext of one frame (`EncryptedFrame::decrypt`).
    pub fn push(&mut self, plaintext: &[u8]) {
        self.buf.extend_from_slice(plaintext);
    }

    /// Next complete packet (opcode + body), None until the rest arrives.
    pub fn next_packet(&mut self) -> Option<Vec<u8>> {
        let len = u16::from_be_bytes(*self.buf.first_chunk()?) as usize;
        let packet = self.buf.get(2..2 + len)?.to_vec();
        self.buf.drain(..2 + len);
        Some(packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_matches_live_capture() {
        // Real packets captured 2026-12-22 (eco.exe via CrossOver -> Lumeris):
        // C->S 24B: ct_len 16, pt_len 12; C->S 88B: ct_len 80 (0x50), pt_len 66 (0x42).
        let p1 = [
            0u8, 0, 0, 0x10, 0, 0, 0, 0x0c, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
        ];
        let (f, n) = EncryptedFrame::parse(&p1).unwrap();
        assert_eq!((f.pt_len, f.ct.len(), n), (12, 16, 24));
        // padding rule: pt 66 -> floor(66/16)*16+16 = 80
        assert_eq!(pad_zero(&[0xA5; 66]).len(), 80);
    }

    #[test]
    fn frame_roundtrip_with_aes() {
        let aes = aes::Aes::new(b"0123456789abcdef");
        for pt_len in [4usize, 8, 12, 21, 24, 66, 91] {
            let pt: Vec<u8> = (0..pt_len).map(|i| (i * 7) as u8).collect();
            let frame = EncryptedFrame::encrypt(&pt, &aes);
            let (f, n) = EncryptedFrame::parse(&frame).unwrap();
            assert_eq!(n, frame.len());
            assert_eq!(f.pt_len as usize, pt_len);
            // padded ct length = floor(len/16)*16 + 16
            assert_eq!(f.ct.len(), pt_len / 16 * 16 + 16);
            assert_eq!(f.decrypt(&aes), pt);
        }
    }

    #[test]
    fn parse_all_handles_multi_frame_packet() {
        // Real S->C packet from login capture (2026-12-22): frames back to back.
        let aes = aes::Aes::new(b"0123456789abcdef");
        let mut buf = Vec::new();
        buf.extend_from_slice(&EncryptedFrame::encrypt(b"hello world!", &aes));
        buf.extend_from_slice(&EncryptedFrame::encrypt(b"abc", &aes));
        let fs = EncryptedFrame::parse_all(&buf).unwrap();
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[0].pt_len, 12);
        assert_eq!(fs[1].pt_len, 3);
        // partial trailing record -> Short (caller keeps remainder)
        let mut partial = buf.clone();
        partial.extend_from_slice(&[0, 0, 0, 0x10, 0]);
        assert_eq!(EncryptedFrame::parse_all(&partial), Err(DecodeError::Short));
    }

    #[test]
    fn packets_survive_splitting_and_joining() {
        let aes = aes::Aes::new(b"0123456789abcdef");
        // SendVersion is 10 bytes, so its frame has pt_len 12: the first client frame in the capture.
        let small = [0u8, 1, 0, 0, 1, 2, 3, 4, 5, 6];
        let big = vec![7u8; 20_000]; // needs three frames
        let mut wire = EncryptedFrame::encrypt_packet(&small, &aes).unwrap();
        assert_eq!(wire[..8], [0, 0, 0, 16, 0, 0, 0, 12]);
        wire.extend(EncryptedFrame::encrypt_packet(&big, &aes).unwrap());
        let frames = EncryptedFrame::parse_all(&wire).unwrap();
        assert_eq!(frames.len(), 4);

        let mut stream = PacketStream::default();
        let mut got = Vec::new();
        for f in &frames {
            stream.push(&f.decrypt(&aes));
            got.extend(std::iter::from_fn(|| stream.next_packet()));
        }
        assert_eq!(got, [small.to_vec(), big]);

        // Longer than the client accepts: an error, not "wait for more".
        let huge = [0xFF, 0xFF, 0xFF, 0xF0, 0, 0, 0, 1];
        assert_eq!(
            EncryptedFrame::parse(&huge),
            Err(DecodeError::BadContentLen)
        );

        // Two packets in one frame.
        stream.push(&[0, 2, 0, 10, 0, 2, 0, 11]);
        assert_eq!(stream.next_packet(), Some(vec![0, 10]));
        assert_eq!(stream.next_packet(), Some(vec![0, 11]));
        assert_eq!(stream.next_packet(), None);
        assert!(EncryptedFrame::encrypt_packet(&[0; 0x1_0000], &aes).is_err());
    }
}
