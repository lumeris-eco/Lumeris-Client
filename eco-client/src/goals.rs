//! What there is to do in a capture of the Ancient Ark and in a field of the main story: one window with two looks.
//!
//! From eco.exe: goals `0x644d50` and `0x5e6220`, start and end `0x81c2a0` and `0x81c160`, the clock `0x6472c0` and `0x5eb630`, the windows
//! `0x645ee0`, `0x6480a0` and `0x647b30`, `0x5e7b80` and `0x5ed5a0`, their tips `0x6470b0` and `0x5eb300`, marks `0x644b10`, `0x789090` and `0x78b370`,
//! effects `0x6455a0` and `0x5e6900`, places `0x645df0` and `0x5e7930`, music `0x6450d0`, HP `0x647470`.

use crate::hud::Mark;
use crate::info::Texts;
use crate::look::{Tables, cell, number};
use crate::stall::scroll;
use crate::ui::{
    Art, At, Control, Desktop, Font, Kind, Painter, SIZE, Sheet, Sprite, Window, caption, text,
};
use eco_protocol::depths::{Goal, Mark as Told};
use std::collections::{BTreeMap, HashMap};
use std::io::Result;

pub const ARK: u16 = 0x2198;
pub const STORY: u16 = 0x4010;
pub const WINDOWS: [u16; 2] = [ARK, STORY];
/// The switches of the lists, their scroll bars, and ten buttons for each list.
const SWITCH: u16 = 1;
const BAR: u16 = 0x30;
const PLACE: u16 = 0x40;
const LINES: usize = 4;
const LINE: i32 = 16;
/// How much an open list needs.
const LIST: i32 = 104;
/// Seconds in which time gets short.
const SHORT: u32 = 300;
const HURRY: u32 = 1147;
const REWARD: u32 = 1100;
/// How long a place is marked on the small map.
const MARKED: f32 = 5.0;

const BLUE: u32 = 0xFF00_99FF;
const RED: u32 = 0xFFFF_0000;
const GOLD: u32 = 0xFFFF_C000;
const GREY: u32 = 0xFFBF_BFBF;
const WHITE: u32 = 0xFFFF_FFFF;
const BROWN: u32 = 0xFF86_411F;

/// A row of `aa_gimmick.csv`. Of two things the first is for a goal that opens, and the other for one that is done.
struct Gimmick {
    text: String,
    places: [[Option<(i32, i32)>; 3]; 2],
    /// Which one matters most, and its number. No row names an NPC that would have to fight nearby.
    music: [(u32, u32); 2],
    /// Cell and number.
    effects: [Vec<((i32, i32), u32)>; 2],
    tips: [String; 2],
    main: bool,
}

impl Gimmick {
    /// Where a goal is that has been there for a while.
    fn marked(&self, done: bool, story: bool) -> Vec<(i32, i32)> {
        let [open, end] = &self.places;
        let one = |(&open, &end): (&Option<_>, &Option<_>)| match (done, story) {
            (false, _) => open,
            (true, false) => open.or(end),
            (true, true) => end.or(open),
        };
        open.iter().zip(end).filter_map(one).collect()
    }
}

/// A row of `aa_capture.csv` or `storyfield_capture.csv`.
struct Capture {
    title: String,
    /// The other look, which all fields of the story have.
    another: bool,
    /// Fighters and monsters, with the pictures of their marks.
    who: [Vec<(u32, i32)>; 2],
}

/// The tables.
#[derive(Default)]
pub struct Book {
    gimmicks: HashMap<u32, Gimmick>,
    ark: HashMap<u32, Capture>,
    story: HashMap<u32, Capture>,
    /// `aa_castinfo.csv`: what is said when the HP of a fighter falls, from the highest share down. By capture, monster and slot.
    falls: HashMap<(u32, bool, u32), Vec<(i32, String)>>,
}

fn signed(row: &[String], i: usize) -> i32 {
    cell(row, i).parse().unwrap_or(-1)
}

