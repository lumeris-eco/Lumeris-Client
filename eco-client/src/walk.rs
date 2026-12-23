//! Going from place to place in a map: the own character, which slides along walls and reports to the server, and
//! everyone else, who goes where the server says.
//!
//! From eco.exe: a step of the player `0x53a6b0` and of others `0x8f9dc0`, starting `0x902b40`, the clock `0x609050`,
//! after the steps `0x8fcfe0`, stopping `0x9059e0`, reports `0x53cc00` and `0x819df0`, events `0x53a550`, the ground
//! under the mouse `0x8aeea0`, targets of the held button and the arrow keys `0x91f230` and `0x91aa50`.

use crate::select::{facing, rotation};
use crate::solid::{Solid, slide};
use eco_assets::map::Map;
use eco_protocol::map;
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::SQRT_2;

const WALK_SPEED: f32 = 120.0;
/// Until the server says something else.
const RUN_SPEED: f32 = 330.0;
/// What the client takes for a thirtieth.
const STEP: f32 = 0.033_333_335;
/// Room that the player keeps to a closed cell.
const ROOM: f32 = 49.0;
const REPORT_SECONDS: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gait {
    Walk,
    Run,
}

/// x and z of someone, and where to.
#[derive(Clone)]
pub struct Walker {
    at: Vec2,
    target: Vec2,
    way: Vec2,
    /// Of the start of the frame.
    cell: (i32, i32),
    pub gait: Option<Gait>,
    /// Units per second when running.
    pub speed: f32,
    /// Others hurry when they are far behind.
    hurry: f32,
    /// How much faster some moves go (`+0x12410`).
    pub rush: f32,
    degrees: i32,
    /// Follows `degrees`.
    turned: Quat,
    /// Furniture is where it was put, whatever the ground is like.
    fixed: Option<(Vec3, Quat)>,
}

fn flat(v: Vec2) -> Vec3 {
    Vec3::new(v.x, 0.0, v.y)
}

fn sign(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v.signum() }
}

fn centre(map: &Map, cell: (i32, i32)) -> Vec2 {
    map.centre(cell).into()
}

fn cell(map: &Map, v: Vec2) -> (i32, i32) {
    map.cell_at(v.x, v.y)
}

fn free(map: &Map, v: Vec2) -> bool {
    map.stand(cell(map, v), true) && map.inside(v.x, v.y)
}

impl Walker {
    /// In the middle of a cell; `direction` as in [`map::Spot`].
    pub fn new(map: &Map, spot: map::Spot) -> Self {
        let mut walker = Self {
            at: Vec2::ZERO,
            target: Vec2::ZERO,
            way: Vec2::ZERO,
            cell: (0, 0),
            gait: None,
            speed: RUN_SPEED,
            hurry: 1.0,
            rush: 1.0,
            degrees: 0,
            turned: Quat::IDENTITY,
            fixed: None,
        };
        let (x, y) = spot.cell;
        walker.put(map, centre(map, (x.into(), y.into())));
        walker.face(i32::from(spot.direction) * 45);
        walker
    }

    pub fn position(&self, map: &Map) -> Vec3 {
        if let Some((at, _)) = self.fixed {
            return at;
        }
        Vec3::new(self.at.x, map.ground(self.at.x, self.at.y), self.at.y)
    }

    /// Which way it looks: 0 is south, 90 west.
    pub fn degrees(&self) -> i32 {
        self.degrees
    }

    pub fn rotation(&self) -> Quat {
        self.fixed.map_or(self.turned, |(_, turned)| turned)
    }

    pub fn cell(&self) -> (i32, i32) {
        self.cell
    }

    /// The cell it goes to, or stands in.
    pub fn goal(&self, map: &Map) -> (i32, i32) {
        cell(map, self.target)
    }

    /// Stands there at once.
    pub fn put(&mut self, map: &Map, at: Vec2) {
        self.at = at;
        self.cell = cell(map, at);
        self.stop();
    }

    pub fn fix(&mut self, map: &Map, at: Vec3, turned: Quat) {
        self.put(map, Vec2::new(at.x, at.z));
        self.fixed = Some((at, turned));
    }

