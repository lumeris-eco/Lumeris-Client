//! Someone in a map: what they look like, what they do, and the thread that loads them.
//!
//! From eco.exe: appearing `0x902ad0` and `0x8fcc70`, a new look `0x8e8610` and `0x8e8060`, motions `0x903ba0` and
//! `0x867540`, labels `0x8dec20` and `0x8fdc60`, their colours `0x8e4770`, who is near `0x8fa2d0`.

mod moves;
pub mod ride;

use crate::airship;
use crate::character::{Cast, Character, Wardrobe};
use crate::effect::{Art, Files};
use crate::fight::{self, Fighter};
use crate::gallery::Picture;
use crate::loading::{Curtain, Wanted};
use crate::look::{REST, RUN, STAND, Tables, WALK, motion};
use crate::numbers;
use crate::online::Dressed;
use crate::scenery::{Air, Land};
use crate::solid::Solid;
use crate::walk::{Gait, Walker};
use eco_assets::archive::Archive;
use eco_assets::spr::parse_sprite;
use eco_assets::ssp::{Skills, parse_skills};
use eco_assets::tex::{Texture, parse_bmp, parse_png, parse_texture};
use eco_protocol::login;
use eco_protocol::map::Outfit;
use eco_protocol::possession::Seat;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Quat, Vec3};
use std::collections::VecDeque;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// A door opens, and is open.
const OPENS: &str = "621";
const OPEN: &str = "622";
const APPEAR_SECONDS: f32 = 0.7;
/// From the box of someone up to the label.
const ABOVE: f32 = 60.0;

const WHITE: u32 = 0xFFFF_FFFF;
const NPC: u32 = 0xFFFC_C614;
/// A monster that is five levels above the player or more, five below or more, and in between.
const STRONG: u32 = 0xFFFF_3A3A;
const WEAK: u32 = 0xFF6E_C7FF;
const EQUAL: u32 = 0xFF63_FF63;

#[derive(Clone, PartialEq)]
pub enum Body {
    Person(Box<login::Character>, Outfit),
    /// By its number in the picture tables.
    Creature(u32),
    /// By the name of its model.
    Thing(String),
}