impl Book {
    pub fn open(table: &mut impl FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let gimmicks = table("aa_gimmick.csv")?.into_iter().map(|r| {
            let at = |i| (signed(&r, i), signed(&r, i + 1));
            let there = |&(x, y): &(i32, i32)| x >= 0 && y >= 0;
            let places = [23, 55]
                .map(|from| std::array::from_fn(|k| Some(at(from + 3 * k + 1)).filter(there)));
            let effects = [3, 35].map(|from| {
                let all = (0..5).map(|k| (at(from + 4 * k), number(&r, from + 4 * k + 2)));
                all.filter(|(at, id)| there(at) && *id > 0).collect()
            });
            let gimmick = Gimmick {
                text: cell(&r, 1).to_owned(),
                places,
                music: [32, 64].map(|i| (number(&r, i), number(&r, i + 1))),
                effects,
                tips: [66, 67].map(|i| cell(&r, i).to_owned()),
                main: number(&r, 68) != 0,
            };
            (number(&r, 0), gimmick)
        });
        let gimmicks = gimmicks.collect();
        let mut falls: HashMap<_, Vec<_>> = HashMap::new();
        for r in table("aa_castinfo.csv")? {
            // They count from 1.
            let slot = number(&r, 2).wrapping_sub(1);
            let all = falls.entry((number(&r, 0), number(&r, 1) != 0, slot));
            let fall = (signed(&r, 4), cell(&r, 5).to_owned());
            all.or_default().push(fall);
        }
        let mut captures = |name, [people, monsters]: [(usize, usize); 2], story: bool| {
            let rows = table(name)?.into_iter().map(|r| {
                let who = |(from, count)| {
                    let one = |k| (number(&r, from + 2 * k), signed(&r, from + 2 * k + 1));
                    (0..count).map(one).collect()
                };
                let capture = Capture {
                    title: cell(&r, 4).to_owned(),
                    another: story || number(&r, 1) == 1,
                    who: [who(people), who(monsters)],
                };
                (number(&r, 0), capture)
            });
            Ok::<HashMap<_, _>, std::io::Error>(rows.collect())
        };
        Ok(Self {
            falls,
            gimmicks,
            ark: captures("aa_capture.csv", [(32, 10), (52, 5)], false)?,
            story: captures("storyfield_capture.csv", [(44, 8), (60, 7)], true)?,
        })
    }
}

/// What a goal does besides being in the list.
#[derive(Debug, Default, PartialEq)]
pub struct Moment {
    pub banner: Option<String>,
    pub effects: Vec<Effect>,
}

/// Its cell and its number.
pub type Effect = ((i32, i32), u32);

#[derive(Default)]
pub struct Goals {
    /// Whether it is a field of the story, and its row.
    capture: Option<(bool, u32)>,
    seconds: f32,
    /// Part of a second of the goals that have a time.
    part: f32,
    lists: [Vec<Goal>; 3],
    /// Goals without a text.
    hidden: Vec<Goal>,
    /// How much the music of a goal matters that is played.
    music: u32,
    open: [bool; 3],
    /// Lists that go to their end.
    last: [bool; 3],
    small: bool,
    /// The music for the last minutes has started.
    hurried: bool,
    rewarded: bool,
    greeted: bool,
    marks: BTreeMap<(bool, u8), Told>,
    /// Places that a goal is at, and for how long.
    places: Vec<(i32, i32)>,
    place_seconds: f32,
    /// Without what the player has pulled.
    height: i32,
    wide: (i32, i32),
}

impl Goals {
    pub fn start(&mut self, story: bool, capture: u32, seconds: u32) {
        // Goals of a field stay (`0x869f30`).
        let lists = if story {
            std::mem::take(&mut self.lists)
        } else {
            Default::default()
        };
        *self = Self {
            capture: Some((story, capture)),
            seconds: seconds as f32,
            lists,
            open: self.open,
            small: self.small,
            height: self.height,
            wide: self.wide,
            ..Default::default()
        };
    }

    pub fn time(&mut self, seconds: u32) {
        self.seconds = seconds as f32;
    }

    /// Goals of a floor or a room, which come without banners. Gives their effects.
    pub fn floor(&mut self, goals: Vec<Goal>, book: &Book, texts: &Texts) -> Vec<Effect> {
        self.lists = Default::default();
        self.hidden.clear();
        self.music = 0;
        self.list(0, goals, book, texts)
    }

