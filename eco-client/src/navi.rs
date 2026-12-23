//! Navigation through events: the list of events, the window with the steps of the one that is on, and what shows the way.
//!
//! From eco.exe: packets `0x85ead0`, `0x85e640`, `0x85ed90` and `0x85eee0`, list `0x6c3a90`, `0x6c52b0`, `0x6c4de0`, `0x6c5d00`, `0x6c6970` and
//! `0x6c73f0`, window `0x6c44d0`, `0x6c6e70`, `0x6c5e40` and `0x6c5eb0`, arrow `0x6c6d20`, mark on the NPC `0x6c6e10`.

use crate::actor::Loader;
use crate::gallery::Picture;
use crate::hud::wrap;
use crate::info::Texts;
use crate::journey::{Deed, Goal, spot};
use crate::look::{cell, number};
use crate::missions::gauge;
use crate::text::BROWN;
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Sprite, Window,
    caption, text,
};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_assets::tex::Texture;
use eco_protocol::journey::{self, Journey, Steps};
use eco_render::ui::TextureId;
use std::collections::{BTreeMap, HashMap};
use std::io::Result;

pub const LIST: u16 = 0x1F40;
const STEPS: u16 = 0x1FA4;
/// Boxes, by the numbers that their answers have in the original.
const START_BOX: u16 = 0x1F54;
const END_BOX: u16 = 0x1F55;
const WALK_BOX: u16 = 0x1FAF;
pub const WINDOWS: [u16; 5] = [LIST, STEPS, START_BOX, END_BOX, WALK_BOX];
/// The menu of categories.
pub const CATEGORIES: u16 = 0x1F41;

const PREVIOUS: u16 = 0x1F43;
const NEXT: u16 = 0x1F44;
const REWARD: u16 = 0x1F47;
const START: u16 = 0x1F48;
const ROWS: u16 = 0x100;
/// The button in the title that leaves only the target of the window with the steps, and the sizes of both.
const FOLD: u16 = 9;
const SIZES: [(i32, i32); 2] = [(320, 251), (200, 32)];
const BAR: u16 = 0x1FA9;
const WALK: u16 = 0x1FAA;
const END: u16 = 0x1FAB;

/// Bits of an event.
const STARTED: u8 = 1;
const DONE: u8 = 2;
const PAYS: u8 = 4;
/// As many events as a category shows, and steps the window.
const EVENTS: usize = 18;
const VIEW: usize = 3;

const WHITE: u32 = 0xFFFF_FFFF;
const BLUE: u32 = 0xFF00_99FF;
const GREY: u32 = 0xFF50_5050;

struct Category {
    id: u32,
    name: String,
    file: String,
}

/// `naviinfo.csv`
pub struct Step {
    id: u32,
    /// 0 for beginners.
    level: usize,
    percent: u32,
    pub world: u32,
    pub map: u32,
    pub npc: u32,
    pub cell: (i32, i32),
    target: String,
    text: String,
}

struct Tale {
    name: String,
    steps: Vec<Step>,
}

/// Category and event.
type Key = (u32, u32);

/// The tables.
#[derive(Default)]
pub struct Guide {
    categories: Vec<Category>,
    events: BTreeMap<Key, Tale>,
    /// The event that a step belongs to.
    known: HashMap<u32, Key>,
}

impl Guide {
    pub fn open(archive: &mut Archive) -> Result<Self> {
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let categories = table("naviinfo_category.csv")?;
        let categories = categories.iter().map(|r| Category {
            id: number(r, 0),
            name: cell(r, 1).to_owned(),
            file: cell(r, 2).to_lowercase(),
        });
        let mut guide = Self {
            categories: categories.collect(),
            ..Default::default()
        };
        for r in table("naviinfo.csv")? {
            // The texts are the last ones, after many columns that nothing reads.
            let Some([_, name, target, text]) = r.last_chunk() else {
                continue;
            };
            let key = (number(&r, 1), number(&r, 2));
            let step = Step {
                id: number(&r, 0),
                level: number(&r, 4).saturating_sub(1) as usize,
                percent: number(&r, 6),
                world: number(&r, 8),
                map: number(&r, 9),
                npc: number(&r, 10),
                cell: (number(&r, 11) as i32, number(&r, 12) as i32),
                target: target.clone(),
                text: text.replace("$R", "\n").replace("$r", "\n"),
            };
            guide.known.insert(step.id, key);
            let tale = guide.events.entry(key).or_insert_with(|| Tale {
                name: name.clone(),
                steps: Vec::new(),
            });
            tale.steps.push(step);
        }
        Ok(guide)
    }