/// What the loading thread has to do. Figures have a ticket, so that one that comes too late is noticed.
enum Order {
    Land(u32),
    /// The last is [`Actor::first`].
    Figure(u32, Body, Vec<&'static str>, bool),
    /// The large picture of an NPC, by its file.
    Portrait(u32, String),
    Picture(Picture),
    /// The small picture of an item, by its number.
    Icon(u32),
    /// By its number.
    Effect(u32),
    /// The table of skills, and the numbers of a fight.
    Fights,
    /// The picture of a skill.
    Skill(u16),
    /// The small picture of a skill or an emotion, by its file.
    Emblem(String),
    /// The picture of a world.
    Continent(u32),
    /// Another sky, or else other weather, for a map, by its number.
    Air(u32, bool, u8),
    /// What a flying garden is made of.
    Ship(u32, airship::Parts, airship::Side),
    Screen(
        Option<&'static str>,
        Vec<Option<Dressed>>,
        Sender<Result<Cast>>,
    ),
    Curtain(Wanted, Sender<Curtain>),
}

impl Order {
    /// The monsters of a full map take seconds: the map and what the player looks at go before them.
    fn turn(&self) -> u8 {
        match self {
            Self::Land(_) => 0,
            Self::Icon(_) | Self::Skill(_) | Self::Emblem(_) => 1,
            Self::Picture(_) | Self::Portrait(..) | Self::Continent(_) | Self::Screen(..) => 1,
            Self::Figure(.., true) => 2,
            Self::Effect(_) | Self::Fights | Self::Air(..) | Self::Ship(..) | Self::Curtain(..) => {
                3
            }
            Self::Figure(.., false) => 4,
        }
    }
}

pub enum Loaded {
    Land(u32, Result<Box<Land>>),
    Figure(u32, Result<Character>),
    Portrait(u32, Result<Option<Texture>>),
    Picture(Picture, Option<Texture>),
    Icon(u32, Option<Texture>),
    Effect(u32, Option<Box<Art>>),
    Fights(Skills, Vec<(u32, Texture)>),
    Skill(u16, Option<Texture>),
    Emblem(String, Option<Texture>),
    Continent(u32, Option<Texture>),
    Air(u32, Air),
    Ship(u32, Vec<(usize, Character)>),
}

/// The thread that reads maps and figures while the screen goes on.
pub struct Loader {
    orders: Sender<Order>,
    pub loaded: Receiver<Loaded>,
    tickets: u32,
}

fn work(data: PathBuf, orders: Receiver<Order>, loaded: Sender<Loaded>) {
    let mut wardrobe = Wardrobe::open(&data);
    let mut effects = Files::open(&data)
        .inspect_err(|e| eprintln!("Tanpa efek: {e}"))
        .ok();
    let mut icons = Archive::open(&data.join("sprite/item/item")).ok();
    let mut emblems = Archive::open(&data.join("sprite/skillicon/skillicon")).ok();
    let mut chips = Archive::open(&data.join("sprite/chip/chip")).ok();
    let mut cards = Archive::open(&data.join("sprite/iriscard/iriscard")).ok();
    let mut waiting = VecDeque::new();
    loop {
        if waiting.is_empty() {
            waiting.extend(orders.recv());
        }
        waiting.extend(orders.try_iter());
        let next = (0..waiting.len()).min_by_key(|&n| waiting[n].turn());
        let Some(order) = next.and_then(|n| waiting.remove(n)) else {
            return;
        };
        let done = match order {
            Order::Land(id) => Loaded::Land(id, Land::load(&data, id).map(Box::new)),
            Order::Figure(ticket, body, motions, _) => {
                let figure = match (&mut wardrobe, &body) {
                    (Err(e), _) => Err(Error::other(e.to_string())),
                    (Ok(w), Body::Person(look, outfit)) => w.person(look, outfit, &motions),
                    (Ok(w), Body::Creature(pict)) => w.creature(*pict, &motions),
                    (Ok(w), Body::Thing(name)) => w.model(&format!("{name}.TXT"), 0, &motions, ""),
                };
                Loaded::Figure(ticket, figure)
            }
            Order::Portrait(npc, file) => Loaded::Portrait(npc, portrait(&data, &file)),
            Order::Effect(id) => {
                let archives = wardrobe.as_mut().ok().map(|w| &mut w.archives);
                let art = effects.as_mut().zip(archives);
                Loaded::Effect(id, art.and_then(|(f, a)| f.load(a, id)).map(Box::new))
            }
            Order::Picture(which) => {
                let picture = which.load(&data).inspect_err(|e| eprintln!("Gambar: {e}"));
                Loaded::Picture(which, picture.ok())
            }
            Order::Emblem(file) => {
                let mut find = |name: &str| {
                    let archives = [&mut emblems, &mut chips, &mut cards];
                    let mut found = archives.into_iter().flatten();
                    found.find_map(|a| a.read(name).ok().flatten())
                };
                // A few cards have none of their own.
                let other = file.ends_with("iris_s.png").then_some("10000000iris_s.png");
                let bytes = find(&file).or_else(|| find(other?));
                // Some are beside the archives. The names are all from the client's own files.
                let bytes = bytes.or_else(|| std::fs::read(data.join("sprite").join(&file)).ok());
                let parse = |b: Vec<u8>| parse_bmp(&b).or(parse_png(&b)).or(parse_texture(&b));
                Loaded::Emblem(file, bytes.and_then(parse))
            }
            Order::Air(map, sky, number) => match Air::load(&data, map, sky, number) {
                Ok(Some(air)) => Loaded::Air(map, air),
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("Cuaca: {e}");
                    continue;
                }
            },
            Order::Ship(ticket, parts, side) => {
                let models = wardrobe.as_mut().map(|w| airship::load(w, &parts, side));
                Loaded::Ship(ticket, models.unwrap_or_default())
            }
            // Nobody may want them any more.
            Order::Screen(room, looks, back) => {
                let wardrobe = wardrobe.as_mut().map_err(|e| Error::other(e.to_string()));
                let _ = back.send(wardrobe.and_then(|w| w.cast(room, &looks)));
                continue;
            }
            Order::Curtain(wanted, back) => {
                let _ = back.send(wanted.load(wardrobe.as_mut().ok()));
                continue;
            }
            Order::Continent(world) => Loaded::Continent(world, continent(&data, world)),
            Order::Icon(id) => Loaded::Icon(id, icons.as_mut().and_then(|a| icon(a, id))),
            Order::Fights => fights(&data),
            Order::Skill(id) => {
                let mut read = |end| emblems.as_mut()?.read(format!("SI_{id:04}.{end}")).ok()?;
                let bytes = read("TGA").or_else(|| read("tga"));
                Loaded::Skill(id, bytes.and_then(|b| parse_texture(&b)))
            }
        };
        if loaded.send(done).is_err() {
            return;
        }
    }
}

