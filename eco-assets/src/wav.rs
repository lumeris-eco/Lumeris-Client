//! Sound effects (`data/sound/*.wav`), as the client's reader `0x9e5b60` and `0x9e59e0` takes them: plain PCM only.

/// Decoded sound: whole frames of `channels` samples from -1 to 1.
pub struct Pcm {
    pub channels: usize,
    pub rate: u32,
    pub samples: Vec<f32>,
}

/// None if this is not PCM with 8 or 16 bits. A last frame that is not complete is left out.
pub fn parse_wav(bytes: &[u8]) -> Option<Pcm> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let word = |b: &[u8], at: usize| Some(u16::from_le_bytes(*b.get(at..)?.first_chunk()?));
    let long = |b: &[u8], at: usize| Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?));
    let (mut at, mut format) = (12, None);
    loop {
        let size = long(bytes, at + 4)? as usize;
        let body = &bytes[at + 8..];
        let body = &body[..size.min(body.len())];
        match &bytes[at..at + 4] {
            b"fmt " => {
                format = Some((
                    word(body, 0)?,
                    word(body, 2)?,
                    long(body, 4)?,
                    word(body, 14)?,
                ));
            }
            b"data" => {
                let (tag, channels, rate, bits) = format?;
                if tag != 1 || channels == 0 || rate == 0 {
                    return None;
                }
                let mut samples: Vec<f32> = match bits {
                    8 => body
                        .iter()
                        .map(|&b| (f32::from(b) - 128.0) / 128.0)
                        .collect(),
                    16 => body
                        .chunks_exact(2)
                        .map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0)
                        .collect(),
                    _ => return None,
                };
                let channels = usize::from(channels);
                samples.truncate(samples.len() / channels * channels);
                return Some(Pcm {
                    channels,
                    rate,
                    samples,
                });
            }
            _ => {}
        }
        at = at.checked_add(8 + size.next_multiple_of(2))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_sound() {
        let bytes = std::fs::read("../../data/sound/se_2010.wav").unwrap();
        let s = parse_wav(&bytes).unwrap();
        assert_eq!((s.channels, s.rate, s.samples.len()), (2, 22050, 4639 * 2));
        assert!(s.samples.iter().any(|v| v.abs() > 0.05));
        for n in 0..60 {
            parse_wav(&bytes[..n]);
        }
    }

    #[test]
    fn every_sound_effect_opens() {
        let mut count = 0;
        for file in std::fs::read_dir("../../data/sound").unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|e| e == "wav") {
                let s = parse_wav(&std::fs::read(&path).unwrap());
                let s = s.unwrap_or_else(|| panic!("{path:?}"));
                assert!(!s.samples.is_empty() && s.channels <= 2, "{path:?}");
                count += 1;
            }
        }
        assert_eq!(count, 889);
    }
}
