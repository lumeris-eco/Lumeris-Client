//! Trains, turntables and other machines that move by themselves, by the clock of the server.
//!
//! From eco.exe: lists of keys `0x929330`, `0x9294f0` and `0x9290a0`, clock `0x92bba0`, one frame `0x92a8a0`, what happens
//! at a moment `0x929d30`, effects `0x9299b0`, drawing `0x924230`.

use crate::character::wrap;
use crate::effect::{Effects, Start};
use crate::scenery::Model;
use eco_assets::hsc::{Line, Machine, What};
use eco_assets::mrb::Name;
use eco_render::pose::Pose;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::ops::{Add, Mul, Sub};

/// Numbers for effects, which no actor has.
const FIRST: u32 = 0xFFFF_0000;

/// Values at moments, with even steps in between.
struct Track<T>(Vec<(f32, T)>);

impl<T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>> Track<T> {
    fn at(&self, time: f32, usual: T) -> T {
        let next = self.0.partition_point(|(t, _)| *t <= time);
        match (next.checked_sub(1).map(|i| self.0[i]), self.0.get(next)) {
            (Some((from, a)), Some(&(to, b))) => a + (b - a) * ((time - from) / (to - from)),
            (Some((_, last)), None) => last,
            (None, first) => first.map_or(usual, |(_, first)| *first),
        }
    }

    /// From `at` on it takes `lasts` seconds to get to what `to` makes of the value there.
    fn add(&mut self, (at, lasts): (f32, f32), usual: T, to: impl FnOnce(T) -> T) {
        let before = self.at(at, usual);
        let mut key = |time, value| {
            let i = self.0.partition_point(|(t, _)| *t <= time);
            self.0.insert(i, (time, value));
        };
        if lasts > 0.0 {
            key(at, before);
        }
        key(at + lasts, to(before));
    }
}

struct One {
    places: Track<Vec3>,
    /// Degrees.
    turns: Track<Vec3>,
    fades: Track<f32>,
    /// At what second effects start or stop, and the clip.
    events: Vec<(f32, What)>,
    /// Where it was in its round, and for how long its clip has run.
    time: f32,
    clip: f32,
    paused: bool,
    at: Vec3,
    turned: Option<Quat>,
    effects: BTreeMap<Name, u32>,
    /// Where effects hang on it.
    sockets: Vec<(Name, Mat4)>,
    drawables: Vec<Drawable>,
}

impl One {
    fn new(lines: &[Line], drawables: Vec<Drawable>) -> Self {
        let mut one = Self {
            places: Track(Vec::new()),
            turns: Track(Vec::new()),
            fades: Track(Vec::new()),
            events: Vec::new(),
            time: 0.0,
            clip: 0.0,
            paused: false,
            at: Vec3::ZERO,
            turned: None,
            effects: BTreeMap::new(),
            sockets: Vec::new(),
            drawables,
        };
        for line in lines {
            let when = (line.at, line.lasts);
            match line.what {
                What::Place(at) => one.places.add(when, Vec3::ZERO, |_| at.into()),
                What::Turn { by, more } => one.turns.add(when, Vec3::ZERO, |before| {
                    Vec3::from(by) + if more { before } else { Vec3::ZERO }
                }),
                What::Fade(alpha) => one.fades.add(when, 1.0, |_| alpha),
                _ => one.events.push((line.at, line.what.clone())),
            }
        }
        one
    }

    fn turn(&self, time: f32) -> Quat {
        let [x, y, z] = self
            .turns
            .at(time, Vec3::ZERO)
            .to_array()
            .map(f32::to_radians);
        Quat::from_euler(glam::EulerRot::YXZ, y, x, z)
    }

    /// Those from the last frame up to `time`, also over the end of the round, in the order of the file.
    fn passed(&mut self, time: f32) -> Vec<What> {
        let old = std::mem::replace(&mut self.time, time);
        let events = self.events.iter().filter(|(at, _)| match old <= time {
            true => (old..time).contains(at),
            false => *at >= old || *at < time,
        });
        events.map(|(_, what)| what.clone()).collect()
    }
}

/// All machines of a map; goes with the list they were made from.
#[derive(Default)]
pub struct Trains(Vec<One>);

impl Trains {
    pub fn new(machines: &[(Model, Machine)], renderer: &Renderer) -> Self {
        let one = |(model, machine): &(Model, Machine)| {
            let pieces = model.pieces.iter();
            One::new(
                &machine.lines,
                pieces.map(|p| p.upload(renderer, 1)).collect(),
            )
        };
        Self(machines.iter().map(one).collect())
    }

