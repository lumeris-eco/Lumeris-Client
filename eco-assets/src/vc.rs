//! Voices: `data/sound/{event,short,long}`, Ogg Vorbis with every bit inverted (`0x630d00`).

use crate::archive::Archive;
use crate::wav::Pcm;
use std::io::Result;
use std::path::Path;

/// What is said, and by that its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// `0x62f360`
    Event(u32),
    /// Of the talk window of Another chronicles, with its line counted from 1 (`0x5773d0`).
    Line { talk: u32, line: u32, long: bool },
}

impl Voice {
    /// `data` is the folder of the client. None if there is no such voice, or it is broken.
    pub fn read(self, data: &Path) -> Result<Option<Pcm>> {
        let (archive, name) = match self {
            Self::Event(id) => ("event", format!("{id}.VC")),
            Self::Line { talk, line, long } => (
                if long { "long" } else { "short" },
                format!("{talk}_{line:04}.VC"),
            ),
        };
        let bytes = Archive::open(&data.join("sound").join(archive))?.read(name)?;
        Ok(bytes.and_then(parse_vc))
    }
}

pub fn parse_vc(mut bytes: Vec<u8>) -> Option<Pcm> {
    bytes.iter_mut().for_each(|b| *b = !*b);
    // A broken number of channels, up to 255, would take gigabytes. The first packet is alone in its page.
    if !matches!(bytes.get(39), Some(1 | 2)) {
        return None;
    }
    let sound = oxideav_vorbis::decode_ogg_to_pcm(&bytes).ok()?;
    let frames = sound.pcm.first()?.len();
    // The client gets whole numbers of 16 bits, which end at 1.
    let frame = |i: usize| sound.pcm.iter().map(move |side| side[i].clamp(-1.0, 1.0));
    let samples: Vec<f32> = (0..frames).flat_map(frame).collect();
    // Broken numbers in the headers can give NaN, which would spoil everything that is heard with it.
    let whole = !samples.is_empty() && !samples.iter().any(|v| v.is_nan());
    (sound.sample_rate > 0 && whole).then_some(Pcm {
        channels: sound.pcm.len(),
        rate: sound.sample_rate,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::{names, open};

    #[test]
    fn each_kind_can_be_heard() {
        let data = Path::new("../../data");
        let line = |long| Voice::Line {
            talk: 10003,
            line: if long { 1 } else { 2 },
            long,
        };
        for voice in [Voice::Event(100), line(false), line(true)] {
            let pcm = voice.read(data).unwrap().unwrap();
            assert_eq!((pcm.channels, pcm.rate), (1, 48000));
            assert!(pcm.samples.iter().any(|v| v.abs() > 0.05), "{voice:?}");
        }
        assert!(Voice::Event(u32::MAX).read(data).unwrap().is_none());
    }

    /// Puts the right checksum on every page, or the damage would not get past it.
    fn sign(mut bytes: Vec<u8>) -> Vec<u8> {
        bytes.iter_mut().for_each(|b| *b = !*b);
        let mut rest = &mut bytes[..];
        while rest.starts_with(b"OggS") && rest.len() > 26 {
            let body = 27 + usize::from(rest[26]);
            let sizes = rest.get(27..body).unwrap_or_default();
            let end = body + sizes.iter().map(|&n| usize::from(n)).sum::<usize>();
            let Some((page, next)) = rest.split_at_mut_checked(end) else {
                break;
            };
            page[22..26].fill(0);
            let sum = page.iter().fold(0u32, |sum, &b| {
                (0..8).fold(sum ^ u32::from(b) << 24, |s, _| {
                    (s << 1) ^ ((s >> 31) * 0x04C1_1DB7)
                })
            });
            page[22..26].copy_from_slice(&sum.to_le_bytes());
            rest = next;
        }
        bytes.iter_mut().for_each(|b| *b = !*b);
        bytes
    }

    #[test]
    fn many_voices_decode_and_broken_ones_are_harmless() {
        let (mut count, mut stereo) = (0, 0);
        for archive in ["sound/event", "sound/short", "sound/long"] {
            let mut names = names(archive);
            names.sort();
            let mut archive = open(archive);
            for name in names.iter().step_by(24) {
                let bytes = archive.read(name).unwrap().unwrap();
                let pcm = parse_vc(bytes.clone()).unwrap();
                match (pcm.channels, pcm.rate) {
                    (1, 48000) => {}
                    (2, 44100) => stereo += 1,
                    other => panic!("{other:?}"),
                }
                let seconds = pcm.samples.len() / pcm.channels / pcm.rate as usize;
                assert!(seconds < 30, "{seconds}");
                if count % 8 == 0 {
                    let _ = parse_vc(bytes[..bytes.len() / 2].to_vec());
                    // From the headers into the sound.
                    for at in (0..bytes.len()).step_by(bytes.len() / 9 + 1) {
                        let mut broken = bytes.clone();
                        broken[at] ^= 0x5A;
                        let pcm = parse_vc(sign(broken));
                        assert!(pcm.is_none_or(|p| p.samples.iter().all(|v| v.is_finite())));
                    }
                    assert!(parse_vc(sign(bytes.clone())).is_some());
                    let mut crowd = bytes.clone();
                    crowd[39] = !255;
                    assert!(parse_vc(sign(crowd)).is_none());
                }
                count += 1;
            }
        }
        assert!(count >= 200 && stereo > 0, "{count} {stereo}");
        assert!(parse_vc(Vec::new()).is_none());
    }
}
