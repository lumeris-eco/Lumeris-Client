//! `map/ese` entries: sky, fog, music, sounds, weather, sun and machines of a map (`0x89c400`, `0x971bf0`).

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
    pub noises: Vec<Noise>,
    /// Files in `map/wcd`.
    pub weather: Vec<Name>,
    /// The table of the sun or the moon.
    pub flare: Option<Name>,
    /// Files in `map/hsc`.
    pub machines: Vec<Name>,
}

/// A place that can be heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Noise {
    pub id: u32,
    pub volume: f32,
    /// As loud as that up to `near`, softer up to `far`, and nothing from `range` on.
    pub near: f32,
    pub far: f32,
    pub range: f32,
    pub cell: (u8, u8),
    /// From one start to the next, 30 for each frame.
    pub wait: [i32; 2],
    /// The same on the left and on the right.
    pub flat: bool,
}

fn noise(data: &[u8]) -> Option<Noise> {
    let [volume, near, far, range] = floats(data, 20)?;
    let flat = u32_at(data, 46)? & 2 != 0;
    let [near, far] = if flat && near == far {
        [range; 2]
    } else {
        [near, far]
    };
    let [low, high] = [u32_at(data, 38)? as i32, u32_at(data, 42)? as i32];
    Some(Noise {
        id: u32_at(data, 16)?,
        volume,
        near,
        far,
        range,
        cell: (*data.get(36)?, *data.get(37)?),
        wait: if high < low { [0; 2] } else { [low, high] },
        flat,
    })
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
            1 => {
                environment.music = u32_at(data, 8).filter(|&n| n > 0);
                let records = data.get(0x14..).unwrap_or_default().chunks_exact(58);
                let count = u32_at(data, 4)? as usize;
                environment.noises = records.take(count).filter_map(noise).collect();
            }
            2 => {
                let [start, end] = floats(data, 6)?;
                let bgra = u32_at(data, 2)?.to_le_bytes();
                environment.fog = (data[1] != 0).then_some(Fog { bgra, start, end });
            }
            3 => {
                let records = data.get(0x10..).unwrap_or_default().chunks_exact(0x4A);
                let names = records.take(u32_at(data, 4)? as usize);
                environment.machines = names.filter_map(|name| text(name, 0)).collect();
            }
            4 => {
                let records = data.get(0x10..).unwrap_or_default().chunks_exact(0x54);
                let names = records.take(u32_at(data, 4)? as usize);
                environment.weather = names.filter_map(|name| text(name, 0)).collect();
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
        if kind == 6 && variant != 1 && u32_at(data, 0x14c)? & 2 != 0 {
            environment.flare = text(data, 0x10c).filter(|name| !name.is_empty());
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
        assert_eq!(town.flare.unwrap().to_ascii_lowercase(), b"lensflare");
        for n in 0..bytes.len() {
            assert!(parse_ese(&bytes[..n]).is_none());
        }
        let bytes = archive.read("20211000.ese").unwrap().unwrap();
        let noises = parse_ese(&bytes).unwrap().noises;
        assert_eq!(
            (noises.len(), noises[0].id, noises[0].cell),
            (6, 3055, (39, 188))
        );
        assert_eq!((noises[0].near, noises[0].range), (1000.0, 3000.0));
        assert!(noises[0].flat);
        let bytes = archive.read("10001000.ese").unwrap().unwrap();
        assert_eq!(parse_ese(&bytes).unwrap().weather, [b"10001000"]);
        let bytes = archive.read("10063100.ese").unwrap().unwrap();
        assert_eq!(parse_ese(&bytes).unwrap().machines, [b"10063100"]);
    }
}
