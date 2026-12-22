//! The places of a map that can be heard.
//!
//! From eco.exe: `0x89cd10`, and where they are `0x89c400`.

use crate::loading::random;
use crate::sound::{Level, Owner, Sound};
use eco_assets::ese::Noise;
use eco_assets::map::Map;
use glam::Vec3;

pub struct Noises(Vec<Place>);

struct Place {
    noise: Noise,
    at: Vec3,
    /// Near enough, since a frame ago or longer.
    near: bool,
    waited: f32,
    wait: f32,
}

fn pause([low, high]: [i32; 2]) -> f32 {
    (low + random(high.saturating_sub(low) as usize) as i32) as f32
}

impl Noises {
    pub fn new(noises: &[Noise], map: &Map) -> Self {
        let place = |noise: &Noise| {
            let (x, y) = noise.cell;
            let (x, z) = map.centre((x.into(), y.into()));
            Place {
                noise: noise.clone(),
                at: Vec3::new(x, 0.0, z),
                near: false,
                waited: 0.0,
                wait: pause([0, noise.wait[1]]),
            }
        };
        Self(noises.iter().map(place).collect())
    }

    pub fn update(&mut self, dt: f32, ears: Vec3, right: Vec3, sound: &mut Sound, on: bool) {
        for (i, place) in self.0.iter_mut().enumerate() {
            let Place { noise, at, .. } = place;
            let (off, near, far) = (*at - ears, noise.near, noise.far);
            let was = place.near;
            place.near = on && off.length() < noise.range;
            if !place.near {
                if was {
                    sound.stop_place(i);
                }
                continue;
            }
            let mut level = Level::away(off, right, near, far);
            level.own *= noise.volume;
            if noise.flat {
                level.sides = [1.0; 2];
            }
            let plays = sound.set_place(i, level);
            // The client counts 30 for each frame, however many there are; here as if there were 60 in a second.
            place.waited += if was { dt * 1800.0 } else { 0.0 };
            if was && place.waited > place.wait {
                (place.waited, place.wait) = (0.0, 0.0);
                if !plays {
                    place.wait = pause(noise.wait);
                    let repeat = noise.flat && noise.wait == [0; 2];
                    sound.voice(noise.id, Owner::Place(i), level, repeat);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn a_mill_is_heard_nearby() {
        let data = Path::new("../../data");
        let land = Land::load(data, 20_211_000).unwrap();
        let mut noises = Noises::new(&land.environment.noises, &land.map);
        let mut sound = Sound::load(data, false);
        let there = noises.0[0].at;
        let mut go = |to: Vec3, sound: &mut Sound| {
            sound.played.clear();
            noises.update(0.1, to, Vec3::X, sound, true);
            assert!(sound.played.is_empty(), "first it only gets ready");
            noises.update(0.1, to, Vec3::X, sound, true);
            std::mem::take(&mut sound.played)
        };
        assert_eq!(go(there, &mut sound), [3055]);
        assert_eq!(go(there + Vec3::X * 3001.0, &mut sound), [0; 0]);
        assert_eq!(go(there - Vec3::Z * 2999.0, &mut sound), [3055]);
    }
}