    /// The events of a category, in the order that the server sends them in.
    fn of(&self, category: u32) -> impl Iterator<Item = (Key, &Tale)> {
        let events = self.events.range((category, 0)..=(category, u32::MAX));
        events.map(|(key, tale)| (*key, tale)).take(EVENTS)
    }
}

/// The step that comes next.
fn current(steps: Steps, count: usize) -> usize {
    let done = (steps.shown & steps.done).count_ones() as usize;
    done.min(count.saturating_sub(1))
}

fn bit(steps: u64, i: usize) -> bool {
    i < 64 && steps & 1 << i != 0
}

#[derive(Default)]
pub struct Navi {
    /// How far each event is that the server has told of.
    far: HashMap<Key, (u8, Steps)>,
    /// Index of the category in the list, and the event chosen there.
    category: usize,
    chosen: Option<Key>,
    /// The step that the server named last, which stands for the event that is on.
    running: Option<u32>,
    /// The reward that was asked for.
    asked: Option<Key>,
    /// Windows to open in the next frame: the list, and the steps.
    opens: [bool; 2],
    folded: bool,
    /// The first step in view has to be the newest.
    newest: bool,
    /// The file of the picture behind the list that is there or on its way.
    file: Option<String>,
    fresh: Option<Texture>,
    picture: Option<(TextureId, (i32, i32))>,
}