    /// Is where somebody else is, who carries this one (`0x905ab0`).
    pub fn ride(&mut self, host: &Self) {
        (self.at, self.cell) = (host.at, host.cell);
        (self.degrees, self.turned) = (host.degrees, host.turned);
        self.stop();
    }

    /// Looks there at once.
    pub fn face(&mut self, degrees: i32) {
        self.degrees = degrees;
        self.turned = rotation(degrees);
    }

    pub fn turn(&mut self, degrees: i32) {
        self.degrees = degrees;
    }

    pub fn stop(&mut self) {
        self.target = self.at;
        self.gait = None;
    }

    /// Goes no further: the next step ends here.
    pub fn halt(&mut self) {
        self.target = self.at;
    }

    /// No `gait`: whoever stands goes on standing (`0x902b40`). No `degrees`: the way it goes.
    pub fn go(&mut self, to: Vec2, gait: Option<Gait>, degrees: Option<i32>) {
        self.target = to;
        self.way = (to - self.at).normalize_or_zero();
        self.rush = 1.0;
        self.gait = gait.or(self.gait);
        self.degrees = degrees.unwrap_or_else(|| facing(flat(self.at), flat(to)));
    }

    /// [`Self::go`] for someone else.
    pub fn follow(&mut self, to: Vec2, gait: Option<Gait>, degrees: Option<i32>) {
        let distance = to.distance(self.at);
        self.hurry = match distance <= self.speed {
            true => 1.0,
            false => distance / (self.speed * 0.5),
        };
        self.go(to, gait, degrees);
    }

    fn pace(&self) -> Option<f32> {
        let speed = match self.gait? {
            Gait::Walk => WALK_SPEED,
            Gait::Run => self.speed,
        };
        Some(speed * self.rush)
    }

    /// Clips and turning go faster on the way (`0x901c2d`).
    pub fn rate(&self) -> f32 {
        if self.gait.is_some() { 1.1 } else { 1.0 }
    }

    /// In steps of a thirtieth of a second. What does not fit in ten of them and the rest is lost.
    fn frame(&mut self, dt: f32, map: &Map, step: impl Fn(&mut Self, f32)) {
        let before = self.at;
        let whole = (dt * 30.0 + 0.0001).trunc();
        for _ in 0..whole.min(10.0) as i32 {
            step(self, STEP);
        }
        // The client lets the rest be a little less than nothing, which can push the player back.
        step(self, (dt - whole * STEP).max(0.0));
        self.cell = cell(map, self.at);
        if self.gait.is_some() {
            self.degrees = facing(flat(before), flat(self.at));
        }
        let part = (4.0 * dt * self.rate()).min(1.0);
        self.turned = self.turned.slerp(rotation(self.degrees), part);
    }

    /// Someone else goes straight, whatever is in the way.
    pub fn update(&mut self, dt: f32, map: &Map) {
        self.frame(dt, map, |w, dt| {
            let Some(speed) = w.pace() else { return };
            let old = w.at;
            w.at += w.way * speed * w.hurry * dt;
            if w.target.distance(old) <= w.at.distance(old) {
                w.at = w.target;
                w.gait = None;
            }
            w.way = (w.target - w.at).normalize_or_zero();
        });
    }

    /// On a flying garden only boxes are in the way, not cells (`0x53b2a0`).
    fn step_among(&mut self, dt: f32, solids: &[Solid], map: &Map) {
        let Some(speed) = self.pace() else { return };
        let old = self.at;
        self.at = slide(solids, old, self.way * speed * dt, map.ground(old.x, old.y));
        let moved = (self.at - old).abs();
        let stuck = dt > 0.0 && moved.x < 0.5 && moved.y < 0.5;
        if stuck {
            self.stop();
        } else if self.target.distance(old) <= self.at.distance(old) {
            self.at = self.target;
            self.gait = None;
        }
        self.way = (self.target - self.at).normalize_or_zero();
    }

