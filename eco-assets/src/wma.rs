//! Sound from the packets of a music file. The client leaves this to Windows (`0x9d6f80`), this one to `oxideav-wma`.

use crate::asf::Asf;
use crate::wav::Pcm;
use oxideav_core::{CodecId, CodecParameters, Error, Frame, Packet, TimeBase};

/// WMA 2. The 14 files with WMA Pro, all for maps, need another decoder.
const WMA2: u16 = 0x161;
/// Frames that the decoder gives before the music starts.
const EARLY: usize = 4096;

/// Gives the music piece by piece until `give` returns false. None if it cannot be decoded, or not to its end.
pub fn decode(asf: &Asf, mut give: impl FnMut(Pcm) -> bool) -> Option<()> {
    if asf.format_tag != WMA2 || asf.channels == 0 {
        return None;
    }
    let channels = usize::from(asf.channels);
    let mut format = CodecParameters::audio(CodecId::new("wma2"));
    format.sample_rate = Some(asf.sample_rate);
    format.channels = Some(asf.channels);
    format.bit_rate = Some(u64::from(asf.bytes_per_second) * 8);
    format.extradata = asf.extra.clone();
    let mut decoder = oxideav_wma::make_decoder(&format).ok()?;
    let mut early = EARLY * channels;
    let frames = asf.duration.checked_mul(u64::from(asf.sample_rate))? / 1000;
    let mut left = usize::try_from(frames).ok()?.checked_mul(channels)?;
    let packets = asf.packets.iter().map(Some).chain([None]);
    for packet in packets {
        match packet {
            Some(p) => decoder.send_packet(&Packet::new(0, TimeBase::new(1, 1000), p.clone())),
            None => decoder.flush(),
        }
        .ok()?;
        loop {
            let frame = match decoder.receive_frame() {
                Ok(Frame::Audio(frame)) => frame,
                Err(Error::NeedMore | Error::Eof) => break,
                _ => return None,
            };
            let values = frame.data.first()?.chunks_exact(4);
            // Windows gives whole numbers of 16 bits, which end at 1.
            let values =
                values.map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0));
            let all = values.len();
            let samples: Vec<f32> = values.skip(early).take(left).collect();
            early = early.saturating_sub(all);
            left -= samples.len();
            let pcm = Pcm {
                channels,
                rate: asf.sample_rate,
                samples,
            };
            if !pcm.samples.is_empty() && !give(pcm) || left == 0 {
                return Some(());
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asf::parse_asf;

    fn open(name: &str) -> Asf {
        parse_asf(&std::fs::read(format!("../../data/sound/{name}.wma")).unwrap()).unwrap()
    }

    #[test]
    fn login_music_has_its_length() {
        let mut asf = open("bgm_1000");
        // Its first ten seconds; all of it takes long.
        asf.duration = 10_000;
        let (mut frames, mut loudest) = (0, 0f32);
        decode(&asf, |pcm| {
            assert_eq!((pcm.channels, pcm.rate), (2, 44100));
            frames += pcm.samples.len() / 2;
            loudest = pcm.samples.iter().fold(loudest, |m, v| m.max(v.abs()));
            true
        })
        .unwrap();
        assert_eq!(frames, 441_000);
        assert!(loudest > 0.05 && loudest <= 1.0);
        // It can be stopped.
        let mut blocks = 0;
        decode(&asf, |_| {
            blocks += 1;
            false
        });
        assert_eq!(blocks, 1);
    }

    #[test]
    fn broken_music_is_refused() {
        assert!(decode(&open("bgm_1064"), |_| true).is_none());
        let mut asf = open("bgm_1000");
        asf.packets.truncate(3);
        asf.packets[1] = vec![0xA5; 5];
        asf.extra.clear();
        assert!(decode(&asf, |_| true).is_none());
        let mut asf = open("bgm_1000");
        asf.duration = u64::MAX / 10_000;
        assert!(decode(&asf, |_| true).is_none());
    }
}
