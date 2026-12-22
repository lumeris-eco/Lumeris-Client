//! The screen in a map: who is there, what the player does with mouse and keys, and what the map server hears of it.
//!
//! From eco.exe: entering and changing maps `0x911850` and `0x883970`, own character `0x539ec0`, order of a frame
//! `0x607d70`, the mouse on the ground `0x91c390` and `0x91f230`, keys `0x91aa50`, NPCs `0x8d93c0`, `0x8d96e0` and
//! `0x8d98e0`, looks `0x8e8610`, leaving `0x68e700` and `0x921d60`, Escape `0x5536b0`.

use crate::actor::{Actor, Asks, Body, Kind, Loaded, Loader};
use crate::camera::Camera;
use crate::info::Texts;
use crate::look::{Npc, REST, Tables, motion};
use crate::scenery::{Land, Scenery, Sight};
use crate::ui::{Command, Control, Desktop, Fade, Painter, Sheet, Window};
use crate::walk::{Gait, Player, Walker, pick, turned};
use eco_assets::map::Map;
use eco_protocol::login::Character;
use eco_protocol::map::{self, Info, Me, News, Outfit, Spot};
use eco_render::{MapView, Renderer, outline_width};
use glam::{Vec2, Vec3};
use std::collections::BTreeMap;
use std::rc::Rc;
use winit::keyboard::NamedKey;

const FADE_SECONDS: f32 = 0.3;
/// The button is held for this long: the character goes on without it.
const AUTO_SECONDS: f32 = 1.5;
/// Between asking to leave and leaving.
const LEAVE_SECONDS: f32 = 5.0;
const DOUBLE_CLICK_SECONDS: f32 = 0.5;

const QUIT: u16 = 0x68;
const LOG_OUT: u16 = 0x39;
const RESUME: u16 = 0x3A;

/// Lines that belong in the chat window.
const NOTICE: u32 = 0xFFFF_FB60;
const NOTICE_SECONDS: f32 = 6.0;
const TITLE: u32 = 0xFFFF_FF99;
/// 0x8e0580
const PARTY: u32 = 0xFF66_FFFF;
/// What the character does while it waits to leave.
const LEAVING: u16 = 135;

/// What has to be done outside of the map.
pub enum Action {
    Send(Vec<u8>),
    /// The screen is dark and a map is being loaded.
    Load,
    Music(u32),
    /// The screen is dark and the server lets the character go.
    Leave,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Until the loading screen is gone.
    Loading,
    /// The map gets light. The character is there after that, and only then the server hears that the map is loaded.
    Appearing,
    Playing,
    /// The screen goes dark before another map.
    Going(u32, Spot),
    /// The same before the characters are shown.
    Leaving,
    Left,
}

/// How far things are seen, by the settings: objects in units, characters and shadows in cells.
#[derive(Clone, Copy)]
pub struct Ranges {
    pub objects: f32,
    pub characters: i32,
    pub shadows: i32,
}

struct Place {
    land: Box<Land>,
    scenery: Scenery,
    player: Player,
}

#[derive(Default)]
struct Mouse {
    /// It went down since the last frame, with Shift or without; or up.
    pressed: Option<bool>,
    released: bool,
    /// For how long the button is down.
    held: Option<f32>,
    /// The character goes on towards the mouse.
    auto: bool,
    /// The last click with the right button, and for how long another one there counts as the second.
    right: Option<(f32, (i32, i32))>,
    /// Notches of the last turn of the wheel since the last frame.
    wheel: f32,
}

#[derive(Default)]
struct Keys {
    /// Left, right, up, down, home, end.
    down: [bool; 6],
    control: bool,
    alt: bool,
    /// An arrow went down since the last frame, which starts nothing yet.
    fresh: bool,
}

const KEYS: [NamedKey; 6] = [
    NamedKey::ArrowLeft,
    NamedKey::ArrowRight,
    NamedKey::ArrowUp,
    NamedKey::ArrowDown,
    NamedKey::Home,
    NamedKey::End,
];

