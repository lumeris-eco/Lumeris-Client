//! `effect/effect.spp`: trees of nodes with tracks that move, colour and sound them, 30 frames per second.
//!
//! From eco.exe: the file `0x9b77c0`, one effect `0x9b7a60` and `0x9bc6e0`, tracks of one kind on a node that become one
//! curve `0x9c2090`, their keys `0xcfd700`, reading a curve `0x9c1fb0`.

use crate::mrb::Name;
use crate::read::{floats, text, u32_at};
use crate::ssp::blob;

/// `0xba1820` and its neighbour, as the client rounds them.
pub const FRAME: f32 = 0.033_333_335;
const NODE: usize = 0x7C;

pub struct Node {
    /// A sprite (`.SPR`) or a model (`.TXT`), empty for one that only holds others or makes particles.
    pub file: Name,
    /// In seconds, like all times here.
    pub start: f32,
    pub end: f32,
    pub looped: bool,
    pub offset: [f32; 3],
    /// How it turns towards the camera, 0 to 6.
    pub facing: u32,
    /// Its offset turns with the parent.
    pub turned: bool,
    /// Goes on also where it cannot be seen.
    pub kept: bool,
    pub parent: Option<usize>,
    /// The first node after this one that is not below it.
    pub after: usize,
    pub tracks: Vec<Track>,
}

pub struct Track {
    pub start: f32,
    pub end: f32,
    pub what: What,
}

/// A value at a time. `on` is false where a track ends, which counts for those that do nothing in a gap.
#[derive(Debug, Clone, PartialEq)]
pub struct Key<T> {
    pub time: f32,
    pub on: bool,
    pub value: T,
}

/// Never empty.
pub struct Curve<T>(Vec<Key<T>>);

impl<T> Curve<T> {
    /// The keys before and after `time`, and how far it is from one to the other. The original takes the first key that is
    /// later, also where tracks overlap.
    pub fn at(&self, time: f32) -> (&Key<T>, &Key<T>, f32) {
        let keys = &self.0;
        match keys.iter().position(|k| k.time > time) {
            Some(0) => (&keys[0], &keys[0], 0.0),
            Some(i) => {
                let (a, b) = (&keys[i - 1], &keys[i]);
                (a, b, (time - a.time) / (b.time - a.time))
            }
            None => (&keys[keys.len() - 1], &keys[keys.len() - 1], 0.0),
        }
    }
}

pub enum What {
    /// Alpha, red, green, blue, and how much the alpha flickers.
    Color(Curve<[f32; 5]>),
    /// Radians about x, y, z, and how much each of them shakes.
    Rotation(Curve<[f32; 6]>),
    Size(Curve<Size>),
    Movement(Curve<[f32; 3]>),
    Sound(Sound),
    /// 0 up and down, 1 to the side, 2 both; then width and period in frames, up and to the side.
    Shake(Curve<(u32, [(f32, i32); 2])>),
    /// How far a sprite comes towards the eye.
    Pull(Curve<f32>),
    Flash(Curve<Flash>),
    Placement(Curve<Placement>),
    Flight(Curve<Flight>),
    /// How far, and from where to where: u, v.
    Uv(Curve<(f32, [f32; 2], [f32; 2])>),
    Filter(Curve<bool>),
    /// How many in a frame.
    Sparks(Curve<i32>, Box<Sparks>),
    Swarm(Curve<Amount>, Box<Swarm>),
    Trail(Box<Trail>),
}

#[derive(Clone)]
pub struct Size {
    pub part: f32,
    pub shake: f32,
    pub from: [f32; 3],
    pub to: [f32; 3],
}

pub struct Sound {
    pub id: u32,
    pub volume: f32,
    pub looped: bool,
    /// Up to where it is as loud as it gets, and from where it is not heard.
    pub range: [f32; 2],
    /// Seconds in which it gets loud at the start and soft at the end.
    pub fades: [f32; 2],
    /// Times its own speed, least and most.
    pub pitch: [f32; 2],
}

#[derive(Clone)]
pub struct Flash {
    pub alpha: f32,
    /// 0xRRGGBB
    pub color: u32,
    /// Nobody further away sees it, unless it is below 1.
    pub radius: f32,
}

#[derive(Clone)]
pub struct Placement {
    pub place: Place,
    /// How the pictures of a sprite go on (`0x9bc500`), and which one it is for 5.
    pub playback: u32,
    pub picture: i32,
}