    fn step(&mut self, dt: f32, map: &Map) {
        let Some(speed) = self.pace() else { return };
        let (old, way) = (self.at, self.way);
        let from = centre(map, self.cell);
        let far = speed * dt;
        let stand = |v: Vec2| map.stand(cell(map, v), true);
        let mut at = old + way * far;
        let moved = at.distance(old);
        if moved <= 50.0 {
            if !free(map, at + way * (SQRT_2 * ROOM)) {
                at = Vec2::new(old.x + way.x * far, old.y);
                if !stand(at) {
                    at.x = from.x;
                }
                at.y = old.y + way.y * far;
                if !stand(at) {
                    at.y = from.y;
                }
            }
        } else {
            // Slow frames or great speed: look at the way in between.
            let part = (at - old) / 30.0;
            if let Some(i) = (1..=30).find(|&i| !free(map, old + part * i as f32)) {
                let last = cell(map, old + part * (i - 1) as f32);
                at = centre(map, last) + Vec2::new(sign(part.x), sign(part.y));
                if !stand(self.target) {
                    self.target = at;
                }
            }
        }
        // Keep room to closed cells on both sides, and slide along them.
        let (mut hits_x, mut hits_z) = (false, false);
        if at.x != old.x {
            let ahead = Vec2::new(at.x + ROOM * sign(at.x - old.x), at.y);
            if !free(map, ahead) {
                at.x = centre(map, cell(map, at)).x;
                hits_x = true;
            }
        }
        if at.y != old.y {
            let ahead = Vec2::new(at.x, at.y + ROOM * sign(at.y - old.y));
            if !free(map, ahead) {
                at.y = centre(map, cell(map, at)).y;
                hits_z = true;
            }
        }
        let (goal, here) = (cell(map, self.target), cell(map, at));
        let along = |v: f32| if v == 0.0 { 1.0 } else { v };
        let (side_x, side_z) = (sign(way.x), sign(way.y));
        let stuck = match (hits_x, hits_z) {
            (true, false) if goal.1 != self.cell.1 => {
                if map.stand((here.0, here.1 - side_z as i32), true) {
                    at.y = old.y + along(side_z) * far;
                }
                false
            }
            (true, false) => at.y.trunc() == old.y.trunc(),
            (false, true) if goal.0 != self.cell.0 => {
                if map.stand((here.0 + side_x as i32, here.1), true) {
                    at.x = old.x + along(side_x) * far;
                }
                false
            }
            (false, true) => at.x.trunc() == old.x.trunc(),
            (hits, _) => hits,
        };
        if stuck {
            self.target = at;
        }
        self.at = at;
        if stuck || self.target.distance(old) <= at.distance(old) {
            self.at = self.target;
            self.gait = None;
        }
        self.way = (self.target - self.at).normalize_or_zero();
    }
}

/// The own character.
pub struct Player {
    pub walker: Walker,
    pub gait: Gait,
    /// It possesses somebody or something: it does not go anywhere, and tells nothing (`0x819df0`).
    pub carried: bool,
    /// On a flying garden: what is in the way there.
    pub solids: Option<Vec<Solid>>,
    /// Seconds since the last report on the way.
    unreported: f32,
    /// Cell and direction as last reported, on whatever map.
    reported: ((i32, i32), i32),
    /// The cell that was last looked at for events, however one came there.
    checked: (i32, i32),
    /// The event it stands on, which does not happen again before it has left.
    event: i32,
}

impl Player {
    pub fn new(map: &Map, spot: map::Spot) -> Self {
        let mut player = Self {
            walker: Walker::new(map, spot),
            gait: Gait::Run,
            carried: false,
            solids: None,
            unreported: REPORT_SECONDS,
            reported: ((0, 0), 0),
            checked: (0, 0),
            event: 0,
        };
        player.settle(map);
        player
    }

    /// On another map (`0x9114b0`).
    pub fn enter(&mut self, map: &Map, spot: map::Spot) {
        let walker = Walker::new(map, spot);
        let speed = self.walker.speed;
        self.walker = Walker { speed, ..walker };
        self.settle(map);
    }

    /// Whatever is on this cell does not happen to one who arrives there.
    pub fn settle(&mut self, map: &Map) {
        self.checked = self.walker.cell;
        self.event = map.cell(self.checked).map_or(0, |c| c.event);
    }

    pub fn go(&mut self, to: Vec2) {
        // The client takes targets as 16-bit numbers.
        self.walker.go(to.trunc(), Some(self.gait), None);
    }

