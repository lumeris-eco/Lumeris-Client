//! What effects leave in the air: particles, and the trails of weapons. All of it lives on after its effect.
//!
//! From eco.exe: particles of track 4 `0x9cb900`, `0x9cb6e0` and `0x9ccc90`, of track 13 `0x9cc0f0`, `0x9cb4a0` and
//! `0x9ccff0`, trails `0x9d38e0`, `0x9d3fc0`, `0x9d3150`, `0x9d3300`, `0x9d4b10` and `0x9d4e40`, their edges `0x9d35a0`.

use crate::effect::{Ready, Seen};
use crate::loading::random;
use eco_assets::effect::{Range, Sparks, Swarm, Trail};
use glam::{Quat, Vec2, Vec3};
use std::rc::Rc;

/// At once in the whole game.
const MOST: usize = 2048;
const MOST_TRAILS: usize = 30;

/// A number from `a` to `b` in steps of one `steps`th (`0x9a0030`).
pub fn between([a, b]: [f32; 2], steps: f32) -> f32 {
    let count = (steps * (b - a)) as i32;
    match count {
        0 => a,
        // The remainder of a negative number is that of the positive one.
        _ => a + random(count.unsigned_abs() as usize) as f32 / steps,
    }
}

fn one_of(range: &Range) -> f32 {
    match range.random {
        true => between([range.least, range.most], 100.0),
        false => range.most,
    }
}

/// Whose they are: the effect and the node in it.
pub type Owner = (u32, usize);

/// What a particle does.
enum Way {
    Flies {
        /// Units in a frame.
        speed: Vec3,
        pull: Vec3,
        color: [f32; 3],
    },
    Swarms {
        swarm: Swarmed,
        /// Of the node, for as long as the effect lasts.
        centre: Vec3,
        speed: f32,
        acceleration: f32,
        drag: f32,
        delay: f32,
        near: bool,
    },
}

/// The part of a [`Swarm`] that counts later on.
#[derive(Clone, Copy)]
struct Swarmed {
    stops: bool,
    dies: bool,
    scale: [f32; 2],
    colors: [[f32; 4]; 2],
}

struct Particle {
    owner: Owner,
    art: Rc<Ready>,
    /// In the world, or from the centre.
    at: Vec3,
    /// What it is turned about, by as much as the effect was when it was made.
    origin: Vec3,
    yaw: f32,
    size: f32,
    roll: f32,
    /// Radians in a frame.
    turn: f32,
    age: f32,
    life: f32,
    way: Way,
}

impl Particle {
    /// False once it is gone. `f`: frames.
    fn update(&mut self, dt: f32, centre: impl Fn(Owner) -> Option<Vec3>) -> bool {
        let f = dt * 30.0;
        let before = self.age;
        self.age += dt;
        self.roll += self.turn * f;
        match &mut self.way {
            Way::Flies { speed, pull, .. } => {
                *speed += *pull * f;
                self.at += *speed * f;
            }
            Way::Swarms {
                swarm,
                centre: middle,
                speed,
                acceleration,
                drag,
                delay,
                near,
            } => {
                *middle = centre(self.owner).unwrap_or(*middle);
                if before >= *delay {
                    if *near && swarm.dies {
                        return false;
                    }
                    if *near && swarm.stops {
                        self.at -= self.at * 0.1 * f;
                        return self.age < self.life;
                    }
                    *speed += *acceleration * f;
                    *speed -= *drag * *speed * f;
                    let far = self.at.length();
                    self.at -= self.at.normalize_or_zero() * *speed * f;
                    if far <= *speed {
                        self.at -= self.at * 0.5 * f;
                        *near = true;
                    }
                }
            }
        }
        self.age < self.life
    }

    fn color(&self) -> [f32; 4] {
        let part = self.age / self.life;
        match &self.way {
            Way::Flies {
                color: [r, g, b], ..
            } => {
                let alpha = match part * 100.0 {
                    q if q < 20.0 => q * 0.05,
                    q if q < 60.0 => 1.0,
                    q => (100.0 - q) * 0.025,
                };
                [*r, *g, *b, alpha.clamp(0.0, 1.0)]
            }
            Way::Swarms { swarm, .. } => {
                let [from, to] = swarm.colors;
                let [a, r, g, b] =
                    std::array::from_fn(|i| (from[i] + (to[i] - from[i]) * part).trunc() / 255.0);
                [r, g, b, a]
            }
        }
    }

    fn place(&self) -> (Vec3, f32) {
        let turned = Quat::from_rotation_y(self.yaw);
        match &self.way {
            Way::Flies { .. } => (self.origin + turned * (self.at - self.origin), self.size),
            Way::Swarms { swarm, centre, .. } => {
                let [from, to] = swarm.scale;
                let scale = from + (to - from) * self.age / self.life;
                (*centre + turned * self.at, self.size * scale)
            }
        }
    }
}

/// Where a node is that makes something.
pub struct Source<'a> {
    pub owner: Owner,
    pub art: &'a Rc<Ready>,
    pub at: Vec3,
    pub origin: Vec3,
    /// Of the effect.
    pub yaw: f32,
}