/// `whom`: 1 a fixed vector, 2 the user, 3 the target. `part`: 0 feet, 1 head, 2 middle, 3 towards the other one, 4 a bone;
/// 5 is what flights have for 3: at the height of the feet (`0x97b080`).
#[derive(Clone)]
pub struct Place {
    pub whom: u32,
    pub part: u32,
    pub fixed: [f32; 3],
    pub bone: Name,
}

#[derive(Clone)]
pub struct Flight {
    pub part: f32,
    pub shake: f32,
    /// 0 target, 1 cell, 2 user.
    pub goal: u32,
    pub place: Place,
    pub offset: [f32; 3],
    /// By how much the goal can differ along each axis.
    pub spread: [f32; 3],
    /// How high it goes, and by how much that can differ.
    pub height: [f32; 2],
}

/// A track of kind 4.
pub struct Sparks {
    /// 0 point, 1 disc, 2 cylinder, 3 ball.
    pub shape: u32,
    pub radius: f32,
    pub height: f32,
    pub size: f32,
    /// Degrees in a frame, least and most.
    pub turn: [f32; 2],
    pub fall: f32,
    /// Units in a frame, least and most.
    pub speed: [[f32; 3]; 2],
    pub pull: [f32; 3],
    /// In frames, least and most.
    pub life: [i32; 2],
    /// 0xRRGGBB
    pub color: u32,
}

/// Kind 13: either the most, or anything between the least and that.
#[derive(Clone, Copy)]
pub struct Range {
    pub random: bool,
    pub most: f32,
    pub least: f32,
}

/// The same in whole numbers.
#[derive(Clone)]
pub struct Amount {
    pub random: bool,
    pub most: i32,
    pub least: i32,
}

impl Amount {
    /// How many it is, with nothing added to what chance gives (`0x9ba180`).
    pub fn draw(&self, chance: i32) -> i32 {
        match self.most.checked_sub(self.least) {
            Some(count) if self.random && count > 0 => chance % count,
            _ => self.most,
        }
    }
}

pub struct Swarm {
    /// 0 point, 1 and 2 ring, 3 sphere.
    pub shape: u32,
    /// What happens in the middle: it stays, or is gone.
    pub stops: bool,
    pub dies: bool,
    pub radius: Range,
    pub height: Range,
    pub size: Range,
    /// Frames.
    pub life: Amount,
    pub speed: Range,
    pub acceleration: Range,
    pub drag: Range,
    /// Frames before it moves.
    pub delay: Amount,
    /// Degrees in a frame.
    pub turn: Range,
    /// Of its size, at the start and the end.
    pub scale: [f32; 2],
    /// Alpha, red, green, blue at the start and the end.
    pub colors: [[f32; 4]; 2],
}

pub struct Trail {
    /// 0 between two bones, 1 a line that is as wide as `edges[0][0]` to each side.
    pub mode: u32,
    /// Seconds.
    pub life: f32,
    pub edges: [[f32; 3]; 2],
    pub bones: [Name; 2],
    pub alpha: f32,
    /// u and v of the first corner and of the last.
    pub part: [f32; 4],
    /// Alpha, red, green, blue of the front and the rear.
    pub colors: [[f32; 4]; 2],
    pub widening: f32,
    /// Alpha it loses in a frame once its life is over.
    pub fading: f32,
}

/// All effects.
pub struct Effects(Vec<u8>);

impl Effects {
    pub fn new(file: Vec<u8>) -> Self {
        Self(file)
    }

    /// The nodes, each before those below it. None if there is no such effect.
    pub fn effect(&self, number: u32) -> Option<Vec<Node>> {
        let b = blob(&self.0, usize::try_from(number).ok()?)?;
        let mut root = 0;
        // Blocks in front, of which nothing is needed (`0x9bd9b0`).
        loop {
            match u32_at(b, root)? {
                0 => break,
                size => root = root.checked_add(size as usize)?,
            }
        }
        let mut nodes = Vec::new();
        siblings(b, root + 4, None, &mut nodes)?;
        Some(nodes)
    }
}

/// A pointer in the file; 0 is none.
fn pointer(b: &[u8], at: usize) -> Option<Option<usize>> {
    u32_at(b, at).map(|p| Some(p as usize).filter(|&p| p != 0))
}