pub struct Field {
    pub desktop: Desktop,
    pub fade: Fade,
    texts: Rc<Texts>,
    loader: Loader,
    state: State,
    /// The map that is loaded, or being loaded, and where the character stands there.
    map: u32,
    spot: Spot,
    place: Option<Place>,
    /// The character on the way from one map to another.
    traveller: Option<Player>,
    /// What came before the map was there.
    early: Vec<News>,
    /// Number of the own character.
    id: u32,
    own: Actor,
    look: Character,
    outfit: Outfit,
    speed: f32,
    others: BTreeMap<u32, (Walker, Actor)>,
    asks: Asks,
    camera: Camera,
    mouse: Mouse,
    keys: Keys,
    /// Until the character may leave, once the server has agreed.
    leaving: Option<f32>,
    notices: Vec<(String, f32)>,
    /// Seconds since the scenery was last drawn, and of the last frame.
    passed: f32,
    dt: f32,
}

fn degrees(direction: u32) -> i32 {
    // The client adds half a degree more for those in between.
    let between = if direction > 7 { 22 } else { 0 };
    (direction & 7) as i32 * 45 + between
}

fn gait(kind: u16) -> Option<Gait> {
    match kind {
        map::WALK => Some(Gait::Walk),
        map::RUN => Some(Gait::Run),
        _ => None,
    }
}

/// Kinds of [`News::Move`] after which someone is somewhere else at once.
fn jumps(kind: u16) -> bool {
    matches!(kind, 0x0D..=0x0F | 0x12 | 0x17)
}

/// Whether the walker still goes on after the step.
fn follow(walker: &mut Walker, map: &Map, to: Vec2, degrees: Option<u16>, kind: u16) {
    let degrees = degrees.map(i32::from);
    if jumps(kind) {
        walker.put(map, to);
        degrees.into_iter().for_each(|d| walker.face(d));
    } else {
        walker.follow(to, gait(kind), degrees);
    }
}

fn point(x: i16, z: i16) -> Vec2 {
    Vec2::new(x.into(), z.into())
}

impl Field {
    pub fn new(
        me: Me,
        texts: Rc<Texts>,
        mut loader: Loader,
        tables: &Tables,
        size: (i32, i32),
    ) -> Self {
        // An earlier map may have been left before everything was there.
        loader.loaded.try_iter().for_each(drop);
        let mut own = Actor::new(Kind::Player);
        own.name.clone_from(&me.character.name);
        let body = Body::Person(Box::new(me.character.clone()), me.outfit.clone());
        own.dress(body, tables, &mut loader);
        loader.land(me.character.map_id);
        let mut field = Self {
            desktop: Desktop::default(),
            fade: Fade::default(),
            texts,
            loader,
            state: State::Loading,
            map: me.character.map_id,
            spot: me.spot,
            place: None,
            traveller: None,
            early: Vec::new(),
            id: me.actor,
            own,
            look: me.character,
            outfit: me.outfit,
            speed: f32::from(me.speed),
            others: BTreeMap::new(),
            asks: Asks::default(),
            camera: Camera::new(),
            mouse: Mouse::default(),
            keys: Keys::default(),
            leaving: None,
            notices: Vec::new(),
            passed: 0.0,
            dt: 0.0,
        };
        field.desktop.resize(size);
        field
    }

    /// Gives the loading thread back.
    pub fn into_loader(self) -> Loader {
        self.loader
    }

    /// Everything that is to be seen at first is loaded.
    pub fn ready(&self) -> bool {
        let others = self.others.values().map(|(_, actor)| actor);
        self.place.is_some() && !others.chain([&self.own]).any(Actor::waiting)
    }

    /// The loading screen is gone.
    pub fn show(&mut self) {
        self.desktop.shelve(false);
        // It may have to go on to another map at once.
        if matches!(self.state, State::Going(..)) {
            return;
        }
        self.state = State::Appearing;
        self.fade.show_in(FADE_SECONDS);
        let name = self.texts.map(self.map);
        self.notice(format!("< {name} >"));
    }

    fn notice(&mut self, line: String) {
        self.notices.push((line, NOTICE_SECONDS));
    }