    pub fn room(
        &mut self,
        [goals, events]: [Vec<Goal>; 2],
        book: &Book,
        texts: &Texts,
    ) -> Vec<Effect> {
        self.lists[1..].iter_mut().for_each(Vec::clear);
        self.hidden.clear();
        let mut effects = self.list(1, goals, book, texts);
        effects.extend(self.list(2, events, book, texts));
        effects
    }

    fn list(&mut self, list: u8, goals: Vec<Goal>, book: &Book, texts: &Texts) -> Vec<Effect> {
        let one = |goal| self.goal(false, list, goal, book, texts).effects;
        goals.into_iter().flat_map(one).collect()
    }

    /// To the room with the reward. Gives its map.
    pub fn end(&mut self, seconds: u32, book: &Book) -> (u32, u32) {
        self.lists = Default::default();
        self.hidden.clear();
        self.marks.clear();
        self.seconds = seconds as f32;
        (self.hurried, self.rewarded) = (false, true);
        let another = self.row(book).is_some_and(|row| row.another);
        (if another { 80_010_000 } else { 80_260_000 }, REWARD)
    }

    /// Whether the player has just come to the reward, once.
    pub fn take_reward(&mut self) -> bool {
        self.rewarded && !std::mem::replace(&mut self.greeted, true)
    }

    /// A room does not change the music of the last minutes.
    pub fn hurried(&self) -> bool {
        self.hurried
    }

    /// The music goes on whatever the next map has (`0x89cd10`).
    pub fn keeps_music(&self) -> bool {
        self.hurried || self.rewarded
    }

    fn clock(&self) -> u32 {
        self.seconds.ceil() as u32
    }

    fn short(&self) -> bool {
        self.capture.is_some() && !self.rewarded && self.clock() < SHORT
    }

