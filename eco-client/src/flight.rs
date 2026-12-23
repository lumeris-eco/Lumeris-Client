//! The film of an airship that takes off or lands.
//!
//! From eco.exe: a frame `0x9208b0`, the way of the eye `0x9205c0` and `0xcdb6c8`.

use crate::effect::{Effects, GENERAL, Start};
use crate::loading::random;
use glam::Vec3;

const SECONDS: f32 = 9.0;
/// How long before its end it gets dark.
pub const DARK: f32 = 1.0;
const LIGHT: f32 = 1.5;
pub const TARGET: Vec3 = Vec3::new(0.0, 140.0, 0.0);
const START: u32 = 9932;
const END: u32 = 9933;

type Way = [[f32; 3]; 4];

const WAYS: [Way; 7] = {
    const LAST: [f32; 3] = [-500.0, -500.0, 10_000.0];
    const FIRST: Way = [
        [3000.0, 1000.0, -5000.0],
        [-1500.0, -300.0, -500.0],
        [4000.0, 2000.0, 5000.0],
        LAST,
    ];
    [
        FIRST,
        [
            [-3000.0, 1000.0, -9000.0],
            [2500.0, -300.0, -500.0],
            [-4000.0, 2000.0, 5000.0],
            LAST,
        ],
        [
            [3000.0, 100.0, -5000.0],
            [-5000.0, 3000.0, 0.0],
            [3000.0, 1500.0, 5000.0],
            LAST,
        ],
        [
            [-3000.0, 100.0, -5000.0],
            [5000.0, 3000.0, 0.0],
            [-3000.0, 1500.0, 5000.0],
            LAST,
        ],
        [
            [500.0, 2000.0, 5000.0],
            [3000.0, -2500.0, -7000.0],
            [-4000.0, 2000.0, -5000.0],
            LAST,
        ],
        [
            [1000.0, 300.0, -10_000.0],
            [1000.0, 300.0, 0.0],
            [1000.0, 300.0, 0.0],
            [1000.0, 300.0, 10_000.0],
        ],
        FIRST,
    ]
};

/// What the screen does.
#[derive(Debug, PartialEq)]
pub enum Turn {
    Light(f32),
    Dark(f32),
}

pub struct Flight {
    way: Way,
    left: f32,
    /// What is left after the left button went down: the way goes on while it gets dark.
    cut: Option<f32>,
    began: bool,
    /// The effect that goes with the eye, and whether that at its end is there.
    effect: Option<u32>,
    ends: bool,
}

impl Flight {
    pub fn new() -> Self {
        Self {
            way: WAYS[random(WAYS.len())],
            left: SECONDS,
            cut: None,
            began: false,
            effect: None,
            ends: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        let t = 1.0 - (self.left / SECONDS).clamp(0.0, 1.0);
        let [a, b, c, d] = self.way.map(Vec3::from);
        let u = 1.0 - t;
        a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t
    }

    /// `skips`: the left button went down. It is over when it gives [`Self::over`].
    pub fn update(&mut self, dt: f32, skips: bool, effects: &mut Effects) -> Option<Turn> {
        if !std::mem::replace(&mut self.began, true) {
            self.effect = Some(effects.start(Start::at(START, self.eye(), GENERAL)));
            return Some(Turn::Light(LIGHT));
        }
        let before = self.left;
        self.left -= dt;
        let dark = match &mut self.cut {
            Some(cut) => {
                *cut -= dt;
                false
            }
            None if skips && self.left > DARK => {
                self.cut = Some(DARK);
                true
            }
            None => before > DARK && self.left <= DARK,
        };
        if self.left <= 7.0
            && !self.ends
            && let Some(start) = self.effect.take()
        {
            effects.stop(start);
        }
        if self.left <= 2.0 && !self.ends {
            self.ends = true;
            self.effect = Some(effects.start(Start::at(END, self.eye(), GENERAL)));
        }
        if let Some((at, _)) = self.effect.and_then(|effect| effects.place(effect)) {
            *at = self.eye();
        }
        dark.then_some(Turn::Dark(DARK))
    }

    pub fn over(&self) -> bool {
        self.cut.unwrap_or(self.left) <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_light_and_dark() {
        let mut effects = Effects::default();
        let mut flight = Flight::new();
        assert_eq!(flight.eye(), Vec3::from(flight.way[0]));
        assert_eq!(
            flight.update(0.1, false, &mut effects),
            Some(Turn::Light(LIGHT))
        );
        assert_eq!(flight.update(7.9, false, &mut effects), None);
        assert_eq!(
            flight.update(0.2, false, &mut effects),
            Some(Turn::Dark(DARK))
        );
        assert!(!flight.over());
        flight.update(1.0, false, &mut effects);
        assert!(flight.over() && flight.eye() == Vec3::from(flight.way[3]));
        let mut skipped = Flight::new();
        skipped.update(0.1, false, &mut effects);
        assert_eq!(
            skipped.update(0.1, true, &mut effects),
            Some(Turn::Dark(DARK))
        );
        // The way goes on where it was.
        assert!(skipped.left > 8.0 && !skipped.over());
        assert_eq!(skipped.update(1.0, true, &mut effects), None);
        assert!(skipped.over());
    }
}
