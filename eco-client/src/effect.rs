//! Plays the effects of `effect/effect.spp`: trees of nodes that hang on someone or stand somewhere, each with its own
//! clock.
//!
//! From eco.exe: starting `0x99ef70`, `0x99ef10`, `0x99efc0`, stopping `0x9a0bc0` and `0x9a0cb0`, order of a frame
//! `0x9a0170`, one effect `0x9bcda0`, its place `0x97a5d0`, tracks `0x9bcd20` with `0x9ba430`, `0x9ba5c0`, `0x9ba4e0`,
//! `0x9ba820`, `0x9bab60`, `0x9bac20`, `0x9bade0`, `0x9bae60`, `0x9baf90`, `0x9bb0f0`, `0x9bb2b0` and `0x9bb340`, places
//! `0x97a920` and `0x97b080`, pictures `0x9bc500`, drawing `0x9a0d00`, `0x9bf1e0`, `0x9bfb80` and `0x9c1290`.

use crate::actor::Actor;
use crate::character::{Archives, need, wrap};
use crate::loading::random;
use crate::net::invalid;
use crate::scenery::{Model, movement};
use crate::sound::Level;
use crate::spark::{Air, Owner, Source, between};
use crate::trains::Trains;
use crate::walk::Walker;
use eco_assets::anim::Clip;
use eco_assets::archive::Archive;
use eco_assets::effect::{Curve, FRAME, Node, Place, What};
use eco_assets::map::Map;
use eco_assets::spr::{Sprite, parse_sprite};
use eco_assets::tex::Texture;
use eco_render::effect::{Corner, Look, Picture, Quad};
use eco_render::pose::Pose;
use eco_render::{Drawable, Renderer};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::Path;
use std::rc::Rc;

/// Groups for [`Effects::stop_of`].
pub const GENERAL: u32 = 1;
pub const MOTION: u32 = 2;
/// Of a skill. Those of casting it have both.
pub const SKILL: u32 = 4;
pub const CASTING: u32 = 8;
pub const CURSOR: u32 = 0x10;
/// It belongs to a model.
pub const MODEL: u32 = 0x40;

/// Up to here someone is towards the other one (`0x97a920`).
const TOWARDS: f32 = 50.0;
/// How far a sprite comes towards the eye if no track says something else.
const PULL: f32 = 50.0;

/// Everything of an effect that is read from files.
pub struct Art {
    pub nodes: Vec<Node>,
    /// By node.
    shapes: Vec<Shape>,
}

enum Shape {
    Nothing,
    Sprite(Sprite),
    Model(Box<Model>),
}

/// What effects are read from.
pub struct Files {
    effects: eco_assets::effect::Effects,
    sprites: Archive,
}

impl Files {
    pub fn open(data: &Path) -> std::io::Result<Self> {
        Ok(Self {
            effects: eco_assets::effect::Effects::new(std::fs::read(
                data.join("effect/effect.spp"),
            )?),
            sprites: Archive::open(&data.join("effect/effect"))?,
        })
    }

    /// None if there is no such effect. Parts that cannot be read are left out.
    pub fn load(&mut self, archives: &mut Archives, number: u32) -> Option<Art> {
        let nodes = self.effects.effect(number)?;
        let mut shape = |file: &[u8]| {
            if file.is_empty() {
                return Ok(Shape::Nothing);
            }
            if file.to_ascii_lowercase().ends_with(b".spr") {
                let bytes = need(std::slice::from_mut(&mut self.sprites), file)?;
                let sprite = parse_sprite(&bytes).filter(|s| !s.pictures.is_empty());
                return Ok(Shape::Sprite(sprite.ok_or_else(|| invalid("rusak"))?));
            }
            let mut model: Model = archives.load(&String::from_utf8_lossy(file), 0)?.into();
            // The file is always played (`0x9bdc80`), so its bones leave the bind pose even if nothing moves them.
            model.clip.get_or_insert_with(Clip::empty);
            Ok::<_, std::io::Error>(Shape::Model(Box::new(model)))
        };
        let shapes = nodes.iter().map(|node| {
            shape(&node.file).unwrap_or_else(|e| {
                let file = String::from_utf8_lossy(&node.file);
                eprintln!("Bagian {file} dari efek {number} dilewati: {e}");
                Shape::Nothing
            })
        });
        let shapes = shapes.collect();
        Some(Art { nodes, shapes })
    }
}

/// An effect with its pictures on the GPU.
pub struct Ready {
    pub art: Art,
    /// By node.
    pictures: Vec<Vec<Picture>>,
}

/// What to start: on someone, from one to another, on a cell, or anywhere.
#[derive(Clone)]
pub struct Start {
    pub number: u32,
    /// Whose effect it is, and who it is for.
    pub user: Option<u32>,
    pub target: Option<u32>,
    /// The socket of the part of the target that it follows, empty for the whole.
    pub part: Vec<u8>,
    pub cell: Option<(i32, i32)>,
    /// Where it stands without a cell or a target.
    pub at: Vec3,
    pub yaw: f32,
    pub scale: f32,
    pub flags: u32,
    /// Seconds until it begins.
    pub delay: f32,
    /// Above where it would be on a cell, and where placements on someone put it.
    pub height: f32,
    pub speed: f32,
    pub volume: f32,
    /// Starts over at its end, whatever its file says.
    pub looped: Option<bool>,
}

impl Start {
    fn new(number: u32, flags: u32) -> Self {
        Self {
            number,
            user: None,
            target: None,
            part: Vec::new(),
            cell: None,
            at: Vec3::ZERO,
            yaw: 0.0,
            scale: 1.0,
            flags,
            delay: 0.0,
            height: 0.0,
            speed: 1.0,
            volume: 1.0,
            looped: None,
        }
    }

    /// Follows someone.
    pub fn on(number: u32, actor: u32, flags: u32) -> Self {
        Self::between(number, actor, actor, flags)
    }

    /// From `user` to `target`, which it follows.
    pub fn between(number: u32, user: u32, target: u32, flags: u32) -> Self {
        Self {
            user: Some(user),
            target: Some(target),
            ..Self::new(number, flags)
        }
    }

    pub fn on_cell(number: u32, cell: (i32, i32), flags: u32) -> Self {
        Self {
            cell: Some(cell),
            ..Self::new(number, flags)
        }
    }

    pub fn at(number: u32, at: Vec3, flags: u32) -> Self {
        Self {
            at,
            ..Self::new(number, flags)
        }
    }
}

/// Who is where in a map.
pub struct World<'a> {
    pub map: &'a Map,
    pub own: (u32, &'a Walker, &'a Actor),
    pub others: &'a BTreeMap<u32, (Walker, Actor)>,
    pub trains: &'a Trains,
    /// What the camera looks at, which is where one hears from.
    pub ear: Vec3,
    /// To the right in the picture.
    pub right: Vec3,
}

/// Where someone stands.
struct Stand {
    position: Vec3,
    yaw: f32,
    scale: f32,
}