    fn row<'a>(&self, book: &'a Book) -> Option<&'a Capture> {
        let (story, id) = self.capture?;
        if story { &book.story } else { &book.ark }.get(&id)
    }

    pub fn goal(
        &mut self,
        story: bool,
        list: u8,
        goal: Goal,
        book: &Book,
        texts: &Texts,
    ) -> Moment {
        let mut moment = Moment::default();
        let Some((gimmick, mut all)) = book
            .gimmicks
            .get(&goal.id)
            .zip(self.lists.get_mut(usize::from(list)))
        else {
            return moment;
        };
        let hidden = gimmick.text.is_empty();
        if hidden {
            all = &mut self.hidden;
        }
        let mut starts = goal.done.then_some(1);
        match all.iter_mut().find(|g| g.id == goal.id) {
            // As in the original, one without a text begins once more when it is done.
            Some(known) if hidden => {
                starts = (known.done != goal.done).then_some(0);
                known.done = goal.done;
            }
            Some(known) => {
                known.done = goal.done;
                // Without their flags the numbers go out of sight, but only those that come are new.
                (known.count, known.seconds) = (goal.count, goal.seconds);
            }
            None => {
                // Also for one that is done already.
                starts = Some(0);
                if !hidden && !goal.done && list < if story { 1 } else { 2 } {
                    let another = self.capture.and_then(|(_, id)| book.ark.get(&id));
                    let key = match (story, another.is_some_and(|row| row.another)) {
                        (true, _) => "GAME_STORYFIELDINFO_ANNOUNCE_CLEAR_",
                        (_, true) => "GAME_AARCH_ANOTHER_ANNOUNCE_CLEAR_",
                        _ => "GAME_AARCH_ANNOUNCE_CLEAR_",
                    };
                    moment.banner = Some(texts.get(&format!("{key}{list}")).to_owned());
                }
                all.push(goal);
                self.open[usize::from(list)] |= !hidden;
                self.last[usize::from(list)] |= !hidden;
            }
        }
        if story {
            all.sort_by_key(|goal| !goal.done);
        }
        if let Some(which) = starts {
            moment.effects.clone_from(&gimmick.effects[which]);
            self.show_place(gimmick.places[which].iter().flatten().copied().collect());
        }
        moment
    }

    fn show_place(&mut self, places: Vec<(i32, i32)>) {
        if !places.is_empty() {
            self.places = places;
            self.place_seconds = MARKED;
        }
    }

    /// Gives what is said about its HP.
    pub fn mark(&mut self, mark: Told, book: &Book) -> Option<String> {
        let key = (mark.monster, mark.slot);
        if !mark.shown {
            self.marks.remove(&key);
            return None;
        }
        let percent = mark.percent;
        let before = self.marks.insert(key, mark).map(|m| m.percent);
        // The server knows no HP in the story and always sends 0, which would be a lie.
        let (_, capture) = self.capture.filter(|(story, _)| !story)?;
        let falls = book.falls.get(&(capture, key.0, key.1.into()))?;
        let step = |hp: u8| falls.iter().rposition(|fall| fall.0 >= i32::from(hp));
        let now = step(percent)?;
        (before.map(step) != Some(Some(now))).then(|| falls[now].1.clone())
    }

    pub fn pass(&mut self, dt: f32) {
        self.seconds = (self.seconds - dt).max(0.0);
        self.place_seconds -= dt;
        self.part += dt;
        while self.part >= 1.0 {
            self.part -= 1.0;
            for goal in self.lists.iter_mut().flatten() {
                goal.seconds = goal.seconds.map(|s| s.saturating_sub(1));
            }
        }
    }

    /// The music for the last minutes when they start, or that of a goal.
    pub fn music(&mut self, book: &Book) -> Option<u32> {
        if self.short() && !std::mem::replace(&mut self.hurried, true) {
            return Some(HURRY);
        }
        let all = self.lists.iter().flatten().chain(&self.hidden);
        let songs = all.filter_map(|g| Some(book.gimmicks.get(&g.id)?.music[usize::from(g.done)]));
        let (matters, song) = songs.filter(|(_, song)| *song > 0).max()?;
        let new = matters > self.music;
        self.music = self.music.max(matters);
        new.then_some(song)
    }

    /// The marks on the small map. `at`: where somebody is.
    pub fn marks(&self, tables: &Tables, at: impl Fn(u32) -> Option<(i32, i32)>) -> Vec<Mark> {
        let Some((row, (story, _))) = self.row(&tables.depths.goals).zip(self.capture) else {
            return Vec::new();
        };
        let marks = self.marks.values().filter_map(|mark| {
            let who = row.who[usize::from(mark.monster)].get(usize::from(mark.slot))?;
            let variant = if mark.monster { 1 } else { mark.variant };
            let picture = match who.1 {
                ..0 => return None,
                n @ 3..=5 => n + i32::from(variant),
                n => n,
            };
            // The server names no place in the story. That the one of the actor counts is a guess.
            let cell = match mark.cell {
                (0, 0) => at(mark.actor)?,
                (x, y) => (x.into(), y.into()),
            };
            let monster = tables.monsters.get(&who.0).map(|m| &m.name);
            let npc = || tables.npcs.iter().find(|n| n.id == who.0).map(|n| &n.name);
            Some(Mark {
                sprite: sprite(story, picture)?,
                cell,
                tip: monster.or_else(npc).cloned().unwrap_or_default(),
            })
        });
        marks.collect()
    }

    /// Where the goals are that show it now, and since when.
    pub fn places(&self) -> (&[(i32, i32)], f32) {
        let shown = self.place_seconds > 0.0;
        let places = self.places.get(..).filter(|_| shown);
        (places.unwrap_or_default(), MARKED - self.place_seconds)
    }
}

/// What the two windows have in other places.
struct Plan {
    least: (i32, i32),
    small: (i32, i32),
    /// Room for the title of the small one.
    title: i32,
    width: i32,
    clock: i32,
    /// The switches, their lists and the pictures for them.
    lists: &'static [usize],
    /// Up to the first list, which lies this much higher than in the Ark.
    lower: i32,
    /// How high it is without lists.
    base: i32,
    bar: (i32, i32),
}