impl Navi {
    pub fn hear(&mut self, news: &Journey, desktop: &mut Desktop, guide: &Guide) -> Vec<Deed> {
        match *news {
            Journey::Events(category, ref events) => {
                let known = guide.of(category).map(|(key, _)| key);
                self.far.extend(known.zip(events.iter().copied()));
                if let Some(i) = guide.categories.iter().position(|c| c.id == category) {
                    self.category = i;
                }
                self.chosen = None;
                self.opens[0] = true;
            }
            Journey::Step(step, steps) => {
                let Some(&key) = guide.known.get(&step) else {
                    self.running = None;
                    return Vec::new();
                };
                self.running = Some(step);
                let state = self.far.entry(key).or_default();
                *state = (state.0 | STARTED, steps);
                self.newest = true;
                // It says once more which one it is as soon as its window is there (`0x6c4dbc`).
                if desktop.window(STEPS).is_none() && !self.opens[1] {
                    self.opens[1] = true;
                    let steps = &guide.events[&key].steps;
                    let id = steps[current(state.1, steps.len())].id;
                    return vec![Deed::Send(journey::start_event(id))];
                }
            }
            Journey::EventOver(step, steps) => {
                let Some(&key) = guide.known.get(&step) else {
                    return Vec::new();
                };
                let state = self.far.entry(key).or_default();
                *state = (state.0 | DONE, steps);
                if desktop.window(STEPS).is_some() {
                    let mut deeds = vec![Deed::Message("GAME_NAVIGATION_DATA_CLEAR")];
                    if self.event(guide) == Some(key) {
                        deeds.extend(self.stop(desktop));
                    }
                    return deeds;
                }
            }
            Journey::Started(0) => {}
            Journey::Started(_) => {
                self.running = None;
                desktop.close(STEPS);
            }
            Journey::Rewarded(0) => {
                if let Some(state) = self.asked.take().and_then(|key| self.far.get_mut(&key)) {
                    state.0 &= !PAYS;
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn stop(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        desktop.close(STEPS);
        self.opens[1] = false;
        self.running
            .take()
            .map(|_| Deed::Send(journey::STOP_EVENT.to_vec()))
    }

    /// The step that shows the way now.
    pub fn step<'a>(&self, guide: &'a Guide) -> Option<&'a Step> {
        let steps = &guide.events.get(&self.event(guide)?)?.steps;
        steps.iter().find(|s| Some(s.id) == self.running)
    }

    fn event(&self, guide: &Guide) -> Option<Key> {
        guide.known.get(&self.running?).copied()
    }

    /// The row in the menu at the bottom.
    pub fn toggle(&mut self, desktop: &mut Desktop, guide: &Guide) -> Option<Deed> {
        if desktop.window(LIST).is_some() {
            desktop.close(LIST);
            return Some(Deed::Send(journey::CLOSE_EVENTS.to_vec()));
        }
        // The list comes with the answer.
        let category = guide.categories.get(self.category)?;
        Some(Deed::Send(journey::events(category.id, false)))
    }

    /// Another category, by its index.
    pub fn turn_to(&mut self, category: usize, guide: &Guide) -> Option<Deed> {
        let new = guide.categories.get(category)?;
        (self.category, self.chosen) = (category, None);
        Some(Deed::Send(journey::events(new.id, true)))
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        guide: &Guide,
    ) -> Vec<Deed> {
        let count = guide.categories.len().max(1);
        let state = |key| self.far.get(&key).copied().unwrap_or_default();
        let deed = match (window, control) {
            (LIST, CLOSE) => self.toggle(desktop, guide),
            (LIST, CATEGORIES) => {
                let names = guide.categories.iter().map(|c| c.name.clone());
                Some(Deed::Menu(CATEGORIES, names.zip(0..).collect()))
            }
            (LIST, PREVIOUS) => self.turn_to((self.category + count - 1) % count, guide),
            (LIST, NEXT) => self.turn_to((self.category + 1) % count, guide),
            (LIST, REWARD) => self.chosen.and_then(|key| {
                let steps = &guide.events.get(&key)?.steps;
                self.asked = Some(key);
                let step = steps.get(current(state(key).1, steps.len()))?;
                Some(Deed::Send(journey::take_reward(step.id)))
            }),
            (LIST, START) => Some(match self.chosen {
                Some(_) => Deed::Ask(START_BOX, "GAME_EVENT_NAVIGATION_CHECK_ON", String::new()),
                None => Deed::Message("GAME_EVENT_NAVIGATION_LIST_EER"),
            }),
            (LIST, row) => {
                let row = usize::from(row.wrapping_sub(ROWS));
                let category = guide.categories.get(self.category).map_or(0, |c| c.id);
                self.chosen = guide
                    .of(category)
                    .nth(row)
                    .map(|(key, _)| key)
                    .or(self.chosen);
                None
            }
            (STEPS, WALK) => Some(Deed::Ask(
                WALK_BOX,
                "GAME_EVENT_NAVIGATION_AUTORUN",
                String::new(),
            )),
            // The cross does the same here. That it does not only hide the window is a guess.
            (STEPS, END | CLOSE) => Some(Deed::Ask(
                END_BOX,
                "GAME_EVENT_NAVIGATION_CHECK_OFF",
                String::new(),
            )),
            // It stays where it is (`0x6c5bb0`, `0x6c5ad0`).
            (STEPS, FOLD) => {
                self.folded = !self.folded;
                None
            }
            (STEPS, _) => None,
            (asked, answer) => {
                desktop.close(asked);
                match (asked, answer) {
                    (START_BOX, OK) => return self.start(desktop, guide),
                    (END_BOX, OK) => self.stop(desktop),
                    (WALK_BOX, OK) => self.step(guide).map(|s| Deed::Walk(s.goal())),
                    _ => None,
                }
            }
        };
        deed.into_iter().collect()
    }

    fn start(&mut self, desktop: &mut Desktop, guide: &Guide) -> Vec<Deed> {
        let chosen = self.chosen.and_then(|k| Some((k, guide.events.get(&k)?)));
        let Some((key, tale)) = chosen else {
            return Vec::new();
        };
        let (state, far) = self.far.get(&key).copied().unwrap_or_default();
        if state & DONE != 0 {
            return vec![Deed::Message("GAME_EVENT_NAVIGATION_PERFECT_EER")];
        }
        let step = tale.steps.get(current(far, tale.steps.len()));
        let Some(step) = step.filter(|_| state & STARTED != 0) else {
            return vec![Deed::Message("GAME_EVENT_NAVIGATION_REASONABLE_EER")];
        };
        let mut deeds: Vec<_> = self.stop(desktop).into_iter().collect();
        desktop.close(LIST);
        deeds.push(Deed::Send(journey::CLOSE_EVENTS.to_vec()));
        self.running = Some(step.id);
        (self.opens[1], self.newest) = (true, true);
        deeds.push(Deed::Send(journey::start_event(step.id)));
        deeds
    }

    /// Gives the picture back if it was for somebody else.
    pub fn loaded(&mut self, which: &Picture, picture: Option<Texture>) -> Option<Texture> {
        if !matches!((which, &self.file), (Picture::File(file), Some(own)) if file == own) {
            return picture;
        }
        self.fresh = picture;
        None
    }

    fn open(desktop: &mut Desktop, texts: &Texts, steps: bool) {
        let (id, size, title) = match steps {
            false => (LIST, (480, 380), "GAME_EVENT_NAVIGATION_TITLE"),
            true => (STEPS, SIZES[0], "GAME_NAVIGATION_DATA_TITLE"),
        };
        let (width, height) = desktop.size;
        desktop.open(Window {
            id,
            at: ((width - size.0) / 2, (height - size.1) / 2),
            size,
            title: Some(texts.get(title).to_owned()),
            icon: !steps,
            badge: Some((120, 80)),
            ..Default::default()
        });
    }

    /// `leads`: whether walking on its own gets to a map.
    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        (guide, texts, loader): (&Guide, &Texts, &Loader),
        painter: &mut Painter,
        leads: impl Fn(u32) -> bool,
    ) {
        for steps in [false, true] {
            let id = if steps { STEPS } else { LIST };
            let opens = std::mem::take(&mut self.opens[usize::from(steps)]);
            if opens && desktop.window(id).is_none() {
                self.folded &= !steps;
                Self::open(desktop, texts, steps);
            }
        }
        if let Some(window) = desktop.window(LIST) {
            self.prepare_list(window, guide, texts, loader, painter);
        }
        let key = self.event(guide);
        let tale = key.and_then(|key| Some((guide.events.get(&key)?, self.far.get(&key)?.1)));
        if let Some(window) = desktop.window(STEPS)
            && let Some((tale, far)) = tale
        {
            self.prepare_steps(window, tale, far, texts, painter, leads);
        }
    }

    fn prepare_list(
        &mut self,
        window: &mut Window,
        guide: &Guide,
        texts: &Texts,
        loader: &Loader,
        painter: &mut Painter,
    ) {
        let Some(category) = guide.categories.get(self.category) else {
            return;
        };
        let file = format!("interface/navi/{}.bmp", category.file);
        if self.file.as_ref() != Some(&file) {
            loader.picture(Picture::File(file.clone()));
            self.file = Some(file);
        }
        if let Some(fresh) = self.fresh.take() {
            let size = (fresh.width as i32, fresh.height as i32);
            let id = match self.picture {
                Some((id, _)) => {
                    painter.ui.replace(id, &fresh);
                    id
                }
                None => painter.ui.add(&fresh),
            };
            self.picture = Some((id, size));
        }
        let mut art = Vec::new();
        if let Some((id, (w, h))) = self.picture {
            let to = [1, 16, 1 + w, 16 + h];
            art.push(Art::Picture(id, to, [0, 0, w, h], WHITE));
        }
        let far = |key| self.far.get(&key).copied().unwrap_or_default();
        let chosen = self
            .chosen
            .and_then(|key| Some((far(key), guide.events.get(&key)?)));
        let percent = chosen.as_ref().map_or(0, |((state, far), tale)| {
            let steps = tale.steps.iter().enumerate();
            let done = steps.filter(|(i, _)| bit(far.shown & far.done, *i));
            match state & DONE {
                0 => done.map(|(_, s)| s.percent).sum::<u32>().min(100),
                _ => 100,
            }
        });
        gauge(&mut art, (54, 70), percent, false, 246);
        let mut put = |font, (x, y), line: &str| {
            let place = [x, y, 0, 0];
            art.push(text(painter, place, font, line, WHITE, At::Shade));
        };
        let line = |n| texts.get(&format!("GAME_EVENT_NAVIGATION_STATIC_{n}"));
        put(Font::Small, (10, 18), line(1));
        put(Font::Small, (8, 70), line(2));
        put(Font::Usual, (28, 39), &category.name);
        let heads = [(15, 199, 240), (255, 218, 108), (363, 237, 101)];
        let mut rows = Vec::new();
        for (x, v, w) in heads {
            art.push(Art::Sprite(Sprite(Sheet::Part28, [0, v, w, 19]), (x, 100)));
            art.push(Art::Light([x, 119, x + w, 349]));
        }
        let step = painter.small.line();
        for (i, (key, tale)) in guide.of(category.id).enumerate() {
            let (state, far) = far(key);
            let y = 118 + step * i as i32;
            if self.chosen == Some(key) {
                art.push(Art::Fill([16, y, 464, y + step], 0xE065_9CE1));
            }
            let color = match state {
                s if s & STARTED == 0 => GREY,
                s if s & DONE != 0 => BLUE,
                _ => WHITE,
            };
            let at = current(far, tale.steps.len());
            let level = tale.steps.get(if state & DONE != 0 { 0 } else { at });
            let level = ["LOW", "MIDDLE", "HIGH"][level.map_or(0, |s| s.level).min(2)];
            let how = match (state & DONE != 0, state & PAYS != 0) {
                (true, true) => 3,
                (true, false) => 4,
                _ if at > 0 => 2,
                _ => 1,
            };
            let level = texts.get(&format!("GAME_EVENT_NAVIGATION_DIFFICULTY_{level}"));
            let how = texts.get(&format!("GAME_EVENT_NAVIGATION_EVENTINFO_{how}"));
            for (x, w, line) in [(20, 224, &*tale.name), (274, 60, level), (383, 48, how)] {
                let line = painter.small.cut(line, w - 8);
                let place = [x, y, w, step];
                art.push(text(painter, place, Font::Small, line, color, At::Shade));
            }
            rows.push(spot(ROWS + i as u16, [15, y, 453, y + step], String::new()));
        }
        window.art = art;
        let pays = chosen.is_some_and(|((state, _), _)| state & PAYS != 0);
        let button = |id, rect, sheet, at| Control::button(id, rect, sheet, at);
        rows.extend([
            button(CATEGORIES, [289, 41, 18, 19], Sheet::World01, (0, 112)).across(),
            button(PREVIOUS, [10, 37, 18, 13], Sheet::World01, (100, 48)).looks([0, 1, 0, 2, 0]),
            button(NEXT, [10, 50, 18, 13], Sheet::World01, (118, 48)).looks([0, 1, 0, 2, 0]),
            button(REWARD, [360, 70, 100, 24], Sheet::Part28, (0, 148))
                .looks([0; 5])
                .when(pays),
            button(START, [393, 357, 67, 17], Sheet::Part28, (100, 79)).looks([0, 1, 0, 2, 0]),
            crate::stock::cross(480),
        ]);
        window.controls = rows;
    }

    fn prepare_steps(
        &mut self,
        window: &mut Window,
        tale: &Tale,
        far: Steps,
        texts: &Texts,
        painter: &Painter,
        leads: impl Fn(u32) -> bool,
    ) {
        window.size = SIZES[usize::from(self.folded)];
        (window.fine, window.plain) = (self.folded, self.folded);
        let step = tale.steps.get(current(far, tale.steps.len()));
        let target = step.map_or("", |s| &s.target);
        if self.folded {
            // `0x6c43c0`
            let line = painter.small.cut(target, 200 - 8);
            let place = [0, 16, 200, 16];
            window.art = vec![text(painter, place, Font::Small, line, BROWN, At::Middle)];
            window.controls = vec![crate::stock::cross(200), caption(FOLD, 200, 1, false)];
            return;
        }
        let seen: Vec<_> = (0..tale.steps.len())
            .filter(|&i| bit(far.shown, i))
            .collect();
        let last = seen.len().saturating_sub(VIEW);
        let first = match std::mem::take(&mut self.newest) {
            true => last,
            false => window.scrolled(BAR).min(last),
        };
        // `0x6c5690`
        let mut art = vec![Art::Light([16, 65, 296, 216])];
        let mut put = |place, font, line: &str, color, at| {
            art.push(text(painter, place, font, line, color, at));
        };
        let label = |name| texts.get(&format!("GAME_NAVIGATION_DATA_{name}_TEXT"));
        let (small, usual) = (Font::Small, Font::Usual);
        put([18, 23, 24, 16], small, label("EVENT"), BROWN, At::Middle);
        put([54, 20, 260, 14], usual, &tale.name, BROWN, At::Left);
        put([18, 41, 24, 16], small, label("TARGET"), BROWN, At::Middle);
        put([54, 38, 260, 14], usual, target, BROWN, At::Left);
        for (row, &i) in seen.iter().enumerate().skip(first).take(VIEW) {
            let y = 71 + 45 * (row - first) as i32;
            let color = if bit(far.done, i) { BROWN } else { BLUE };
            let number = (row + 1).to_string();
            put([9, y, 24, 12], small, &number, BROWN, At::Right);
            let line = wrap(&tale.steps[i].text, 262 - 8, &painter.text).join("\n");
            put([37, y, 262, 42], usual, &line, color, At::Left);
        }
        let goal = step.map(Step::goal);
        let has = step.map(|s| {
            let place = s.map > 0;
            [place && s.cell != (0, 0), s.world > 0, place && s.npc > 0]
        });
        let mut controls = Vec::new();
        for (i, on) in has.unwrap_or_default().into_iter().enumerate() {
            let (x, n) = (10 + 29 * i as i32, i as i32);
            let sprite = Sprite(Sheet::Part28, [24 * n, 172, 24, 24]);
            let tint = if on { WHITE } else { 0x40FF_FFFF };
            art.push(Art::Tint(sprite, (x, 220), tint));
            controls.push(Control {
                id: 0,
                rect: [x, 220, x + 24, 244],
                kind: Kind::Tip(
                    texts
                        .get(&format!("GAME_NAVIGATION_DATA_POP_{}", i + 1))
                        .to_owned(),
                ),
            });
        }
        // TODO: help stays off, Lumeris does not know what it asks for (0x1EB5).
        art.push(Art::Sprite(
            Sprite(Sheet::Presets, [0, 136, 67, 17]),
            (176, 222),
        ));
        window.art = art;
        controls.extend([
            Control {
                id: BAR,
                rect: [298, 65, 314, 217],
                kind: Kind::Scroll {
                    rows: seen.len(),
                    view: VIEW,
                    first,
                },
            },
            Control::button(WALK, [106, 222, 67, 17], Sheet::Part38, (0, 85))
                .when(goal.is_some_and(|g| leads(g.map))),
            Control::button(END, [246, 222, 67, 17], Sheet::Part28, (100, 130))
                .looks([0, 1, 0, 2, 0]),
            crate::stock::cross(320),
            caption(FOLD, 320, 1, false),
        ]);
        window.controls = controls;
    }
}

impl Step {
    fn goal(&self) -> Goal {
        Goal {
            map: if self.map > 0 { self.map } else { self.world },
            npc: (self.npc > 0).then_some(self.npc),
            cell: (self.map > 0 && self.cell != (0, 0)).then_some(self.cell),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn an_event_is_started_and_goes_on() {
        let data = Path::new("../../data");
        let guide = Guide::open(&mut Archive::open(&data.join("xls/table")).unwrap()).unwrap();
        let mut desktop = Desktop::default();
        let mut navi = Navi::default();
        let sent = navi.toggle(&mut desktop, &guide);
        assert_eq!(sent, Some(Deed::Send(journey::events(1, false))));
        let step = |shown, done| Steps { shown, done };
        let events = vec![(STARTED, step(0b11, 1)), (0, step(0, 0))];
        navi.hear(&Journey::Events(1, events), &mut desktop, &guide);
        // Without a choice there is only a message, and the second event has not begun.
        assert_eq!(
            navi.command((LIST, START), &mut desktop, &guide),
            [Deed::Message("GAME_EVENT_NAVIGATION_LIST_EER")]
        );
        navi.command((LIST, ROWS + 1), &mut desktop, &guide);
        assert_eq!(
            navi.command((START_BOX, OK), &mut desktop, &guide),
            [Deed::Message("GAME_EVENT_NAVIGATION_REASONABLE_EER")]
        );
        navi.command((LIST, ROWS), &mut desktop, &guide);
        let second = guide.events[&(1, 1)].steps[1].id;
        assert_eq!(
            navi.command((START_BOX, OK), &mut desktop, &guide),
            [
                Deed::Send(journey::CLOSE_EVENTS.to_vec()),
                Deed::Send(journey::start_event(second))
            ]
        );
        assert_eq!(navi.step(&guide).map(|s| s.id), Some(second));
        // The server names the third, while the window is still to open.
        let third = guide.events[&(1, 1)].steps[2].id;
        let news = Journey::Step(third, step(0b111, 0b11));
        assert_eq!(navi.hear(&news, &mut desktop, &guide), []);
        assert_eq!(navi.step(&guide).map(|s| s.id), Some(third));
        // The last one has nothing after it.
        assert_eq!(current(step(0b111, 0b111), 3), 2);
        assert_eq!(current(step(0, u64::MAX), 3), 0);
        // One that nobody knows switches everything off.
        navi.hear(&Journey::Step(1, step(1, 0)), &mut desktop, &guide);
        assert!(navi.step(&guide).is_none());
    }
}