impl World<'_> {
    fn actor(&self, id: u32) -> Option<(&Walker, &Actor)> {
        if id == self.own.0 {
            return Some((self.own.1, self.own.2));
        }
        self.others.get(&id).map(|(walker, actor)| (walker, actor))
    }

    fn stand(&self, id: u32, part: &[u8]) -> Option<Stand> {
        if let Some((position, turned)) = self.trains.place(id) {
            return Some(Stand {
                position,
                yaw: turned.to_euler(glam::EulerRot::YXZ).0,
                scale: 1.0,
            });
        }
        let (walker, actor) = self.actor(id)?;
        let (mut position, mut rotation) = (walker.position(self.map), walker.rotation());
        if !part.is_empty() {
            let at = actor.bone(position, rotation, part)?;
            (_, rotation, position) = at.to_scale_rotation_translation();
        }
        Some(Stand {
            position,
            yaw: rotation.to_euler(glam::EulerRot::YXZ).0,
            scale: actor.scale,
        })
    }

    /// A place on someone, and how the bone there is turned.
    fn part(&self, id: u32, other: Option<u32>, place: &Place) -> Option<(Vec3, Option<Quat>)> {
        if let Some((at, _)) = self.trains.place(id) {
            let bone = self.trains.socket(id, &place.bone);
            let bone = bone.map(|b| b.to_scale_rotation_translation());
            return Some(bone.map_or((at, None), |(_, turned, at)| (at, Some(turned))));
        }
        let (walker, actor) = self.actor(id)?;
        let feet = walker.position(self.map);
        let middle = |(centre, _): (f32, f32)| feet.y + centre;
        let at = match place.part {
            0 => feet,
            // Without a box they stay at the feet.
            1 => match actor.trunk() {
                Some((centre, height)) => feet.with_y(middle((centre, 0.0)) + height * 0.5),
                None => feet,
            },
            2 => feet.with_y(actor.trunk().map_or(feet.y, middle)),
            3 => {
                let other = other.and_then(|other| self.stand(other, b""));
                let way = other.map_or(Vec3::ZERO, |o| o.position - feet);
                let way = way.normalize_or_zero() * TOWARDS;
                feet + way.with_y(actor.trunk().map_or(way.y, |t| middle(t) - feet.y))
            }
            5 => {
                let other = other.and_then(|other| self.stand(other, b""));
                let way = other.map_or(Vec3::ZERO, |o| o.position - feet);
                feet + way.normalize_or_zero() * TOWARDS
            }
            _ => {
                let bone = actor.bone(feet, walker.rotation(), &place.bone)?;
                let (_, turned, at) = bone.to_scale_rotation_translation();
                return Some((at, Some(turned)));
            }
        };
        Some((at, None))
    }

    /// The middle of a cell on the ground (`0x97a5d0`).
    pub fn cell(&self, cell: (i32, i32)) -> Vec3 {
        let (x, z) = self.map.centre(cell);
        Vec3::new(x, self.map.ground(x, z), z)
    }
}

/// A sound that is on now.
pub struct Tone {
    /// The effect, the node, the track, and how often the node has started over.
    pub key: (u32, usize, usize, u32),
    pub id: u32,
    pub looped: bool,
    /// Times its own speed.
    pub pitch: f32,
    pub level: Level,
}

/// What a node is like now. All of it but the place stays when a track ends, until the node starts over.
#[derive(Clone)]
struct State {
    time: f32,
    /// By track: when it last did something.
    last: Vec<f32>,
    /// Of its pictures, and how they go on.
    clock: f32,
    playback: u32,
    picture: i32,
    /// A placement has begun, which goes on until there is a gap.
    placed: bool,
    /// Red, green, blue, alpha.
    color: [f32; 4],
    size: Vec3,
    rotation: Vec3,
    pull: f32,
    uv: [f32; 2],
    wraps: bool,
    smooth: bool,

    /// How often it has started over.
    round: u32,
    visible: bool,
    /// Out of sight, while everything else goes on.
    hidden: bool,
    at: Vec3,
    /// What the yaw turns it about.
    origin: Vec3,
    yaw: f32,
    /// How far it has flown.
    shift: Vec3,
    bone: Quat,
    /// From the nodes above it.
    turned: Quat,
}

impl State {
    fn new(node: &Node, time: f32) -> Self {
        Self {
            time,
            last: vec![0.0; node.tracks.len()],
            clock: time,
            playback: 0,
            picture: 0,
            placed: false,
            color: [1.0; 4],
            size: Vec3::ONE,
            rotation: Vec3::ZERO,
            pull: PULL,
            uv: [0.0; 2],
            wraps: false,
            smooth: false,
            round: 0,
            visible: false,
            hidden: false,
            at: Vec3::ZERO,
            origin: Vec3::ZERO,
            yaw: 0.0,
            shift: Vec3::ZERO,
            bone: Quat::IDENTITY,
            turned: Quat::IDENTITY,
        }
    }

    /// Yaw about the origin.
    fn seen_at(&self) -> Vec3 {
        self.origin + Quat::from_rotation_y(self.yaw) * (self.at - self.origin)
    }
}

/// D3DXMatrixRotationYawPitchRoll.
fn turn(yaw: f32, pitch: f32, roll: f32) -> Quat {
    Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, roll)
}

/// `value`, or less by up to twice `by` (`0x9c2780`).
pub fn shake(value: f32, by: f32) -> f32 {
    let steps = (by * 1000.0) as i32;
    if steps == 0 {
        return value;
    }
    let less = random(0x100) as u32 % steps.unsigned_abs().saturating_mul(2);
    value - less as f32 * 0.001
}

fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// A curve whose values are numbers, at `time`.
fn read<const N: usize>(curve: &Curve<[f32; N]>, time: f32) -> [f32; N] {
    let (a, b, part) = curve.at(time);
    std::array::from_fn(|i| mix(a.value[i], b.value[i], part))
}

/// Which frame of `length` a sprite is at after `time` seconds (`0x9bc500`).
fn frame(playback: u32, time: f32, picture: i32, length: u32) -> u32 {
    let last = length.saturating_sub(1);
    let passed = (time.max(0.0) / FRAME) as u32;
    match playback {
        1 => passed.min(last),
        // The first picture is there for two frames once it comes back.
        2 => match passed % (last * 2 + 1) {
            there if there <= last => there,
            back => last * 2 - back,
        },
        3 => last - passed % length.max(1),
        4 => last.saturating_sub(passed),
        5 => picture.max(0) as u32,
        _ => passed,
    }
}

/// What effects do besides being there.
#[derive(Default)]
struct Deeds {
    air: Air,
    tones: Vec<Tone>,
    /// Of the camera: to the right and up.
    shake: Vec2,
    flash: Option<[f32; 4]>,
}

struct Running {
    start: Start,
    /// None until it is loaded; its clocks wait for that.
    ready: Option<Rc<Ready>>,
    states: Vec<State>,
    /// By node and track: what is left to chance once until the node starts over.
    chance: Vec<Vec<[f32; 4]>>,
    /// By node.
    drawables: Vec<Vec<Drawable>>,
    at: Vec3,
    yaw: f32,
    scale: f32,
    done: bool,
    /// So far out of sight that it makes no particles.
    culled: bool,
}

fn chance(what: &What) -> [f32; 4] {
    match what {
        What::Flight(curve) => {
            let flight = &curve.at(0.0).0.value;
            let [x, y, z] = flight.spread.map(|far| between([-far, far], 1.0));
            let [height, more] = flight.height;
            [x, y, z, height + between([-more, more], 1.0)]
        }
        What::Swarm(..) => [random(0x8000) as f32, 0.0, 0.0, 0.0],
        What::Sound(sound) => [between(sound.pitch, 100.0), 0.0, 0.0, 0.0],
        _ => [0.0; 4],
    }
}