    /// Up to a cell's length towards `way`, as long as a key or the button is held. Nothing at the edge of the map.
    pub fn go_towards(&mut self, way: Vec2, map: &Map) {
        let to = self.walker.at + way.normalize_or_zero() * 100.0;
        let (east, north) = map.half();
        if (-east..east).contains(&to.x) && (-north..north).contains(&to.y) {
            self.go(to);
        }
    }

    /// Moves on, and gives the packets that tell the server.
    pub fn update(&mut self, dt: f32, map: &Map) -> Vec<Vec<u8>> {
        if self.carried {
            return Vec::new();
        }
        let went = self.walker.gait.is_some();
        let solids = self.solids.as_deref();
        self.walker.frame(dt, map, |w, dt| match solids {
            Some(solids) => w.step_among(dt, solids, map),
            None => w.step(dt, map),
        });
        self.unreported += dt;
        let mut packets = Vec::new();
        let goes = self.walker.gait.is_some();
        if went && !goes {
            packets.extend(self.report(self.walker.at, map));
        } else if goes && self.unreported >= REPORT_SECONDS {
            self.unreported = 0.0;
            packets.extend(self.report(self.walker.at, map));
        }
        let cell = self.walker.cell;
        let event = map.cell(cell).map_or(0, |c| c.event);
        if std::mem::replace(&mut self.checked, cell) == cell || event < 0 {
            return packets;
        }
        if event > 0 && event != self.event {
            packets.extend(self.stay(map));
            packets.push(map::touch(event as u32));
        }
        self.event = event;
        packets
    }

    /// Stops in this cell, and tells the server.
    pub fn stay(&mut self, map: &Map) -> Option<Vec<u8>> {
        self.walker.stop();
        self.report(centre(map, self.walker.cell), map)
    }

    /// Stops right here, and tells the server.
    pub fn stop(&mut self, map: &Map) -> Option<Vec<u8>> {
        self.walker.stop();
        self.report(self.walker.at, map)
    }

    /// Nothing if cell and direction are still the same for the server.
    fn report(&mut self, at: Vec2, map: &Map) -> Option<Vec<u8>> {
        let kind = match self.gait {
            Gait::Walk => map::WALK,
            Gait::Run => map::RUN,
        };
        self.tell(at, kind, map)
    }

    fn tell(&mut self, at: Vec2, kind: u16, map: &Map) -> Option<Vec<u8>> {
        if self.carried {
            return None;
        }
        let (at, degrees) = (at.trunc(), self.walker.degrees);
        let now = (cell(map, at), ((degrees + 1) / 45) & 7);
        if std::mem::replace(&mut self.reported, now) == now {
            return None;
        }
        Some(map::step(at.x as i16, at.y as i16, degrees as u16, kind))
    }

    pub fn turn(&mut self, degrees: i32, map: &Map) -> Option<Vec<u8>> {
        self.walker.turn(degrees);
        self.tell(self.walker.at, map::STAND, map)
    }

    /// Turns on the spot to the nearest of eight directions.
    pub fn turn_to(&mut self, point: Vec3, map: &Map) -> Option<Vec<u8>> {
        let angle = facing(flat(self.walker.at), point) as f32;
        self.walker
            .turn((((angle + 22.5) * 0.022_222_223) as i32 & 7) * 45);
        self.tell(self.walker.at, map::STAND, map)
    }
}

/// A direction in the picture, right and up, as one on the ground for a camera at `yaw`.
pub fn turned(way: Vec2, yaw: f32) -> Vec2 {
    let (sin, cos) = yaw.sin_cos();
    Vec2::new(way.x * cos + way.y * sin, -way.x * sin + way.y * cos)
}

/// Where a line meets a triangle of the ground, from above.
fn meets(corners: [Vec3; 3], eye: Vec3, direction: Vec3) -> Option<Vec3> {
    let [a, b, c] = corners;
    let (ab, ac) = (b - a, c - a);
    let across = direction.cross(ac);
    let det = ab.dot(across);
    // Only from above.
    if det >= 0.0 {
        return None;
    }
    let from = eye - a;
    let u = from.dot(across) / det;
    let up = from.cross(ab);
    let v = direction.dot(up) / det;
    let along = ac.dot(up) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && along >= 0.0).then(|| eye + direction * along)
}