    /// Takes what the thread has loaded. Fails if a map cannot be read.
    pub fn receive(
        &mut self,
        tables: &Tables,
        renderer: &Renderer,
        actions: &mut Vec<Action>,
    ) -> std::io::Result<()> {
        while let Ok(loaded) = self.loader.loaded.try_recv() {
            match loaded {
                Loaded::Land(id, land) if id == self.map => self.arrive(land?, tables, renderer),
                Loaded::Land(..) => continue,
                Loaded::Figure(ticket, figure) => {
                    let others = self.others.values_mut().map(|(_, actor)| actor);
                    let mut rest = Some(figure);
                    for actor in others.chain([&mut self.own]) {
                        let Some(figure) = rest.take() else { break };
                        rest = actor.arrive(ticket, figure, renderer);
                    }
                    continue;
                }
            }
            let music = self.place.as_ref();
            actions.extend(
                music
                    .and_then(|p| p.land.environment.music)
                    .map(Action::Music),
            );
            for news in std::mem::take(&mut self.early) {
                actions.extend(self.news(news, tables));
            }
        }
        Ok(())
    }

    fn arrive(&mut self, land: Box<Land>, tables: &Tables, renderer: &Renderer) {
        let mut player = match self.traveller.take() {
            Some(mut player) => {
                player.enter(&land.map, self.spot);
                player
            }
            None => Player::new(&land.map, self.spot),
        };
        if self.speed > 0.0 {
            player.walker.speed = self.speed;
        }
        self.camera.enter(land.environment.open_sky);
        let scenery = land.upload(renderer);
        self.place = Some(Place {
            land,
            scenery,
            player,
        });
        let map = self.map;
        for npc in tables.npcs.iter().filter(|n| n.shown && n.map == map) {
            self.npc(npc, None, None, tables);
        }
    }

    fn npc(&mut self, npc: &Npc, at: Option<Spot>, number: Option<u16>, tables: &Tables) {
        let Some(place) = &self.place else { return };
        if let Some((walker, actor)) = self.others.get_mut(&npc.id) {
            match at {
                None if actor.keeps_doing(npc.motion) => return,
                None => {
                    actor.perform(npc.motion, true, 10, false, tables, &mut self.loader);
                    return;
                }
                Some(at) if walker.cell() == (at.cell.0.into(), at.cell.1.into()) => return,
                Some(_) => {}
            }
        }
        let (cell, direction) = match at.filter(|at| at.cell != (0, 0)) {
            Some(at) => (
                (at.cell.0.into(), at.cell.1.into()),
                u32::from(at.direction),
            ),
            None => (npc.cell, npc.direction),
        };
        let number = number.unwrap_or(npc.motion);
        let map = &place.land.map;
        let mut walker = Walker::new(
            map,
            Spot {
                cell: (0, 0),
                direction: 0,
            },
        );
        walker.put(map, map.centre(cell).into());
        walker.face(degrees(direction));
        let mut actor = Actor::new(Kind::Npc).solid(npc.alpha);
        actor.name.clone_from(&npc.name);
        actor.title.clone_from(&npc.title);
        (actor.nameless, actor.scale, actor.shadow) = (npc.nameless, npc.scale, npc.shadow);
        actor.idle = Some(motion(npc.motion));
        actor.perform(number, true, 10, false, tables, &mut self.loader);
        actor.dress(Body::Creature(npc.pict), tables, &mut self.loader);
        self.others.insert(npc.id, (walker, actor));
    }

