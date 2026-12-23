//! The skills of the character: the list that the server sends, the window with them, and learning.
//!
//! From eco.exe: the window `0x7dafd0`, `0x7da5b0` and `0x7dd9e0`, its tabs `0x7df0c0`, rows `0x7dd850` and `0x7da1c0`, order and
//! buttons `0x7df8a0`, questions `0x7dad90`, tips `0x68b1a0`, pictures `0x68c140` and `0x720010`, what the server says `0x53d510`,
//! `0x824c90` and `0x8228d0`.

use crate::actor::Loader;
use crate::info::Texts;
use crate::stock::Icon;
use crate::text::{DARK_BROWN, Text};
use crate::ui::{
    Art, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite, Window,
    brown_digit, caption, digits, question,
};
use eco_assets::ssp::{Skill, Skills};
use eco_assets::tex::Texture;
use eco_protocol::map::Levels;
use eco_protocol::skill::{self as wire, Known};
use std::collections::{BTreeMap, HashMap};

pub const WINDOW: u16 = 0x190;
/// The question before learning. The number is not the client's.
const ASK: u16 = 0x2F0B;
pub const WINDOWS: [u16; 2] = [WINDOW, ASK];

const SCROLL: u16 = 1;
const STYLE: u16 = 2;
const TAB: u16 = 0x10;
/// The first row; every row has ten numbers.
const ROW: u16 = 0x100;
const ICON: u16 = 0;
const UP: u16 = 1;
const DOWN: u16 = 2;
const LEARN: u16 = 3;

/// The window with a list. A narrower one only has pictures (`0x7dd390`), so its width says which it is, also when it opens
/// where it was the last time.
const WIDE: i32 = 340;
/// Least and greatest height of it.
const LIST: [i32; 2] = [203, 298];
const PICTURES: [i32; 4] = [110, 286, 110, 275];

const WHITE: u32 = 0xFFFF_FFFF;
const HALF: u32 = 0x80FF_FFFF;

/// The level cannot be chosen.
const ONE_LEVEL: u32 = 0x400;

/// A category, the sheet of its tab, and where that is, normal and selected.
type Look = (u8, Sheet, [(i32, i32); 2]);

/// Categories of [`wire::Skill::List`] in the order of their tabs.
/// TODO: without category 8, which comes with Another Book; add it (0x6d7) with that.
const TABS: [Look; 7] = [
    (0, Sheet::Presets, [(0, 153), (0, 170)]),
    (1, Sheet::Presets, [(63, 153), (63, 170)]),
    (2, Sheet::Presets, [(126, 153), (126, 170)]),
    (6, Sheet::Presets, [(189, 187), (126, 187)]),
    (3, Sheet::Presets, [(63, 187), (0, 187)]),
    (DUAL, Sheet::Part37, [(0, 0), (0, 17)]),
    (5, Sheet::Presets, [(189, 153), (189, 170)]),
];
/// Skills of the joint job, which only the window with pictures shows, and of the dual job.
const JOINT: u8 = 4;
const DUAL: u8 = 7;
/// How far apart the tabs are.
const TAB_STEP: i32 = 66;

/// An item, a skill or anything else in a slot that can be dragged, as one number.
pub fn dragged(id: u16, level: u8) -> u32 {
    u32::from(id) | u32::from(level) << 16
}

pub fn dropped(item: u32) -> (u16, u8) {
    (item as u16, (item >> 16) as u8)
}

/// Pictures of skills, which are loaded when they are first needed.
#[derive(Default)]
pub struct Icons {
    icons: HashMap<u16, Icon>,
    fresh: Vec<(u16, Texture)>,
}

impl Icons {
    pub fn loaded(&mut self, id: u16, picture: Option<Texture>) {
        self.fresh.extend(picture.map(|p| (id, p)));
    }

    pub fn prepare(&mut self, painter: &mut Painter) {
        for (id, picture) in self.fresh.drain(..) {
            let size = (picture.width as i32, picture.height as i32);
            self.icons
                .insert(id, Some((painter.ui.add(&picture), size)));
        }
    }