    /// `clock`: seconds of the server.
    pub fn update(
        &mut self,
        (dt, clock): (f32, f64),
        machines: &[(Model, Machine)],
        effects: &mut Effects,
        renderer: &Renderer,
    ) {
        for ((i, one), (model, machine)) in self.0.iter_mut().enumerate().zip(machines) {
            let time = match machine.every > 0.0 {
                true => clock % f64::from(machine.every),
                false => clock,
            } as f32;
            for what in one.passed(time) {
                match what {
                    What::Effect(slot, number) => {
                        let old = one.effects.remove(&slot);
                        old.into_iter().for_each(|h| effects.stop(h));
                        if number > 0 {
                            let handle = effects.start(Start::on(number, FIRST + i as u32, 0));
                            one.effects.insert(slot, handle);
                        }
                    }
                    // A guess: what the client keeps of it was not found to be read, but the file says what it is for.
                    What::Pause(on) => one.paused = on,
                    _ => {}
                }
            }
            one.at = one.places.at(time, Vec3::ZERO);
            let turn = one.turn(time);
            let turned = one
                .turned
                .map_or(turn, |t| t.slerp(turn, (4.0 * dt).min(1.0)));
            one.turned = Some(turned);
            let alpha = one.fades.at(time, 1.0);
            if !one.paused {
                one.clip += dt * 1000.0;
            }
            let clip = model.clip.as_ref();
            let clip = clip.map(|c| (c, wrap(one.clip, c.end())));
            let root = Mat4::from_rotation_translation(turned, one.at);
            let pose = Pose::new(&model.skeleton, clip, root);
            let skeleton = &model.skeleton;
            let sockets = skeleton.bones.iter().filter(|b| b.socket);
            let sockets =
                sockets.filter_map(|b| Some((b.name.clone(), pose.socket(skeleton, &b.name)?)));
            one.sockets = sockets.collect();
            for (piece, drawable) in model.pieces.iter().zip(&mut one.drawables) {
                let bones = pose.palette(&model.skeleton, &piece.mesh);
                renderer.set_bones(drawable, &bones, alpha);
                renderer.show(drawable, alpha > 0.0, alpha < 1.0);
            }
        }
    }

    /// Where a machine is, by the number that its effects have.
    pub fn place(&self, id: u32) -> Option<(Vec3, Quat)> {
        let one = self.0.get(id.checked_sub(FIRST)? as usize)?;
        Some((one.at, one.turned?))
    }

    pub fn socket(&self, id: u32, name: &[u8]) -> Option<Mat4> {
        let one = self.0.get(id.checked_sub(FIRST)? as usize)?;
        let mut sockets = one.sockets.iter();
        sockets.find(|(own, _)| own == name).map(|(_, at)| *at)
    }

    pub fn drawables(&self) -> impl Iterator<Item = &Drawable> {
        self.0.iter().flat_map(|one| &one.drawables)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turntable_goes_round() {
        let line = |at, lasts, what| Line { at, lasts, what };
        let turn = |y, more| What::Turn {
            by: [0.0, y, 0.0],
            more,
        };
        let smoke = |number| What::Effect(b"a".to_vec(), number);
        let lines = [
            line(0.0, 0.0, What::Fade(0.0)),
            line(0.0, 0.0, turn(90.0, false)),
            line(10.0, 20.0, turn(-180.0, true)),
            line(5.0, 2.0, What::Fade(1.0)),
            line(5.0, 0.0, smoke(1)),
            line(3.0, 0.0, smoke(0)),
        ];
        let mut one = One::new(&lines, Vec::new());
        let y = |time| one.turns.at(time, Vec3::ZERO).y;
        assert_eq!([0.0, 10.0, 20.0, 40.0].map(y), [90.0, 90.0, 0.0, -90.0]);
        assert_eq!(
            [4.0, 6.0, 9.0].map(|t| one.fades.at(t, 1.0)),
            [0.0, 0.5, 1.0]
        );
        // At first all that has been, and later what comes, also over the end.
        assert_eq!(one.passed(6.0), [smoke(1), smoke(0)]);
        assert!(one.passed(20.0).is_empty());
        assert_eq!(one.passed(4.0), [smoke(0)]);
    }
}