fn siblings(b: &[u8], first: usize, parent: Option<usize>, nodes: &mut Vec<Node>) -> Option<()> {
    let mut next = Some(first);
    while let Some(n) = next {
        // A file that points in circles.
        if nodes.len() > b.len() / NODE {
            return None;
        }
        let index = nodes.len();
        nodes.push(Node {
            file: pointer(b, n + 8)?.map_or(Some(Name::new()), |p| text(b, p))?,
            start: seconds(b, n + 0x10)?,
            end: seconds(b, n + 0x14)?,
            looped: u32_at(b, n + 0x18)? == 1,
            offset: floats(b, n + 0x2C)?,
            facing: u32_at(b, n + 0x5C)?,
            turned: u32_at(b, n + 0x68)? & 1 != 0,
            kept: u32_at(b, n + 0x68)? & 2 != 0,
            parent,
            after: 0,
            tracks: tracks(b, pointer(b, n + 0x78)?)?,
        });
        if let Some(child) = pointer(b, n + 0x70)? {
            siblings(b, child, Some(index), nodes)?;
        }
        nodes[index].after = nodes.len();
        next = pointer(b, n + 0x74)?;
    }
    Some(())
}

fn whole(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(|n| n as i32)
}

fn seconds(b: &[u8], at: usize) -> Option<f32> {
    whole(b, at).map(|frames| frames as f32 * FRAME)
}

fn float(b: &[u8], at: usize) -> Option<f32> {
    floats::<1>(b, at).map(|[f]| f)
}

fn tracks(b: &[u8], first: Option<usize>) -> Option<Vec<Track>> {
    let (mut all, mut next) = (Vec::new(), first);
    while let Some(t) = next {
        if all.len() > b.len() / 0x20 {
            return None;
        }
        all.push((u32_at(b, t + 0x24)?, t));
        next = pointer(b, t + 0x1C)?;
    }
    let mut tracks = Vec::new();
    for (i, &(kind, t)) in all.iter().enumerate() {
        // Those of the same kind are part of the first one, except sounds.
        if kind != 5 && all[..i].iter().any(|(other, _)| *other == kind) {
            continue;
        }
        let mut same: Vec<usize> = match kind {
            5 => vec![t],
            _ => all.iter().filter(|o| o.0 == kind).map(|o| o.1).collect(),
        };
        same.sort_by_key(|&t| whole(b, t + 0x10));
        let Some(what) = what(b, kind, t, &same)? else {
            continue;
        };
        let starts = same.iter().map(|&t| seconds(b, t + 0x10));
        let ends = same.iter().map(|&t| seconds(b, t + 0x14));
        tracks.push(Track {
            start: starts.reduce(|a, b| Some(a?.min(b?)))??,
            end: ends.reduce(|a, b| Some(a?.max(b?)))??,
            what,
        });
    }
    Some(tracks)
}

/// One key where each track starts and one where it ends.
fn curve<T>(
    b: &[u8],
    tracks: &[usize],
    value: impl Fn(usize, bool) -> Option<T>,
) -> Option<Curve<T>> {
    let mut keys = Vec::new();
    for &t in tracks {
        for (at, ends) in [(0x10, false), (0x14, true)] {
            keys.push(Key {
                time: seconds(b, t + at)?,
                on: !ends,
                value: value(t, ends)?,
            });
        }
    }
    Some(Curve(keys))
}

