//! Someone in a map: what they look like, what they do, and the thread that loads them.
//!
//! From eco.exe: appearing `0x902ad0` and `0x8fcc70`, a new look `0x8e8610` and `0x8e8060`, motions `0x903ba0` and
//! `0x867540`, labels `0x8dec20` and `0x8fdc60`, their colours `0x8e4770`, who is near `0x8fa2d0`.

use crate::character::{Character, Wardrobe};
use crate::look::{REST, RUN, STAND, Tables, WALK, motion};
use crate::scenery::Land;
use crate::walk::{Gait, Walker};
use eco_protocol::login;
use eco_protocol::map::Outfit;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Quat, Vec3};
use std::io::{Error, Result};
use std::path::PathBuf;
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
}

/// What the loading thread has to do. Figures have a ticket, so that one that comes too late is noticed.
enum Order {
    Land(u32),
    Figure(u32, Body, Vec<&'static str>),
}

pub enum Loaded {
    Land(u32, Result<Box<Land>>),
    Figure(u32, Result<Character>),
}

/// The thread that reads maps and figures while the screen goes on.
pub struct Loader {
    orders: Sender<Order>,
    pub loaded: Receiver<Loaded>,
    tickets: u32,
}

fn work(data: PathBuf, orders: Receiver<Order>, loaded: Sender<Loaded>) {
    let mut wardrobe = Wardrobe::open(&data);
    for order in orders {
        let done = match order {
            Order::Land(id) => Loaded::Land(id, Land::load(&data, id).map(Box::new)),
            Order::Figure(ticket, body, motions) => {
                let figure = match (&mut wardrobe, &body) {
                    (Err(e), _) => Err(Error::other(e.to_string())),
                    (Ok(w), Body::Person(look, outfit)) => w.person(look, outfit, &motions),
                    (Ok(w), Body::Creature(pict)) => w.creature(*pict, &motions),
                };
                Loaded::Figure(ticket, figure)
            }
        };
        if loaded.send(done).is_err() {
            return;
        }
    }
}

impl Loader {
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

    fn figure(&mut self, body: Body, motions: Vec<&'static str>) -> u32 {
        self.tickets += 1;
        let _ = self.orders.send(Order::Figure(self.tickets, body, motions));
        self.tickets
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Player,
    Pet,
    Npc,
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
}

pub struct Actor {
    pub kind: Kind,
    pub name: String,
    pub title: String,
    pub party: String,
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
    /// None until the server has told.
    pub body: Option<Body>,
    /// The motions that were asked for with `ticket`.
    motions: Vec<&'static str>,
    ticket: u32,
    waiting: bool,
    figure: Option<(Character, Vec<Drawable>)>,
    special: Option<Special>,
}

impl Actor {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            name: String::new(),
            title: String::new(),
            party: String::new(),
            idle: None,
            nameless: false,
            scale: 1.0,
            shadow: true,
            set: 0,
            solid: 1.0,
            alpha: 0.0,
            near: true,
            body: None,
            motions: Vec::new(),
            ticket: 0,
            waiting: false,
            figure: None,
            special: None,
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
        self.ticket = loader.figure(body.clone(), motions.clone());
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
        if walks {
            return;
        }
        let speed = if speed < 1 { 10 } else { speed };
        self.special = Some(Special {
            motion: motion(number),
            repeat,
            rate: speed as f32 * 0.1,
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

    /// Takes the figure if it is the last one that was asked for, or else gives it back.
    pub fn arrive(
        &mut self,
        ticket: u32,
        figure: Result<Character>,
        renderer: &Renderer,
    ) -> Option<Result<Character>> {
        if !self.waiting || self.ticket != ticket {
            return Some(figure);
        }
        self.waiting = false;
        match figure {
            Ok(mut character) => {
                let titania = matches!(&self.body, Some(Body::Person(look, _)) if look.race == 1);
                character.stand_in_box(titania);
                let drawables = character.upload(renderer);
                let before = self.figure.replace((character, drawables));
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
        let near = away <= range;
        if near && !self.near {
            self.appear();
        }
        self.near = near;
        self.alpha = (self.alpha + dt / APPEAR_SECONDS).min(self.solid);
        let gait = walker.gait.map(|gait| match gait {
            Gait::Walk => WALK,
            Gait::Run => RUN,
        });
        if gait.is_some() {
            self.special = None;
        }
        let Some((character, _)) = &mut self.figure else {
            return Vec::new();
        };
        if let Some(Special { motion, repeat, .. }) = self.special
            && !repeat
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
            });
        }
        let (next, once, rate) = match self.special {
            Some(s) => (s.motion, !s.repeat, s.rate),
            None => (
                match (gait, self.idle) {
                    (None, Some(idle)) => idle,
                    _ => tables.act(self.set, gait.unwrap_or(STAND)),
                },
                false,
                walker.rate(),
            ),
        };
        let fade = character.usual_fade(next);
        match once {
            true => character.play_once(next, fade),
            false => character.play(next, fade),
        }
        character.advance(dt * rate)
    }

    /// Puts it where it is, and gives what to draw and whether it is see-through.
    pub fn place(
        &self,
        renderer: &Renderer,
        position: Vec3,
        rotation: Quat,
    ) -> Option<(&[Drawable], bool)> {
        let (character, drawables) = self.figure.as_ref().filter(|_| self.near)?;
        let scale = Vec3::splat(self.scale);
        let root = Mat4::from_scale_rotation_translation(scale, rotation, position);
        character.place(renderer, drawables, root, self.alpha);
        Some((drawables, self.alpha < 1.0))
    }

    /// How far above its feet the label is. None if it has no label now.
    pub fn label(&self) -> Option<f32> {
        if self.nameless || !self.near {
            return None;
        }
        let (character, _) = self.figure.as_ref()?;
        let b = character.boxes.first()?;
        let half: f32 = (0..3).map(|i| (b.axes[i][1] * b.size[i] / 2.0).abs()).sum();
        Some((b.center[1] + half) * self.scale + ABOVE)
    }

    /// `level` of the player.
    pub fn color(&self, level: u32) -> u32 {
        match self.kind {
            Kind::Player | Kind::Pet => WHITE,
            Kind::Npc => NPC,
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
}
