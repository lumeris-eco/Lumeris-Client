//! Snow, rain, and what else flies about around the player.
//!
//! From eco.exe: chances `0x89af30`, moving `0x89a4d0`, drawing `0x89b3d0`.

use crate::loading::random;
use eco_assets::tex::Texture;
use eco_assets::wcd::Weather;
use eco_render::material::Context;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Vec3};
use std::f32::consts::TAU;

const PLACES: usize = 1024;
/// A burst comes with a frame in the client, however many there are. Deviation: here at most 60 in a second.
const LEAST: f32 = 16.6;

/// What some of the pieces have in common.
struct Group {
    speed: Vec3,
    push: Vec3,
    /// Of a point, or half of the width and the height.
    size: [f32; 2],
    sway: Vec3,
    sway_speed: f32,
    phase: f32,
}

struct Piece {
    group: usize,
    start: Vec3,
    seconds: f32,
    /// Milliseconds.
    life: f32,
}

pub struct Fall {
    drawable: Drawable,
    groups: Vec<Group>,
    pieces: Vec<Piece>,
    timer: f32,
}

/// From `low` on; if `high` is less it still goes up, as the remainder does in C.
fn between(low: f32, high: f32) -> f32 {
    low + random((high - low).abs() as usize) as f32
}

fn vector([low, high]: [[f32; 3]; 2]) -> Vec3 {
    Vec3::from([0, 1, 2].map(|i| between(low[i], high[i])))
}

impl Group {
    fn new(w: &Weather) -> Self {
        let any = || random(100) as f32 - 50.0;
        Self {
            speed: vector(w.speed),
            push: vector(w.push),
            size: match w.quad {
                Some(sides) => sides.map(|[low, high]| between(low, high)),
                None => [between(w.size[0], w.size[1]); 2],
            },
            sway: Vec3::new(any(), 0.0, any()).normalize_or_zero() * between(w.sway[0], w.sway[1]),
            sway_speed: between(w.sway_speed[0], w.sway_speed[1]),
            phase: 0.0,
        }
    }
}

/// How solid a piece is after `part` hundredths of its life.
fn solid(keys: &[(i32, f32)], part: i32) -> f32 {
    let next = keys.iter().position(|&(at, _)| at > part);
    match next.and_then(|i| Some((keys.get(i.checked_sub(1)?)?, keys[i]))) {
        Some((&(from, a), (to, b))) => {
            a + (b - a) * (part as f32 - from as f32) / (to as f32 - from as f32)
        }
        None => 0.0,
    }
}

impl Fall {
    pub fn new(weather: &Weather, picture: &Texture, renderer: &Renderer) -> Self {
        let context = Context::flat(None, true, false);
        Self {
            drawable: renderer.flat(picture, &context, [255; 3], PLACES),
            groups: (0..10).map(|_| Group::new(weather)).collect(),
            pieces: Vec::new(),
            timer: 0.0,
        }
    }

    pub fn drawable(&self) -> &Drawable {
        &self.drawable
    }

    pub fn update(&mut self, dt: f32, w: &Weather, player: Vec3) {
        for group in &mut self.groups {
            group.phase += group.sway_speed * dt;
            if group.phase >= TAU {
                group.phase = 0.0;
            }
        }
        self.pieces.retain_mut(|piece| {
            piece.seconds += dt;
            piece.seconds * 1000.0 <= piece.life
        });
        self.timer += dt * 1000.0;
        if self.timer <= w.interval.max(LEAST) {
            return;
        }
        self.timer = 0.0;
        let free = PLACES - self.pieces.len();
        for _ in 0..free.min(w.burst as usize) {
            let area = w.area.max(0);
            let beside = || (random(area as usize) as i32 - area / 2) as f32;
            let [low, high] = w.height.map(|h| h as f32);
            self.pieces.push(Piece {
                group: random(self.groups.len()),
                start: player + Vec3::new(beside(), between(low, high), beside()),
                seconds: 0.0,
                life: between(w.life[0], w.life[1]),
            });
        }
    }

    /// `height` of the window in pixels.
    pub fn place(
        &mut self,
        w: &Weather,
        view: Mat4,
        ahead: Vec3,
        height: f32,
        renderer: &Renderer,
    ) {
        let right = Vec3::Y.cross(ahead).normalize_or(Vec3::X);
        let up = match w.quad {
            Some(_) => Vec3::Y,
            None => ahead.cross(right),
        };
        // How many pixels something of size 1 has at depth 1.
        let lens = view.row(1).truncate().length() * height / 2.0;
        let mut copies = Vec::with_capacity(self.pieces.len());
        for piece in &self.pieces {
            let (group, t) = (&self.groups[piece.group], piece.seconds);
            let at =
                piece.start + group.speed * t + group.push * t * t + group.sway * group.phase.sin();
            let depth = (view * at.extend(1.0)).w;
            if depth <= 0.0 {
                continue;
            }
            let [wide, tall] = match w.quad {
                Some(_) => group.size.map(|half| half * 2.0),
                None => group.size.map(|size| {
                    let pixels = height * size / (10.0 * depth.sqrt());
                    pixels.clamp(1.0, 32.0) * depth / lens
                }),
            };
            let part = (t * 1000.0 / piece.life * 100.0) as i32;
            let matrix = Mat4::from_cols(
                (right * wide).extend(0.0),
                (up * tall).extend(0.0),
                right.cross(up).extend(0.0),
                at.extend(1.0),
            );
            copies.push((matrix, solid(&w.keys, part)));
        }
        renderer.set_flat(&mut self.drawable, &copies);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chances_go_up() {
        for _ in 0..200 {
            assert!((-1700.0..=-1401.0).contains(&between(-1700.0, -2000.0)));
            assert!((4.0..8.0).contains(&between(4.0, 8.0)));
        }
        assert_eq!(between(3.0, 3.0), 3.0);
        let keys = [(0, 0.0), (10, 1.0), (100, 0.5)];
        assert_eq!(
            [0, 5, 10, 100].map(|p| solid(&keys, p)),
            [0.0, 0.5, 1.0, 0.0]
        );
        assert_eq!(solid(&[], 3), 0.0);
    }
}