/// Inner None: nothing to do.
fn what(b: &[u8], kind: u32, first: usize, same: &[usize]) -> Option<Option<What>> {
    // The number at the start or the end of a track, which are next to each other.
    let either = |at: usize, ends: bool| float(b, if ends { at + 4 } else { at });
    let place = |t: usize, whom, part, bone| {
        Some(Place {
            whom,
            part: u32_at(b, t + part)?,
            fixed: floats(b, t + 0x38)?,
            bone: text(b, t + bone)?,
        })
    };
    let three = |t: usize, at: usize| floats::<3>(b, t + at);
    let count = |t: usize| (whole(b, t + 0x14)?).checked_sub(whole(b, t + 0x10)?);
    Some(Some(match kind {
        1 => What::Color(curve(b, same, |t, ends| {
            Some([
                either(t + 0x28, ends)?,
                either(t + 0x3C, ends)?,
                either(t + 0x4C, ends)?,
                either(t + 0x5C, ends)?,
                float(b, t + 0x34)?,
            ])
        })?),
        2 => What::Rotation(curve(b, same, |t, ends| {
            let (from, rate, [i, j, k]) = (three(t, 0x28)?, three(t, 0x34)?, three(t, 0x40)?);
            let length = if ends { count(t)? as f32 } else { 0.0 };
            let [x, y, z] = std::array::from_fn(|i| length * rate[i] + from[i]);
            Some([x, y, z, i, j, k])
        })?),
        3 => What::Size(curve(b, same, |t, ends| {
            Some(Size {
                part: either(t + 0x28, ends)?,
                shake: float(b, t + 0x34)?,
                from: three(t, 0x3C)?,
                to: three(t, 0x48)?,
            })
        })?),
        4 => What::Sparks(
            curve(b, same, |t, _| whole(b, t + 0x68))?,
            Box::new(sparks(b, first)?),
        ),
        5 => What::Sound(Sound {
            id: u32_at(b, first + 0x30)?,
            volume: float(b, first + 0x54)?,
            looped: u32_at(b, first + 0x34)? != 0,
            range: match u32_at(b, first + 0x2C)? {
                0 => [500.0, 10_000.0],
                _ => floats(b, first + 0x4C)?,
            },
            fades: [seconds(b, first + 0x44)?, seconds(b, first + 0x48)?],
            pitch: floats(b, first + 0x58)?,
        }),
        6 => {
            let mut keys = Vec::new();
            for &t in same {
                movement(b, t, count(t)?, &mut keys)?;
            }
            if keys.is_empty() {
                return Some(None);
            }
            What::Movement(Curve(keys))
        }
        7 => What::Shake(curve(b, same, |t, _| {
            let way = |at: usize| Some((float(b, t + at)?, whole(b, t + at + 4)?));
            Some((u32_at(b, t + 0x28)?, [way(0x2C)?, way(0x34)?]))
        })?),
        8 => What::Pull(curve(b, same, |t, _| match u32_at(b, t + 0x28)? {
            1 => float(b, t + 0x2C),
            _ => Some(0.0),
        })?),
        // The client works out the flicker of the alpha and then does not use it.
        9 => What::Flash(curve(b, same, |t, ends| {
            Some(Flash {
                alpha: either(t + 0x28, ends)?,
                color: u32_at(b, first + 0x3C)?,
                radius: float(b, first + 0x48)?,
            })
        })?),
        10 => What::Placement(curve(b, same, |t, _| {
            Some(Placement {
                place: place(t, u32_at(b, t + 0x28)?, 0x6C, 0x80)?,
                playback: u32_at(b, t + 0x2C)?,
                picture: whole(b, t + 0x30)?,
            })
        })?),
        12 => What::Flight(curve(b, same, |t, ends| {
            let goal = u32_at(b, t + 0x3C)?;
            let mut place = place(t, if goal == 2 { 2 } else { 3 }, 0x80, 0x94)?;
            if place.part == 3 {
                place.part = 5;
            }
            Some(Flight {
                part: either(t + 0x28, ends)?,
                shake: float(b, t + 0x34)?,
                goal,
                place,
                offset: three(t, 0x4C)?,
                spread: three(t, 0x58)?,
                height: floats(b, t + 0x74)?,
            })
        })?),
        13 => What::Swarm(
            curve(b, same, |t, _| amount(b, t + 0x68))?,
            Box::new(swarm(b, first)?),
        ),
        14 => What::Trail(Box::new(trail(b, first)?)),
        15 => What::Uv(curve(b, same, |t, ends| {
            let [u0, u1, v0, v1] = floats(b, t + 0x3C)?;
            Some((either(t + 0x28, ends)?, [u0, v0], [u1, v1]))
        })?),
        16 => What::Filter(curve(b, same, |t, _| Some(u32_at(b, t + 0x28)? == 1))?),
        _ => return Some(None),
    }))
}

/// `v` turned about z, then x, then y, as by D3DXMatrixRotationYawPitchRoll.
fn turn([x, y, z]: [f32; 3], [pitch, yaw, roll]: [f32; 3]) -> [f32; 3] {
    let about = |a: f32, b: f32, angle: f32| {
        let (sin, cos) = angle.sin_cos();
        (a * cos - b * sin, a * sin + b * cos)
    };
    let (x, y) = about(x, y, roll);
    let (y, z) = about(y, z, pitch);
    let (z, x) = about(z, x, yaw);
    [x, y, z]
}