const PLANS: [Plan; 2] = [
    Plan {
        least: (207, 70),
        small: (140, 35),
        title: 90,
        width: 260,
        clock: 85,
        lists: &[0, 1, 2],
        lower: 0,
        base: 57,
        bar: (81, 72),
    },
    // A line for points, which are never shown, has been taken out (`0x5ed5a0`).
    Plan {
        least: (257, 72),
        small: (240, 37),
        title: 180,
        width: 280,
        clock: 185,
        lists: &[0, 2],
        lower: 2,
        base: 59,
        bar: (81, 66),
    },
];

impl Goals {
    /// On a map with `window` it is there, on others none is.
    pub fn arrive(&mut self, window: Option<u16>, desktop: &mut Desktop) {
        for id in WINDOWS.into_iter().filter(|&id| Some(id) != window) {
            desktop.close(id);
        }
        let Some(id) = window else {
            // Whoever leaves hears no more of it: the server does not always tell the end.
            return *self = Self::default();
        };
        self.places.clear();
        if desktop.window(id).is_some() {
            return;
        }
        self.small = false;
        let plan = &PLANS[usize::from(id == STORY)];
        let size = (plan.width, 60);
        let (w, h) = desktop.size;
        (self.height, self.wide) = (0, (plan.width, 0));
        desktop.open(Window {
            id,
            at: ((w - size.0) / 2, (h - size.1) / 2),
            size,
            title: Some(String::new()),
            fine: true,
            ..Default::default()
        });
    }