fn continent(data: &Path, world: u32) -> Option<Texture> {
    let name = match world {
        0 => "continental_map.bmp".to_owned(),
        n => format!("continental_map_{n:02}.bmp"),
    };
    let archive = Archive::open(&data.join("sprite/minimap/minimap"));
    parse_texture(&archive.ok()?.read(&name).ok()??)
}

/// `0x71ff70`: the ending is written in both ways, and there is one for items without a picture.
fn icon(archive: &mut Archive, id: u32) -> Option<Texture> {
    let names = [id, 10_000_000].map(|id| ["TGA", "tga"].map(|end| format!("{id}p.{end}")));
    let mut names = names.into_iter().flatten();
    let bytes = names.find_map(|name| archive.read(name).ok().flatten())?;
    parse_texture(&bytes)
}

/// Without its files a fight goes on, but nothing is seen of the numbers and no skill is known.
fn fights(data: &Path) -> Loaded {
    let skills = std::fs::read(data.join("effect/effect.ssp"));
    let skills = skills.map(|bytes| parse_skills(&bytes)).unwrap_or_default();
    let archive = Archive::open(&data.join("effect/effect"));
    let pictures = archive.map(|mut archive| {
        let read = |id| {
            let sprite = parse_sprite(&archive.read(format!("{id}.spr")).ok()??)?;
            Some((id, sprite.pictures.into_iter().next()?.1))
        };
        numbers::pictures().filter_map(read).collect()
    });
    Loaded::Fights(skills, pictures.unwrap_or_default())
}

fn portrait(data: &Path, file: &str) -> std::io::Result<Option<Texture>> {
    let mut archive = Archive::open(&data.join("sprite/npcgrp/npcgrp"))?;
    let bytes = archive.read(format!("{file}.png"))?;
    Ok(bytes.and_then(|bytes| parse_png(&bytes)))
}

impl Loader {
    pub fn effect(&self, id: u32) {
        let _ = self.orders.send(Order::Effect(id));
    }

    pub fn picture(&self, which: Picture) {
        let _ = self.orders.send(Order::Picture(which));
    }

    pub fn icon(&self, id: u32) {
        let _ = self.orders.send(Order::Icon(id));
    }

    pub fn fights(&self) {
        let _ = self.orders.send(Order::Fights);
    }

    pub fn skill(&self, id: u16) {
        let _ = self.orders.send(Order::Skill(id));
    }

    pub fn emblem(&self, file: &str) {
        let _ = self.orders.send(Order::Emblem(file.to_owned()));
    }

    pub fn continent(&self, world: u32) {
        let _ = self.orders.send(Order::Continent(world));
    }

    pub fn air(&self, map: u32, sky: bool, number: u8) {
        let _ = self.orders.send(Order::Air(map, sky, number));
    }

    pub fn portrait(&self, npc: u32, file: &str) {
        let _ = self.orders.send(Order::Portrait(npc, file.to_owned()));
    }

    /// Who stands in a screen before the map, and its room if it has none yet. None is nobody.
    pub fn screen(
        &self,
        room: Option<&'static str>,
        looks: Vec<Option<Dressed>>,
    ) -> Receiver<Result<Cast>> {
        let (back, cast) = channel();
        let _ = self.orders.send(Order::Screen(room, looks, back));
        cast
    }