/// One key for each frame (`0x9b9b60`).
fn movement(b: &[u8], t: usize, count: i32, keys: &mut Vec<Key<[f32; 3]>>) -> Option<()> {
    let [from, to] = [0x38, 0x44].map(|at| floats::<3>(b, t + at));
    let [angles, rates] = [0x50, 0x68].map(|at| floats::<3>(b, t + at));
    let (from, to, mut angles, rates) = (from?, to?, angles?, rates?);
    let (mut part, rate) = (float(b, t + 0x28)?, float(b, t + 0x34)?);
    let mut time = seconds(b, t + 0x10)?;
    // The longest effects have some thousand frames; a damaged file must not fill the memory.
    for i in 0..count.min(0xFFFF) {
        let there = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part);
        keys.push(Key {
            time,
            on: i < count - 1,
            value: turn(there, angles),
        });
        time += FRAME;
        part += rate;
        (0..3).for_each(|i| angles[i] += rates[i]);
    }
    Some(())
}

fn sparks(b: &[u8], t: usize) -> Option<Sparks> {
    let [radius, height, size, slow, fast, fall] = floats(b, t + 0x2C)?;
    Some(Sparks {
        shape: u32_at(b, t + 0x28)?,
        radius,
        height,
        size,
        turn: [slow, fast],
        fall,
        speed: [floats(b, t + 0x44)?, floats(b, t + 0x50)?],
        pull: floats(b, t + 0x5C)?,
        life: [whole(b, t + 0x6C)?, whole(b, t + 0x70)?],
        color: u32_at(b, t + 0x74)?,
    })
}

fn amount(b: &[u8], at: usize) -> Option<Amount> {
    Some(Amount {
        random: u32_at(b, at)? != 0,
        most: whole(b, at + 4)?,
        least: whole(b, at + 8)?,
    })
}

fn swarm(b: &[u8], t: usize) -> Option<Swarm> {
    let range = |at: usize| {
        let [most, least] = floats(b, t + at + 4)?;
        let random = u32_at(b, t + at)? != 0;
        Some(Range {
            random,
            most,
            least,
        })
    };
    Some(Swarm {
        shape: u32_at(b, t + 0x28)?,
        stops: u32_at(b, t + 0x30)? == 1,
        dies: u32_at(b, t + 0x34)? == 1,
        radius: range(0x38)?,
        height: range(0x44)?,
        size: range(0x50)?,
        life: amount(b, t + 0x5C)?,
        speed: Range {
            random: u32_at(b, t + 0x74)? != 0,
            most: float(b, t + 0x78)?,
            least: float(b, t + 0x84)?,
        },
        acceleration: range(0x90)?,
        drag: range(0x9C)?,
        delay: amount(b, t + 0xB4)?,
        turn: range(0xC0)?,
        scale: floats(b, t + 0xCC)?,
        colors: colors(b, t + 0xD4)?,
    })
}

/// Two times alpha, red, green and blue.
fn colors(b: &[u8], at: usize) -> Option<[[f32; 4]; 2]> {
    let mut colors = [[0.0; 4]; 2];
    for (i, part) in colors.as_flattened_mut().iter_mut().enumerate() {
        *part = whole(b, at + i * 4)? as f32;
    }
    Some(colors)
}