/// The cell under the mouse and the place on it, for a line from `eye`. First the blocks of three by three cells around
/// the player are tried, and only in the nearest of those the cells.
pub fn pick(
    map: &Map,
    player: (i32, i32),
    eye: Vec3,
    direction: Vec3,
) -> Option<((i32, i32), Vec3)> {
    let (east, north) = map.half();
    let corner = |x: i32, y: i32| {
        let height = map.corner((x, y));
        Vec3::new(x as f32 * 100.0 - east, height, north - y as f32 * 100.0)
    };
    let quad = |x: i32, y: i32, right: i32, down: i32| {
        let [a, b, c, d] =
            [(x, y), (right, y), (x, down), (right, down)].map(|(x, y)| corner(x, y));
        meets([a, c, b], eye, direction).or_else(|| meets([b, c, d], eye, direction))
    };
    let blocks = |p: i32, size: i32| ((p - 127).max(0)..(p + 127).min(size)).step_by(3);
    let end = |from: i32, size: i32| (from + 3).min(size);
    let mut nearest = None;
    for x in blocks(player.0, map.width) {
        for y in blocks(player.1, map.height) {
            let far = (x - player.0).abs() + (y - player.1).abs();
            if nearest.is_none_or(|(n, _, _)| far < n)
                && quad(x, y, end(x, map.width), end(y, map.height)).is_some()
            {
                nearest = Some((far, x, y));
            }
        }
    }
    let (_, left, top) = nearest?;
    let mut cells =
        (left..end(left, map.width)).flat_map(|x| (top..end(top, map.height)).map(move |y| (x, y)));
    cells.find_map(|(x, y)| Some(((x, y), quad(x, y, x + 1, y + 1)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    fn at(cell: (u8, u8)) -> map::Spot {
        map::Spot { cell, direction: 0 }
    }

    /// Start, clicked cell, thirtieths of a second, and where it ends; from a line by line copy of the client's code.
    type Walk = ((u8, u8), (i32, i32), i32, (f32, f32));

    fn walks(id: u32, walks: &[Walk]) {
        let map = Land::load(Path::new("../../data"), id).unwrap().map;
        for &(start, goal, steps, end) in walks {
            let mut w = Walker::new(&map, at(start));
            w.go(centre(&map, goal), Some(Gait::Run), None);
            let mut n = 0;
            while w.gait.is_some() {
                w.cell = cell(&map, w.at);
                w.step(1.0 / 30.0, &map);
                assert!(map.stand(cell(&map, w.at), true));
                n += 1;
            }
            assert_eq!(n, steps, "{start:?} to {goal:?}");
            assert!(w.at.distance(end.into()) < 0.6, "{start:?}: {}", w.at);
        }
    }

    #[test]
    fn along_the_walls_of_a_town() {
        walks(
            10_023_000,
            &[
                ((40, 143), (36, 147), 55, (-9128.9, -1650.0)),
                ((137, 65), (131, 60), 72, (350.0, 6750.0)),
                ((115, 152), (108, 160), 109, (-1850.0, -3244.9)),
                ((150, 123), (143, 117), 84, (1550.0, 1050.0)),
                ((112, 72), (107, 71), 51, (-1850.0, 5636.9)),
                ((125, 241), (118, 245), 78, (-750.0, -11734.0)),
                ((113, 95), (107, 88), 95, (-2043.0, 3850.0)),
            ],
        );
    }

    #[test]
    fn through_a_field() {
        walks(
            10_015_000,
            &[
                ((53, 146), (49, 150), 13, (-7450.0, -1950.0)),
                ((200, 38), (194, 33), 81, (6750.0, 9444.8)),
                ((18, 160), (11, 168), 97, (-11650.0, -4050.0)),
                ((114, 39), (113, 32), 14, (-1408.8, 8950.0)),
                ((70, 188), (71, 182), 51, (-5665.1, -5650.0)),
                ((45, 51), (47, 53), 39, (-8055.1, 7550.0)),
            ],
        );
    }

    fn fields(packet: &[u8]) -> Vec<i16> {
        let pairs = packet.chunks(2).skip(1);
        pairs.map(|p| i16::from_be_bytes([p[0], p[1]])).collect()
    }

    #[test]
    fn what_the_server_hears() {
        let map = Land::load(Path::new("../../data"), 10_023_000).unwrap().map;
        let mut p = Player::new(&map, at((127, 95)));
        assert!(p.update(0.5, &map).is_empty());
        p.go(centre(&map, (127, 99)));
        let mut heard = Vec::new();
        for _ in 0..120 {
            heard.extend(p.update(1.0 / 60.0, &map));
        }
        // At once, after 0.6 seconds, and at the end.
        let heard: Vec<_> = heard.iter().map(|p| fields(p)).collect();
        assert_eq!(heard.len(), 3, "{heard:?}");
        let (x, z) = map.centre((127, 99));
        assert_eq!(heard[2], [x as i16, z as i16, 0, 7]);
        let north = p.turn_to(Vec3::new(x, 0.0, z + 500.0), &map);
        assert_eq!(fields(&north.unwrap()), [x as i16, z as i16, 180, 1]);
        assert!(p.turn_to(Vec3::new(x, 0.0, z + 400.0), &map).is_none());
    }

    #[test]
    fn a_way_out_is_touched_once() {
        let map = Land::load(Path::new("../../data"), 10_015_000).unwrap().map;
        let all = (1..255u8).flat_map(|y| (1..255u8).map(move |x| (x, y)));
        let int = |(x, y): (u8, u8)| (i32::from(x), i32::from(y));
        let event = |c| map.cell(int(c)).unwrap().event;
        let (from, to) = all
            .flat_map(|(x, y)| [((x - 1, y), (x, y)), ((x + 1, y), (x, y))])
            .find(|&(a, b)| {
                let both = map.stand(int(a), true) && map.stand(int(b), true);
                both && event(a) == 0 && event(b) > 0
            })
            .unwrap();
        let mut p = Player::new(&map, at(from));
        p.go(centre(&map, int(to)));
        let mut touches = Vec::new();
        for _ in 0..60 {
            touches.extend(p.update(1.0 / 60.0, &map));
        }
        let touches: Vec<_> = touches.iter().filter(|p| p[..2] == [5, 0xE6]).collect();
        assert_eq!(touches, [&map::touch(event(to) as u32)]);
        // Put back beside it, it can be touched again.
        p.walker.put(&map, centre(&map, int(from)));
        assert!(p.update(0.1, &map).is_empty());
        p.go(centre(&map, int(to)));
        let again: Vec<_> = (0..60).flat_map(|_| p.update(1.0 / 60.0, &map)).collect();
        assert!(again.contains(&map::touch(event(to) as u32)));
        // One who arrives there can stay.
        let mut p = Player::new(&map, at(to));
        assert!(p.update(0.1, &map).is_empty());
    }

    #[test]
    fn the_cell_under_the_mouse() {
        let map = Land::load(Path::new("../../data"), 10_023_000).unwrap().map;
        for goal in [(127, 95), (120, 90), (131, 100)] {
            let (x, z) = map.centre(goal);
            let (x, z) = (x + 10.0, z - 20.0);
            let point = Vec3::new(x, map.ground(x, z), z);
            let eye = point + Vec3::new(300.0, 1500.0, -900.0);
            let (cell, hit) = pick(&map, (127, 95), eye, (point - eye).normalize()).unwrap();
            assert_eq!(cell, goal);
            assert!(hit.distance(point) < 0.5);
        }
        let sky = pick(&map, (127, 95), Vec3::Y * 500.0, Vec3::Y);
        assert!(sky.is_none());
    }

    #[test]
    fn others_catch_up() {
        let map = Land::load(Path::new("../../data"), 10_015_000).unwrap().map;
        let mut w = Walker::new(&map, at((100, 100)));
        w.follow(w.at + Vec2::new(-660.0, 0.0), Some(Gait::Run), None);
        // Twice the way of a second takes half as long.
        for _ in 0..29 {
            assert!(w.gait.is_some());
            w.update(1.0 / 60.0, &map);
        }
        w.update(0.05, &map);
        assert!(w.gait.is_none() && w.at == w.target);
        assert_eq!(w.degrees, 90);
        assert_eq!(
            turned(Vec2::Y, std::f32::consts::FRAC_PI_2).round(),
            Vec2::X
        );
    }
}