    pub fn command(&mut self, window: u16, control: u16, desktop: &mut Desktop, book: &Book) {
        let lists = PLANS[usize::from(window == STORY)].lists;
        match control {
            SIZE => {
                self.small = !self.small;
                if let Some(window) = desktop.window(window) {
                    match self.small {
                        true => self.wide = window.size,
                        false => window.size = self.wide,
                    }
                }
            }
            SWITCH..=3 => {
                let list = usize::from(control - SWITCH);
                self.open[list] = !self.open[list];
            }
            PLACE.. => {
                let (n, line) = ((control - PLACE) / 10, (control - PLACE) % 10);
                let first = desktop.window(window).map_or(0, |w| w.scrolled(BAR + n));
                let goal = self.lists.get(usize::from(n));
                let goal = goal.and_then(|all| all.get(first + usize::from(line)));
                if let Some((goal, row)) = goal.and_then(|g| Some((g, book.gimmicks.get(&g.id)?)))
                    && usize::from(n) < lists.len()
                {
                    let places = row.marked(goal.done, window == STORY);
                    self.show_place(places);
                }
            }
            _ => {}
        }
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        book: &Book,
        texts: &Texts,
        painter: &Painter,
    ) {
        let Some(id) = WINDOWS.into_iter().find(|&id| desktop.window(id).is_some()) else {
            return;
        };
        let story = id == STORY;
        let plan = &PLANS[usize::from(story)];
        let row = self.row(book);
        let another = story || row.is_some_and(|row| row.another);
        let title = row.map_or("", |row| &row.title).to_owned();
        let Some(window) = desktop.window(id) else {
            return;
        };
        let shown: Vec<usize> = (0..plan.lists.len())
            .filter(|&n| !self.small && self.open[n] && !self.lists[n].is_empty())
            .collect();
        let mut more = 0;
        if self.small {
            window.size = plan.small;
            window.limits = None;
        } else {
            let height = (plan.base + LIST * shown.len() as i32).max(plan.least.1);
            // Only the first list of the story grows, up to ten lines.
            let room = if story && shown.contains(&0) {
                6 * LINE
            } else {
                0
            };
            let pulled = (window.size.1 - self.height).clamp(0, room);
            let pulled = if self.height == 0 { 0 } else { pulled };
            (self.height, window.size.1) = (height, height + pulled);
            window.limits = Some([plan.least.0, 504, height, height + room]);
            more = pulled / LINE;
        }
        let w = window.size.0;
        let cut = if self.small { plan.title } else { w - 40 };
        window.title = Some(painter.font(Font::Small).cut(&title, cut).to_owned());
        let clock_color = if self.short() { 0xFFFF_0033 } else { BROWN };
        let seconds = self.clock();
        let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
        let label = match story {
            true => "GAME_STORYFIELDINFO_REMAIN_TIME",
            false => "GAME_REMAIN_TIME",
        };
        let label = texts.get(label);
        let put = |rect, words: &str, color, at| text(painter, rect, Font::Usual, words, color, at);
        let mut art = vec![
            put([5, 13, 64, 16], label, BROWN, At::Left),
            put([plan.clock - 4, 13, 54, 16], &clock, clock_color, At::Right),
        ];
        let mut controls = vec![caption(SIZE, w, 0, false)];
        let mut tips = Vec::new();
        if !self.small {
            for (n, &look) in plan.lists.iter().enumerate() {
                let at = [10 + 58 * n as i32, 39 + plan.lower, 52, 16];
                let from = (52 * look as i32, 0);
                let (sheet, from) = match another {
                    true => (Sheet::Part49, from),
                    false => (Sheet::Part29, (from.0 + 60, 0)),
                };
                if self.lists[n].is_empty() {
                    // That one without goals is darker is a guess.
                    let [x, y, w, h] = at;
                    let sprite = Sprite(sheet, [from.0, from.1, w, h]);
                    art.push(Art::Faded(sprite, [x, y, x + w, y + h], 0xFF80_8080));
                    continue;
                }
                let button = Control::button(SWITCH + n as u16, at, sheet, from);
                controls.push(button.looks([0, 1, 0, 2, 0]));
            }
        }
        let mut y = plan.lower;
        for n in shown {
            let goals = &self.lists[n];
            let look = plan.lists[n];
            let head = match another {
                true => Sprite(Sheet::Part49, [128, 153 + 19 * look as i32, 87, 19]),
                false => {
                    let (u, v) = [(60, 48), (147, 48), (60, 67)][look];
                    Sprite(Sheet::Part29, [u, v, 87, 19])
                }
            };
            art.push(Art::Sprite(head, (11, 57 + y)));
            let more = if n == 0 { more } else { 0 };
            let view = LINES + more as usize;
            let last = goals.len().saturating_sub(view);
            let bar = BAR + n as u16;
            let first = match std::mem::take(&mut self.last[n]) {
                true => last,
                false => window.scrolled(bar).min(last),
            };
            for (i, goal) in goals.iter().skip(first).take(view).enumerate() {
                let Some(row) = book.gimmicks.get(&goal.id) else {
                    continue;
                };
                let top = 87 + y + LINE * i as i32;
                let has_place = !row.marked(goal.done, story).is_empty();
                let right = w - 25 - if has_place { 14 } else { 0 };
                let line = shorten(&line(goal, row, story, texts), (right - 6) / 10 - 1, texts);
                let color = color(goal, row.main, n == 2, another);
                let width = painter.font(Font::Tiny).width(&line);
                let rect = [6, top - 2, right - 6, 12];
                art.push(text(painter, rect, Font::Tiny, &*line, color, At::Left));
                let tip = tip(goal, row, (n == 2, another, story), texts);
                if !tip.is_empty() {
                    tips.push(Control {
                        id: 0,
                        rect: [10, top, 10 + width, top + 14],
                        kind: Kind::Tip(tip),
                    });
                }
                if has_place {
                    let button = PLACE + 10 * n as u16 + i as u16;
                    let at = [15 + width, top, 14, 14];
                    let button = Control::button(button, at, Sheet::Arrows, (240, 80));
                    controls.push(button.looks([0, 2, 3, 1, 0]));
                }
            }
            let (from, height) = plan.bar;
            let rect = [w - 20, from + y, w - 4, from + y + height + LINE * more];
            controls.push(scroll(bar, rect, goals.len(), view, first));
            y += LIST + LINE * more;
        }
        controls.append(&mut tips);
        window.art = art;
        window.refill(controls);
    }
}

/// `0x6480a0`, `0x5ecf90`
fn line(goal: &Goal, row: &Gimmick, story: bool, texts: &Texts) -> String {
    let prefix = if story {
        "GAME_STORYFIELDINFO_ADD_"
    } else {
        "GAME_AARCHINFO_ADD_"
    };
    let mut line = row.text.clone();
    let mut add = |key: &str, n: i64| {
        let number = texts.get(&format!("{prefix}{key}"));
        line += &format!("\u{3000}{}", number.replace("%4d", &format!("{n:4}")));
    };
    if let Some([done, all]) = goal.count {
        add("MOB", i64::from(all) - i64::from(done));
    }
    if let Some(seconds) = goal.seconds {
        add("TIME", seconds.into());
    }
    line
}

