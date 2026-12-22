//! `.SPR` entries of `effect/effect`: the pictures of a sprite, one after the other (`0x9b8180`, `0x9b85b0`).

use crate::read::{u16_at, u32_at};
use crate::tex::{Texture, expand};

pub struct Sprite {
    /// How it goes over what is there: 1 adds light, 2 is colour minus picture, 3 is coloured, 0 keeps its own colours.
    pub blend: u8,
    /// Each with its length in frames.
    pub pictures: Vec<(u32, Texture)>,
}

pub fn parse_sprite(bytes: &[u8]) -> Option<Sprite> {
    let count = u16_at(bytes, 2)?;
    let mut pictures = Vec::new();
    let (mut first, mut whole) = (0, 0);
    for i in 0..usize::from(count) {
        let r = 4 + i * 0x1C;
        let format = u16_at(bytes, r + 4)?;
        let (width, height) = (u16_at(bytes, r + 16)?, u16_at(bytes, r + 18)?);
        let texel = match format {
            1 | 2 => 2,
            3 => 4,
            _ => return None,
        };
        let size = usize::from(width) * usize::from(height) * texel;
        whole += size;
        // Every picture has pixels of its own, and a graphics card takes no larger ones.
        if width.max(height) > 8192 || whole > bytes.len() {
            return None;
        }
        let pixels = bytes.get(u32_at(bytes, r + 24)? as usize..)?.get(..size)?;
        let bgra = match format {
            3 => pixels.to_vec(),
            _ => {
                let pairs = pixels.chunks_exact(2);
                let colors = pairs.map(|p| expand(format - 1, u16::from_le_bytes([p[0], p[1]])));
                colors.flatten().collect()
            }
        };
        if size == 0 {
            return None;
        }
        first = if i == 0 { format } else { first };
        let texture = Texture {
            width: width.into(),
            height: height.into(),
            bgra,
        };
        pictures.push((u16_at(bytes, r + 2)?.into(), texture));
    }
    Some(Sprite {
        blend: match (u16_at(bytes, 0)?, first) {
            (blend @ 0..=3, _) => blend as u8,
            (_, 1) => 1,
            (_, 2 | 3) => 3,
            _ => 0,
        },
        pictures,
    })
}

impl Sprite {
    /// Frames until it starts over.
    pub fn length(&self) -> u32 {
        self.pictures.iter().map(|(length, _)| length).sum()
    }

    /// Which picture is there after so many frames.
    pub fn at(&self, frame: u32) -> usize {
        let Some(mut left) = frame.checked_rem(self.length()) else {
            return 0;
        };
        let after = self.pictures.iter().position(|(length, _)| {
            let here = left < *length;
            left = left.saturating_sub(*length);
            here
        });
        after.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::{names, open};

    #[test]
    fn every_sprite_can_be_read() {
        let mut archive = open("effect/effect");
        let mut blends = [0; 4];
        for name in names("effect/effect") {
            let bytes = archive.read(&name).unwrap().unwrap();
            let sprite = parse_sprite(&bytes).unwrap();
            blends[usize::from(sprite.blend)] += 1;
            let size = |t: &Texture| (t.width, t.height);
            let mut pictures = sprite.pictures.iter().map(|(_, t)| size(t));
            let first = pictures.next().unwrap();
            assert!(pictures.all(|size| size == first));
            assert!(parse_sprite(&bytes[..bytes.len() - 1]).is_none());
        }
        assert_eq!(blends, [385, 493, 4, 29]);
    }

    #[test]
    fn nothing_too_large() {
        let made = |width: u16, count: u16| {
            let mut bytes = [1, count].map(u16::to_le_bytes).concat();
            for _ in 0..count {
                let record = [0, 1, 3, 0, 0, 0, 0, 0, width, 1, 0, 0, 4 + 28 * count, 0];
                bytes.extend(record.map(u16::to_le_bytes).concat());
            }
            bytes.resize(bytes.len() + usize::from(width) * 4, 0);
            parse_sprite(&bytes)
        };
        assert_eq!(made(8192, 1).unwrap().pictures.len(), 1);
        assert!(made(8193, 1).is_none());
        // Many with the same pixels.
        assert!(made(100, 9).is_none());
    }

    #[test]
    fn pictures_follow_each_other() {
        let picture = || Texture {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        let mut sprite = Sprite {
            blend: 0,
            pictures: vec![(2, picture()), (3, picture())],
        };
        assert_eq!([0, 1, 2, 4, 5, 7].map(|n| sprite.at(n)), [0, 0, 1, 1, 0, 1]);
        sprite.pictures.iter_mut().for_each(|p| p.0 = 0);
        assert_eq!(sprite.at(7), 0);
    }
}