    pub fn curtain(&self, wanted: Wanted) -> Receiver<Curtain> {
        let (back, curtain) = channel();
        let _ = self.orders.send(Order::Curtain(wanted, back));
        curtain
    }

    pub fn start(data: PathBuf) -> Self {
        let (orders, inbox) = channel();
        let (outbox, loaded) = channel();
        std::thread::spawn(move || work(data, inbox, outbox));
        Self {
            orders,
            loaded,
            tickets: 0,
        }
    }

    /// If the thread is gone nothing comes back, and the loading screen stays; that only happens after a panic.
    pub fn land(&self, id: u32) {
        let _ = self.orders.send(Order::Land(id));
    }

    pub fn ship(&mut self, parts: airship::Parts, side: airship::Side) -> u32 {
        self.tickets += 1;
        let _ = self.orders.send(Order::Ship(self.tickets, parts, side));
        self.tickets
    }

    fn figure(&mut self, body: Body, motions: Vec<&'static str>, first: bool) -> u32 {
        self.tickets += 1;
        let order = Order::Figure(self.tickets, body, motions, first);
        let _ = self.orders.send(order);
        self.tickets
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Player,
    Pet,
    Npc,
    /// Of a flying garden. Its name shows under the mouse only.
    Furniture,
    /// The colour of its name, if it does not depend on its level.
    Monster {
        level: u32,
        color: Option<u32>,
    },
}

/// A motion that was asked for by its number.
#[derive(Clone, Copy)]
struct Special {
    motion: &'static str,
    repeat: bool,
    rate: f32,
    /// Column of [`Tables::act`], 0 if it is none of those.
    code: usize,
}

pub struct Actor {
    pub kind: Kind,
    pub name: String,
    pub title: String,
    pub party: String,
    /// Number of the character, which every map knows it by, and its ring.
    pub person: u32,
    pub ring: String,
    /// What an NPC does when nothing else is asked for.
    pub idle: Option<&'static str>,
    pub nameless: bool,
    pub scale: f32,
    pub shadow: bool,
    /// Row of the motion table.
    pub set: u32,
    /// How solid it gets, and how solid it is.
    solid: f32,
    alpha: f32,
    /// Near enough to the player to be seen.
    near: bool,
    /// The player looks at it, so it is loaded before the others.
    pub first: bool,
    /// None until the server has told.
    pub body: Option<Body>,
    /// The motions that were asked for with `ticket`.
    motions: Vec<&'static str>,
    ticket: u32,
    waiting: bool,
    figure: Option<(Character, Vec<Drawable>)>,
    /// The effects of a figure that has just come.
    pub worn: Option<Vec<(Vec<u8>, u32)>>,
    special: Option<Special>,
    /// It was on its way in the last frame.
    walks: bool,
    pub fight: Fighter,
    pub camp: eco_protocol::war::Camp,
    /// In whom it sits.
    pub seat: Option<Seat>,
    /// It is out of sight in there, or its player is (`0x903000`).
    pub unseen: bool,
    /// Half there: what possesses something of its own, and its pet (`0x8e9c10`, `0x8ea590`).
    pub veiled: bool,
    /// Where it sits in sight, on what its host rides.
    pub perch: Option<ride::Perch>,
    /// All of it is black, as nobody knows what it looks like.
    pub black: bool,
    /// What it rides. That has the same place and does the same.
    pub mount: Option<Box<Actor>>,
    /// Of a mount: its rider is not drawn (`0x8fe510`).
    pub hides_rider: bool,
    /// Not drawn, whatever else is known.
    pub hidden: bool,
}

impl Actor {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            name: String::new(),
            title: String::new(),
            party: String::new(),
            person: 0,
            ring: String::new(),
            idle: None,
            nameless: false,
            scale: 1.0,
            shadow: true,
            set: 0,
            solid: 1.0,
            alpha: 0.0,
            near: true,
            first: false,
            body: None,
            motions: Vec::new(),
            ticket: 0,
            waiting: false,
            figure: None,
            worn: None,
            special: None,
            walks: false,
            fight: Fighter::default(),
            camp: Default::default(),
            seat: None,
            unseen: false,
            veiled: false,
            perch: None,
            black: false,
            mount: None,
            hides_rider: false,
            hidden: false,
        }
    }

    pub fn solid(mut self, alpha: f32) -> Self {
        self.solid = alpha;
        self
    }

    /// Fades in once more.
    pub fn appear(&mut self) {
        self.alpha = 0.0;
    }

    /// The figure stays as it is until the new one is loaded.
    pub fn dress(&mut self, body: Body, tables: &Tables, loader: &mut Loader) {
        let usual = [STAND, WALK, RUN, REST].map(|what| tables.act(self.set, what));
        let mut motions = usual.to_vec();
        if self.fight.engaged {
            let all = fight::ALL.iter();
            motions.extend(all.flat_map(|&what| tables.acts(self.set, what)));
        }
        motions.extend(self.special.map(|s| s.motion));
        if motions.contains(&OPENS) {
            motions.push(OPEN);
        }
        motions.extend(self.idle);
        motions.sort_unstable();
        motions.dedup();
        if self.body.as_ref() == Some(&body) && self.motions == motions {
            return;
        }
        self.ticket = loader.figure(body.clone(), motions.clone(), self.first);
        self.waiting = true;
        (self.body, self.motions) = (Some(body), motions);
    }

    /// Does the motion with this number, 10 being the normal speed. Whoever walks goes on walking.
    pub fn perform(
        &mut self,
        number: u16,
        repeat: bool,
        speed: u32,
        walks: bool,
        tables: &Tables,
        loader: &mut Loader,
    ) {
        if walks || self.holds() || self.fight.dead() {
            return;
        }
        self.settle();
        if let Some(mount) = &mut self.mount {
            mount.perform(number, repeat, speed, walks, tables, loader);
        }
        let speed = if speed < 1 { 10 } else { speed };
        self.special = Some(Special {
            motion: motion(number),
            repeat,
            rate: speed as f32 * 0.1,
            code: 0,
        });
        if let Some((character, _)) = &mut self.figure {
            character.start_over();
        }
        if let Some(body) = self.body.clone() {
            self.dress(body, tables, loader);
        }
    }

    /// Whether it does this motion until something else comes.
    pub fn keeps_doing(&self, number: u16) -> bool {
        let doing = match self.special {
            Some(s) => s.repeat.then_some(s.motion),
            None => self.idle,
        };
        doing == Some(motion(number))
    }

    /// Whether one that repeats is on, which then goes on after a new look.
    pub fn repeats(&self) -> bool {
        self.special.is_some_and(|s| s.repeat)
    }

    /// Whether the figure that was asked for is still to come.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// Whether it has a figure.
    pub fn built(&self) -> bool {
        self.figure.is_some()
    }

    /// Takes the figure if it is the last one that was asked for, or else gives it back.
    pub fn arrive(
        &mut self,
        ticket: u32,
        figure: Result<Character>,
        renderer: &Renderer,
    ) -> Option<Result<Character>> {
        if !self.waiting || self.ticket != ticket {
            return match &mut self.mount {
                Some(mount) => mount.arrive(ticket, figure, renderer),
                None => Some(figure),
            };
        }
        self.waiting = false;
        match figure {
            Ok(mut character) => {
                let titania = matches!(&self.body, Some(Body::Person(look, _)) if look.race == 1);
                character.stand_in_box(titania);
                if self.black {
                    character.blacken();
                }
                let drawables = character.upload(renderer);
                self.fight.tints.fresh();
                let effects = character.effects();
                let before = self.figure.replace((character, drawables));
                // With other clips it is still the same figure, whose effects go on.
                if before.as_ref().is_none_or(|(c, _)| c.effects() != effects) {
                    self.worn = Some(effects);
                }
                if let (Some((new, _)), Some((old, _))) = (&mut self.figure, &before) {
                    new.take_over(old);
                }
            }
            // As in the client it is there, but nothing is seen of it.
            Err(e) => eprintln!("{} tidak digambar: {e}", self.name),
        }
        None
    }

    /// Goes on by `dt` seconds. `away`: how many cells from the player it is. Gives the sounds it makes.
    pub fn update(
        &mut self,
        dt: f32,
        walker: &Walker,
        away: i32,
        range: i32,
        tables: &Tables,
    ) -> Vec<u32> {
        let mount = self.mount.as_mut();
        let mut sounds = mount.map_or_else(Vec::new, |mount| {
            mount.update(dt, walker, away, range, tables)
        });
        let near = away <= range;
        if near && !self.near {
            self.appear();
        }
        self.near = near;
        self.alpha = match self.fight.fades {
            true => (self.alpha - dt / APPEAR_SECONDS).max(0.0),
            false => (self.alpha + dt / APPEAR_SECONDS).min(self.solid),
        };
        let gait = self.perch.map_or(walker.gait, |perch| perch.gait);
        let gait = gait.map(|gait| match gait {
            Gait::Walk => WALK,
            Gait::Run => RUN,
        });
        let slid = self.fight.slides && gait.is_none();
        self.walks = gait.is_some();
        if slid {
            self.fight.slides = false;
            self.stand();
        }
        if self.walks && !self.stays() && !self.fight.slides {
            self.special = None;
        }
        self.go_on(tables);
        let ready = self.fight.ready;
        let stand = self.fight.stands();
        let Some((character, _)) = &mut self.figure else {
            return sounds;
        };
        if let Some(Special { motion, repeat, .. }) = self.special
            && !repeat
            && self.special.is_some_and(|s| s.code == 0)
            && self.motions.contains(&motion)
            && !self.waiting
            && character.plays(motion)
            && character.ended(motion)
        {
            // A door that has opened stays open (`0x53e180`).
            let open = self.idle.is_some() && motion == OPENS;
            self.special = open.then_some(Special {
                motion: OPEN,
                repeat: true,
                rate: 1.0,
                code: 0,
            });
        }
        let (next, once, rate) = match self.special {
            Some(s) => (s.motion, !s.repeat, s.rate),
            None => (
                match (gait, self.idle) {
                    (None, Some(idle)) => idle,
                    _ => tables.act(self.set, gait.unwrap_or(stand)),
                },
                false,
                // Whoever fights hurries (`0x902540`).
                if ready && self.walks {
                    1.3
                } else {
                    walker.rate()
                },
            ),
        };
        let fade = character.usual_fade(next);
        match once {
            true => character.play_once(next, fade),
            false => character.play(next, fade),
        }
        sounds.extend(character.advance(dt * rate));
        self.fight.struck |= character.struck && self.fight.holds();
        if self.fight.holds() {
            self.fight.flings += character.flung;
        }
        sounds
    }

    /// On the ground, or where a mount has its seat (`0x9014c0`).
    fn root(&self, position: Vec3, rotation: Quat) -> Mat4 {
        let mount = self.mount.as_ref();
        let seat = mount.and_then(|m| m.bone(position, rotation, b"s_chara"));
        let seat = self.perch.map(|perch| perch.seat).or(seat);
        let ground = || Mat4::from_rotation_translation(rotation, position);
        seat.unwrap_or_else(ground) * Mat4::from_scale(Vec3::splat(self.scale))
    }

    /// Puts it where it is, and gives what to draw and whether it is see-through.
    pub fn place(
        &self,
        renderer: &Renderer,
        position: Vec3,
        rotation: Quat,
    ) -> Option<(&[Drawable], bool)> {
        // A rider shows when there is something to sit on.
        let rides = self.mount.as_ref();
        let gone = self.hidden || self.unseen || self.fight.unseen();
        if gone || rides.is_some_and(|m| m.hides_rider || m.waiting) {
            return None;
        }
        let (character, drawables) = self.figure.as_ref().filter(|_| self.near)?;
        let alpha = self.alpha * if self.veiled { 0.5 } else { 1.0 };
        let root = self.root(position, rotation);
        character.place(renderer, drawables, root, alpha);
        self.fight.tints.paint(renderer, character, drawables);
        Some((drawables, alpha < 1.0))
    }

    /// The effects of its models, as if it had just come.
    pub fn wear_again(&mut self) {
        self.worn = self.figure.as_ref().map(|(c, _)| c.effects());
    }

    /// What its motions have started since the last time, see [`Character::shown`].
    pub fn shown(&mut self) -> Vec<Option<u32>> {
        let figure = self.figure.as_mut();
        figure.map_or_else(Vec::new, |(c, _)| std::mem::take(&mut c.shown))
    }

    /// How far the middle of its box is above its feet, and how high the box is (`0x50b750`), without its scale.
    pub fn trunk(&self) -> Option<(f32, f32)> {
        let b = self.figure.as_ref()?.0.boxes.first()?;
        Some((b.center[1] * self.scale, b.size[1]))
    }

    /// A point on it, see [`Character::bone`].
    pub fn bone(&self, position: Vec3, rotation: Quat, name: &[u8]) -> Option<Mat4> {
        let root = self.root(position, rotation);
        self.figure.as_ref()?.0.bone(root, name)
    }

    /// Its boxes, for whoever would walk through it.
    pub fn solids(&self, position: Vec3, rotation: Quat) -> Vec<Solid> {
        let root = self.root(position, rotation);
        let boxes = self.figure.iter().flat_map(|(c, _)| &c.boxes);
        boxes.map(|b| Solid::new(b, root)).collect()
    }

    /// Whether the mouse can take it at `position` on the line from `eye` along `direction`.
    pub fn hit(&self, position: Vec3, rotation: Quat, eye: Vec3, direction: Vec3) -> bool {
        let taken = !self.near || self.unseen || self.perch.is_some();
        let Some((character, _)) = self.figure.as_ref().filter(|_| !taken) else {
            return false;
        };
        let root = self.root(position, rotation);
        character.hit(root, eye, direction)
    }

    /// How far above its feet the label is. None if it has no label now.
    pub fn label(&self) -> Option<f32> {
        self.head().filter(|_| !self.apart())
    }

    /// Whether it possesses, or its player does: it has no label, and nothing is heard of it (`0x8dec20`, `0x900480`).
    pub fn apart(&self) -> bool {
        self.seat.is_some() || self.unseen || self.veiled
    }

    /// Whether it shows what only characters have around them (`0x8fe690`).
    pub fn personal(&self) -> bool {
        let covered = self.mount.as_ref().is_some_and(|m| m.hides_rider);
        self.kind == Kind::Player && !self.apart() && !covered
    }

    /// The same also for whoever possesses, which has no label but may speak.
    pub fn head(&self) -> Option<f32> {
        if self.nameless || !self.near || self.hidden {
            return None;
        }
        let (character, _) = self.figure.as_ref()?;
        let b = character.boxes.first()?;
        let half: f32 = (0..3).map(|i| (b.axes[i][1] * b.size[i] / 2.0).abs()).sum();
        // `0x8f9620`
        let half = half * if self.seat.is_some() { 0.3 } else { 1.0 };
        let saddle = self.mount.as_ref();
        let saddle = saddle.and_then(|m| m.bone(Vec3::ZERO, Quat::IDENTITY, b"s_chara"));
        let saddle = saddle.map_or(0.0, |saddle| saddle.w_axis.y);
        Some(saddle + (b.center[1] + half) * self.scale + ABOVE)
    }

    /// `level` of the player. Those of players and pets are in [`crate::arena::color`].
    pub fn color(&self, level: u32) -> u32 {
        match self.kind {
            Kind::Player | Kind::Pet => WHITE,
            Kind::Npc | Kind::Furniture => NPC,
            Kind::Monster { color: Some(c), .. } => c,
            Kind::Monster { level: own, .. } if own >= level + 5 => STRONG,
            Kind::Monster { level: own, .. } if own + 5 <= level => WEAK,
            Kind::Monster { .. } => EQUAL,
        }
    }
}

