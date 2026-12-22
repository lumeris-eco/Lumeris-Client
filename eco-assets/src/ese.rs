//! `map/ese` entries: sky, fog and music of a map (`0x89c400`, `0x971bf0`). Its sounds and weather are not read yet.

use crate::mrb::Name;
use crate::read::{floats, text, u32_at};

#[derive(Default)]
pub struct Environment {
    /// Decides how the camera, the shadows and the background work.
    pub open_sky: bool,
    pub fog: Option<Fog>,
    pub sky: Option<Sky>,
    /// Number of the music.
    pub music: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    pub bgra: [u8; 4],
    pub start: f32,
    pub end: f32,
}

pub struct Sky {
    /// Models: the dome, and three layers of clouds.
    pub models: [Name; 4],
    /// How fast the clouds turn, in degrees per second.
    pub speeds: [f32; 3],
}

pub fn parse_ese(bytes: &[u8]) -> Option<Environment> {
    let first = u32_at(bytes, 0)? == 1;
    let mut environment = Environment::default();
    let mut at = 8;
    for _ in 0..u32_at(bytes, 4)? {
        let kind = u32_at(bytes, at)?;
        let (variant, header) = match first {
            true => (1, 8),
            false => (u32_at(bytes, at + 4)?, 12),
        };
        let size = u32_at(bytes, at + header - 4)? as usize;
        let data = bytes.get(at + header..)?.get(..size)?;
        at += header + size;
        match kind {
            1 => environment.music = u32_at(data, 8).filter(|&n| n > 0),
            2 => {
                let [start, end] = floats(data, 6)?;
                let bgra = u32_at(data, 2)?.to_le_bytes();
                environment.fog = (data[1] != 0).then_some(Fog { bgra, start, end });
            }
            5 => environment.open_sky = data.first()? & 1 != 0,
            6 if variant != 1 && u32_at(data, 0x14c)? & 1 != 0 => {
                let mut models = [0, 0x40, 0x80, 0xc0].map(|at| text(data, at).unwrap_or_default());
                if models[0].is_empty() {
                    models[0] = b"dome_sky00".to_vec();
                }
                let speeds = floats(data, 0x100)?;
                environment.sky = Some(Sky { models, speeds });
            }
            _ => {}
        }
    }
    Some(environment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn a_field_and_a_town() {
        let mut archive = open("map/ese");
        let bytes = archive.read("10015000.ese").unwrap().unwrap();
        let field = parse_ese(&bytes).unwrap();
        assert!(!field.open_sky && field.fog.is_none() && field.sky.is_none());
        assert_eq!(field.music, Some(1010));
        let bytes = archive.read("10023000.ese").unwrap().unwrap();
        let town = parse_ese(&bytes).unwrap();
        assert!(town.open_sky && town.fog.is_none());
        assert_eq!(town.music, Some(1080));
        let sky = town.sky.unwrap();
        assert_eq!(sky.models[0], b"dome_sky08");
        assert_eq!(sky.speeds, [0.1, 0.3, 0.5]);
        for n in 0..bytes.len() {
            assert!(parse_ese(&bytes[..n]).is_none());
        }
    }
}
