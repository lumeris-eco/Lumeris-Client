//! The screen in a map: who is there, what the player does with mouse and keys, and what the map server hears of it.
//!
//! From eco.exe: entering and changing maps `0x911850` and `0x883970`, own character `0x539ec0`, order of a frame
//! `0x607d70`, the mouse on the ground `0x91c390` and `0x91f230`, keys `0x91aa50`, NPCs `0x8d93c0`, `0x8d96e0` and
//! `0x8d98e0`, looks `0x8e8610`, leaving `0x68e700` and `0x921d60`, Escape `0x5536b0`.

mod cast;
mod combat;
mod company;

use self::company::Company;
use crate::actor::{Actor, Asks, Body, Kind, Loaded, Loader};
use crate::bag::Bag;
use crate::bar::{self, Bar};
use crate::camera::Camera;
use crate::create_ui::Lists;
use crate::doll::Doll;
use crate::effect::{GENERAL, Seen, Start, World};
use crate::event::{self, Deed, Event};
use crate::fight::{self, Hunt, Order};
use crate::gallery::{self, Gallery};
use crate::ground::{self, Ground};
use crate::hud::{ANNOUNCEMENT, Hud, LINE, Now, PARTY as PARTY_CHAT, RING as RING_CHAT, SYSTEM};
use crate::info::Texts;
use crate::item_info::{Details, INFO};
use crate::look::{Npc, REST, Tables, motion};
use crate::menu::{self, Menu, Rows};
use crate::noises::Noises;
use crate::numbers::Numbers;
use crate::options::Options;
use crate::pointer;
use crate::quests;
use crate::scenery::{Land, Scenery, Sight};
use crate::search;
use crate::shop::{self, Shop};
use crate::show::{self, Shows};
use crate::signs;
use crate::skills::{self, Book, Icons};
use crate::social_ui;
use crate::sound::{Level, Sound};
use crate::status_ui::{self, Status};
use crate::stock::{self, Purpose, Shelf, Stock, slot_item};
use crate::storage::{STORAGE, Storage};
use crate::text::Text;
use crate::trade::{TRADE, Trade};
use crate::ui::{Command, Control, Desktop, Fade, MESSAGE, Painter, Sheet, Window, message_box};
use crate::values::{Values, Wearer};
use crate::walk::{Gait, Player, Walker, pick, turned};
use crate::walls;
use crate::world_map;
use crate::worn::LOOK;
use eco_assets::map::Map;
use eco_assets::ssp::Skills;
use eco_assets::tex::Texture;
use eco_protocol::goods::Goods;
use eco_protocol::ground::Ground as Lies;
use eco_protocol::item::{self, Carried};
use eco_protocol::login::Character;
use eco_protocol::map::{self, Audience, Info, Me, News, Outfit, Spot};
use eco_protocol::script::{self, Script};
use eco_protocol::stats::Stats;
use eco_render::ui::TextureId;
use eco_render::{MapView, Renderer, outline_width};
use glam::{IVec2, Vec2, Vec3};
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

const TITLE: u32 = 0xFFFF_FF99;
/// 0x8e0580
const PARTY: u32 = 0xFF66_FFFF;
/// What the character does while it waits to leave.
const LEAVING: u16 = 135;

/// What has to be done outside of the map.
pub enum Action {
    Send(Vec<u8>),
    /// For the login server.
    Login(Vec<u8>),
    /// The screen is dark and a map is being loaded.
    Load,
    Music(u32),
    /// The screen is dark and the server lets the character go.
    Leave,
    /// Opens or closes the settings.
    Options,
    Sound(u32),
    /// One that comes from somewhere on the map.
    Heard(u32, Level),
    /// Sounds and music of a script.
    Script(Script),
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
    /// Effects may shake the camera.
    pub shakes: bool,
}

struct Place {
    noises: Noises,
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

const BAR_KEYS: [NamedKey; 12] = [
    NamedKey::F1,
    NamedKey::F2,
    NamedKey::F3,
    NamedKey::F4,
    NamedKey::F5,
    NamedKey::F6,
    NamedKey::F7,
    NamedKey::F8,
    NamedKey::F9,
    NamedKey::F10,
    NamedKey::F11,
    NamedKey::F12,
];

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
    /// A script has taken the player out of sight (`0x904c00`).
    hidden: bool,
    pub fade: Fade,
    texts: Rc<Texts>,
    loader: Loader,
    pub shows: Shows,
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
    hud: Hud,
    menu: Menu,
    lists: Rc<Lists>,
    pub bag: Bag,
    stock: Stock,
    shop: Shop,
    storage: Storage,
    trade: Trade,
    details: Details,
    doll: Doll,
    /// The item that the right button was pressed on: window, control and number.
    look_at: Option<(u16, u16, u32)>,
    status: Status,
    values: Values,
    event: Event,
    company: Company,
    portrait: Portrait,
    gallery: Gallery,
    ground: Ground,
    /// A message box that is still to open.
    message: Option<String>,
    /// Seconds since the scenery was last drawn, and of the last frame.
    passed: f32,
    dt: f32,
    hunt: Hunt,
    numbers: Numbers,
    skills: Skills,
    book: Book,
    icons: Icons,
    pub bar: Bar,
}

/// The large picture of an NPC behind the windows.
#[derive(Default)]
struct Portrait {
    npc: Option<u32>,
    /// Left, middle or right.
    side: u32,
    down: i32,
    fresh: Option<Texture>,
    id: Option<TextureId>,
    /// None until it is loaded.
    size: Option<(i32, i32)>,
}