/// How many questions about looks can be open, and how they are spread over time (`0x8522c0`, `0x816ca0`).
#[derive(Default)]
pub struct Asks {
    /// Asked for in this second or so, and not answered.
    wanted: i32,
    open: i32,
    queue: Vec<u32>,
    seconds: f32,
}

impl Asks {
    /// Whether to ask now; if not, it is done later.
    pub fn ask(&mut self, actor: u32) -> bool {
        self.wanted += 1;
        if self.wanted < 5 && self.open < 10 {
            self.open += 1;
            return true;
        }
        if !self.queue.contains(&actor) {
            self.queue.push(actor);
        }
        false
    }

    fn next(&mut self) -> Option<u32> {
        let actor = (!self.queue.is_empty()).then(|| self.queue.remove(0))?;
        self.open += 1;
        self.wanted = (self.wanted - 1).max(0);
        Some(actor)
    }

    /// An answer has come. Gives whom to ask about next.
    pub fn answered(&mut self) -> Option<u32> {
        self.open = (self.open - 1).max(0);
        let next = self.next();
        if next.is_none() {
            self.wanted = (self.wanted - 1).max(0);
        }
        next
    }

    pub fn forget(&mut self, actor: u32) {
        let before = self.queue.len();
        self.queue.retain(|a| *a != actor);
        if self.queue.len() < before {
            self.wanted = (self.wanted - 1).max(0);
        }
    }

