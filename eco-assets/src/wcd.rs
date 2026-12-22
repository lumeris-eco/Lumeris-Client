//! `map/wcd` entries: what falls or flies about in the air of a map (`0x89add0`).

use crate::mrb::Name;
use crate::read::{floats, text, u32_at};

#[derive(Debug, Clone)]
pub struct Weather {
    /// Side of the square around the player where it starts, and how high above the feet: from, to.
    pub area: i32,
    pub height: [i32; 2],
    /// Milliseconds.
    pub interval: f32,
    pub burst: u32,
    /// Ends of the ranges that chance picks from. The second may be the smaller one.
    pub speed: [[f32; 3]; 2],
    pub push: [[f32; 3]; 2],
    /// Of a point.
    pub size: [f32; 2],
    pub sway: [f32; 2],
    /// Radians in a second.
    pub sway_speed: [f32; 2],
    /// Milliseconds.
    pub life: [f32; 2],
    /// Half the width and half the height of what stands upright. None for points.
    pub quad: Option<[[f32; 2]; 2]>,
    /// In `other/tex`.
    pub texture: Name,
    /// How solid it is after so many hundredths of its life.
    pub keys: Vec<(i32, f32)>,
}

pub fn parse_wcd(bytes: &[u8]) -> Option<Weather> {
    let int = |at| Some(u32_at(bytes, at)? as i32);
    let second = u32_at(bytes, 0)? == 2;
    let quad = match second && u32_at(bytes, 372)? == 1 {
        true => {
            let [low, high, small, tall] = floats(bytes, 376)?;
            Some([[low, high], [small, tall]])
        }
        false => None,
    };
    let keys = bytes.get(if second { 404 } else { 372 }..)?;
    let count = u32_at(bytes, 32)? as usize;
    let keys = keys.chunks_exact(8).take(count);
    let keys = keys.map(|key| Some((u32_at(key, 0)? as i32, floats::<1>(key, 4)?[0])));
    Some(Weather {
        area: int(8)?,
        height: [int(12)?, int(16)?],
        interval: floats::<1>(bytes, 20)?[0],
        burst: u32_at(bytes, 24)?,
        speed: [floats(bytes, 36)?, floats(bytes, 48)?],
        push: [floats(bytes, 60)?, floats(bytes, 72)?],
        size: floats(bytes, 84)?,
        sway: floats(bytes, 92)?,
        sway_speed: floats(bytes, 100)?,
        life: floats(bytes, 108)?,
        quad,
        texture: text(bytes, 116)?,
        keys: keys.collect::<Option<_>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::{names, open};

    #[test]
    fn snow_and_rain() {
        let mut archive = open("map/wcd");
        let names = names("map/wcd");
        assert_eq!(names.len(), 11);
        for name in names {
            let bytes = archive.read(&name).unwrap().unwrap();
            let weather = parse_wcd(&bytes).unwrap();
            assert!(!weather.keys.is_empty() && !weather.texture.is_empty());
            (0..bytes.len()).for_each(|n| drop(parse_wcd(&bytes[..n])));
        }
        let mut read = |name: &str| parse_wcd(&archive.read(name).unwrap().unwrap()).unwrap();
        let snow = read("10001000.wcd");
        assert_eq!((snow.area, snow.height, snow.burst), (4000, [600, 800], 1));
        assert_eq!((snow.interval, snow.size), (3.0, [4.0, 8.0]));
        assert_eq!(snow.speed, [[0.0, -100.0, 0.0], [0.0, -50.0, 0.0]]);
        assert!(snow.quad.is_none());
        let rain = read("furniture_rain.wcd");
        assert_eq!(rain.quad, Some([[3.0, 5.0], [150.0, 200.0]]));
        assert_eq!((rain.burst, rain.life), (2000, [1000.0, 2000.0]));
    }
}