/// By track, each time that the node begins (`0x9bd9f0`).
fn chances(node: &Node) -> Vec<[f32; 4]> {
    node.tracks.iter().map(|t| chance(&t.what)).collect()
}

impl Running {
    fn begin(&mut self, ready: Rc<Ready>) {
        let art = &ready.art;
        self.states = art.nodes.iter().map(|n| State::new(n, 0.0)).collect();
        self.chance = art.nodes.iter().map(chances).collect();
        self.ready = Some(ready);
    }

    /// Where the whole effect is.
    fn stand(&mut self, world: &World) {
        let start = &self.start;
        if let Some(cell) = start.cell {
            self.at = world.cell(cell) + Vec3::Y * start.height;
        // Once someone is gone it stays. Above someone only the placements put it.
        } else if let Some(stand) = start.target.and_then(|t| world.stand(t, &start.part)) {
            (self.at, self.yaw) = (stand.position, stand.yaw);
            if start.flags & MODEL != 0 {
                self.scale = stand.scale;
            }
        }
    }

    fn update(
        &mut self,
        handle: u32,
        dt: f32,
        (world, view): (&World, Option<Mat4>),
        deeds: &mut Deeds,
    ) {
        let Some(ready) = self.ready.clone() else {
            return;
        };
        if self.start.delay > 0.0 {
            self.start.delay -= dt * self.start.speed;
            if self.start.delay > 0.0 {
                return;
            }
        }
        self.stand(world);
        let nodes = &ready.art.nodes;
        if let (Some(root), Some(state)) = (nodes.first(), self.states.first()) {
            // Where the last frame has left it, if there was one (`0x9bcae0`).
            let at = if state.time > 0.0 { state.at } else { self.at };
            let bound = self.start.flags & 0x3B0 == 0 && !root.kept;
            self.culled = bound && view.is_some_and(|view| outside(view, at));
        }
        for (i, node) in nodes.iter().enumerate() {
            let parent = node.parent.map(|p| self.states[p].clone());
            let (at, origin, yaw, turned) = match &parent {
                Some(p) => (p.at, p.origin, p.yaw, p.turned),
                None => (self.at, self.at, self.yaw, Quat::IDENTITY),
            };
            let bone = parent.as_ref().map_or(Quat::IDENTITY, |p| p.bone);
            let place = |state: &mut State| {
                (state.at, state.origin, state.yaw) = (at, origin, yaw);
                (state.bone, state.shift) = (bone, Vec3::ZERO);
            };
            place(&mut self.states[i]);
            let time = self.states[i].time;
            if time >= node.start {
                if time >= node.end {
                    self.run((handle, i), &ready, world, deeds);
                    let looped = self.start.looped.filter(|_| i == 0);
                    if looped.unwrap_or(node.looped) {
                        let time = match node.end > 0.001 {
                            true => time % node.end,
                            false => 0.0,
                        };
                        for (j, node) in nodes.iter().enumerate().take(node.after).skip(i) {
                            self.states[j] = State {
                                round: self.states[j].round.wrapping_add(1),
                                ..State::new(node, time)
                            };
                            self.chance[j] = chances(node);
                        }
                        place(&mut self.states[i]);
                    } else if i == 0 {
                        self.done = true;
                    }
                }
                self.run((handle, i), &ready, world, deeds);
            }
            let state = &mut self.states[i];
            let makes =
                |what: &What| matches!(what, What::Sparks(..) | What::Swarm(..) | What::Trail(_));
            state.visible = (node.start..node.end).contains(&state.time)
                && !node.tracks.iter().any(|t| makes(&t.what));
            state.at += Vec3::from(node.offset);
            state.turned = Quat::IDENTITY;
            if let Some(p) = parent.filter(|_| node.facing == 6 || node.turned) {
                let turned = turned * turn(p.rotation.y, p.rotation.x, p.rotation.z);
                if node.turned {
                    let about = p.at + state.shift;
                    state.at = about + turned * (state.at - about);
                }
                if node.facing == 6 {
                    state.turned = turned;
                }
            }
        }
        // Only now (`0x9bcc40`), so that everything has been at its very start once.
        let dt = dt * self.start.speed;
        for state in &mut self.states {
            state.time += dt;
            if state.visible {
                state.clock += dt;
            }
        }
    }

    /// The tracks of a node, as far as their time has come.
    fn run(&mut self, owner: Owner, ready: &Rc<Ready>, world: &World, deeds: &mut Deeds) {
        let node = &ready.art.nodes[owner.1];
        for (k, track) in node.tracks.iter().enumerate() {
            let state = &self.states[owner.1];
            let last = state.last[k];
            if track.start <= state.time
                && last < track.end
                && self.act(owner, k, ready, world, deeds)
            {
                let state = &mut self.states[owner.1];
                state.last[k] = state.time;
            }
        }
    }