/// A place along the edge of a weapon some time ago.
struct Edge {
    front: Vec3,
    rear: Vec3,
    /// Of a line: to each side.
    half: f32,
    life: f32,
    alpha: f32,
}

struct Ribbon {
    owner: Owner,
    art: Rc<Ready>,
    /// The track in the node, for what it looks like.
    track: usize,
    age: f32,
    /// The newest first.
    edges: Vec<Edge>,
}

impl Ribbon {
    /// None if there is no such track, which cannot be.
    fn trail(&self) -> Option<&Trail> {
        let node = self.art.art.nodes.get(self.owner.1)?;
        match &node.tracks.get(self.track)?.what {
            eco_assets::effect::What::Trail(trail) => Some(trail),
            _ => None,
        }
    }

    fn update(&mut self, dt: f32, alive: bool) {
        self.age += dt;
        let Some((mode, widening, fading)) = self.trail().map(|t| (t.mode, t.widening, t.fading))
        else {
            return self.edges.clear();
        };
        for (i, edge) in self.edges.iter_mut().enumerate() {
            if i > 0 && mode == 0 {
                edge.rear += (edge.rear - edge.front) * widening;
            } else if i > 0 {
                edge.half += edge.half * widening;
            }
            if !alive {
                edge.life = 0.0;
            }
            // By the frame, however long it is. A file without it would keep the edge for ever.
            if edge.life <= 0.0 {
                edge.alpha -= if fading > 0.0 { fading } else { 1.0 };
            }
            edge.life -= dt;
        }
        self.edges.retain(|e| e.alpha > 0.0);
    }

    /// The two sides of a line at `at`, on the way to `next`, as the picture shows it.
    fn sides(seen: &Seen, at: Vec3, next: Vec3, half: f32) -> [Vec3; 2] {
        let back = seen.view.inverse();
        let (a, b) = (seen.view.project_point3(at), seen.view.project_point3(next));
        let pixels = seen.size / 2.0;
        let way = ((b - a).truncate() * pixels).normalize_or_zero();
        let across = Vec2::new(-way.y, way.x) / pixels;
        [-1.0, 1.0].map(|side| {
            let there = back.project_point3(a + (across * side).extend(0.0));
            at + (there - at).normalize_or_zero() * half
        })
    }

    fn draw(&self, seen: &mut Seen) {
        let Some(trail) = self.trail() else { return };
        let edges = &self.edges;
        let ends: Vec<[Vec3; 2]> = match trail.mode {
            0 => edges.iter().map(|e| [e.front, e.rear]).collect(),
            _ => (0..edges.len())
                .map(|i| {
                    let at = edges[i].front;
                    let next = match (edges.get(i + 1), i.checked_sub(1)) {
                        (Some(next), _) => next.front,
                        (None, Some(before)) => at * 2.0 - edges[before].front,
                        (None, None) => at,
                    };
                    Self::sides(seen, at, next, edges[i].half)
                })
                .collect(),
        };
        let color = |side: usize, edge: &Edge| {
            let [a, r, g, b] = trail.colors[side].map(|part| part / 255.0);
            [r, g, b, (a * edge.alpha).clamp(0.0, 1.0)]
        };
        let [x0, y0, x1, y1] = trail.part;
        for i in 1..edges.len() {
            let (new, old) = (i - 1, i);
            let corners = [
                (ends[new][0], [x0, y0], color(0, &edges[new])),
                (ends[old][0], [x1, y0], color(0, &edges[old])),
                (ends[old][1], [x1, y1], color(1, &edges[old])),
                (ends[new][1], [x0, y1], color(1, &edges[new])),
            ];
            seen.trail(&self.art, self.owner.1, self.age, corners);
        }
    }
}

#[derive(Default)]
pub struct Air {
    particles: Vec<Particle>,
    ribbons: Vec<Ribbon>,
}

impl Air {
    /// Particles of track 4. `from`: where the node is without its own offset, which counts here.
    pub fn sparks(&mut self, n: usize, sparks: &Sparks, source: &Source) {
        let side = || random(200) as f32 - 100.0;
        let far = || between([0.0, sparks.radius], 100.0);
        for _ in 0..n.min(MOST.saturating_sub(self.particles.len())) {
            let from = match sparks.shape {
                1 | 2 => {
                    let mut from = Vec3::new(side(), 0.0, side()).normalize_or_zero() * far();
                    if sparks.shape == 2 {
                        let height = sparks.height as usize;
                        from.y = random(height) as f32 - sparks.height * 0.5;
                    }
                    from
                }
                3 => Vec3::new(side(), side(), side()).normalize_or_zero() * far(),
                _ => Vec3::ZERO,
            };
            let [slow, fast] = sparks.speed;
            let speed = std::array::from_fn(|i| between([slow[i], fast[i]], 100.0));
            let life = between(sparks.life.map(|n| n as f32), 1.0).trunc() / 30.0;
            let [_, r, g, b] = sparks.color.to_be_bytes();
            self.particles.push(Particle {
                owner: source.owner,
                art: source.art.clone(),
                at: source.at + from,
                origin: source.origin,
                yaw: source.yaw,
                size: sparks.size,
                roll: 0.0,
                turn: between(sparks.turn, 100.0).to_radians(),
                age: 0.0,
                life,
                way: Way::Flies {
                    speed: Vec3::from_array(speed),
                    pull: Vec3::from(sparks.pull) + Vec3::Y * sparks.fall,
                    color: [r, g, b].map(|part| f32::from(part) / 255.0),
                },
            });
        }
    }