fn shorten(line: &str, most: i32, texts: &Texts) -> String {
    let most = usize::try_from(most).unwrap_or(0);
    if line.chars().count() <= most {
        return line.to_owned();
    }
    let short: String = line.chars().take(most.saturating_sub(1)).collect();
    short + texts.get("FONT_3POINT_LEADER")
}

/// `last`: of the list about what goes on.
fn color(goal: &Goal, main: bool, last: bool, another: bool) -> u32 {
    match (goal.done, another) {
        _ if last => BLUE,
        (true, false) => BROWN,
        (true, true) if main => WHITE,
        (true, true) => GREY,
        (false, true) if goal.seconds.is_some() => RED,
        (false, true) if main => GOLD,
        (false, _) => BLUE,
    }
}

fn tip(
    goal: &Goal,
    row: &Gimmick,
    (last, another, story): (bool, bool, bool),
    texts: &Texts,
) -> String {
    let tip = row.tips[usize::from(last)].replace("$R", "\n");
    let Some(seconds) = goal.seconds.filter(|_| another) else {
        return tip;
    };
    let key = match story {
        true => "GAME_STORYFIELDINFO_BALOON_TIME",
        false => "GAME_AARCHINFO_BALOON_TIME",
    };
    let minutes = format!("{:4}", seconds / 60);
    let whole = texts.get(key).replace("%s", &tip).replace("%4d", &minutes);
    whole.replace("$r", "\n")
}