    /// False if it has to wait longer.
    fn act(
        &mut self,
        owner: Owner,
        k: usize,
        ready: &Rc<Ready>,
        world: &World,
        deeds: &mut Deeds,
    ) -> bool {
        let node = &ready.art.nodes[owner.1];
        let track = &node.tracks[k];
        let chance = self.chance[owner.1][k];
        let state = &mut self.states[owner.1];
        let time = state.time;
        let source = |at| Source {
            owner,
            art: ready,
            at,
            origin: state.origin,
            yaw: self.yaw,
        };
        // The frames since it last made some.
        let frames = (time - track.start.max(state.last[k])) * 30.0;
        match &track.what {
            What::Color(curve) => {
                let [a, r, g, b, _] = read(curve, time);
                let alpha = shake(a, curve.at(time).0.value[4]);
                state.color = [r, g, b, alpha.clamp(0.0, 1.0)];
            }
            What::Rotation(curve) => {
                let [x, y, z, ..] = read(curve, time);
                let [.., i, j, k] = curve.at(time).0.value;
                state.rotation = Vec3::new(shake(x, i), shake(y, j), shake(z, k));
            }
            What::Size(curve) => {
                let (a, b, part) = curve.at(time);
                let (a, b) = (&a.value, &b.value);
                let far = shake(mix(a.part, b.part, part), a.shake).clamp(0.0, 1.0);
                let from = Vec3::from(a.from).lerp(b.from.into(), part);
                let to = Vec3::from(a.to).lerp(b.to.into(), part);
                state.size = from.lerp(to, far);
            }
            What::Movement(curve) => state.at += Vec3::from(read(curve, time)),
            What::Pull(curve) => {
                let key = curve.at(time).0;
                state.pull = if key.on { key.value } else { PULL };
            }
            What::Uv(curve) => {
                let (a, b, part) = curve.at(time);
                let far = mix(a.value.0, b.value.0, part).clamp(0.0, 1.0);
                state.uv = std::array::from_fn(|i| mix(a.value.1[i], a.value.2[i], far));
                state.wraps = true;
            }
            What::Filter(curve) => state.smooth = curve.at(time).0.value,
            What::Sound(sound) => {
                if time >= track.end {
                    return true;
                }
                let [rise, fall] = sound.fades;
                let (since, left) = (time - track.start, track.end - time);
                let part = match () {
                    _ if since < rise => since / rise,
                    _ if left < fall => left / fall,
                    _ => 1.0,
                };
                let [near, end] = sound.range;
                // Both the client's own way of getting softer and that of DirectSound.
                let mut level = Level::away(state.seen_at() - world.ear, world.right, near, end);
                level.own = (level.own * sound.volume * part * self.start.volume).min(1.0);
                deeds.tones.push(Tone {
                    key: (
                        owner.0,
                        owner.1,
                        k,
                        if sound.looped { 0 } else { state.round },
                    ),
                    id: sound.id,
                    looped: sound.looped,
                    pitch: chance[0],
                    level,
                });
            }
            What::Shake(curve) => {
                let key = curve.at(time).0;
                deeds.shake = Vec2::ZERO;
                if key.on {
                    let left = track.end - time;
                    let count = (left / FRAME) as i32;
                    let part = left / (track.end - track.start) * 1.2;
                    let (kind, ways) = key.value;
                    let [up, side] = ways.map(|(width, period)| {
                        let period = period.max(1);
                        let angle = (count % period) * (360 / period);
                        (angle as f32).to_radians().cos() * width * part
                    });
                    deeds.shake = Vec2::new(
                        if kind == 0 { 0.0 } else { side },
                        if kind == 1 { 0.0 } else { up },
                    );
                }
            }
            What::Flash(curve) => {
                let (a, b, part) = curve.at(time);
                let radius = a.value.radius;
                let near =
                    radius < 1.0 || world.own.1.position(world.map).distance(state.at) <= radius;
                if near {
                    let alpha = mix(a.value.alpha, b.value.alpha, part).clamp(0.0, 1.0);
                    let [_, r, g, b] = a.value.color.to_be_bytes().map(|c| f32::from(c) / 255.0);
                    deeds.flash = Some([r, g, b, alpha]);
                }
            }
            What::Placement(curve) => {
                let key = curve.at(time).0;
                let begins = key.on && !state.placed;
                state.placed = key.on;
                if !key.on {
                    return true;
                }
                if begins {
                    (state.playback, state.picture) = (key.value.playback, key.value.picture);
                    state.clock = 0.0;
                }
                let place = &key.value.place;
                if let Some((at, turned)) = reach(&self.start, world, place) {
                    (state.at, state.origin) = (at, at);
                    state.at.y += self.start.height;
                    if let Some(turned) = turned {
                        (state.bone, state.yaw) = (turned, 0.0);
                    }
                }
            }
            What::Flight(curve) => {
                let (a, b, part) = curve.at(time);
                let flight = &a.value;
                let goal = match (flight.goal, self.start.cell) {
                    (1, Some(cell)) => Some(world.cell(cell) + Vec3::Y * self.start.height),
                    (1, None) => None,
                    _ => reach(&self.start, world, &flight.place).map(|(at, _)| at),
                };
                let goal = goal.unwrap_or(state.at);
                let [x, y, z, height] = chance;
                let aim = goal + Vec3::from(flight.offset) + Vec3::new(x, y, z);
                let far = shake(mix(flight.part, b.value.part, part), flight.shake);
                let way = (aim - state.at) * far;
                state.at += way;
                state.shift += way;
                state.origin = state.at;
                let left = aim - state.at;
                // As someone who looks there (`0x96cec0`).
                state.yaw = -FRAC_PI_2 - left.z.atan2(left.x);
                state.at.y += (far * PI).sin() * height;
            }
            What::Sparks(curve, sparks) => {
                let count = (frames * curve.at(time).0.value as f32) as i32;
                if count < 1 || self.culled {
                    return count > 0;
                }
                let at = state.at + Vec3::from(node.offset);
                deeds.air.sparks(count as usize, sparks, &source(at));
            }
            What::Swarm(curve, swarm) => {
                let amount = curve.at(time).0.value.draw(chance[0] as i32);
                let count = (frames * amount as f32) as i32;
                if count < 1 || self.culled {
                    return count > 0;
                }
                let at = state.at + Vec3::from(node.offset);
                deeds.air.swarm(count as usize, swarm, &source(at));
            }
            What::Trail(trail) => {
                if time >= track.end {
                    return true;
                }
                let bone = |name: &[u8]| {
                    // `0` is the node itself.
                    if name.starts_with(b"0") {
                        return Some((state.at, None));
                    }
                    let place = Place {
                        whom: 2,
                        part: 4,
                        fixed: [0.0; 3],
                        bone: name.to_vec(),
                    };
                    find(&self.start, world, &place)
                };
                let end = |i: usize| {
                    let (at, turned) = bone(&trail.bones[i])?;
                    Some(at + turned.unwrap_or(Quat::IDENTITY) * Vec3::from(trail.edges[i]))
                };
                let ends = match trail.mode {
                    0 => end(0).zip(end(1)).map(|(a, b)| [a, b]),
                    _ if trail.bones[0].starts_with(b"0") => Some([state.at; 2]),
                    _ => end(0).map(|at| [at; 2]),
                };
                if let Some(ends) = ends {
                    deeds.air.trail(k, trail, &source(state.at), ends);
                }
            }
        }
        true
    }
}

/// Whether a place is more than 5 cells outside what the camera sees (`0x9bcae0`).
fn outside(view: Mat4, at: Vec3) -> bool {
    let [x, y, z, w] = view.transpose().to_cols_array_2d().map(Vec4::from);
    [w + x, w - x, w + y, w - y, z, w - z]
        .into_iter()
        .any(|p| p.dot(at.extend(1.0)) < -500.0 * p.truncate().length())
}

/// Where a track wants its node, if there is such a place now.
/// TODO: the effect of a map object stays where the object is, find its bones once one is seen that needs them.
fn find(start: &Start, world: &World, place: &Place) -> Option<(Vec3, Option<Quat>)> {
    let (who, other) = match place.whom {
        1 => return Some((place.fixed.into(), None)),
        2 => (start.user, start.target),
        3 => (start.target, start.user),
        _ => return None,
    };
    if start.part.is_empty() {
        return world.part(who?, other, place);
    }
    // That part has the points, and is no actor.
    match place.part {
        4 => {
            let bone = [&start.part[..], b" ", &place.bone].concat();
            let place = Place {
                bone,
                ..place.clone()
            };
            world.part(who?, other, &place)
        }
        _ => Some((world.stand(who?, &start.part)?.position, None)),
    }
}

/// The same, or the feet if there is no such bone (`0x97a920`, `0x97b080`).
fn reach(start: &Start, world: &World, place: &Place) -> Option<(Vec3, Option<Quat>)> {
    find(start, world, place).or_else(|| {
        let feet = Place {
            part: 0,
            ..place.clone()
        };
        find(start, world, &feet)
    })
}