impl Portrait {
    fn draw(&mut self, painter: &mut Painter, (width, height): (i32, i32)) {
        if let Some(picture) = self.fresh.take() {
            self.size = Some((picture.width as i32, picture.height as i32));
            match self.id {
                Some(id) => painter.ui.replace(id, &picture),
                None => self.id = Some(painter.ui.add(&picture)),
            }
        }
        let Some((id, (w, h))) = self.id.zip(self.size) else {
            return;
        };
        let left = width * (self.side as i32 + 1) / 4 - w / 2;
        let bottom = height + self.down;
        let to = [left, bottom - h, left + w, bottom];
        painter.ui.picture(id, to, [0, 0, w, h], 0xFFFF_FFFF);
    }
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
        lists: Rc<Lists>,
        rows: Rc<Rows>,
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
        loader.fights();
        own.engage(tables, &mut loader);
        let mut field = Self {
            desktop: Desktop::default(),
            hidden: false,
            fade: Fade::default(),
            hud: Hud::new(me.character.name.clone(), texts.clone(), lists.clone()),
            menu: Menu::new(rows),
            lists,
            bag: Bag::default(),
            stock: Stock::default(),
            shop: Shop::default(),
            storage: Storage::default(),
            trade: Trade::default(),
            details: Details::default(),
            doll: Doll::default(),
            look_at: None,
            status: Status::default(),
            values: Values::default(),
            event: Event::default(),
            company: Company::default(),
            portrait: Portrait::default(),
            gallery: Gallery::default(),
            ground: Ground::default(),
            message: None,
            texts,
            loader,
            shows: Shows::default(),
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
            passed: 0.0,
            dt: 0.0,
            hunt: Hunt::default(),
            numbers: Numbers::default(),
            skills: Skills::default(),
            book: Book::default(),
            icons: Icons::default(),
            bar: Bar::default(),
        };
        field.bag.range = me.range.into();
        field.company.circle.me = me.person;
        field.desktop.resize(size);
        field.desktop.put_behind(Menu::window());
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
        match std::mem::take(&mut self.fade.way) {
            0 => self.fade.show_in(FADE_SECONDS),
            // The script that led here shows it (`0x911850`).
            way => self.fade.white |= way == 2,
        }
        let name = self.texts.map(self.map);
        self.notice(format!("< {name} >"));
    }

    fn notice(&mut self, line: String) {
        self.hud.log(SYSTEM, "", &line);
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
                Loaded::Portrait(npc, picture) => {
                    // Without its picture the NPC still talks.
                    if self.portrait.npc == Some(npc) {
                        self.portrait.fresh = picture.ok().flatten();
                    }
                    continue;
                }
                Loaded::Picture(which, picture) => {
                    self.gallery.loaded(which, picture);
                    continue;
                }
                Loaded::Icon(id, picture) => {
                    if let Some(picture) = self.ground.loaded(id, picture) {
                        self.stock.loaded(id, picture);
                    }
                    continue;
                }
                Loaded::Effect(id, art) => {
                    self.shows.effects.loaded(id, art, renderer);
                    continue;
                }
                Loaded::Fights(skills, pictures) => {
                    self.skills = skills;
                    self.numbers.loaded(pictures);
                    continue;
                }
                Loaded::Skill(id, picture) => {
                    self.icons.loaded(id, picture);
                    continue;
                }
                Loaded::Continent(world, picture) => {
                    self.company.world.loaded(world, picture);
                    continue;
                }
                Loaded::Emblem(file, picture) => {
                    self.company.ui.loaded(file, picture);
                    continue;
                }
                Loaded::Figure(ticket, figure) => {
                    let others = self.others.values_mut().map(|(_, actor)| actor);
                    let mut rest = Some(figure);
                    for actor in others.chain([&mut self.own]) {
                        let Some(figure) = rest.take() else { break };
                        rest = actor.arrive(ticket, figure, renderer);
                    }
                    if let Some(figure) = rest {
                        self.doll.arrive(ticket, figure, renderer);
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
        self.event.arrive();
        self.ground.clear();
        self.camera.enter(land.environment.open_sky);
        let scenery = land.upload(renderer);
        self.hud
            .enter(self.texts.map(self.map), land.picture.clone());
        self.company.world.enter(&land.map);
        self.place = Some(Place {
            noises: Noises::new(&land.environment.noises, &land.map),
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
        if let News::Script(script) = news {
            if matches!(script, Script::Picture { waits: false, .. }) {
                return self.happen(News::Script(script), tables);
            }
            let begins = script == Script::Begin;
            self.event.hear(script);
            let stop = begins.then(|| place.player.stay(&place.land.map));
            return stop.flatten().map(Action::Send).into_iter().collect();
        }
        match self.event.hold(news) {
            Some(news) => self.happen(news, tables),
            None => Vec::new(),
        }
    }

    /// What the script does here.
    fn play(&mut self, deeds: Vec<Deed>, tables: &Tables) -> Vec<Action> {
        let mut actions = Vec::new();
        for deed in deeds {
            match deed {
                Deed::Send(packet) => actions.push(Action::Send(packet)),
                Deed::Sound(id) => actions.push(Action::Sound(id)),
                Deed::News(news) => actions.extend(self.happen(news, tables)),
                Deed::Motion(npc, motion, repeat) => {
                    let known = tables.npcs.iter().find(|n| n.id == npc);
                    let motion = motion.or(known.map(|n| n.motion));
                    if let Some((_, actor)) = self.others.get_mut(&npc)
                        && let Some(motion) = motion
                    {
                        actor.perform(motion, repeat, 10, false, tables, &mut self.loader);
                    }
                }
            }
        }
        actions
    }

    fn happen(&mut self, news: News, tables: &Tables) -> Vec<Action> {
        self.note(&news);
        self.company.overhear(&news, self.id);
        let news = match news {
            News::Fight(fight) => return self.fight(fight, tables),
            News::Skill(skill) => return self.skill(skill, tables),
            News::World(world) => {
                self.world(world, tables);
                return Vec::new();
            }
            news => news,
        };
        let Some(place) = &mut self.place else {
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
            News::MyLevels(levels) => {
                self.look.level = levels.level;
                self.values.left = None;
                self.hud.own.levels = levels;
            }
            News::MyJob { job, joint } => (self.hud.own.job, self.hud.own.joint) = (job, joint),
            News::Points {
                actor,
                most,
                points,
            } if actor == self.id => {
                let own = &mut self.hud.own;
                match most {
                    true => own.most = points,
                    false => {
                        // Whoever is hurt stays (`0x821d30`).
                        let hurt = points[0] < own.points[0];
                        own.points = points;
                        if hurt && self.leaving.is_some() {
                            return vec![self.stay()];
                        }
                    }
                }
            }
            News::Points { .. } => {}
            News::Experience(shares) => self.hud.own.shares = shares,
            News::Say { actor, text } => self.hear(actor, &text),
            News::Group {
                audience,
                name,
                text,
            } => {
                let id = match audience {
                    Audience::Party => PARTY_CHAT,
                    _ => RING_CHAT,
                };
                if !self.hud.forbids(&text) {
                    if id == PARTY_CHAT {
                        self.say_to_party(&name, &text);
                    }
                    self.hud.log(id, &name, &text);
                }
            }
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
                // Whoever jumps is seen where it was and where it comes to, and appears once more (`0x902b40`).
                let jumper = match self.others.get_mut(&actor) {
                    _ if !jumps(kind) => None,
                    None if actor == self.id => Some((&player.walker, &mut self.own)),
                    other => other.map(|(walker, actor)| (&*walker, actor)),
                };
                if let Some((walker, someone)) = jumper {
                    let (x, z) = point(x, z).into();
                    let there = Vec3::new(x, map.ground(x, z), z);
                    self.shows.jump(kind, [walker.position(map), there]);
                    someone.appear();
                }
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
                    combat::mark(&monster.kind, &mut someone.fight);
                    someone.fight.undead = monster.undead;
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
                self.shows.vanish(actor);
            }
            News::ShowNpc { npc, at, motion } => {
                let known = tables.npcs.iter().find(|n| n.id == npc);
                known
                    .into_iter()
                    .for_each(|n| self.npc(n, at, motion, tables));
            }
            News::HideNpc(npc) => {
                self.others.remove(&npc);
                self.shows.vanish(npc);
            }
            News::Script(
                script @ (Script::Sound { .. }
                | Script::ChangeSound { .. }
                | Script::StopSound(_)
                | Script::Jingle(_)
                | Script::StopJingle
                | Script::StopMusic
                | Script::MusicVolume(_)),
            ) => return vec![Action::Script(script)],
            News::Script(Script::Picture {
                file, size, title, ..
            }) => {
                self.desktop.close(gallery::WINDOW);
                self.gallery.open(file, size, title, loader);
            }
            News::Script(Script::ClosePicture) => {
                self.desktop.close(gallery::WINDOW);
                self.gallery.close();
            }
            // TODO: a pet stays in sight, add with pets.
            News::Script(Script::Hide(on)) => self.hidden = on,
            News::Script(Script::Dress { npc, pict }) => {
                if let Some((_, actor)) = self.others.get_mut(&npc) {
                    actor.dress(Body::Creature(pict), tables, loader);
                }
            }
            News::Script(Script::Walk {
                npc,
                cell,
                speed,
                direction,
                motion,
            }) => {
                let Some((walker, actor)) = self.others.get_mut(&npc) else {
                    return Vec::new();
                };
                let direction = direction.map(|d| degrees(d.into()));
                match cell {
                    Some((x, y)) => {
                        if speed > 0 {
                            walker.speed = speed.into();
                        }
                        let to = map.centre((x.into(), y.into()));
                        walker.follow(to.into(), Some(Gait::Run), direction);
                    }
                    None => direction.into_iter().for_each(|d| walker.turn(d)),
                }
                if !actor.keeps_doing(motion) {
                    actor.perform(motion, true, 10, cell.is_some(), tables, loader);
                }
            }
            News::Effect(effect) => self.shows.hear(effect),
            News::Ground(Lies::Appear(lying)) => {
                let known = lying.source == self.id || self.others.contains_key(&lying.source);
                self.ground.appear(*lying, map, known);
            }
            News::Ground(Lies::Vanish(id)) => self.ground.vanish(id),
            // Somebody else was faster (`0x8654e0`).
            News::Carried(Carried::PickedUp(id, -1)) => self.ground.vanish(id),
            News::Carried(Carried::PickedUp(_, code)) if !matches!(code, -99 | -16..=0) => {
                self.message = Some(format!("pickup_item, error code [ {code}]"));
            }
            // Both in a box (`0x847bc0`).
            News::Carried(Carried::Dropped(id, -2)) => {
                self.bag.hear(Carried::Remove(id));
                self.message = Some(self.texts.get("GAME_SMSG_ITEM_DROPERR2").to_owned());
            }
            News::Carried(Carried::Dropped(_, code)) if !matches!(code, -21..=-15 | -11..=0) => {
                self.message = Some(format!("drop_item, error code [ {code}]"));
            }
            News::Carried(carried) => {
                for (name, number) in self.bag.hear(carried) {
                    let text = self.texts.get(&name);
                    let text = match number {
                        Some(n) => text.replace("%d", &n.to_string()),
                        None => text.to_owned(),
                    };
                    if !text.is_empty() {
                        self.hud.log(SYSTEM, "", &text);
                    }
                }
            }
            News::Goods(goods) => {
                let (desktop, texts) = (&mut self.desktop, &self.texts);
                self.shop.hear(&goods, &self.bag, desktop, texts);
                let mut deeds = self.storage.hear(goods.clone(), desktop, texts);
                self.company.circle.trading &= goods != Goods::TradeOver;
                let (own, bag) = (&self.own.name, &mut self.bag);
                deeds.extend(self.trade.hear(goods, own, bag, desktop, texts));
                self.company.circle.trading |= self.trade.open();
                return self.manage(deeds, tables);
            }
            News::Stats(Stats::Attack { actor, kind }) => {
                if actor == self.id {
                    self.values.attack = kind;
                }
            }
            News::Stats(stats) => {
                if matches!(stats, Stats::Fighting(_)) {
                    self.values.preview = None;
                    self.status.changed();
                }
                self.values.hear(stats);
            }
            News::Social(social) => return self.hear_social(social, tables),
            News::Quest(quest) => return self.hear_quest(quest, tables),
            // The queue has all others.
            News::Script(_) | News::Fight(_) | News::Skill(_) | News::World(_) => {}
            // The client reads whether it repeats and how loud it is, and uses neither.
            News::Music { song, .. } => {
                let own = place.land.environment.music;
                let song = Some(song).filter(|&s| s as i32 >= 0).or(own);
                return vec![song.map_or(Action::Script(Script::StopMusic), Action::Music)];
            }
            News::MayLeave(0) => self.leaving = Some(LEAVE_SECONDS),
            News::MayLeave(_) => {}
        }
        Vec::new()
    }

    /// What the player does with items, with the mouse and by waiting.
    fn use_items(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<stock::Deed> {
        // An attack or a skill also keeps the hands full (`0x914eb0`).
        let fights = self.hunt.waiting || self.own.fight.holds();
        let busy = self.busy() || self.hud.own.points[0] == 0 || fights;
        let state = (self.id, self.look.gender, busy, self.keys.control);
        let wearer = self.wearer();
        let mut shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        // The windows that take something out of the bag come before the bag.
        let mut deeds = self.trade.mouse(&mut self.desktop, &mut shelf, text);
        deeds.extend(self.storage.mouse(&mut self.desktop, &mut shelf, text));
        self.storage.update(dt);
        if let Some(place) = &self.place {
            let (desktop, loader) = (&mut self.desktop, &mut self.loader);
            self.doll
                .update(dt, &self.own, &place.land.map, desktop, tables, loader);
        }
        let own = &self.hud.own;
        let asked = self
            .status
            .update(dt, own, &mut self.values, &mut self.desktop);
        deeds.extend(asked);
        if let Some((window, control, id)) = self.look_at.take() {
            let item = match window {
                STORAGE => self.storage.item(id).cloned(),
                TRADE => (self.trade.item(control, id).or_else(|| self.bag.get(id))).cloned(),
                stock::ITEMS | stock::EQUIPMENT => self.bag.get(id).cloned(),
                bar::WINDOW => self.bar.item(id, &self.bag).cloned(),
                LOOK => self.company.worn.item(id).cloned(),
                _ if shop::WINDOWS.contains(&window) => self.shop.item(id, &self.bag, tables),
                // TODO: skills have a window like this too (`0x68a950`), add it with that.
                _ => None,
            };
            if let Some(item) = item {
                self.details.show(item, &mut self.desktop, &self.texts);
            }
        }
        let (bag, desktop) = (&mut self.bag, &mut self.desktop);
        self.stock
            .mouse(bag, desktop, state, tables, &self.texts, text, &mut deeds);
        deeds.extend(self.stock.update(dt, bag, desktop));
        deeds.extend(self.shop.mouse(desktop, bag, tables, &self.texts));
        deeds
    }

    /// Skills and items that were clicked twice, or are on a key.
    fn use_shortcuts(&mut self, tables: &Tables, text: &Text) -> Vec<Action> {
        let desktop = &mut self.desktop;
        let packets = match self.bar.mouse(&self.bag, desktop) {
            Some(bar::Entry::Skill(id, level)) if self.book.knows(id) => self.use_skill(id, level),
            Some(bar::Entry::Skill(..)) => {
                let line = self.texts.get("GAME_SKILL_USE_ERR_NOTSTATE").to_owned();
                self.notice(line);
                Vec::new()
            }
            Some(bar::Entry::Item(kind)) => {
                // As with two clicks on it in the bag, but never into a warehouse or a trade.
                let item = bar::item(kind, &self.bag).map(|id| (bar::WINDOW, id));
                desktop.twice = item.or(desktop.twice);
                Vec::new()
            }
            Some(bar::Entry::Gesture(key)) => {
                let word = tables.words.gesture(key).map_or("", |g| g.word());
                return self.say(0, word, tables, text);
            }
            None => Vec::new(),
        };
        packets.into_iter().map(Action::Send).collect()
    }

    fn manage(
        &mut self,
        deeds: impl IntoIterator<Item = stock::Deed>,
        tables: &Tables,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        for deed in deeds {
            match deed {
                stock::Deed::Send(packet) => actions.push(Action::Send(packet)),
                stock::Deed::Line(line) if line.is_empty() => {}
                stock::Deed::Line(line) => self.hud.log(SYSTEM, "", &line),
                stock::Deed::Choose(item, ground) => {
                    actions.extend(self.choose_for(item, ground).map(Action::Send));
                }
                stock::Deed::Many(purpose @ (Purpose::HandOver | Purpose::TakeBack), id, n) => {
                    let why = self.trade.put(purpose, id, n, &mut self.bag, tables);
                    let why = why.map(|name| self.texts.get(name).to_owned());
                    self.message = why.or(self.message.take());
                }
                stock::Deed::Many(purpose, id, n) => {
                    let (bag, n) = (&self.bag, n.into());
                    let deed = self.storage.carry(purpose, id, n, bag, tables, &self.texts);
                    actions.extend(self.manage(deed, tables));
                }
            }
        }
        actions
    }

    /// Whether a script or a trade has the player (`0x88c010`, `0x91cd30`).
    fn busy(&self) -> bool {
        self.event.busy() || self.trade.open()
    }

    /// The windows with items that close on another map and with death (`0x6074f0`).
    fn close_deals(&mut self, tables: &Tables) -> Vec<Action> {
        let desktop = &mut self.desktop;
        self.stock.close_questions(desktop);
        let deeds = [
            self.shop.close(desktop),
            self.storage.close(desktop),
            self.trade.close(&mut self.bag, desktop),
        ];
        self.company.circle.trading = false;
        self.manage(deeds.into_iter().flatten(), tables)
    }

    fn wearer(&self) -> Wearer {
        Wearer {
            race: self.look.race,
            gender: self.look.gender,
            job: self.hud.own.job,
            level: self.hud.own.levels.level as i32,
            reborn: self.look.rebirth,
            base: self.values.base,
        }
    }

    /// Somebody says something, or the system (`0x883c40`). Who is not there is not heard.
    fn hear(&mut self, actor: i32, text: &str) {
        if self.hud.forbids(text) {
            return;
        }
        let Ok(id @ 1..) = u32::try_from(actor) else {
            let id = if matches!(actor, 0 | -9 | -14) {
                self.company.announce(actor, text);
                ANNOUNCEMENT
            } else {
                actor
            };
            return self.hud.log(id, "", text);
        };
        let name = match self.others.get(&id) {
            Some((_, someone)) => someone.name.clone(),
            None if id == self.id => self.own.name.clone(),
            None => return,
        };
        self.company.say(id, text, false);
        self.hud.log(actor, &name, text);
    }

    /// Calls leaving off.
    fn stay(&mut self) -> Action {
        self.leaving = None;
        self.notice(self.texts.get("GAME_LOG_CANCELED_LOGOUT").to_owned());
        Action::Send(map::STAY.to_vec())
    }

    fn set_speed(&mut self, speed: i16) {
        if speed > 0 {
            self.speed = speed.into();
            if let Some(place) = &mut self.place {
                place.player.walker.speed = self.speed;
            }
        }
    }

    /// The status brings the large equipment window with it (`0x7e8f20`).
    fn toggle_status(&mut self) {
        self.status.toggle(&mut self.desktop, &self.texts);
        let status = self
            .desktop
            .window(status_ui::STATUS)
            .map(|w| (w.at, w.size));
        let Some(((x, y), (width, _))) = status else {
            return;
        };
        if self.desktop.window(stock::EQUIPMENT).is_none() {
            self.stock
                .toggle(stock::EQUIPMENT, &mut self.desktop, &self.texts);
            // On the left where there is no room on the right (`0x7eda70`).
            let right = x + width;
            let x = match right >= self.desktop.size.0 - 10 {
                true => x - Doll::WIDTH,
                false => right,
            };
            self.doll.stand_at((x, y), &mut self.desktop);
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
            if let Some(Body::Person(before, _)) = &actor.body
                && before.form != info.character.form
            {
                let start = Start::on(show::FORM, info.actor, GENERAL);
                self.shows.effects.start(start);
            }
            actor.name.clone_from(&info.character.name);
            (actor.party, actor.ring) = (info.party, info.ring);
            actor.person = info.person;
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
        let (eye, [way, ..]) = (self.camera.eye(), self.rays());
        let (map, walls) = (&place.land.map, &place.land.walls);
        if !walls.is_empty() {
            let way = way.normalize_or_zero();
            let there = eye + way * walls::hit(walls, eye, way, 12_700.0)?;
            return Some(map.cell_at(there.x, there.z));
        }
        let cell = place.player.walker.cell();
        pick(map, cell, eye, way).map(|(cell, _)| cell)
    }

    /// The NPC or whoever can be fought under the mouse, the nearest one if there are more (`0x91b8a0`).
    /// TODO: labels do not count; add them if someone is hard to hit.
    fn under_mouse(&self) -> Option<u32> {
        let map = &self.place.as_ref()?.land.map;
        let (eye, rays) = (self.camera.eye(), self.rays());
        let away = |walker: &Walker| walker.position(map).distance(eye);
        let all = self.others.iter().filter(|(_, (walker, actor))| {
            let (at, turned) = (walker.position(map), walker.rotation());
            self.can_be_clicked(actor) && rays.iter().any(|&way| actor.hit(at, turned, eye, way))
        });
        let nearest = all.min_by(|(_, a), (_, b)| away(&a.0).total_cmp(&away(&b.0)));
        nearest.map(|(id, _)| *id)
    }

    /// Row and kind of the mouse pointer (`0x915610`), without a kind while it stays as it is. No map has objects with an
    /// event, so theirs is left out.
    pub fn pointer(&self, tables: &Tables) -> (usize, Option<usize>) {
        let row = match self.hunt.choosing {
            // `0x9200f0`
            Some((fight::Wish::Skill(0x2906, _), true)) => pointer::ON_WARP,
            Some((_, true)) => pointer::ON_PLACE,
            Some((_, false)) => pointer::ON_SOMEBODY,
            None if self.mouse.auto || self.mouse.held.is_some() => pointer::LEADS,
            None => pointer::USUAL,
        };
        let kind = || {
            if self.desktop.covered() {
                return pointer::PLAIN;
            }
            if self.item_under_mouse(tables).is_some() {
                return pointer::ITEM;
            }
            if let Some(id) = self.target_under_mouse() {
                let npc = |(_, actor): &(Walker, Actor)| actor.kind == Kind::Npc;
                return match self.others.get(&id).is_some_and(npc) {
                    true => pointer::TALK,
                    // With this one nobody attacks.
                    false if row == pointer::USUAL && self.weapon() == 32 => pointer::PLAIN,
                    false => pointer::FIGHT,
                };
            }
            let map = self.place.as_ref().map(|p| &p.land.map);
            let there = map.and_then(|map| Some((map, self.pick()?)));
            match there {
                Some((map, at)) if map.cell(at).is_some_and(|c| c.event / 10_000_000 == 4) => {
                    pointer::WARP
                }
                Some((map, at)) if map.stand(at, true) => pointer::PLAIN,
                _ => pointer::CLOSED,
            }
        };
        (row, (!self.desktop.dragging()).then(kind))
    }

    /// The lines from the eye through the mouse and right beside it.
    fn rays(&self) -> [Vec3; 5] {
        let ((x, y), (width, height)) = (self.desktop.cursor, self.desktop.size);
        let back = self.camera.matrix(self.aspect(), None).inverse();
        let eye = self.camera.eye();
        ground::AROUND.map(|(dx, dy)| {
            let x = (x + dx) as f32 / width as f32 * 2.0 - 1.0;
            let y = 1.0 - (y + dy) as f32 / height as f32 * 2.0;
            back.project_point3(Vec3::new(x, y, 1.0)) - eye
        })
    }

    fn item_under_mouse(&self, tables: &Tables) -> Option<u32> {
        if self.desktop.covered() || self.hunt.choosing.is_some() {
            return None;
        }
        let (eye, facing) = (self.camera.eye(), self.camera.facing());
        self.ground.under(eye, self.rays(), facing, tables)
    }

    /// Picks an item up, or goes there first (`0x91d410`).
    fn take(&mut self, id: u32) -> Vec<Vec<u8>> {
        let bound = self.bound();
        self.hunt.order = Order::None;
        let (Some(place), Some(there)) = (&mut self.place, self.ground.cell(id)) else {
            return Vec::new();
        };
        if !self.event.can_start() || self.trade.open() || self.own.fight.dead() {
            return Vec::new();
        }
        let (own, range) = (place.player.walker.cell(), ground::range(id));
        if (own.0 - there.0).abs().max((own.1 - there.1).abs()) <= range {
            return vec![item::pick_up(id)];
        }
        let map = &place.land.map;
        let Some(cell) = fight::approach(map, own, there, range) else {
            return Vec::new();
        };
        // Whoever goes there does not go on fighting. In the middle of a blow it stays where it is.
        (self.hunt.lock, self.hunt.target) = (false, None);
        if !bound {
            place.player.go(map.centre(cell).into());
            self.hunt.order = Order::Take(id);
        }
        vec![script::PEACE.to_vec()]
    }

    /// Talks to an NPC, or goes there first (`0x912c60`).
    fn talk(&mut self, npc: u32) -> Vec<Vec<u8>> {
        let mut packets = vec![script::PEACE.to_vec()];
        let hunt = &mut self.hunt;
        (hunt.lock, hunt.order, hunt.target) = (false, Order::None, Some(npc));
        let (Some(place), Some((walker, _))) = (&mut self.place, self.others.get(&npc)) else {
            return packets;
        };
        if !self.event.can_start()
            || self.trade.open()
            || self.own.fight.state != fight::State::Free
        {
            return packets;
        }
        let map = &place.land.map;
        let id = self.map;
        let narrow = matches!(id / 1_000_000, 70 | 75 | 90 | 91)
            || matches!(id / 10_000_000, 8 | 12)
            || id / 10_000 == 9200;
        let range = if narrow { 1 } else { 3 };
        let (own, there) = (place.player.walker.cell(), walker.cell());
        if (own.0 - there.0).abs().max((own.1 - there.1).abs()) <= range {
            packets.extend(place.player.stay(map));
            packets.push(map::touch(npc));
            self.event.start(npc);
        } else if let Some(cell) = fight::approach(map, own, there, range) {
            place.player.go(map.centre(cell).into());
            self.hunt.order = Order::Talk(npc);
        }
        packets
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
            self.doll.release();
            // Not if it turned the camera (`0x91b8a0`). Whoever aims has no menu.
            if self.hunt.right_at == self.desktop.cursor && !self.unchoose() {
                self.company.clicked = self.state == State::Playing;
            }
            return;
        }
        (self.hunt.right_at, self.hunt.lowers) = (self.desktop.cursor, true);
        self.doll.press(&mut self.desktop);
        if let Some((window, control)) = self.desktop.under() {
            // An item says more about itself (`0x741460`).
            let item = control.and_then(|c| slot_item(&mut self.desktop, window, c));
            self.look_at = item.zip(control).map(|(id, c)| (window, c, id));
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
        self.doll.wheel(up, &mut self.desktop);
    }

    pub fn key(&mut self, key: NamedKey, down: bool) {
        if down && self.desktop.active() == Some(LINE) {
            self.hud.recall(key, &mut self.desktop);
        }
        if let Some(n) = BAR_KEYS.iter().position(|k| *k == key) {
            self.bar.key(n, down && self.state == State::Playing);
        }
        match key {
            NamedKey::PageUp if down => self.bar.turn(1),
            NamedKey::PageDown if down => self.bar.turn(2),
            _ => {}
        }
        if let Some(i) = KEYS.iter().position(|k| *k == key) {
            // Up counts whoever has the keys now.
            let down = down && self.desktop.idle();
            self.keys.fresh |= down && !self.keys.down[i] && i < 4;
            self.keys.down[i] = down;
        }
    }

    pub fn modifiers(&mut self, control: bool, alt: bool) {
        (self.keys.control, self.keys.alt) = (control, alt);
        self.bar.hold(control, alt);
    }

    /// No key and no button is down any more, as far as one can know.
    pub fn lose_focus(&mut self) {
        self.keys = Keys::default();
        self.bar.hold(false, false);
        self.camera.release();
        self.doll.release();
        self.mouse = Mouse::default();
        self.hunt.held = false;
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
        if self.unchoose() {
            return;
        }
        if self.desktop.window(QUIT).is_some() || self.desktop.idle() {
            self.ask_to_leave();
        }
        self.desktop.leave();
    }

    /// A letter that no window takes.
    /// A digit of the number pad.
    pub fn pad(&mut self) {
        self.stock.pad(&mut self.desktop);
    }

    pub fn begin_line(&mut self) {
        if self.state == State::Playing && self.desktop.idle() {
            self.hud.begin(&mut self.desktop);
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        if window >= menu::STRIP {
            let (race, used) = (self.look.race, (window, control));
            let chosen = self.company.row.take().or_else(|| {
                self.menu
                    .command(used, &mut self.desktop, race, &self.texts, text)
            });
            match chosen {
                Some(menu::OPTIONS) => return vec![Action::Options],
                Some(menu::LOG_OUT) => self.ask_to_leave(),
                Some(menu::SKILLS) => self.book.toggle(&mut self.desktop, &self.texts),
                Some(menu::STATUS) => self.toggle_status(),
                Some(menu::ITEMS) => {
                    self.stock
                        .toggle(stock::ITEMS, &mut self.desktop, &self.texts);
                }
                Some(menu::EQUIPMENT) => {
                    let id = stock::EQUIPMENT;
                    self.stock.toggle(id, &mut self.desktop, &self.texts);
                }
                Some(menu::MINI_MAP) => self.hud.toggle_map(&mut self.desktop),
                Some(row @ (menu::ECO_SHOP | menu::NC_SHOP)) => {
                    if let Some(deed) = self.shop.close(&mut self.desktop) {
                        return self.manage([deed], tables);
                    }
                    let shop = if row == menu::ECO_SHOP {
                        "/vcashshop"
                    } else {
                        "/ncshop"
                    };
                    return self.say(0, shop, tables, text);
                }
                Some(row) => self.open_row(row, text),
                None => {}
            }
            return Vec::new();
        }
        if event::WINDOWS.contains(&window) {
            let too_long = self.texts.get("GAME_CONTENT_TOO_LONG").to_owned();
            let used = (window, control);
            let deeds = self
                .event
                .command(used, &mut self.desktop, &self.lists, &too_long, text);
            return self.play(deeds, tables);
        }
        if window == stock::EQUIPMENT && self.doll.command(control) {
            return Vec::new();
        }
        if stock::WINDOWS.contains(&window) {
            let used = (window, control);
            let (bag, desktop) = (&mut self.bag, &mut self.desktop);
            let deed = self
                .stock
                .command(used, bag, desktop, tables, &self.texts, text);
            return self.manage(deed, tables);
        }
        if shop::WINDOWS.contains(&window) {
            let (bag, desktop) = (&self.bag, &mut self.desktop);
            let deeds = self
                .shop
                .command(control, desktop, bag, tables, &self.texts);
            return self.manage(deeds, tables);
        }
        if window == INFO {
            self.details.command(control, &mut self.desktop);
            return Vec::new();
        }
        if status_ui::WINDOWS.contains(&window) {
            let deed = self.status.command(
                (window, control),
                &self.hud.own,
                &mut self.values,
                &mut self.desktop,
                (&tables.plan, &self.texts, text),
            );
            return self.manage(deed, tables);
        }
        if window == STORAGE {
            let deed = self.storage.command(control, &mut self.desktop, tables);
            return self.manage(deed, tables);
        }
        if window == TRADE {
            let (bag, stock) = (&mut self.bag, &mut self.stock);
            let (desktop, given) = (&mut self.desktop, (tables, &*self.texts));
            let deeds = self
                .trade
                .command(control, desktop, bag, stock, given, text);
            self.company.circle.trading = self.trade.open();
            return self.manage(deeds, tables);
        }
        if skills::WINDOWS.contains(&window) {
            let (used, desktop) = ((window, control), &mut self.desktop);
            let levels = &self.hud.own.levels;
            let deed = self
                .book
                .command(used, desktop, levels, &self.skills, &self.texts, text);
            return match deed {
                Some(skills::Deed::Send(packet)) => vec![Action::Send(packet)],
                _ => Vec::new(),
            };
        }
        if window == bar::WINDOW {
            self.bar.command((window, control));
            return Vec::new();
        }
        if window == combat::RETURN {
            return self.go_back();
        }
        if social_ui::owns(window) || window == LOOK {
            return self.use_social((window, control), tables, text);
        }
        if window == world_map::WORLD {
            self.desktop.close(window);
            return Vec::new();
        }
        if window == search::WINDOW {
            let packets = self.company.search.command(control, &mut self.desktop);
            return packets.into_iter().map(Action::Send).collect();
        }
        if quests::WINDOWS.contains(&window) {
            return self.use_quests((window, control), tables);
        }
        if window == MESSAGE {
            self.desktop.close(MESSAGE);
            return Vec::new();
        }
        if window != QUIT {
            let held = (self.keys.control, self.keys.alt);
            let packet = self.hud.command((window, control), &mut self.desktop, held);
            if let Some((mode, line)) = self.hud.special.take() {
                return self.say(mode, &line, tables, text);
            }
            return packet.map(Action::Send).into_iter().collect();
        }
        self.desktop.close(QUIT);
        if control != LOG_OUT {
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
        if !shift {
            self.hunt.order = Order::None;
        }
        let bound = self.bound();
        let place = self.place.as_mut()?;
        let map = &place.land.map;
        if cell == place.player.walker.cell() {
            return None;
        }
        let (x, z) = map.centre(cell);
        if shift {
            return place.player.turn_to(Vec3::new(x, 0.0, z), map);
        }
        if bound {
            return None;
        }
        if map.stand(cell, true) {
            self.shows.mark(Some(Vec3::new(x, map.ground(x, z), z)));
        }
        place.player.go((x, z).into());
        None
    }

    /// As long as the button is held: towards the mouse.
    fn pull(&mut self) {
        self.shows.mark(None);
        let (x, y) = self.desktop.cursor;
        let own = self.project(self.position()).filter(|_| (x, y) != (-1, -1));
        let Some(own) = own else { return };
        let way = Vec2::new(x as f32 - own.x, own.y - y as f32).normalize_or_zero();
        self.go_towards(way);
    }

    fn go_towards(&mut self, way: Vec2) {
        self.hunt.order = Order::None;
        if self.bound() {
            return;
        }
        let way = turned(way, self.camera.yaw());
        if let Some(place) = self.place.as_mut().filter(|_| way != Vec2::ZERO) {
            place.player.go_towards(way, &place.land.map);
        }
    }

    fn input(&mut self, dt: f32, tables: &Tables) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        if self.mouse.released {
            self.hunt.held = false;
        }
        // The script has the player (`0x914950`), or death.
        if self.busy() || self.own.fight.dead() {
            let (wheel, right) = (self.mouse.wheel, self.mouse.right);
            self.mouse = Mouse {
                wheel,
                right,
                ..Default::default()
            };
            return packets;
        }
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
            // Before everything else, unless the player chooses for a skill (`0x91b8a0`).
            if let Some(id) = self.item_under_mouse(tables) {
                (self.mouse.auto, self.mouse.held) = (false, None);
                return self.take(id);
            }
            self.shows.mark(None);
            // `0x91c390`
            let choosing = self.hunt.choosing;
            let on_ground = match choosing {
                Some((_, ground)) => ground || self.target_under_mouse().is_none(),
                None => self.under_mouse().is_none(),
            };
            if on_ground && !shift {
                packets.extend(self.give_up(true));
            }
            if choosing.is_some() && !(on_ground && shift) {
                (self.mouse.auto, self.mouse.held) = (false, None);
                packets.extend(self.choose(tables));
                return packets;
            }
            if let Some(npc) = self.under_mouse() {
                (self.mouse.auto, self.mouse.held) = (false, None);
                if self
                    .others
                    .get(&npc)
                    .is_some_and(|(_, a)| a.kind != Kind::Npc)
                {
                    return self.click_on(npc, tables);
                }
                return self.talk(npc);
            }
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

    fn use_keys(&mut self, dt: f32) -> Vec<Vec<u8>> {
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
            return Vec::new();
        }
        // They stay down while a window has the keys, and then go on.
        let free = self.desktop.idle() && !self.busy() && !self.own.fight.dead();
        if !(left || right || up || down) || alt || !free {
            return Vec::new();
        }
        if std::mem::take(&mut self.keys.fresh) {
            (self.mouse.held, self.mouse.auto) = (None, false);
            return Vec::new();
        }
        let across = if left { -1.0 } else { f32::from(right) };
        let ahead = if up { 1.0 } else { -f32::from(down) };
        let packets = self.walk_off();
        self.go_towards(Vec2::new(across, ahead));
        packets
    }

    /// The next frame. Also gives the sounds of the own character.
    pub fn update(
        &mut self,
        dt: f32,
        tables: &Tables,
        ranges: Ranges,
        text: &Text,
    ) -> (Vec<Action>, Vec<u32>) {
        self.dt = dt;
        self.passed += dt;
        let right = self.mouse.right.map(|(left, at)| (left - dt, at));
        self.mouse.right = right.filter(|(left, _)| *left > 0.0);
        self.camera.zoom(std::mem::take(&mut self.mouse.wheel), dt);
        self.turn_camera(dt);
        self.desktop.update(dt);
        self.fade.update(dt);
        let race = self.look.race;
        self.menu
            .update(dt, &mut self.desktop, race, &self.texts, text);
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
                actions.extend(self.close_deals(tables));
                self.state = State::Loading;
                (self.map, self.spot) = (map, spot);
                self.traveller = self.place.take().map(|p| p.player);
                self.asks = Asks::default();
                self.others.clear();
                actions.extend(self.lay_down().map(Action::Send));
                self.shows.leave();
                self.own.wear_again();
                // The client keeps what goes on around the own character.
                let words = &self.own.fight.words;
                self.shows.become_so(self.id, true, &[0; 12], words);
                // `0x721650`
                self.desktop.close(gallery::WINDOW);
                self.gallery.close();
                self.company.leave(self.id);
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
        let went = place.player.walker.gait.is_some();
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
            let made = actor.update(dt, walker, away, ranges.characters, tables);
            // `0x900ae0`
            let off = walker.position(map) - self.camera.target();
            let level = Level::away(off, self.camera.facing().x_axis.truncate(), 500.0, 10_000.0);
            actions.extend(made.into_iter().map(|id| Action::Heard(id, level)));
        }
        let (id, others) = (self.id, &self.others);
        // Loot of a monster comes when it has fallen (`0x8caf20`).
        let there = |source| {
            let falls = |(_, actor): &(Walker, Actor)| !actor.fight.fades;
            source == id || others.get(&source).is_some_and(falls)
        };
        self.ground.update(dt, there);
        let questions = self.asks.update(dt).into_iter().map(map::ask_actor);
        actions.extend(questions.map(Action::Send));
        if self.state == State::Playing {
            if let Some(message) = self.message.take() {
                let size = self.desktop.size;
                self.desktop.open(message_box(&message, text, size));
            }
            let deeds = self
                .event
                .update(dt, &mut self.desktop, &mut self.fade, text);
            actions.extend(self.play(deeds, tables));
            self.show_portrait(tables);
            let face = self.event.face.and_then(|face| tables.speakers.get(&face));
            self.gallery.face(face, &self.loader);
            actions.extend(self.use_shortcuts(tables, text));
            actions.extend(self.update_company(dt, tables, text));
            let deeds = self.use_items(dt, tables, text);
            actions.extend(self.manage(deeds, tables));
            self.fight_on(dt, went && !walked, tables, text, &mut actions);
            let packets = self.input(dt, tables);
            actions.extend(packets.into_iter().map(Action::Send));
            let packets = self.use_keys(dt);
            actions.extend(packets.into_iter().map(Action::Send));
            self.wait_to_leave(dt, walked, &mut actions);
        } else {
            (self.mouse.pressed, self.mouse.released) = (None, false);
        }
        let height = 140.0 * self.own.scale;
        self.camera.follow(self.position(), height);
        self.camera.update(dt);
        if let Some(place) = &self.place {
            self.camera.avoid(&place.land.walls);
        }
        self.show_effects(dt, ranges);
        (actions, sounds)
    }

    /// Effects go on when everyone is where they are in this frame.
    fn show_effects(&mut self, dt: f32, ranges: Ranges) {
        let Some(place) = &self.place else { return };
        let walker = &place.player.walker;
        // It stays until the way is over (`0x53bcb0`).
        if walker.gait.is_none() {
            self.shows.mark(None);
        }
        let others = self.others.iter_mut();
        let others = others.map(|(id, (_, actor))| (*id, actor));
        for (id, actor) in others.chain([(self.id, &mut self.own)]) {
            if let Some(worn) = actor.worn.take() {
                self.shows.wear(id, worn);
            }
            for one in actor.shown() {
                self.shows.perform(id, one);
            }
        }
        let world = World {
            map: &place.land.map,
            own: (self.id, walker, &self.own),
            others: &self.others,
            ear: self.camera.target(),
            right: self.camera.facing().x_axis.truncate(),
        };
        let lasting = &place.land.effects;
        self.shows.update(dt, &world, lasting, ranges.objects);
        let effects = &mut self.shows.effects;
        effects.wanted.drain(..).for_each(|n| self.loader.effect(n));
        let shake = effects.shake();
        self.camera.shake = if ranges.shakes { shake } else { Vec2::ZERO };
    }

    /// The places of the map that can be heard.
    pub fn sound(&mut self, dt: f32, sound: &mut Sound, on: bool) {
        if let Some(place) = &mut self.place {
            let (ears, right) = (self.camera.target(), self.camera.facing().x_axis.truncate());
            place.noises.update(dt, ears, right, sound, on);
        }
    }

    /// The large picture of whoever talks (`0x6cd6c0`).
    fn show_portrait(&mut self, tables: &Tables) {
        if self.portrait.npc == self.event.portrait {
            return;
        }
        self.portrait = Portrait {
            npc: self.event.portrait,
            id: self.portrait.id,
            ..Default::default()
        };
        let known = self.event.portrait.and_then(|npc| {
            let portrait = tables.portraits.get(&npc)?;
            Some((npc, portrait))
        });
        if let Some((npc, (file, side, down))) = known {
            (self.portrait.side, self.portrait.down) = (*side, *down);
            self.loader.portrait(npc, file);
        }
    }

    /// Whoever walks stays.
    fn wait_to_leave(&mut self, dt: f32, walked: bool, actions: &mut Vec<Action>) {
        let Some(left) = &mut self.leaving else {
            return;
        };
        if walked {
            actions.push(self.stay());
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

    pub fn draw_scene(
        &mut self,
        renderer: &Renderer,
        target: &wgpu::Texture,
        ranges: Ranges,
        tables: &Tables,
    ) {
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
            sky: camera.sky(aspect),
            size: IVec2::from(self.desktop.size).as_vec2(),
        };
        scenery.update(passed, land, &sight, renderer);
        let mut layers = scenery.layers(land);
        // They come before the objects on cells (`0x911e28`).
        let facing = camera.facing();
        let lying = self.ground.place(facing, tables, &self.loader, renderer);
        layers.objects[0].splice(0..0, lying);
        let mut feet = Vec::new();
        let own = (&place.player.walker, &self.own);
        let own = (self.state != State::Appearing && !self.hidden).then_some(own);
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
        let seen = Seen::new(eye, camera.target(), far, self.desktop.size);
        let effects = &mut self.shows.effects;
        let cells = ranges.characters.min((ranges.objects / 100.0) as i32);
        effects.prepare(renderer, seen, Some((&land.map, cells)));
        (layers.effects, layers.quads) = (effects.models(), effects.quads());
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

    pub fn draw_doll(&mut self, renderer: &Renderer, painter: &mut Painter) {
        if self.desktop.window(stock::EQUIPMENT).is_none() {
            return;
        }
        let titania = self.look.race == 1;
        self.doll.draw(titania, renderer, painter);
    }

    /// `hidden`: the player wants to see the scene only.
    pub fn draw(
        &mut self,
        painter: &mut Painter,
        options: &Options,
        tables: &Tables,
        hidden: bool,
    ) {
        if !hidden {
            self.draw_fight(painter, options, tables);
        }
        if let Some(place) = self.place.as_ref().filter(|_| !hidden) {
            let own = (&place.player.walker, &self.own);
            let own = (self.state != State::Appearing && !self.hidden).then_some(own);
            let others = self.others.values().map(|(walker, actor)| (walker, actor));
            for (walker, actor) in others.chain(own) {
                self.label(painter, walker.position(&place.land.map), actor);
            }
            let item = self.item_under_mouse(tables);
            let at = item.and_then(|id| self.ground.top(id, self.camera.facing()));
            if let Some((id, at)) = item.zip(at.and_then(|at| self.project(at))) {
                self.ground.label(id, at, painter, tables, &self.texts);
            }
            self.draw_heads(painter, options);
            let Some(place) = &self.place else { return };
            let now = Now {
                cell: place.player.walker.cell(),
                degrees: place.player.walker.degrees(),
                control: self.keys.control,
                alt: self.keys.alt,
                log_font: options.log_font(),
                map_alpha: options.mini_map_alpha(),
            };
            self.hud.prepare(&mut self.desktop, painter, &now);
            self.menu.prepare(&mut self.desktop);
            let (texts, loader) = (&self.texts, &self.loader);
            self.stock.unasked = !options.confirm_drop();
            self.shop.fitting = options.try_button();
            self.stock
                .prepare(&self.bag, &mut self.desktop, tables, texts, loader, painter);
            self.icons.prepare(painter);
            let (desktop, icons) = (&mut self.desktop, &mut self.icons);
            let (levels, skills) = (&self.hud.own.levels, &self.skills);
            let job = self.hud.own.job;
            self.book
                .prepare(desktop, (levels, job), skills, icons, texts, loader);
            let (bag, stock, known) = (&self.bag, &mut self.stock, (skills, icons));
            let social = &mut self.company.ui;
            self.bar.prepare(
                bag, stock, &self.book, desktop, known, tables, texts, loader, social,
            );
            signs::prepare(&self.own.fight.words, desktop, texts);
            self.doll.prepare(&self.values, &mut self.desktop, texts);
            let wearer = self.wearer();
            let (texts, loader) = (&self.texts, &self.loader);
            let mut shelf = Shelf {
                bag: &self.bag,
                stock: &mut self.stock,
                tables,
                texts,
                loader,
                wearer,
            };
            self.shop.prepare(&mut self.desktop, &mut shelf, painter);
            self.storage.prepare(&mut self.desktop, &mut shelf, painter);
            self.trade.prepare(&mut self.desktop, &mut shelf, painter);
            self.details.prepare(&mut self.desktop, &mut shelf, painter);
            let most = self.bag.most;
            let who = (self.look.race, self.look.rebirth);
            let (own, desktop) = (&self.hud.own, &mut self.desktop);
            self.status
                .prepare(own, &self.values, most, who, desktop, texts, painter);
            self.portrait.draw(painter, self.desktop.size);
            self.gallery.prepare(&mut self.desktop, painter);
            self.prepare_company(painter, tables);
        }
        self.desktop.draw(painter, &self.fade);
        if let Some((fight::Wish::Skill(id, level), _)) = self.hunt.choosing
            && let Some(skill) = self.skills.get(&(id, level.max(1)))
            && let Some((picture, (w, h))) = self.icons.get(skill, &self.loader)
        {
            // Beside the mouse. Where exactly is a guess.
            let (x, y) = (self.desktop.cursor.0 + 12, self.desktop.cursor.1 + 12);
            let to = [x, y, x + w, y + h];
            painter.ui.picture(picture, to, [0, 0, w, h], 0xFFFF_FFFF);
        }
        if !hidden {
            self.draw_banners(painter);
        }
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