    /// Particles of track 13.
    pub fn swarm(&mut self, n: usize, swarm: &Swarm, source: &Source) {
        // With 3.14 for half a turn, as in the client.
        let angle = || random(360) as f32 * (314.0 / 18_000.0);
        for _ in 0..n.min(MOST.saturating_sub(self.particles.len())) {
            let out = Vec3::Z * one_of(&swarm.radius);
            let up = Vec3::Y * one_of(&swarm.height);
            let at = match swarm.shape {
                _ if swarm.radius.most <= 0.0 => Vec3::ZERO,
                1 | 2 => up + Quat::from_rotation_y(angle()) * out,
                3 => {
                    let [x, y, z] = [angle(), angle(), angle()];
                    let turned = Quat::from_rotation_z(z) * Quat::from_rotation_y(y);
                    up + turned * Quat::from_rotation_x(x) * out
                }
                _ => Vec3::ZERO,
            };
            self.particles.push(Particle {
                owner: source.owner,
                art: source.art.clone(),
                at,
                origin: source.origin,
                yaw: source.yaw,
                size: one_of(&swarm.size),
                roll: 0.0,
                turn: one_of(&swarm.turn).to_radians(),
                age: 0.0,
                life: match swarm.life.random {
                    true => {
                        let ends = [swarm.life.least, swarm.life.most];
                        between(ends.map(|n| n as f32), 1.0).trunc() / 30.0
                    }
                    false => swarm.life.most as f32 / 30.0,
                },
                way: Way::Swarms {
                    swarm: Swarmed {
                        stops: swarm.stops,
                        dies: swarm.dies,
                        scale: swarm.scale,
                        colors: swarm.colors,
                    },
                    centre: source.at,
                    speed: one_of(&swarm.speed),
                    acceleration: one_of(&swarm.acceleration),
                    drag: one_of(&swarm.drag),
                    delay: swarm.delay.draw(random(0x8000) as i32) as f32 / 30.0,
                    near: false,
                },
            });
        }
    }

    /// One more place of the trail in this track. `ends`: both edges, or twice the middle of a line.
    pub fn trail(&mut self, track: usize, trail: &Trail, source: &Source, ends: [Vec3; 2]) {
        let mut ribbons = self.ribbons.iter();
        let there = ribbons.position(|r| (r.owner, r.track) == (source.owner, track));
        let i = match there {
            Some(i) => i,
            None if self.ribbons.len() >= MOST_TRAILS => return,
            None => {
                self.ribbons.push(Ribbon {
                    owner: source.owner,
                    art: source.art.clone(),
                    track,
                    age: 0.0,
                    edges: Vec::new(),
                });
                self.ribbons.len() - 1
            }
        };
        let edge = Edge {
            front: ends[0],
            rear: ends[1],
            half: trail.edges[0][0],
            life: trail.life,
            alpha: trail.alpha,
        };
        self.ribbons[i].edges.insert(0, edge);
    }

    /// `centre`: where a node is, if its effect still runs.
    pub fn update(&mut self, dt: f32, centre: impl Fn(Owner) -> Option<Vec3>) {
        self.particles.retain_mut(|p| p.update(dt, &centre));
        for ribbon in &mut self.ribbons {
            ribbon.update(dt, centre(ribbon.owner).is_some());
        }
        self.ribbons.retain(|r| !r.edges.is_empty());
    }

    pub fn draw(&self, seen: &mut Seen) {
        for p in &self.particles {
            let (at, size) = p.place();
            let turned = seen.facing * Quat::from_rotation_z(p.roll);
            seen.particle(&p.art, p.owner.1, p.age, (at, size, turned), p.color());
        }
        self.ribbons.iter().for_each(|r| r.draw(seen));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;

    /// The first side is that with the first colour: for one that goes to the right, the one below (`0x9d35a0`).
    #[test]
    fn sides_of_a_trail() {
        let seen = Seen::new(Vec3::NEG_Z, Vec3::ZERO, Mat4::IDENTITY, (400, 300));
        let [front, rear] = Ribbon::sides(&seen, Vec3::ZERO, Vec3::X * 0.5, 7.0);
        assert!(front.abs_diff_eq(Vec3::Y * -7.0, 1e-3), "{front}");
        assert!(rear.abs_diff_eq(Vec3::Y * 7.0, 1e-3), "{rear}");
    }
}