    /// Something from the map server.
    pub fn news(&mut self, news: News, tables: &Tables) -> Vec<Action> {
        let Some(place) = &mut self.place else {
            self.early.push(news);
            return Vec::new();
        };
        let (map, player) = (&place.land.map, &mut place.player);
        let loader = &mut self.loader;
        match news {
            News::Me(me) => {
                self.look = Character {
                    level: self.look.level,
                    ..me.character
                };
                self.outfit.pictures = me.outfit.pictures;
                self.dress(tables);
                let place = self.place.as_mut();
                place
                    .into_iter()
                    .for_each(|p| p.player.walker.turn(i32::from(me.spot.direction) * 45));
                self.set_speed(me.speed);
            }
            News::MySpeed(speed) => self.set_speed(speed),
            News::MyLevel(level) => self.look.level = level,
            News::Speed { actor, speed } if actor == self.id => self.set_speed(speed),
            News::Speed { actor, speed } => {
                if let Some((walker, _)) = self.others.get_mut(&actor)
                    && speed > 0
                {
                    walker.speed = speed.into();
                }
            }
            News::ChangeMap { map, spot } => {
                player.walker.stop();
                self.mouse = Mouse::default();
                self.state = State::Going(map, spot);
                self.fade.cover_in(FADE_SECONDS);
            }
            News::PutBack { x, z } => player.walker.put(map, point(x, z)),
            News::Move {
                actor,
                x,
                z,
                degrees,
                kind,
            } => {
                if actor == self.id {
                    let walker = &mut player.walker;
                    match jumps(kind) {
                        true => follow(walker, map, point(x, z), degrees, kind),
                        false => walker.go(point(x, z), gait(kind), degrees.map(i32::from)),
                    }
                } else if let Some((walker, _)) = self.others.get_mut(&actor) {
                    follow(walker, map, point(x, z), degrees, kind);
                }
            }
            News::Appear { actor, spot, speed } if actor != self.id => {
                let kind = if actor < 10_000 {
                    Kind::Player
                } else {
                    Kind::Pet
                };
                let mut walker = Walker::new(map, spot);
                if let Some(speed) = speed.filter(|&s| s > 0) {
                    walker.speed = speed.into();
                }
                self.others.insert(actor, (walker, Actor::new(kind)));
                if self.asks.ask(actor) {
                    return vec![Action::Send(map::ask_actor(actor))];
                }
            }
            News::Appear { .. } => {}
            News::Monster {
                actor,
                kind,
                spot,
                speed,
            } => {
                let monster = tables.monsters.get(&kind);
                let (level, color) = monster.map_or((0, None), |m| (m.level, m.color));
                let mut walker = Walker::new(map, spot);
                if speed > 0 {
                    walker.speed = speed.into();
                }
                let mut someone = Actor::new(Kind::Monster { level, color });
                if let Some(monster) = monster {
                    someone.name.clone_from(&monster.name);
                    (someone.scale, someone.set) = (monster.scale, monster.set);
                    someone.dress(Body::Creature(monster.pict), tables, loader);
                }
                self.others.insert(actor, (walker, someone));
            }
            News::Info(info) => return self.info(*info, tables),
            News::Dress { actor, outfit } if actor == self.id => {
                self.outfit = outfit;
                self.dress(tables);
            }
            News::Dress { actor, outfit } => {
                if let Some((_, actor)) = self.others.get_mut(&actor)
                    && let Some(Body::Person(look, _)) = &actor.body
                {
                    let look = look.clone();
                    actor.set = tables.set(&look, &outfit);
                    actor.dress(Body::Person(look, outfit), tables, loader);
                }
            }
            News::Motion {
                actor,
                motion,
                repeat,
                speed,
            } => {
                let (walker, actor) = match self.others.get_mut(&actor) {
                    Some((walker, actor)) => (&*walker, actor),
                    None if actor == self.id => (&player.walker, &mut self.own),
                    None => return Vec::new(),
                };
                let walks = walker.gait.is_some();
                actor.perform(motion, repeat, speed, walks, tables, loader);
            }
            News::Vanish(actor) => {
                self.asks.forget(actor);
                self.others.remove(&actor);
            }
            News::ShowNpc { npc, at, motion } => {
                let known = tables.npcs.iter().find(|n| n.id == npc);
                known
                    .into_iter()
                    .for_each(|n| self.npc(n, at, motion, tables));
            }
            News::HideNpc(npc) => {
                self.others.remove(&npc);
            }
            // TODO: its volume is not used, add when a map that has one is ported.
            News::Music { song, .. } => return vec![Action::Music(song)],
            News::MayLeave(0) => self.leaving = Some(LEAVE_SECONDS),
            News::MayLeave(_) => {}
        }
        Vec::new()
    }

    fn set_speed(&mut self, speed: i16) {
        if speed > 0 {
            self.speed = speed.into();
            if let Some(place) = &mut self.place {
                place.player.walker.speed = self.speed;
            }
        }
    }

    /// The own character has another look.
    fn dress(&mut self, tables: &Tables) {
        self.own.set = tables.set(&self.look, &self.outfit);
        let body = Body::Person(Box::new(self.look.clone()), self.outfit.clone());
        self.own.dress(body, tables, &mut self.loader);
    }