fn trail(b: &[u8], t: usize) -> Option<Trail> {
    let [width, height, x0, y0, x1, y1] = {
        let mut all = [0.0; 6];
        for (i, n) in all.iter_mut().enumerate() {
            *n = whole(b, t + 0x8E + i * 4)? as f32;
        }
        all
    };
    let across = |x: f32, size: f32| {
        if size > 1.0 {
            (x - 1.0) / (size - 1.0)
        } else {
            0.0
        }
    };
    Some(Trail {
        mode: u32_at(b, t + 0x28)?,
        life: seconds(b, t + 0x2C)?,
        edges: [floats(b, t + 0x30)?, floats(b, t + 0x3C)?],
        bones: [text(b, t + 0x48)?, text(b, t + 0x69)?],
        alpha: float(b, t + 0x8A)?,
        part: [
            across(x0, width),
            across(y0, height),
            across(x1, width),
            across(y1, height),
        ],
        colors: colors(b, t + 0xA6)?,
        widening: float(b, t + 0xC6)?,
        fading: float(b, t + 0xCA)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effects() -> Effects {
        Effects::new(std::fs::read("../../data/effect/effect.spp").unwrap())
    }

    #[test]
    fn every_effect_can_be_read() {
        let effects = effects();
        let all: Vec<_> = (0..0x8000).filter_map(|n| effects.effect(n)).collect();
        let nodes = all.iter().flatten();
        assert_eq!((all.len(), nodes.clone().count()), (2935, 28_998));
        for nodes in &all {
            assert_eq!(nodes[0].after, nodes.len());
            assert!(nodes[1..].iter().all(|n| n.parent.is_some()));
        }
        let tracks = nodes.flat_map(|n| &n.tracks);
        let of = |what: fn(&What) -> bool| tracks.clone().filter(|t| what(&t.what)).count();
        assert_eq!(of(|w| matches!(w, What::Sound(_))), 1635);
        assert_eq!(of(|w| matches!(w, What::Trail(_))), 101);
        let swarms = tracks.clone().filter_map(|t| match &t.what {
            What::Swarm(_, swarm) => Some(swarm),
            _ => None,
        });
        assert_eq!(swarms.clone().map(|s| s.life.most).max(), Some(100));
        assert!(swarms.clone().all(|s| (0..=50).contains(&s.delay.most)));
        // Two tracks become one curve.
        assert!(of(|w| matches!(w, What::Color(_))) < 29_991 - 9_957);
    }

    #[test]
    fn a_warp() {
        let warp = effects().effect(9003).unwrap();
        assert!(warp[0].looped && warp[0].end == 4.0);
        let files: Vec<_> = warp.iter().map(|n| n.file.as_slice()).collect();
        assert_eq!(
            files,
            [
                &b""[..],
                b"9003a.txt",
                b"9003c.txt",
                b"9003d.txt",
                b"s014.spr"
            ]
        );
        let What::Rotation(turn) = &warp[2].tracks[0].what else {
            panic!("rotation");
        };
        let (a, b, part) = turn.at(1.0);
        let y = a.value[1] + (b.value[1] - a.value[1]) * part;
        assert!((y + 30.0 * 0.078_54).abs() < 0.01, "{y}");
        let What::Sparks(count, sparks) = &warp[4].tracks[0].what else {
            panic!("sparks");
        };
        assert_eq!((count.at(1.0).0.value, sparks.life), (1, [10, 15]));
        assert_eq!(
            (sparks.shape, sparks.radius, sparks.height),
            (2, 25.0, 200.0)
        );
        assert_eq!(sparks.speed, [[-3.0, 1.0, -3.0], [3.0, 3.0, 3.0]]);
    }

    #[test]
    fn a_quarter_turn_about_each_axis() {
        let quarter = std::f32::consts::FRAC_PI_2;
        // Left-handed: from z towards x, from y towards z, from x towards y.
        let turned = [
            turn([0.0, 0.0, 1.0], [0.0, quarter, 0.0]),
            turn([0.0, 1.0, 0.0], [quarter, 0.0, 0.0]),
            turn([1.0, 0.0, 0.0], [0.0, 0.0, quarter]),
        ];
        let wanted = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];
        let near = |(a, b): (&f32, &f32)| (a - b).abs() < 1e-6;
        assert!(
            turned
                .as_flattened()
                .iter()
                .zip(wanted.as_flattened())
                .all(near)
        );
    }

    #[test]
    fn amounts() {
        let amount = |random, most, least| Amount {
            random,
            most,
            least,
        };
        assert_eq!(amount(false, 7, 2).draw(9), 7);
        assert_eq!(amount(true, 7, 2).draw(9), 4);
        assert_eq!(amount(true, 2, 7).draw(9), 2);
    }

    #[test]
    fn keys_before_between_and_after() {
        let key = |time, value| Key {
            time,
            on: true,
            value,
        };
        let curve = Curve(vec![key(1.0, 5), key(2.0, 6), key(4.0, 7)]);
        let at = |time| {
            let (a, b, part) = curve.at(time);
            (a.value, b.value, part)
        };
        assert_eq!(at(0.0), (5, 5, 0.0));
        assert_eq!(at(3.0), (6, 7, 0.5));
        assert_eq!(at(9.0), (7, 7, 0.0));
    }

    #[test]
    fn damaged_files_do_no_harm() {
        let file = std::fs::read("../../data/effect/effect.spp").unwrap();
        let start = u32_at(&file, 9905 * 4).unwrap() as usize;
        let size = crate::read::u16_at(&file, 0x20000 + 9905 * 2).unwrap();
        for at in (0..usize::from(size) - 4).step_by(4) {
            let mut bad = file[..0x30000].to_vec();
            bad.extend(&file[start..start + usize::from(size)]);
            bad[9905 * 4..][..4].copy_from_slice(&0x30000u32.to_le_bytes());
            bad[0x30000 + at..][..4].copy_from_slice(&[4, 0xFF, 0, 0x7F]);
            let _ = Effects::new(bad).effect(9905);
        }
    }
}