    /// Every second there is room for more.
    pub fn update(&mut self, dt: f32) -> Vec<u32> {
        self.seconds += dt;
        let mut now = Vec::new();
        if self.seconds >= 1.0 {
            self.seconds %= 1.0;
            while self.open < 10
                && let Some(actor) = self.next()
            {
                now.push(actor);
            }
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_door_stays_open() {
        let data = std::path::Path::new("../../data");
        let land = Land::load(data, 30_203_000).unwrap();
        let mut wardrobe = Wardrobe::open(data).unwrap();
        let spot = eco_protocol::map::Spot {
            cell: (15, 20),
            direction: 0,
        };
        let walker = Walker::new(&land.map, spot);
        let mut door = Actor::new(Kind::Npc);
        door.idle = Some("111");
        door.special = Some(Special {
            motion: OPENS,
            repeat: false,
            rate: 1.0,
            code: 0,
        });
        door.motions = vec!["111", OPENS, OPEN];
        let figure = wardrobe.creature(35_030_000, &door.motions).unwrap();
        door.figure = Some((figure, Vec::new()));
        door.waiting = false;
        for _ in 0..600 {
            door.update(1.0 / 60.0, &walker, 0, 9, &wardrobe.tables);
        }
        assert!(door.keeps_doing(622));
    }

    #[test]
    fn looks_are_asked_for_a_few_at_a_time() {
        let mut asks = Asks::default();
        let now: Vec<bool> = (1..=8).map(|actor| asks.ask(actor)).collect();
        assert_eq!(now, [true, true, true, true, false, false, false, false]);
        assert!(!asks.ask(5) && asks.queue == [5, 6, 7, 8]);
        assert_eq!(asks.answered(), Some(5));
        asks.forget(7);
        assert!(asks.update(0.5).is_empty());
        assert_eq!(asks.update(0.6), [6, 8]);
        assert_eq!(asks.answered(), None);
    }

    #[test]
    fn everyone_in_a_town_is_drawn() {
        let mut wardrobe = Wardrobe::open(std::path::Path::new("../../data")).unwrap();
        let there = wardrobe.tables.npcs.iter();
        let there = there.filter(|n| n.map == 10_023_000 && n.shown);
        let npcs: Vec<_> = there.cloned().collect();
        assert_eq!(npcs.len(), 73);
        for npc in npcs {
            let figure = wardrobe.creature(npc.pict, &[motion(npc.motion)]);
            assert!(figure.is_ok(), "{} {}", npc.id, npc.name);
        }
        assert_eq!(wardrobe.tables.act(0, RUN), "122");
        assert_eq!(wardrobe.tables.act(3, REST), "364");
    }

    #[test]
    fn what_the_player_looks_at_is_loaded_first() {
        let figure = |ticket, first| Order::Figure(ticket, Body::Creature(1), vec![], first);
        let orders = [
            figure(1, false),
            Order::Effect(1),
            figure(2, true),
            Order::Icon(1),
            Order::Land(1),
            Order::Icon(2),
        ];
        let turns = orders.iter().map(Order::turn);
        assert_eq!(turns.collect::<Vec<_>>(), [4, 3, 2, 1, 0, 1]);
    }
}