/// How a node is turned towards the camera. `body`: it is a model.
fn facing(node: &Node, state: &State, body: bool, seen: &Seen) -> Quat {
    let r = state.rotation;
    let own = turn(r.y, r.x, r.z);
    let bone = if body { state.bone } else { Quat::IDENTITY };
    let d = seen.way;
    match node.facing {
        1 => {
            let angle = if d.z == 0.0 {
                FRAC_PI_2
            } else {
                -(d.y / d.z).atan()
            };
            Quat::from_rotation_x(angle) * bone * own
        }
        2 => {
            let half = if d.x > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 };
            // Straight ahead is what it is just beside that; the division by 0 of the client would turn it round.
            let angle = if d.x == 0.0 {
                0.0
            } else {
                half - (d.z / d.x).atan()
            };
            Quat::from_rotation_y(angle) * bone * own
        }
        3 => {
            let half = if d.x > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 };
            let angle = if d.x == 0.0 {
                0.0
            } else {
                (d.y / d.x).atan() + half + PI
            };
            Quat::from_rotation_z(angle) * bone * own
        }
        4 => bone * turn(state.yaw + r.y, r.x, r.z),
        5 => state.bone * turn(state.yaw + r.y, r.x, r.z),
        6 => bone * Quat::from_rotation_y(state.yaw) * state.turned * own,
        _ => seen.facing * bone * own,
    }
}

/// Who looks at the effects, and what is drawn for them so far.
pub struct Seen {
    eye: Vec3,
    /// From the eye to what it looks at.
    way: Vec3,
    /// Towards the camera.
    pub facing: Quat,
    pub view: Mat4,
    /// Of the window.
    pub size: Vec2,
    /// With their place in the order (`0x9a0d00`).
    quads: Vec<(u8, Quad)>,
}

/// By their blend.
const RANKS: [u8; 4] = [3, 0, 1, 2];
const PARTICLES: u8 = 8;
const TRAILS: u8 = 12;
const FLASH: u8 = 13;

impl Seen {
    pub fn new(eye: Vec3, target: Vec3, view: Mat4, (width, height): (i32, i32)) -> Self {
        let way = target - eye;
        let ahead = way.normalize_or(Vec3::Z);
        let right = Vec3::Y.cross(ahead).normalize_or(Vec3::X);
        let axes = Mat3::from_cols(right, ahead.cross(right), ahead);
        Self {
            eye,
            way,
            facing: Quat::from_mat3(&axes),
            view,
            size: Vec2::new(width.max(1) as f32, height.max(1) as f32),
            quads: Vec::new(),
        }
    }

    /// The picture of a node after so many frames, and how it is blended.
    fn picture(ready: &Ready, node: usize, frame: u32) -> Option<(&Picture, &Texture, u8)> {
        let Shape::Sprite(sprite) = ready.art.shapes.get(node)? else {
            return None;
        };
        let i = sprite.at(frame);
        let picture = ready.pictures.get(node)?.get(i)?;
        Some((picture, &sprite.pictures.get(i)?.1, sprite.blend))
    }

