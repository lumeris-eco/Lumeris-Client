//! ASF, the container of the music files (`data/sound/bgm_*.wma`): the audio format and the packets of its stream.
//!
//! The original leaves this to Windows, so there is no function to port. The layout is Microsoft's "Advanced Systems
//! Format (ASF) Specification", checked here against every music file of the client.

/// The audio stream of an ASF file: the fields of `WAVEFORMATEX`, and its packets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asf {
    /// 0x161 is WMA 2, 0x162 is WMA Pro.
    pub format_tag: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub bytes_per_second: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    /// The codec's own bytes after the format.
    pub extra: Vec<u8>,
    /// Milliseconds.
    pub duration: u64,
    /// The compressed blocks, `block_align` bytes each.
    pub packets: Vec<Vec<u8>>,
}

const HEADER: &[u8] = b"\x30\x26\xB2\x75\x8E\x66\xCF\x11\xA6\xD9\x00\xAA\x00\x62\xCE\x6C";
const DATA: &[u8] = b"\x36\x26\xB2\x75\x8E\x66\xCF\x11\xA6\xD9\x00\xAA\x00\x62\xCE\x6C";
const FILE: &[u8] = b"\xA1\xDC\xAB\x8C\x47\xA9\xCF\x11\x8E\xE4\x00\xC0\x0C\x20\x53\x65";
const STREAM: &[u8] = b"\x91\x07\xDC\xB7\xB7\xA9\xCF\x11\x8E\xE6\x00\xC0\x0C\x20\x53\x65";
const AUDIO: &[u8] = b"\x40\x9E\x69\xF8\x4D\x5B\xCF\x11\xA8\xFD\x00\x80\x5F\x5C\x44\x2B";

/// Little-endian reader that never runs past its end.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }

    fn uint(&mut self, n: usize) -> Option<u64> {
        let bytes = self.take(n)?;
        Some(bytes.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b)))
    }

    fn u16(&mut self) -> Option<u16> {
        Some(self.uint(2)? as u16)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(self.uint(4)? as u32)
    }

    /// A field whose width is two bits of a flag byte: 0, 1, 2 or 4 bytes.
    fn field(&mut self, flags: u8, shift: u8) -> Option<usize> {
        let width = [0, 1, 2, 4][usize::from(flags >> shift & 3)];
        Some(self.uint(width)? as usize)
    }

    /// An object: its id and its contents.
    fn object(&mut self) -> Option<(&'a [u8], Bytes<'a>)> {
        let id = self.take(16)?;
        let size = usize::try_from(self.uint(8)?).ok()?.checked_sub(24)?;
        Some((id, Bytes(self.take(size)?)))
    }
}

/// Reads the file. `None` when it is not ASF, has no audio, or ends inside the header.
pub fn parse_asf(data: &[u8]) -> Option<Asf> {
    let mut file = Bytes(data);
    let (id, mut header) = file.object()?;
    if id != HEADER {
        return None;
    }
    header.take(6)?;
    let (mut found, mut packet_size, mut duration) = (None, 0, 0);
    while !header.0.is_empty() {
        let (id, mut object) = header.object()?;
        if id == FILE {
            object.take(40)?;
            // Play time in 100 ns; it includes the preroll, in ms.
            let play = object.uint(8)? / 10_000;
            object.take(8)?;
            duration = play.saturating_sub(object.uint(8)?);
            object.take(4)?;
            packet_size = object.u32()? as usize;
        } else if id == STREAM && object.take(16)? == AUDIO {
            object.take(38)?;
            let mut asf = Asf {
                format_tag: object.u16()?,
                channels: object.u16()?,
                sample_rate: object.u32()?,
                bytes_per_second: object.u32()?,
                block_align: object.u16()?,
                bits_per_sample: object.u16()?,
                extra: Vec::new(),
                duration: 0,
                packets: Vec::new(),
            };
            let size = object.u16()?;
            asf.extra = object.take(usize::from(size))?.to_vec();
            found = Some(asf);
        }
    }
    let mut asf = found?;
    asf.duration = duration;
    let block = usize::from(asf.block_align);
    if packet_size == 0 || block == 0 || file.take(16)? != DATA {
        return None;
    }
    // Size of the object, file id, number of packets, reserved.
    file.take(34)?;
    let mut object = Vec::new();
    while let Some(packet) = file.take(packet_size) {
        // A damaged packet is dropped, and the music goes on with the next.
        let _ = payloads(Bytes(packet), &mut |size, offset, piece| {
            if offset == 0 {
                object.clear();
            }
            if offset != object.len() {
                return;
            }
            object.extend_from_slice(piece);
            if object.len() == size {
                let blocks = object.chunks_exact(block);
                asf.packets.extend(blocks.map(<[u8]>::to_vec));
                object.clear();
            }
        });
    }
    Some(asf)
}