    pub fn get(&mut self, skill: &Skill, loader: &Loader) -> Icon {
        let id = match (skill.icon, skill.active) {
            (0, true) => skill.id,
            (0, false) => 100,
            (icon, _) => icon,
        };
        *self.icons.entry(id).or_insert_with(|| {
            loader.skill(id);
            None
        })
    }
}

/// What the tip over a skill says (`0x68b1a0`).
pub fn tip(skill: &Skill, level: u8, texts: &Texts) -> String {
    let mut tip = match level {
        0 => skill.name.clone(),
        _ => format!("{} Lv {level}", skill.name),
    };
    // Each text takes in what is there so far.
    let mut add = |name: &str, cost: i32| {
        let text = texts.get(name).replace("%d", &cost.to_string());
        tip = text.replace("%s", &tip);
    };
    if !skill.active {
        add("GAME_SKILL_PASSIVE", 0);
    } else if level > 0 {
        for (name, cost) in ["MP", "SP", "EP"].iter().zip(skill.costs) {
            if cost > 0 {
                add(&format!("GAME_SKILL_CONSUME_{name}"), cost.into());
            }
        }
    }
    tip.replace("$r", "\n").replace("$R", "\n")
}

/// The skills of the character.
#[derive(Default)]
pub struct Learnt {
    lists: BTreeMap<u8, Vec<Known>>,
    counts: BTreeMap<u8, u8>,
    /// The joint job and the dual job, or 0.
    others: [u32; 2],
    /// What was learnt, for a box (`0x822670`).
    pub said: Option<String>,
}

/// The window with them.
#[derive(Default)]
pub struct Book {
    /// The level that a skill is used with, if not the highest.
    levels: HashMap<u16, u8>,
    category: u8,
    /// Those that can be seen now.
    seen: Vec<Known>,
    /// Size of the window in its other style.
    other: Option<(i32, i32)>,
    /// What it is asked for, and whether the skill is known already.
    asked: Option<(u16, bool)>,
}

pub enum Deed {
    Send(Vec<u8>),
    Line(String),
}

/// Whether a skill has a button for the next level, and whether that can be pressed.
fn button(known: &Known, most: u8, level: u32, job: u32, points: u32) -> (bool, bool) {
    let shown =
        (known.level > 0 || met(known, level, job)) && known.level < most && known.needs != [0, 0];
    let enough = points > if known.level > 0 { 0 } else { 2 };
    (shown, shown && enough)
}

/// Without a level of the job it is not one that can be learnt.
fn met(known: &Known, level: u32, job: u32) -> bool {
    let [need, need_job] = known.needs.map(u32::from);
    need <= level && need_job > 0 && need_job <= job
}

/// Place of a category in the levels and points of jobs.
fn stage(category: u8) -> Option<usize> {
    match category {
        0..=2 => Some(category.into()),
        6 => Some(3),
        _ => None,
    }
}

/// Columns and rows of the window with pictures, and its first row.
fn grid((w, h): (i32, i32), skills: usize, before: usize) -> (usize, usize, usize) {
    let fit = |space: i32| (space / 40).max(1) as usize;
    let (all, view) = (fit(w - 10), fit(h - 26));
    let columns = if skills > all * view {
        fit(w - 24)
    } else {
        all
    };
    let last = skills.div_ceil(columns).saturating_sub(view);
    (columns, view, before.min(last))
}

impl Learnt {
    /// Skills of a job that is gone go with it (`0x86dc80`).
    pub fn work(&mut self, joint: u32, dual: u32) {
        for (now, category) in [(joint, JOINT), (dual, DUAL)] {
            if now == 0 {
                self.lists.remove(&category);
            }
        }
        self.others = [joint, dual];
    }