/// Sprites 0x531 and later for the Ark, 0x538 and later for the story (`0x78c880`).
fn sprite(story: bool, picture: i32) -> Option<Sprite> {
    let large = |u, v| Sprite(Sheet::Part49, [u, v, 7, 7]);
    let small = |u| Sprite(Sheet::Storage, [u, 215, 3, 3]);
    Some(match (picture, story) {
        (0, _) => large(0, 248),
        (1, false) | (6, true) => large(21, 248),
        (1, true) | (2, false) => large(7, 248),
        (2, true) | (6, false) => large(14, 248),
        (3, _) => small(171),
        (4, _) => small(177),
        (5, _) => small(180),
        (7, true) => large(28, 248),
        (n @ 8..=11, true) => large(128 + 7 * (n - 8), 210),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::archive::Archive;
    use eco_assets::table::parse_table;
    use std::path::Path;

    fn book() -> (Book, Texts) {
        let data = Path::new("../../data");
        let mut archive = Archive::open(&data.join("xls/table")).unwrap();
        let mut table = |name: &str| Ok(parse_table(&archive.read(name)?.unwrap()));
        (Book::open(&mut table).unwrap(), Texts::open(data).unwrap())
    }

    fn goal(id: u32, done: bool) -> Goal {
        Goal {
            id,
            done,
            count: Some([1, 5]),
            seconds: None,
        }
    }

    #[test]
    fn goals_come_and_are_done() {
        let (book, texts) = book();
        let mut goals = Goals::default();
        goals.start(false, 200_014, 3600);
        assert_eq!(goals.row(&book).unwrap().title, "Inquisitive Girl");
        let forest = goal(50_000_002, false);
        let moment = goals.goal(false, 0, forest.clone(), &book, &texts);
        let banner = texts.get("GAME_AARCH_ANOTHER_ANNOUNCE_CLEAR_0");
        assert_eq!(moment.banner.as_deref(), Some(banner));
        assert_eq!(goals.places().0, [(128, 193)]);
        let row = &book.gimmicks[&50_000_002];
        let text = line(&forest, row, false, &texts);
        assert_eq!(text, "Let's investigate the forest!\u{3000}   4 Left");
        assert_eq!(shorten(&text, 10, &texts), "Let's inv…");
        // Known now, so nothing is said. And one that is in no table is nothing.
        let moment = goals.goal(false, 0, forest, &book, &texts);
        assert_eq!(moment, Moment::default());
        goals.goal(false, 9, goal(50_000_002, false), &book, &texts);
        goals.goal(false, 0, goal(1, false), &book, &texts);
        assert_eq!(goals.lists.each_ref().map(Vec::len), [1, 0, 0]);
        // Once done it still shows where it was.
        let row = &book.gimmicks[&50_000_002];
        assert_eq!([false, true].map(|d| row.marked(d, d)), [[(128, 193)]; 2]);
        assert_eq!(goals.end(60, &book), (80_010_000, REWARD));
        assert!(goals.take_reward() && !goals.take_reward());
        assert!(goals.lists[0].is_empty());
    }

    #[test]
    fn the_story_puts_what_is_done_first() {
        let (book, texts) = book();
        let mut goals = Goals::default();
        goals.start(true, 1_000_001, 7200);
        for (id, done) in [(35_010_015, false), (35_020_021, false), (35_020_021, true)] {
            goals.goal(true, 0, goal(id, done), &book, &texts);
        }
        let ids: Vec<u32> = goals.lists[0].iter().map(|g| g.id).collect();
        assert_eq!(ids, [35_020_021, 35_010_015]);
        goals.start(true, 1_000_002, 7200);
        assert_eq!(goals.lists[0].len(), 2);
    }

    #[test]
    fn time_runs_and_gets_short() {
        let (book, texts) = book();
        let mut goals = Goals::default();
        goals.pass(1.0);
        assert_eq!(goals.music(&book), None);
        goals.start(false, 200_014, 301);
        goals.lists[1].push(Goal {
            seconds: Some(1),
            ..goal(50_000_002, false)
        });
        // The first second of the last five minutes is 4:59.
        goals.pass(1.5);
        assert_eq!((goals.clock(), goals.music(&book)), (300, None));
        goals.pass(0.5);
        assert_eq!((goals.clock(), goals.music(&book)), (299, Some(HURRY)));
        goals.pass(2.0);
        assert_eq!(goals.music(&book), None);
        assert_eq!(goals.lists[1][0].seconds, Some(0));
        // The fight with the Irregular has its own music, once.
        goals.floor(vec![goal(50_000_033, false)], &book, &texts);
        assert_eq!([goals.music(&book), goals.music(&book)], [Some(1165), None]);
        // On another map nothing of it is left.
        assert!(goals.keeps_music());
        goals.arrive(None, &mut Desktop::default());
        goals.pass(1000.0);
        assert!(goals.music(&book).is_none() && !goals.keeps_music());
    }

    #[test]
    fn goals_without_a_text_stay_out_of_sight() {
        let (book, texts) = book();
        let quiet = book.gimmicks.iter().find(|(_, g)| g.text.is_empty());
        let (&quiet, _) = quiet.unwrap();
        let mut goals = Goals::default();
        goals.start(false, 200_014, 3600);
        let moment = goals.goal(false, 0, goal(quiet, false), &book, &texts);
        assert_eq!(moment.banner, None);
        assert!(goals.lists[0].is_empty() && !goals.open[0]);
        assert_eq!(goals.hidden.len(), 1);
        goals.floor(vec![goal(50_000_002, false)], &book, &texts);
        assert_eq!(goals.places().0, [(128, 193)]);
        assert!(goals.hidden.is_empty() && goals.open[0]);
    }

    #[test]
    fn falling_hp_is_said_once_for_each_step() {
        let (book, _) = book();
        let mut goals = Goals::default();
        let mut said = |story, slot, percent| {
            if goals.capture.is_none_or(|(s, _)| s != story) {
                goals.start(story, 200_014, 3600);
            }
            let mark = Told {
                monster: false,
                slot,
                actor: 1,
                variant: 0,
                shown: true,
                cell: (1, 1),
                percent,
            };
            goals.mark(mark, &book).is_some()
        };
        let steps = [100, 76, 75, 60, 49, 48, 9, 80].map(|percent| said(false, 0, percent));
        assert_eq!(steps, [false, false, true, false, true, false, true, false]);
        // One that comes hurt, one without lines, and the story.
        assert!(said(false, 1, 20) && !said(false, 3, 1) && !said(true, 0, 20));
    }
}