    fn info(&mut self, info: Info, tables: &Tables) -> Vec<Action> {
        let next = self.asks.answered();
        let own = info.actor == self.id;
        let someone = match self.others.get_mut(&info.actor) {
            Some((walker, actor)) => Some((walker.gait.is_some(), actor)),
            None if own => {
                let gait = self.place.as_ref().and_then(|p| p.player.walker.gait);
                Some((gait.is_some(), &mut self.own))
            }
            None => None,
        };
        if let Some((walks, actor)) = someone {
            actor.name.clone_from(&info.character.name);
            actor.party = info.party;
            actor.scale = info.size as f32 * 0.001;
            let body = match info.character.race {
                // A creature has its picture where others wear something on the head.
                0xFF => {
                    let pict = info.outfit.pictures.first().copied().unwrap_or(0);
                    actor.set = tables.partner_set(pict);
                    Body::Creature(pict)
                }
                _ => {
                    actor.set = tables.set(&info.character, &info.outfit);
                    if own {
                        let (level, map_id) = (self.look.level, self.look.map_id);
                        self.look = Character {
                            level,
                            map_id,
                            ..info.character.clone()
                        };
                        self.outfit.clone_from(&info.outfit);
                    }
                    Body::Person(Box::new(info.character), info.outfit)
                }
            };
            let (motion, repeat) = match (info.rest, info.motion) {
                (1 | 2, _) => (tables.act(actor.set, REST).parse().unwrap_or(0), false),
                (_, motion) => (motion, true),
            };
            if motion != 0 && !actor.repeats() {
                actor.perform(motion, repeat, 10, walks, tables, &mut self.loader);
            }
            actor.dress(body, tables, &mut self.loader);
        }
        next.map(|actor| Action::Send(map::ask_actor(actor)))
            .into_iter()
            .collect()
    }

    fn aspect(&self) -> f32 {
        self.desktop.size.0.max(1) as f32 / self.desktop.size.1.max(1) as f32
    }

    /// Where the mouse points on the ground.
    fn pick(&self) -> Option<(i32, i32)> {
        let place = self.place.as_ref()?;
        let ((x, y), (width, height)) = (self.desktop.cursor, self.desktop.size);
        let at = Vec2::new(x as f32 / width as f32, y as f32 / height as f32);
        let back = self.camera.matrix(self.aspect(), None).inverse();
        let there = back.project_point3(Vec3::new(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 1.0));
        let eye = self.camera.eye();
        let cell = place.player.walker.cell();
        pick(&place.land.map, cell, eye, there - eye).map(|(cell, _)| cell)
    }

    /// The place in the window of a point in the map, unless it is behind the camera.
    fn project(&self, at: Vec3) -> Option<Vec2> {
        let clip = self.camera.matrix(self.aspect(), None) * at.extend(1.0);
        let (width, height) = self.desktop.size;
        let half = Vec2::new(width as f32, height as f32) / 2.0;
        let at = Vec2::new(clip.x, -clip.y) / clip.w;
        (clip.w > 0.0).then(|| (at + 1.0) * half)
    }

    fn position(&self) -> Vec3 {
        let place = self.place.as_ref();
        place.map_or(Vec3::ZERO, |p| p.player.walker.position(&p.land.map))
    }

    /// The left button on the ground.
    pub fn press(&mut self, shift: bool) {
        self.mouse.pressed = Some(shift);
    }

    pub fn release(&mut self) {
        self.mouse.released = true;
    }

    pub fn right_button(&mut self, down: bool) {
        if !down {
            self.turn_camera(self.dt);
            self.camera.release();
            return;
        }
        if self.desktop.covered() {
            return;
        }
        let (x, y) = self.desktop.cursor;
        let near = |(a, b): (i32, i32)| (a - x).abs() <= 2 && (b - y).abs() <= 2;
        match self.mouse.right.take() {
            Some((_, at)) if near(at) => self.camera.turn_to(0.0),
            _ => self.mouse.right = Some((DOUBLE_CLICK_SECONDS, (x, y))),
        }
        self.camera.press((x as f32, y as f32));
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.desktop.mouse_move(x, y);
    }

    /// Once in a frame, however often the mouse has moved (`0x915a10`).
    fn turn_camera(&mut self, dt: f32) {
        let (x, y) = self.desktop.cursor;
        // That is where the mouse is said to be when it has left the window.
        if (x, y) != (-1, -1) {
            let at = (x as f32, y as f32);
            self.camera.drag(at, self.keys.control, dt);
        }
    }