    /// Something about the skills from the server.
    pub fn hear(
        &mut self,
        news: wire::Skill,
        levels: &mut Levels,
        skills: &Skills,
        texts: &Texts,
    ) -> Option<Deed> {
        match news {
            wire::Skill::List {
                category,
                skills,
                count,
            } => {
                if category == 0 {
                    self.counts.clear();
                }
                self.counts.insert(category, count);
                self.lists.insert(category, skills);
                None
            }
            wire::Skill::Learnt {
                skill,
                points,
                more,
                result,
            } => {
                let line = |name: &str| Some(Deed::Line(texts.get(name).to_owned()));
                match result {
                    0 => {
                        for (own, new) in levels.points[1..].iter_mut().zip(points) {
                            *own = new.unwrap_or(*own);
                        }
                        let name = skills.get(&(skill, 1)).map_or("", |s| &s.name);
                        let text = texts.get("GAME_SKILL_LEARNED").replace("%s", name);
                        self.said = (!more).then(|| text.clone());
                        (!more).then_some(Deed::Line(text))
                    }
                    -5..=-1 => line(&format!("GAME_SMSG_SKLEARN_USEERR{}", -i32::from(result))),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The highest level of a skill that the character has.
    pub fn learnt(&self, id: u16) -> u8 {
        let all = self.lists.values().flatten();
        all.filter(|k| k.id == id)
            .map(|k| k.level)
            .max()
            .unwrap_or(0)
    }

    /// The levels of the character and of the job that the next step takes (`0x7ddc60`).
    pub fn needs(&self, id: u16) -> [u8; 2] {
        let mut all = self
            .lists
            .iter()
            .flat_map(|(c, l)| l.iter().map(move |k| (*c, k)));
        let Some((category, known)) = all.find(|(_, k)| k.id == id) else {
            return [0; 2];
        };
        let [level, job] = known.needs;
        [level, if stage(category).is_some() { job } else { 0 }]
    }

    /// Whether the character can use it.
    pub fn knows(&self, id: u16) -> bool {
        self.learnt(id) > 0
    }
}

impl Book {
    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(WINDOW).is_some() {
            return;
        }
        desktop.open(Window {
            id: WINDOW,
            at: (5, desktop.size.1 - 367),
            size: (WIDE, 275),
            limits: Some([PICTURES[0], WIDE, PICTURES[2], LIST[1]]),
            icon: true,
            badge: Some((40, 0)),
            title: Some(texts.get("GAME_SKILL_TITLE").to_owned()),
            ..Default::default()
        });
    }

    fn level(&self, known: &Known) -> u8 {
        let chosen = self.levels.get(&known.id).copied();
        chosen.unwrap_or(known.level).clamp(0, known.level)
    }

    /// By the kind of job (`0x87f770`, `0x87f800`, `0x87f620`): the tens are the line, and 3, 5 and 7 the second jobs and
    /// the third one. 120 is a third one without second ones.
    fn tabs(job: u32, dual: u32) -> impl Iterator<Item = Look> {
        let kind = if matches!(job, 1..=117) { job % 10 } else { 0 };
        let third = kind == 7 || job == 120;
        TABS.into_iter()
            .filter(move |(category, ..)| match *category {
                1 => matches!(kind, 3 | 7),
                2 => matches!(kind, 5 | 7),
                6 => third,
                DUAL => third && dual > 0,
                3 => matches!(kind, 3 | 5),
                _ => true,
            })
    }

    /// How wide the window with a list is (`0x7df0c0`). A joint job takes the room of a tab.
    fn width(job: u32, [joint, dual]: [u32; 2]) -> i32 {
        let tabs = Self::tabs(job, dual).count() as i32 + i32::from(joint > 0);
        if tabs > 5 { tabs * TAB_STEP + 17 } else { WIDE }
    }

    /// Whether the window with pictures has this category (`0x7df8a0`).
    fn pictured(category: u8, job: u32, dual: u32) -> bool {
        let kind = if matches!(job, 1..=117) { job % 10 } else { 0 };
        match category {
            1 => kind != 5,
            2 => kind != 3,
            3 => dual > 0 || !(kind == 7 || job == 120),
            _ => true,
        }
    }

    /// The skills of the tab that is open: those that are known, those that can be learnt, and the rest.
    fn shown(&self, learnt: &Learnt, levels: &Levels) -> Vec<Known> {
        let job = stage(self.category).map_or(0, |i| levels.jobs[i]);
        let mut shown = learnt
            .lists
            .get(&self.category)
            .cloned()
            .unwrap_or_default();
        shown.sort_by_key(|k| match () {
            _ if k.level > 0 => 0,
            _ if met(k, levels.level, job) => 1,
            _ => 2,
        });
        shown
    }

    fn slot(&self, known: &Known, skill: &Skill, icon: Icon, texts: &Texts) -> Kind {
        let level = self.level(known);
        let usable = skill.active && level > 0;
        let tint = if known.level > 0 { WHITE } else { HALF };
        Kind::Slot(Slot {
            item: usable.then_some(dragged(known.id, level)),
            picture: icon.map(|(id, size)| (id, size, tint)),
            level: if usable { level } else { 0 },
            tip: tip(skill, level, texts),
            ..Default::default()
        })
    }

    /// Fills the window.
    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        (learnt, levels, job): (&Learnt, &Levels, u32),
        skills: &Skills,
        icons: &mut Icons,
        texts: &Texts,
        loader: &Loader,
    ) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (mut w, h) = window.size;
        let small = w < WIDE;
        if !small {
            w = Self::width(job, learnt.others);
            window.size.0 = w;
        }
        window.limits = Some(if small {
            PICTURES
        } else {
            [w, w, LIST[0], LIST[1]]
        });
        let v = if small { 100 } else { 124 };
        let style = Control::button(STYLE, [w - 53, -13, 24, 24], Sheet::Title, (112, v));
        let close = caption(CLOSE, w, 0, false);
        let mut controls = vec![close, if small { style.across() } else { style }];
        let before = window.scrolled(SCROLL);
        if small {
            let dual = learnt.others[1];
            let lists = learnt.lists.iter();
            let lists = lists.filter(|(category, _)| Self::pictured(**category, job, dual));
            let known = lists.flat_map(|(_, list)| list).filter(|k| k.level > 0);
            let known: Vec<_> = known.copied().collect();
            let (columns, view, first) = grid((w, h), known.len(), before);
            if columns * view < known.len() {
                controls.push(Control {
                    id: SCROLL,
                    rect: [w - 20, 21, w - 5, h - 7],
                    kind: Kind::Scroll {
                        rows: known.len().div_ceil(columns),
                        view,
                        first,
                    },
                });
            }
            let seen = known.into_iter().skip(first * columns);
            self.seen = seen.take(columns * view).collect();
            for (n, known) in self.seen.iter().enumerate() {
                let (x, y) = (
                    5 + 40 * (n % columns) as i32,
                    21 + 40 * (n / columns) as i32,
                );
                if let Some(skill) = skills.get(&(known.id, self.level(known).max(1))) {
                    controls.push(Control {
                        id: ROW + 10 * n as u16 + ICON,
                        rect: [x, y, x + 36, y + 36],
                        kind: self.slot(known, skill, icons.get(skill, loader), texts),
                    });
                }
            }
            (window.art, window.controls) = (Vec::new(), controls);
            return;
        }
        let stage = stage(self.category);
        let points = stage.map(|i| levels.points[i + 1]);
        let s = if points.is_some() { 19 } else { 0 };
        let mut art = Vec::new();
        let mut x = 0;
        for (category, sheet, looks) in Self::tabs(job, learnt.others[1]) {
            let selected = category == self.category;
            let (u, v) = looks[usize::from(selected)];
            // The selected look is taken from below the other.
            let v = if selected { v - 17 } else { v };
            controls.push(Control {
                id: TAB + u16::from(category),
                rect: [x, 20, x + 63, 37],
                kind: Kind::Tab {
                    sprite: Sprite(sheet, [u, v, 63, 17]),
                    selected,
                },
            });
            x += TAB_STEP;
        }
        let labels = |v| Sprite(Sheet::Labels2, v);
        if let Some(points) = points {
            let lamp = |on| Sprite(Sheet::Frames, [if on { 208 } else { 224 }, 168, 16, 16]);
            let y = 23 + s;
            art.push(Art::Sprite(labels([0, 36, 60, 12]), (9, y)));
            for (i, x) in [(0, 71), (1, 88)] {
                art.push(Art::Stretch(lamp(points % 3 > i), [x, y, x + 12, y + 12]));
            }
            art.push(Art::Sprite(lamp(points >= 3), (w - 68, 21 + s)));
            art.push(Art::Sprite(labels([60, 36, 60, 12]), (w - 47, y)));
            digits(
                &mut art,
                (points / 3).into(),
                3,
                (w - 41, 21 + s),
                brown_digit,
            );
        }
        let total: u32 = learnt.counts.values().map(|&n| u32::from(n)).sum();
        let texts_below = [
            (8, texts.get("GAME_SKILL_TOTALSKILL").to_owned()),
            (90, format!("{} / 40", total.min(40))),
            (200, texts.get("GAME_SKILL_TOTALEXPOINT").to_owned()),
            (292, format!("{} / 3", points.unwrap_or(0) % 3)),
        ];
        for (x, text) in texts_below {
            art.push(Art::Text(Font::Small, (x, h - 17), text, DARK_BROWN, true));
        }

        let shown = self.shown(learnt, levels);
        let top = 51 + s;
        let (bar, long) = match points {
            Some(_) => (70, h - 101),
            None => (40, h - 47),
        };
        let view = (((h - 20 - top) / 36).clamp(1, 6)) as usize;
        let first = before.min(shown.len().saturating_sub(view));
        controls.push(Control {
            id: SCROLL,
            rect: [w - 24, bar, w - 8, bar + long],
            kind: Kind::Scroll {
                rows: shown.len(),
                view,
                first,
            },
        });
        let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        art.push(Art::Stretch(line, [0, top - 14, w - 28, top + 2]));
        let job_level = stage.map_or(0, |i| levels.jobs[i]);
        self.seen = shown.into_iter().skip(first).take(view).collect();
        for (n, known) in self.seen.iter().enumerate() {
            let level = self.level(known);
            let Some(skill) = skills.get(&(known.id, level.max(1))) else {
                continue;
            };
            let (id, t) = (ROW + 10 * n as u16, top + 36 * n as i32);
            let l = 9;
            controls.push(Control {
                id: id + ICON,
                rect: [l, t, l + 36, t + 36],
                kind: self.slot(known, skill, icons.get(skill, loader), texts),
            });
            let name = skill.name.clone();
            art.push(Art::Text(Font::Small, (l + 48, t), name, DARK_BROWN, false));
            if known.level > 0 {
                let label = Sprite(Sheet::Labels2, [120, 36, 60, 12]);
                art.push(Art::Sprite(label, (l + 100, t + 20)));
                digits(
                    &mut art,
                    known.level.into(),
                    3,
                    (l + 124, t + 17),
                    brown_digit,
                );
            }
            if known.level > 1 && skill.active && skill.flags & ONE_LEVEL == 0 {
                let mut arrow = |id, y, u, on| {
                    let mut control =
                        Control::button(id, [l + 34, t + y, 14, 14], Sheet::Buttons, (u, 136));
                    if let Kind::Button { enabled, .. } = &mut control.kind {
                        *enabled = on;
                    }
                    controls.push(control);
                };
                arrow(id + UP, 3, 224, level < known.level);
                arrow(id + DOWN, 18, 238, level > 1);
            }
            let (shows, on) = button(
                known,
                skill.most,
                levels.level,
                job_level,
                points.unwrap_or(0),
            );
            if shows {
                let u = if known.level == 0 { 168 } else { 90 };
                let at = [w - 36 - 78, t + 19, 78, 17];
                let mut control = Control::button(id + LEARN, at, Sheet::Screenshot, (u, 131));
                if let Kind::Button { enabled, .. } = &mut control.kind {
                    *enabled = on;
                }
                controls.push(control);
            }
        }
        (window.art, window.controls) = (art, controls);
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        skills: &Skills,
        texts: &Texts,
        text: &Text,
    ) -> Option<Deed> {
        if window == ASK {
            desktop.close(ASK);
            let (skill, raise) = self.asked.take().filter(|_| control == OK)?;
            return Some(Deed::Send(match raise {
                true => wire::raise(skill),
                false => wire::learn(skill),
            }));
        }
        match control {
            CLOSE => desktop.close(WINDOW),
            // The right edge stays where it is.
            STYLE => {
                let window = desktop.window(WINDOW)?;
                let (old, default) = match window.size {
                    (w, _) if w < WIDE => (window.size, (WIDE, 275)),
                    size => (size, (150, 150)),
                };
                window.size = self.other.replace(old).unwrap_or(default);
                window.at.0 += old.0 - window.size.0;
                window.controls.clear();
            }
            TAB..ROW => {
                self.category = (control - TAB) as u8;
                if let Some(Kind::Scroll { first, .. }) = desktop
                    .window(WINDOW)
                    .and_then(|w| w.control(SCROLL))
                    .map(|c| &mut c.kind)
                {
                    *first = 0;
                }
            }
            ROW.. => {
                let (row, part) = ((control - ROW) / 10, (control - ROW) % 10);
                let known = *self.seen.get(usize::from(row))?;
                let level = self.level(&known);
                match part {
                    UP => {
                        self.levels.insert(known.id, (level + 1).min(known.level));
                    }
                    DOWN => {
                        self.levels.insert(known.id, level.saturating_sub(1).max(1));
                    }
                    LEARN if self.asked.is_none() => {
                        let raise = known.level > 0;
                        let name = skills.get(&(known.id, 1)).map_or("", |s| &s.name);
                        let message = match raise {
                            true => "GAME_SKILL_LV_UP",
                            false => "GAME_SKILL_LEARN",
                        };
                        let message = texts.get(message).replace("%s", name);
                        desktop.open(question(ASK, &message, text, desktop.size));
                        self.asked = Some((known.id, raise));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    /// The skill of a slot in the window, also one that cannot be used.
    pub fn at(&self, control: u16) -> Option<(u16, u8)> {
        let row = usize::from(control.checked_sub(ROW).filter(|n| n % 10 == ICON)? / 10);
        let known = self.seen.get(row)?;
        Some((known.id, self.level(known)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::ssp::parse_skills;
    use std::path::Path;

    #[test]
    fn who_can_learn() {
        let known = |level, needs| Known {
            id: 1,
            level,
            needs,
        };
        // Enough levels and three thirds of a point.
        assert_eq!(button(&known(0, [1, 5]), 3, 9, 5, 3), (true, true));
        assert_eq!(button(&known(0, [1, 5]), 3, 9, 5, 2), (true, false));
        assert_eq!(button(&known(0, [1, 5]), 3, 9, 4, 9), (false, false));
        assert_eq!(button(&known(0, [1, 0]), 3, 9, 4, 9), (false, false));
        assert_eq!(button(&known(1, [1, 5]), 3, 1, 1, 1), (true, true));
        assert_eq!(button(&known(3, [1, 5]), 3, 9, 9, 9), (false, false));
        assert_eq!(dropped(dragged(3001, 7)), (3001, 7));
    }

    #[test]
    fn pictures_fill_the_window() {
        assert_eq!(grid((150, 150), 9, 0), (3, 3, 0));
        // A bar takes the room of a column.
        assert_eq!(grid((150, 150), 10, 5), (3, 3, 1));
        assert_eq!(grid((130, 110), 7, 9), (2, 2, 2));
    }

    #[test]
    fn a_job_has_tabs() {
        let tabs = |job| Book::tabs(job, 0).map(|(c, ..)| c).collect::<Vec<_>>();
        assert_eq!([41, 1].map(tabs), [[0, 5], [0, 5]]);
        assert_eq!([43, 45].map(tabs), [[0, 1, 3, 5], [0, 2, 3, 5]]);
        let third = (vec![0, 1, 2, 6, 5], vec![0, 6, 5]);
        assert_eq!((tabs(47), tabs(120)), third);
        assert_eq!([43, 47].map(|job| Book::width(job, [0; 2])), [340, 340]);
        let mut learnt = Learnt::default();
        learnt.lists.insert(DUAL, vec![Known::default()]);
        learnt.work(41, 3);
        assert_eq!(Book::width(47, learnt.others), 479);
        assert_eq!(learnt.lists.len(), 1);
        learnt.work(0, 0);
        assert!(learnt.lists.is_empty());
        // The other second job is left out, and the reserve once there is a third job.
        assert!(!Book::pictured(2, 43, 0) && !Book::pictured(3, 47, 0));
        assert!(Book::pictured(3, 47, 1) && Book::pictured(JOINT, 47, 0));
    }

    #[test]
    fn a_skill_is_learnt_from_the_window() {
        let data = Path::new("../../data");
        let texts = Texts::open(data).unwrap();
        let skills = parse_skills(&std::fs::read(data.join("effect/effect.ssp")).unwrap());
        let (mut book, mut desktop) = (Book::default(), Desktop::default());
        desktop.resize((1024, 768));
        let mut levels = Levels {
            level: 10,
            jobs: [5, 0, 0, 0, 0, 0],
            points: [0, 6, 0, 0, 0],
        };
        let known = |id, level| Known {
            id,
            level,
            needs: [1, 5],
        };
        let list = wire::Skill::List {
            category: 0,
            skills: vec![known(3006, 0), known(3001, 2)],
            count: 2,
        };
        let mut all = Learnt::default();
        all.hear(list, &mut levels, &skills, &texts);
        let text = Text::open(14).unwrap();
        let loader = Loader::start(data.into());
        let mut icons = Icons::default();
        book.toggle(&mut desktop, &texts);
        book.prepare(
            &mut desktop,
            (&all, &levels, 41),
            &skills,
            &mut icons,
            &texts,
            &loader,
        );
        let slot = |desktop: &mut Desktop, row: u16| {
            let control = desktop.window(WINDOW)?.control(ROW + 10 * row);
            match &control?.kind {
                Kind::Slot(slot) => Some((slot.item, slot.tip.clone())),
                _ => None,
            }
        };
        let (item, tip) = slot(&mut desktop, 0).unwrap();
        assert_eq!(item, Some(dragged(3001, 2)));
        assert!(
            tip.starts_with("Energy Bolt Lv 2\nMP Consumption: "),
            "{tip}"
        );
        assert!(!tip.contains(['%', '$']), "{tip}");
        assert_eq!(slot(&mut desktop, 1).unwrap().0, None);
        let mut act = |book: &mut Book, desktop: &mut Desktop, used| {
            let deed = book.command(used, desktop, &skills, &texts, &text);
            book.prepare(
                desktop,
                (&all, &levels, 41),
                &skills,
                &mut icons,
                &texts,
                &loader,
            );
            match deed {
                Some(Deed::Send(packet)) => packet,
                _ => Vec::new(),
            }
        };
        assert!(act(&mut book, &mut desktop, (WINDOW, ROW + DOWN)).is_empty());
        assert_eq!(slot(&mut desktop, 0).unwrap().0, Some(dragged(3001, 1)));
        assert!(act(&mut book, &mut desktop, (WINDOW, ROW + 10 + LEARN)).is_empty());
        let packet = act(&mut book, &mut desktop, (ASK, OK));
        assert_eq!(packet, wire::learn(3006));

        let learnt = wire::Skill::Learnt {
            skill: 3006,
            points: [Some(3), None, None, None],
            more: false,
            result: 0,
        };
        let line = all.hear(learnt, &mut levels, &skills, &texts);
        assert!(matches!(line, Some(Deed::Line(l)) if l.contains("Fire Bolt")));
        assert_eq!(levels.points, [0, 3, 0, 0, 0]);
        assert!(all.said.is_some());
    }
}