    fn sprite(&mut self, ready: &Ready, i: usize, state: &State, scale: f32) {
        let length = match &ready.art.shapes[i] {
            Shape::Sprite(sprite) => sprite.length(),
            _ => return,
        };
        let frame = frame(state.playback, state.clock, state.picture, length);
        let Some((picture, texture, blend)) = Self::picture(ready, i, frame) else {
            return;
        };
        let at = state.seen_at();
        let at = at + (self.eye - at).normalize_or_zero() * state.pull;
        let half = Vec2::new(texture.width as f32, texture.height as f32) * 0.5;
        let half = half * state.size.truncate() * scale;
        let turned = facing(&ready.art.nodes[i], state, false, self);
        let [u, v] = state.uv;
        let corner = |x: f32, y: f32| Corner {
            at: at + turned * Vec3::new(x * half.x, y * half.y, 0.0),
            uv: [u + (x + 1.0) * 0.5, v + (1.0 - y) * 0.5],
            color: state.color.map(|part| part.clamp(0.0, 1.0)),
        };
        let quad = Quad {
            corners: [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
                .map(|(x, y)| corner(x, y)),
            picture: picture.clone(),
            look: Look {
                blend,
                wrap: state.wraps,
                smooth: state.smooth,
            },
        };
        let rank = RANKS[usize::from(blend & 3)] + 4 * u8::from(state.wraps);
        self.quads.push((rank, quad));
    }

    /// `place`: where its middle is, how large it is, and how it is turned.
    pub fn particle(
        &mut self,
        ready: &Ready,
        node: usize,
        age: f32,
        (at, size, turned): (Vec3, f32, Quat),
        color: [f32; 4],
    ) {
        let Some((picture, _, blend)) = Self::picture(ready, node, (age * 30.0) as u32) else {
            return;
        };
        let corner = |x: f32, y: f32| Corner {
            at: at + turned * Vec3::new(x, y, 0.0) * size * 0.5,
            uv: [(x + 1.0) * 0.5, (1.0 - y) * 0.5],
            color,
        };
        let quad = Quad {
            corners: [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
                .map(|(x, y)| corner(x, y)),
            picture: picture.clone(),
            look: Look {
                blend,
                wrap: false,
                smooth: false,
            },
        };
        self.quads
            .push((PARTICLES + RANKS[usize::from(blend & 3)], quad));
    }

    pub fn trail(
        &mut self,
        ready: &Ready,
        node: usize,
        age: f32,
        corners: [(Vec3, [f32; 2], [f32; 4]); 4],
    ) {
        let Some((picture, _, blend)) = Self::picture(ready, node, (age * 30.0) as u32) else {
            return;
        };
        let quad = Quad {
            corners: corners.map(|(at, uv, color)| Corner { at, uv, color }),
            picture: picture.clone(),
            look: Look {
                blend,
                wrap: false,
                smooth: false,
            },
        };
        self.quads.push((TRAILS, quad));
    }

    /// The whole window in one colour.
    fn flash(&mut self, white: &Picture, color: [f32; 4]) {
        let back = self.view.inverse();
        let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
        let quad = Quad {
            corners: corners.map(|(x, y)| Corner {
                // Right behind the nearest that is drawn.
                at: back.project_point3(Vec3::new(x, y, 0.001)),
                uv: [0.0; 2],
                color,
            }),
            picture: white.clone(),
            look: Look {
                blend: 3,
                wrap: false,
                smooth: false,
            },
        };
        self.quads.push((FLASH, quad));
    }
}

/// All effects of a map.
#[derive(Default)]
pub struct Effects {
    /// By number; None while it is being loaded.
    arts: BTreeMap<u32, Option<Rc<Ready>>>,
    /// To be loaded.
    pub wanted: Vec<u32>,
    /// By handle, which goes up with every start.
    running: BTreeMap<u32, Running>,
    started: u32,
    deeds: Deeds,
    quads: Vec<Quad>,
    white: Option<Picture>,
    /// Of the last picture.
    view: Option<Mat4>,
}

impl Effects {
    /// Loads one that will be needed.
    pub fn want(&mut self, number: u32) {
        let wanted = &mut self.wanted;
        self.arts.entry(number).or_insert_with(|| {
            wanted.push(number);
            None
        });
    }

    /// Starts one, and gives the number to stop it with. It shows once it is loaded.
    pub fn start(&mut self, start: Start) -> u32 {
        self.want(start.number);
        self.started += 1;
        self.running.insert(
            self.started,
            Running {
                ready: None,
                states: Vec::new(),
                chance: Vec::new(),
                drawables: Vec::new(),
                at: start.at,
                yaw: start.yaw,
                scale: start.scale,
                done: false,
                culled: false,
                start,
            },
        );
        self.started
    }

    /// Its particles stay for their time.
    pub fn stop(&mut self, handle: u32) {
        self.running.remove(&handle);
    }

    /// All of someone that belong to one of the groups in `flags`.
    pub fn stop_of(&mut self, user: u32, flags: u32) {
        let theirs = |start: &Start| start.user == Some(user) && start.flags & flags != 0;
        self.running.retain(|_, one| !theirs(&one.start));
    }

    /// Where one is that follows nobody, and how it is turned.
    pub fn place(&mut self, handle: u32) -> Option<(&mut Vec3, &mut f32)> {
        let one = self.running.get_mut(&handle)?;
        Some((&mut one.at, &mut one.yaw))
    }

    pub fn runs(&self, handle: u32) -> bool {
        self.running.contains_key(&handle)
    }

    /// Another map. What is only being loaded stays.
    pub fn clear(&mut self) {
        self.running.clear();
        self.arts.retain(|_, art| art.is_none());
        self.deeds = Deeds::default();
    }

    pub fn loaded(&mut self, number: u32, art: Option<Box<Art>>, renderer: &Renderer) {
        let art = art.unwrap_or_else(|| {
            eprintln!("Efek {number} tidak ada");
            Box::new(Art {
                nodes: Vec::new(),
                shapes: Vec::new(),
            })
        });
        let pictures = art.shapes.iter().map(|shape| match shape {
            Shape::Sprite(sprite) => {
                let pictures = sprite.pictures.iter();
                pictures.map(|(_, p)| renderer.picture(p)).collect()
            }
            _ => Vec::new(),
        });
        let pictures = pictures.collect();
        let ready = Rc::new(Ready {
            art: *art,
            pictures,
        });
        self.arts.insert(number, Some(ready));
    }

    /// The next frame, after everyone has moved.
    pub fn update(&mut self, dt: f32, world: &World) {
        let deeds = &mut self.deeds;
        deeds.tones.clear();
        (deeds.shake, deeds.flash) = (Vec2::ZERO, None);
        for (handle, one) in &mut self.running {
            if one.ready.is_none()
                && let Some(Some(ready)) = self.arts.get(&one.start.number)
            {
                one.begin(ready.clone());
                one.done = ready.art.nodes.is_empty();
            }
            one.update(*handle, dt, (world, self.view), deeds);
        }
        // Those of a model go with it.
        self.running.retain(|_, one| {
            let start = &one.start;
            let gone = start.flags & MODEL != 0
                && start.user.is_some_and(|user| world.actor(user).is_none());
            !one.done && !gone
        });
        let running = &self.running;
        deeds.air.update(dt, |(handle, node)| {
            Some(running.get(&handle)?.states.get(node)?.at)
        });
    }

    pub fn tones(&self) -> &[Tone] {
        &self.deeds.tones
    }

    /// Of the camera: to the right and up.
    pub fn shake(&self) -> Vec2 {
        self.deeds.shake
    }

    /// Gets the models to their places and the pictures ready. `reach`: how many cells one sees.
    pub fn prepare(&mut self, renderer: &Renderer, mut seen: Seen, reach: Option<(&Map, i32)>) {
        self.view = Some(seen.view);
        let middle = seen.eye + seen.way;
        let far = |at: Vec3| {
            reach.is_some_and(|(map, cells)| {
                let (a, b) = (map.cell_at(at.x, at.z), map.cell_at(middle.x, middle.z));
                (a.0 - b.0).abs().max((a.1 - b.1).abs()) > cells
            })
        };
        for one in self.running.values_mut() {
            let Some(ready) = &one.ready else { continue };
            // TODO: every one that runs has its own copy of the models, share them if many of a kind run at once.
            if one.drawables.is_empty() {
                let shapes = ready.art.shapes.iter();
                let models = shapes.map(|shape| match shape {
                    Shape::Model(model) => {
                        model.pieces.iter().map(|p| p.upload(renderer, 1)).collect()
                    }
                    _ => Vec::new(),
                });
                one.drawables = models.collect();
            }
            for (i, state) in one.states.iter_mut().enumerate() {
                // `0x9bc780`
                let kept = one.start.flags & 0x230 != 0 || ready.art.nodes[i].kept;
                state.hidden = !kept && (far(state.at) || outside(seen.view, state.at));
                match &ready.art.shapes[i] {
                    _ if !state.visible || state.hidden => {}
                    Shape::Nothing => {}
                    Shape::Sprite(_) => seen.sprite(ready, i, state, one.scale),
                    Shape::Model(model) => {
                        let node = &ready.art.nodes[i];
                        let root = Mat4::from_scale_rotation_translation(
                            state.size * one.scale,
                            facing(node, state, true, &seen),
                            state.seen_at(),
                        );
                        let time = state.time - node.start;
                        let clip = model.clip.as_ref();
                        let clip = clip.map(|c| (c, wrap((time * 1000.0).trunc(), c.end())));
                        let pose = Pose::new(&model.skeleton, clip, root);
                        let [r, g, b, alpha] = state.color;
                        for (piece, drawable) in model.pieces.iter().zip(&one.drawables[i]) {
                            let bones = pose.palette(&model.skeleton, &piece.mesh);
                            // The alpha of the material is not used (`0x518a50`).
                            renderer.set_bones(drawable, &bones, alpha);
                            let mut material = piece.material.clone();
                            material.ambient = [r, g, b, material.ambient[3]];
                            let moved = match piece.movement.is_empty() {
                                true => [0.0; 2],
                                false => movement(&piece.movement, state.time),
                            };
                            renderer.repaint(drawable, &material, moved);
                        }
                    }
                }
            }
        }
        self.deeds.air.draw(&mut seen);
        if let Some(color) = self.deeds.flash {
            let white = self.white.get_or_insert_with(|| {
                renderer.picture(&Texture {
                    width: 1,
                    height: 1,
                    bgra: vec![255; 4],
                })
            });
            seen.flash(white, color);
        }
        seen.quads.sort_by_key(|(rank, _)| *rank);
        self.quads = seen.quads.into_iter().map(|(_, quad)| quad).collect();
    }

    pub fn models(&self) -> Vec<&[Drawable]> {
        let all = self.running.values().flat_map(|one| {
            let nodes = one.states.iter().zip(&one.drawables);
            nodes.filter(|(state, d)| state.visible && !state.hidden && !d.is_empty())
        });
        all.map(|(_, drawables)| drawables.as_slice()).collect()
    }

    pub fn quads(&self) -> &[Quad] {
        &self.quads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::{Body, Kind, Loaded, Loader};
    use crate::camera::Camera;
    use crate::character::Wardrobe;
    use crate::look::tests::look;
    use crate::scenery::Land;
    use crate::viewer::tests as viewer;
    use eco_assets::ese::Fog;
    use eco_protocol::map::Spot;
    use eco_render::{Layers, MapView, outline_width};
    use std::f32::consts::FRAC_PI_4;

    const ME: u32 = 1;
    const OTHER: u32 = 2;

    /// Of someone who sees the whole map at once.
    fn everywhere() -> Mat4 {
        Mat4::from_translation(Vec3::Z * 0.5) * Mat4::from_scale(Vec3::splat(1e-6))
    }

    /// Two people in a field, two cells apart.
    struct Scene {
        land: Land,
        renderer: Renderer,
        wardrobe: Wardrobe,
        files: Files,
        own: (Walker, Actor),
        others: BTreeMap<u32, (Walker, Actor)>,
        effects: Effects,
    }

    impl Scene {
        fn new() -> Self {
            let data = Path::new("../../data");
            let land = Land::load(data, 10_015_000).unwrap();
            let mut wardrobe = Wardrobe::open(data).unwrap();
            let renderer = viewer::renderer(&mut wardrobe);
            let mut loader = Loader::start(data.into());
            let mut person = |x| {
                let spot = Spot {
                    cell: (x, 119),
                    direction: 6,
                };
                let mut actor = Actor::new(Kind::Player);
                let body = Body::Person(Box::new(look(0, 1)), Default::default());
                actor.dress(body, &wardrobe.tables, &mut loader);
                let Loaded::Figure(ticket, figure) = loader.loaded.recv().unwrap() else {
                    panic!("figure");
                };
                assert!(actor.arrive(ticket, figure, &renderer).is_none());
                (Walker::new(&land.map, spot), actor)
            };
            Self {
                own: person(8),
                others: [(OTHER, person(10))].into(),
                files: Files::open(data).unwrap(),
                effects: Effects::default(),
                land,
                renderer,
                wardrobe,
            }
        }

        fn step(&mut self, dt: f32) {
            for number in std::mem::take(&mut self.effects.wanted) {
                let art = self.files.load(&mut self.wardrobe.archives, number);
                self.effects
                    .loaded(number, art.map(Box::new), &self.renderer);
            }
            let world = World {
                map: &self.land.map,
                own: (ME, &self.own.0, &self.own.1),
                others: &self.others,
                trains: &Trains::default(),
                ear: self.own.0.position(&self.land.map),
                right: Vec3::X,
            };
            self.effects.update(dt, &world);
        }

        fn run(&mut self, seconds: f32) {
            (0..(seconds * 30.0) as i32).for_each(|_| self.step(1.0 / 30.0));
        }

        fn picture(&mut self, fog: Option<Fog>) -> Vec<u8> {
            let map = &self.land.map;
            let mut camera = Camera::new();
            camera.enter(true);
            camera.zoom(-30.0, 0.1);
            let feet = self.own.0.position(map) + Vec3::X * 100.0;
            camera.follow(feet, 140.0);
            let view = camera.matrix(4.0 / 3.0, None);
            let seen = Seen::new(camera.eye(), camera.target(), view, (1024, 768));
            self.effects.prepare(&self.renderer, seen, None);
            let tables = &self.wardrobe.tables;
            let everyone = self.others.values_mut().chain([&mut self.own]);
            let mut characters = Vec::new();
            for (walker, actor) in everyone {
                actor.update(1.0, walker, 0, 9, tables);
                let (at, turned) = (walker.position(map), walker.rotation());
                characters.extend(actor.place(&self.renderer, at, turned).unwrap().0);
            }
            let layers = Layers {
                characters,
                effects: self.effects.models(),
                quads: self.effects.quads(),
                ..Default::default()
            };
            let view = MapView {
                view_projection: view,
                sky: camera.sky(4.0 / 3.0),
                shadow: camera.shadow(feet, 4.0 / 3.0, 1000.0),
                outline: outline_width(camera.distance()),
                fog,
                light: self.land.light,
            };
            let target = viewer::picture(&self.renderer);
            self.renderer.draw_map(&target, &view, layers, &[]);
            viewer::read_back(&self.renderer, &target)
        }
    }

    /// `ECO_EFFECTS`: a file for the pictures (raw BGRA, 1024x768 each). `ECO_NUMBERS`: other effects and seconds.
    #[test]
    fn effects_are_drawn() {
        let mut scene = Scene::new();
        let mut empty = scene.picture(None);
        let numbers = std::env::var("ECO_NUMBERS");
        let numbers = numbers
            .as_deref()
            .unwrap_or("9003:1 9905:0.8 9015:1 9921:0.5 4131:1");
        let mut pictures = Vec::new();
        for one in numbers.split(' ') {
            let (number, seconds) = one.split_once(':').unwrap();
            let number = number.parse().unwrap();
            let start = Start::between(number, ME, OTHER, GENERAL);
            let handle = scene.effects.start(start);
            scene.run(seconds.parse().unwrap());
            let picture = scene.picture(None);
            let pairs = picture.chunks(4).zip(empty.chunks(4));
            let changed = pairs.filter(|(a, b)| a != b).count();
            assert!(changed > 50, "{number}: {changed}");
            pictures.extend(picture);
            scene.effects.stop(handle);
            scene.effects.clear();
        }
        empty.clear();
        if let Some(path) = std::env::var_os("ECO_EFFECTS") {
            std::fs::write(path, pictures).unwrap();
        }
    }

    /// Fog lights up what is black in their pictures (`0x9a0d00`).
    #[test]
    fn no_fog_on_effects() {
        let mut scene = Scene::new();
        let mut fogged = || {
            let fog = Fog {
                bgra: [255; 4],
                start: 0.0,
                end: 1000.0,
            };
            let (clear, fogged) = (scene.picture(None), scene.picture(Some(fog)));
            scene.effects.start(Start::on(9003, ME, GENERAL));
            scene.run(1.0);
            let pairs = clear.chunks(4).zip(fogged.chunks(4));
            pairs.filter(|(a, b)| a != b).count()
        };
        let (people, all) = (fogged(), fogged());
        assert!(people > 0 && all <= people, "{people} {all}");
    }

    #[test]
    fn a_warp_goes_on_and_a_level_ends() {
        let mut scene = Scene::new();
        let level = scene.effects.start(Start::on(9905, ME, GENERAL));
        let at = Vec3::new(10.0, 20.0, 30.0);
        let warp = scene.effects.start(Start::at(9003, at, GENERAL));
        scene.run(1.0);
        assert!(!scene.effects.tones().is_empty());
        let warps = &scene.effects.running[&warp].states;
        assert!(warps[1].visible && !warps[4].visible);
        // As far as the track of the ring says for the last of 30 steps, of which the first was at 0.
        assert!((warps[2].rotation.y + 29.0 * 0.078_54).abs() < 0.02);
        assert_eq!(warps[0].at, at);
        scene.run(20.0);
        assert!(!scene.effects.runs(level) && scene.effects.runs(warp));
        assert_eq!(scene.effects.running[&warp].states[0].round, 5);
        scene.effects.stop_of(ME, GENERAL);
        assert!(scene.effects.runs(warp));
        scene.effects.start(Start::on(9905, 77, MODEL));
        scene.run(0.1);
        assert_eq!(scene.effects.running.len(), 1);
    }

    /// Whatever the files say, nothing breaks.
    #[test]
    fn many_effects_run() {
        let mut scene = Scene::new();
        let numbers = (0..0x8000).filter(|&n| scene.files.effects.effect(n).is_some());
        let numbers: Vec<u32> = numbers.step_by(23).collect();
        assert_eq!(numbers.len(), 128);
        for number in numbers {
            scene
                .effects
                .start(Start::between(number, ME, OTHER, GENERAL));
            (0..40).for_each(|_| scene.step(0.09));
            let seen = Seen::new(
                Vec3::new(5.0, 400.0, -900.0),
                Vec3::ZERO,
                everywhere(),
                (4, 3),
            );
            scene.effects.prepare(&scene.renderer, seen, None);
            let quads = scene.effects.quads().iter().flat_map(|q| &q.corners);
            let broken = quads.filter(|c| !c.at.is_finite()).count();
            assert_eq!(broken, 0, "{number}");
            scene.effects.clear();
        }
    }

    /// Of 2030, which has nothing else: each lives for 20 frames, and all of them after the effect too.
    #[test]
    fn a_swarm_lives() {
        let mut scene = Scene::new();
        let shown = |scene: &mut Scene| {
            let seen = Seen::new(Vec3::Z * -900.0, Vec3::ZERO, everywhere(), (4, 3));
            scene.effects.prepare(&scene.renderer, seen, None);
            scene.effects.quads().len()
        };
        let handle = scene.effects.start(Start::on(2030, ME, GENERAL));
        scene.run(0.4);
        let count = shown(&mut scene);
        assert!(count >= 9, "{count}");
        scene.effects.stop(handle);
        scene.run(0.2);
        // None is new. Whether one has died by now is left to chance.
        let left = shown(&mut scene);
        assert!((1..=count).contains(&left), "{left} of {count}");
        scene.run(0.6);
        assert_eq!(shown(&mut scene), 0);
        // Far behind the camera none is made (`0x9bcae0`), and the clock goes on.
        let away = Mat4::from_translation(Vec3::X * 10.0) * everywhere();
        let view = |scene: &mut Scene, view| {
            let seen = Seen::new(Vec3::Z * -900.0, Vec3::ZERO, view, (4, 3));
            scene.effects.prepare(&scene.renderer, seen, None);
            scene.effects.quads().len()
        };
        view(&mut scene, away);
        let handle = scene.effects.start(Start::on(2030, ME, GENERAL));
        scene.run(0.4);
        assert_eq!(view(&mut scene, away), 0);
        assert!(scene.effects.running[&handle].states[0].time > 0.3);
        // Nor is one there that is further away than characters are seen.
        scene.effects.clear();
        assert!(scene.effects.arts.is_empty());
        scene.effects.start(Start::on(9003, ME, GENERAL));
        scene.run(0.2);
        let map = &scene.land.map;
        let feet = scene.own.0.position(map);
        for (cells, there) in [(3, true), (1, false)] {
            let eye = feet + Vec3::X * 200.0;
            let seen = Seen::new(eye - Vec3::Z, eye, everywhere(), (4, 3));
            let effects = &mut scene.effects;
            effects.prepare(&scene.renderer, seen, Some((map, cells)));
            assert_eq!(!effects.models().is_empty(), there, "{cells}");
        }
    }

    #[test]
    fn a_flight_and_heights() {
        let mut scene = Scene::new();
        let place = |part, bone: &[u8]| Place {
            whom: 3,
            part,
            fixed: [0.0; 3],
            bone: bone.to_vec(),
        };
        let world = World {
            map: &scene.land.map,
            own: (ME, &scene.own.0, &scene.own.1),
            others: &scene.others,
            trains: &Trains::default(),
            ear: Vec3::ZERO,
            right: Vec3::X,
        };
        let start = Start::between(3000, ME, OTHER, GENERAL);
        let feet = scene.others[&OTHER].0.position(world.map);
        let at = |place| reach(&start, &world, &place).unwrap().0;
        // A bone that nobody has.
        assert_eq!(at(place(4, b"nothing")), feet);
        assert!(at(place(5, b"")).abs_diff_eq(feet - Vec3::X * 50.0, 0.1));
        assert!(at(place(3, b"")).y > feet.y + 50.0);
        // Someone who follows the actor itself is not lifted, one on a cell is.
        let above = |start| Start {
            height: 30.0,
            ..start
        };
        let on = scene.effects.start(above(Start::on(9003, OTHER, 0)));
        let cell = scene
            .effects
            .start(above(Start::on_cell(9003, (10, 119), 0)));
        scene.step(0.1);
        let y = |handle| scene.effects.running[&handle].states[0].at.y;
        assert_eq!((y(on), y(cell)), (feet.y, feet.y + 30.0));
    }

    #[test]
    fn pictures_go_forth_and_back() {
        let shown = |playback| -> Vec<u32> {
            let times = (0..7).map(|i| (i as f32 + 0.5) * FRAME);
            times.map(|time| frame(playback, time, 2, 4)).collect()
        };
        assert_eq!(shown(0), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(shown(1), [0, 1, 2, 3, 3, 3, 3]);
        assert_eq!(shown(2), [0, 1, 2, 3, 2, 1, 0]);
        assert_eq!(shown(3), [3, 2, 1, 0, 3, 2, 1]);
        assert_eq!(shown(4), [3, 2, 1, 0, 0, 0, 0]);
        assert_eq!(shown(5), [2; 7]);
        assert_eq!(frame(2, 7.5 * FRAME, 2, 4), 0);
    }

    #[test]
    fn a_billboard_faces_the_eye() {
        let eye = Vec3::new(-300.0, 300.0, -300.0);
        let seen = Seen::new(eye, Vec3::ZERO, Mat4::IDENTITY, (4, 3));
        assert!((seen.facing * Vec3::Z).abs_diff_eq(-eye.normalize(), 1e-5));
        assert!((seen.facing * Vec3::X).y.abs() < 1e-5);
        let file = Files::open(Path::new("../../data")).unwrap();
        let mut node = file.effects.effect(9003).unwrap().remove(0);
        let state = State::new(&node, 0.0);
        // About the vertical only: its front still looks at the camera from above.
        node.facing = 2;
        let front = facing(&node, &state, false, &seen) * Vec3::Z;
        let (sin, cos) = FRAC_PI_4.sin_cos();
        assert!(front.abs_diff_eq(Vec3::new(sin, 0.0, cos), 1e-5), "{front}");
        // Straight north too.
        let seen = Seen::new(
            Vec3::new(0.0, 9.0, -9.0),
            Vec3::ZERO,
            Mat4::IDENTITY,
            (4, 3),
        );
        let front = facing(&node, &state, false, &seen) * Vec3::Z;
        assert!(front.abs_diff_eq(Vec3::Z, 1e-5), "{front}");
    }

    #[test]
    fn the_arrow_points_where_it_is_turned() {
        let mut scene = Scene::new();
        let archives = &mut scene.wardrobe.archives;
        let art = scene.files.load(archives, 1802).unwrap();
        let Shape::Model(model) = &art.shapes[1] else {
            panic!("arrow");
        };
        let clip = model.clip.as_ref().map(|c| (c, 0.0));
        let seen = Seen::new(-Vec3::Z, Vec3::ZERO, Mat4::IDENTITY, (4, 3));
        for time in [0.0, 0.3, 0.7] {
            let mut state = State::new(&art.nodes[1], time);
            let What::Rotation(curve) = &art.nodes[1].tracks[0].what else {
                panic!("rotation");
            };
            let [x, y, z, ..] = read(curve, time);
            (state.rotation, state.yaw) = (Vec3::new(x, y, z), FRAC_PI_2);
            let root = Mat4::from_quat(facing(&art.nodes[1], &state, true, &seen));
            let mesh = &model.pieces[0].mesh;
            let bones = Pose::new(&model.skeleton, clip, root).palette(&model.skeleton, mesh);
            let tip = bones[0].transform_point3(mesh.vertices[0].position.into());
            assert!(tip.normalize().abs_diff_eq(Vec3::X, 1e-3), "{time}: {tip}");
        }
    }
}