    /// In notches. Only the last one in a frame counts (`0x915880`).
    pub fn wheel(&mut self, up: f32) {
        if !self.desktop.covered() {
            self.mouse.wheel = up;
        }
    }

    pub fn key(&mut self, key: NamedKey, down: bool) {
        if let Some(i) = KEYS.iter().position(|k| *k == key) {
            // Up counts whoever has the keys now.
            let down = down && self.desktop.idle();
            self.keys.fresh |= down && !self.keys.down[i] && i < 4;
            self.keys.down[i] = down;
        }
    }

    pub fn modifiers(&mut self, control: bool, alt: bool) {
        (self.keys.control, self.keys.alt) = (control, alt);
    }

    /// No key and no button is down any more, as far as one can know.
    pub fn lose_focus(&mut self) {
        self.keys = Keys::default();
        self.camera.release();
        self.mouse = Mouse::default();
    }

    /// Escape, or the cross in the corner: asks whether to leave.
    pub fn ask_to_leave(&mut self) {
        if self.desktop.window(QUIT).is_some() {
            self.desktop.close(QUIT);
            return;
        }
        if self.state != State::Playing || self.leaving.is_some() {
            return;
        }
        let (width, height) = self.desktop.size;
        let button = |id, y, v| {
            Control::button(id, [18, y, 200, 19], Sheet::Leave, (0, v)).looks([0, 1, 2, 3, 0])
        };
        let mut window = Window {
            id: QUIT,
            at: ((width - 236) / 2, (height - 82) / 2),
            size: (236, 82),
            modal: true,
            controls: vec![button(RESUME, 18, 76), button(LOG_OUT, 45, 0)],
            ..Default::default()
        };
        window.focus_on(RESUME);
        self.desktop.open(window);
    }

    /// Escape: closes the question, or takes the keys from a window, or asks.
    pub fn escape(&mut self) {
        if self.desktop.window(QUIT).is_some() || self.desktop.idle() {
            self.ask_to_leave();
        }
        self.desktop.leave();
    }

    pub fn command(&mut self, (window, control): Command) -> Vec<Action> {
        self.desktop.close(window);
        if (window, control) != (QUIT, LOG_OUT) {
            return Vec::new();
        }
        if let Some(place) = &mut self.place {
            place.player.walker.halt();
        }
        [map::act(LEAVING, true), map::LEAVE.to_vec()]
            .map(Action::Send)
            .into()
    }

    /// Goes to where the mouse is, or only looks there.
    fn click(&mut self, shift: bool) -> Option<Vec<u8>> {
        let cell = self.pick()?;
        let place = self.place.as_mut()?;
        let map = &place.land.map;
        if cell == place.player.walker.cell() {
            return None;
        }
        let (x, z) = map.centre(cell);
        if shift {
            return place.player.turn_to(Vec3::new(x, 0.0, z), map);
        }
        place.player.go((x, z).into());
        None
    }

    /// As long as the button is held: towards the mouse.
    fn pull(&mut self) {
        let (x, y) = self.desktop.cursor;
        let own = self.project(self.position()).filter(|_| (x, y) != (-1, -1));
        let Some(own) = own else { return };
        let way = Vec2::new(x as f32 - own.x, own.y - y as f32).normalize_or_zero();
        self.go_towards(way);
    }

    fn go_towards(&mut self, way: Vec2) {
        let way = turned(way, self.camera.yaw());
        if let Some(place) = self.place.as_mut().filter(|_| way != Vec2::ZERO) {
            place.player.go_towards(way, &place.land.map);
        }
    }