/// Gives, for each payload of a data packet, the size of its media object, the offset in it, and the bytes.
fn payloads(mut packet: Bytes, give: &mut dyn FnMut(usize, usize, &[u8])) -> Option<()> {
    let mut flags = packet.uint(1)? as u8;
    if flags & 0x80 != 0 {
        packet.take(usize::from(flags & 15))?;
        flags = packet.uint(1)? as u8;
    }
    let widths = packet.uint(1)? as u8;
    packet.field(flags, 5)?;
    packet.field(flags, 1)?;
    let padding = packet.field(flags, 3)?;
    packet.take(6)?;
    let many = flags & 1 != 0;
    let count = if many { packet.uint(1)? as u8 } else { 1 };
    let end = packet.0.len().checked_sub(padding)?;
    packet.0 = &packet.0[..end];
    for _ in 0..count & 63 {
        packet.take(1)?;
        packet.field(widths, 4)?;
        let offset = packet.field(widths, 2)?;
        let replicated = packet.field(widths, 0)?;
        let mut replicated = Bytes(packet.take(replicated)?);
        let size = if many {
            packet.field(count, 6)?
        } else {
            packet.0.len()
        };
        let piece = packet.take(size)?;
        // TODO: "compressed" payloads (1 replicated byte) are dropped, add them if a file ever has one.
        give(replicated.u32()? as usize, offset, piece);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOUND: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/sound");

    /// Every music file: the packets are all of the file but its padding (at most 13%), and last as long as it says.
    #[test]
    fn every_music_file_is_whole() {
        let mut tags = [0, 0];
        for entry in std::fs::read_dir(SOUND).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "wma") {
                continue;
            }
            let file = std::fs::read(&path).unwrap();
            let asf = parse_asf(&file).unwrap();
            tags[usize::from(asf.format_tag - 0x161)] += 1;
            let block = usize::from(asf.block_align);
            assert!(asf.packets.iter().all(|p| p.len() == block), "{path:?}");
            let held = asf.packets.len() * block;
            assert!(
                held <= file.len() && held * 100 > file.len() * 86,
                "{path:?}"
            );
            // The files with six channels have a variable rate, and give its peak.
            let seconds = held as f64 / f64::from(asf.bytes_per_second);
            let asked = asf.duration as f64 / 1000.0;
            let fixed = asf.channels == 2;
            assert!(!fixed || (seconds - asked).abs() < 2.0, "{path:?}");
        }
        assert_eq!(tags, [99, 14]);
    }

    #[test]
    fn damaged_files_do_not_panic() {
        let whole = std::fs::read(format!("{SOUND}/bgm_1000.wma")).unwrap();
        let whole = &whole[..20_000];
        for end in (0..6000).chain([19_999]) {
            let _ = parse_asf(&whole[..end]);
        }
        for at in 0..6000 {
            let mut bad = whole.to_vec();
            bad[at] ^= 0xFF;
            let _ = parse_asf(&bad);
        }
    }
}