    fn input(&mut self, dt: f32) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        if let Some(held) = &mut self.mouse.held {
            *held += dt;
            self.mouse.auto |= *held > AUTO_SECONDS;
        }
        if self.mouse.held.is_some() || self.mouse.auto {
            self.pull();
        }
        // A message box has the keys, and nothing beside it can be clicked (`0x54c530`).
        let pressed = self.mouse.pressed.take();
        if let Some(shift) = pressed.filter(|_| self.desktop.idle()) {
            if !shift {
                (self.mouse.auto, self.mouse.held) = (false, Some(0.0));
            }
            packets.extend(self.click(shift));
        }
        let released = std::mem::take(&mut self.mouse.released);
        if released
            && self.mouse.held.take().is_some()
            && !self.mouse.auto
            && !self.desktop.covered()
            && self.desktop.idle()
        {
            packets.extend(self.click(false));
        }
        packets
    }

    fn use_keys(&mut self, dt: f32) {
        let Keys {
            down: [left, right, up, down, home, end],
            control,
            alt,
            ..
        } = self.keys;
        let one = |minus: bool, plus: bool| f32::from(plus) - f32::from(minus);
        if control {
            // The first one that applies.
            let (around, tilt, away) = match () {
                _ if left || right => (if left { -1.0 } else { 1.0 }, 0.0, 0.0),
                _ if up || down => (0.0, if up { 1.0 } else { -1.0 }, 0.0),
                _ => (0.0, 0.0, one(home, end)),
            };
            self.camera.keys(around, tilt, away, dt);
            return;
        }
        // They stay down while a window has the keys, and then go on.
        if !(left || right || up || down) || alt || !self.desktop.idle() {
            return;
        }
        if std::mem::take(&mut self.keys.fresh) {
            (self.mouse.held, self.mouse.auto) = (None, false);
            return;
        }
        let across = if left { -1.0 } else { f32::from(right) };
        let ahead = if up { 1.0 } else { -f32::from(down) };
        self.go_towards(Vec2::new(across, ahead));
    }

    /// The next frame. Also gives the sounds of the own character.
    pub fn update(&mut self, dt: f32, tables: &Tables, ranges: Ranges) -> (Vec<Action>, Vec<u32>) {
        self.dt = dt;
        self.passed += dt;
        let right = self.mouse.right.map(|(left, at)| (left - dt, at));
        self.mouse.right = right.filter(|(left, _)| *left > 0.0);
        self.camera.zoom(std::mem::take(&mut self.mouse.wheel), dt);
        self.turn_camera(dt);
        self.desktop.update(dt);
        self.fade.update(dt);
        self.notices.iter_mut().for_each(|(_, left)| *left -= dt);
        self.notices.retain(|(_, left)| *left > 0.0);
        let mut actions = Vec::new();
        match self.state {
            // Until the other screen takes over.
            State::Loading | State::Left => return (actions, Vec::new()),
            State::Appearing if !self.fade.running() => {
                self.state = State::Playing;
                self.own.appear();
                self.asks = Asks::default();
                actions.push(Action::Send(map::MAP_LOADED.to_vec()));
            }
            State::Going(map, spot) if !self.fade.running() => {
                self.state = State::Loading;
                (self.map, self.spot) = (map, spot);
                self.traveller = self.place.take().map(|p| p.player);
                self.asks = Asks::default();
                self.others.clear();
                self.loader.land(map);
                actions.push(Action::Load);
                return (actions, Vec::new());
            }
            State::Leaving if !self.fade.running() => {
                self.state = State::Left;
                actions.push(Action::Leave);
                return (actions, Vec::new());
            }
            _ => {}
        }
        let Some(place) = &mut self.place else {
            return (actions, Vec::new());
        };
        let map = &place.land.map;
        let steps = place.player.update(dt, map);
        let walked = place.player.walker.gait.is_some();
        actions.extend(steps.into_iter().map(Action::Send));
        let own = place.player.walker.cell();
        let sounds = self
            .own
            .update(dt, &place.player.walker, 0, ranges.characters, tables);
        for (walker, actor) in self.others.values_mut() {
            walker.update(dt, map);
            let cell = walker.cell();
            let away = (cell.0 - own.0).abs().max((cell.1 - own.1).abs());
            // TODO: nobody else is heard, add with sounds that get softer with distance.
            actor.update(dt, walker, away, ranges.characters, tables);
        }
        let questions = self.asks.update(dt).into_iter().map(map::ask_actor);
        actions.extend(questions.map(Action::Send));
        if self.state == State::Playing {
            let packets = self.input(dt);
            actions.extend(packets.into_iter().map(Action::Send));
            self.use_keys(dt);
            self.wait_to_leave(dt, walked, &mut actions);
        } else {
            (self.mouse.pressed, self.mouse.released) = (None, false);
        }
        let height = 140.0 * self.own.scale;
        self.camera.follow(self.position(), height);
        self.camera.update(dt);
        (actions, sounds)
    }

    /// Whoever walks stays.
    fn wait_to_leave(&mut self, dt: f32, walked: bool, actions: &mut Vec<Action>) {
        let Some(left) = &mut self.leaving else {
            return;
        };
        if walked {
            self.leaving = None;
            actions.push(Action::Send(map::STAY.to_vec()));
            self.notice(self.texts.get("GAME_LOG_CANCELED_LOGOUT").to_owned());
            return;
        }
        let before = left.floor();
        *left -= dt;
        let now = left.floor();
        if *left <= 0.0 {
            self.leaving = None;
            self.state = State::Leaving;
            self.fade.cover_in(FADE_SECONDS);
        } else if now < before {
            let text = self.texts.get("GAME_LOG_REMAINS_LOGOUT");
            self.notice(format!("{text}{} sec", now + 1.0));
        }
    }

    pub fn draw_scene(&mut self, renderer: &Renderer, target: &wgpu::Texture, ranges: Ranges) {
        let (aspect, player) = (self.aspect(), self.position());
        let passed = std::mem::take(&mut self.passed);
        let Some(place) = &mut self.place else { return };
        let Place { land, scenery, .. } = place;
        let camera = &self.camera;
        let (eye, far) = (camera.eye(), camera.matrix(aspect, None));
        let sight = Sight {
            player,
            target: camera.target(),
            eye,
            range: ranges.objects,
            near: camera.matrix(aspect, Some(ranges.objects + eye.distance(player))),
            far,
        };
        scenery.update(passed, land, &sight, renderer);
        let mut layers = scenery.layers(land);
        let mut feet = Vec::new();
        let own = (&place.player.walker, &self.own);
        let own = (self.state != State::Appearing).then_some(own);
        let others = self.others.values().map(|(walker, actor)| (walker, actor));
        let middle = place.player.walker.cell();
        for (walker, actor) in others.chain(own) {
            let at = walker.position(&land.map);
            let Some((drawables, faint)) = actor.place(renderer, at, walker.rotation()) else {
                continue;
            };
            let list = match faint {
                true => &mut layers.fading,
                false => &mut layers.characters,
            };
            list.extend(drawables);
            let cell = walker.cell();
            let away = (cell.0 - middle.0).abs().max((cell.1 - middle.1).abs());
            // TODO: with shadows in the shape of the character everyone has one, leave some out once it is seen.
            if actor.shadow && away <= ranges.shadows.min(ranges.characters) {
                feet.push(at);
            }
        }
        let view = MapView {
            view_projection: far,
            sky: camera.sky(aspect),
            shadow: camera.shadow(player, aspect, ranges.shadows as f32 * 100.0),
            outline: outline_width(camera.distance()),
            fog: land.environment.fog,
            light: land.light,
        };
        renderer.draw_map(target, &view, layers, &feet);
    }

    /// `hidden`: the player wants to see the scene only.
    pub fn draw(&self, painter: &mut Painter, hidden: bool) {
        if let Some(place) = self.place.as_ref().filter(|_| !hidden) {
            let own = (&place.player.walker, &self.own);
            let own = (self.state != State::Appearing).then_some(own);
            let others = self.others.values().map(|(walker, actor)| (walker, actor));
            for (walker, actor) in others.chain(own) {
                self.label(painter, walker.position(&place.land.map), actor);
            }
            // TODO: these belong in the chat window, move them there once it is ported.
            let bottom = self.desktop.size.1 - 40;
            for ((line, _), y) in self
                .notices
                .iter()
                .rev()
                .zip((0..).map(|i| bottom - i * 14))
            {
                painter
                    .small
                    .draw(&mut painter.ui, (8, y), line, NOTICE, true);
            }
        }
        self.desktop.draw(painter, &self.fade);
    }

    fn label(&self, painter: &mut Painter, feet: Vec3, actor: &Actor) {
        let height = actor.label().map(|height| Vec3::Y * height);
        let Some(at) = height.and_then(|height| self.project(feet + height)) else {
            return;
        };
        let x = at.x as i32 - painter.small.width(&actor.name) / 2;
        let y = at.y as i32;
        let color = actor.color(self.look.level);
        let Painter { ui, small, .. } = painter;
        small.draw(ui, (x, y - 16), &actor.party, PARTY, true);
        small.draw(ui, (x, y), &actor.name, color, true);
        if !actor.title.is_empty() {
            small.draw(ui, (x, y - 16), &actor.title, TITLE, true);
        }
    }
}
