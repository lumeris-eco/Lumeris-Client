//! The dual job: the window to learn it or change to another, and the list of all of them.
//!
//! From eco.exe: the window `0x6b5d10` and `0x6b5ee0`, drawing `0x6b6fa0` and `0x6b7b90`, choosing `0x6b7a30`, `0x6b7410`, `0x6b7870` and
//! `0x6b8220`, the end `0x6b7640`, the list `0x7e85c0` and `0x7edb90`, tables `0x93f970`.

use crate::actor::Loader;
use crate::info::Texts;
use crate::look::{cell, number};
use crate::skills::{self, Icons, dragged};
use crate::stock::Deed;
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Kind, List, OK, Painter, Sheet, Slot,
    Sprite, Window, caption, outline, question, text,
};
use eco_assets::ssp::Skills;
use eco_protocol::dual::{self as wire, Dual};
use std::collections::{BTreeMap, HashMap};
use std::io::Result;

const WINDOW: u16 = 0x2B5C;
/// Of the present one and the others.
pub const LIST: u16 = 0x14E6;
/// The question at the end. The number is not the client's.
const ASK: u16 = 0x2B70;
pub const WINDOWS: [u16; 3] = [WINDOW, LIST, ASK];

const TAB: u16 = 0x10;
const PART: u16 = 0x20;
const SERIES: u16 = 0x30;
const SCROLL: u16 = 0x31;
const ROW: u16 = 0x40;
const CHOSEN: u16 = 0x50;

const SIZE: (i32, i32) = (580, 450);
const ROWS: usize = 7;
/// The most skills of a dual job.
const MOST: usize = 10;

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_0033;
const FRAME: u32 = 0xFFFF_0000;
/// A skill that is still out of reach, and a series that cannot be learnt again.
const FAR: u32 = 0xFF70_8090;
const GREY: u32 = 0xFF80_8080;

struct Row {
    skill: u16,
    job: u32,
    /// Level of the series for each level of the skill.
    needs: Vec<u8>,
}

impl Row {
    fn level(&self, series: u8) -> usize {
        self.needs.iter().filter(|&&n| n <= series).count()
    }
}

/// `dualjob_info.csv` and `dualjob_skill_learn.csv`.
pub struct Jobs {
    /// Name and what is said about it.
    names: BTreeMap<u16, (String, String)>,
    skills: HashMap<u16, Vec<Row>>,
}

impl Jobs {
    pub fn open(table: &mut dyn FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let names = table("dualjob_info.csv")?.into_iter().map(|r| {
            let about = cell(&r, 6).replace("$R", "\n").replace("$r", "\n");
            (number(&r, 0) as u16, (cell(&r, 1).to_owned(), about))
        });
        let names = names.filter(|(id, _)| *id > 0).collect();
        let mut skills: HashMap<_, Vec<_>> = HashMap::new();
        for r in table("dualjob_skill_learn.csv")? {
            let needs = (4..14).map(|i| number(&r, i) as u8);
            skills.entry(number(&r, 0) as u16).or_default().push(Row {
                skill: number(&r, 1) as u16,
                job: number(&r, 3),
                needs: needs.filter(|n| *n > 0).collect(),
            });
        }
        Ok(Self { names, skills })
    }

    pub fn name(&self, series: u16) -> &str {
        self.names.get(&series).map_or("", |(name, _)| name)
    }

    /// Those of the base job, the expert, the technical and the chronicle one.
    fn part(&self, series: u16, part: usize) -> impl Iterator<Item = &Row> {
        let rows = self.skills.get(&series).into_iter().flatten();
        rows.filter(move |r| r.job % 10 == 2 * part as u32 + 1)
    }
}

struct Choice {
    learns: bool,
    levels: Vec<(u16, u8)>,
    now: u16,
    /// Those that are chosen for the present one.
    known: Vec<u16>,
    series: u16,
    skills: bool,
    part: usize,
    chosen: Vec<u16>,
}

impl Choice {
    fn level(&self, series: u16) -> u8 {
        let found = self.levels.iter().find(|(id, _)| *id == series);
        found.map_or(0, |(_, level)| *level)
    }

    fn list(&self, jobs: &Jobs) -> Vec<u16> {
        let ids = jobs.names.keys().copied();
        ids.filter(|&id| self.learns || self.level(id) > 0)
            .collect()
    }

    /// Nothing is chosen in another one (`0x6b7a30`).
    fn take(&mut self, series: u16) {
        if self.series != series {
            self.series = series;
            self.chosen.clear();
            if series == self.now {
                self.chosen.clone_from(&self.known);
            }
        }
    }

    /// What cannot be learnt again.
    fn closed(&self) -> bool {
        self.learns && self.level(self.series) > 0
    }
}

#[derive(Default)]
pub struct DualUi {
    /// Level of each series.
    levels: Vec<(u16, u8)>,
    choice: Option<Choice>,
    /// For a message box.
    pub said: Option<String>,
}

/// A line of the file with its number, which is written with three digits.
fn numbered(texts: &Texts, key: &str, n: u8) -> String {
    let n = format!("{n:3}");
    texts.get(&format!("GAME_{key}")).replace("%3d", &n)
}

impl DualUi {
    pub fn hear(
        &mut self,
        news: Dual,
        jobs: &Jobs,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> Option<Deed> {
        match news {
            Dual::Levels(levels) => self.levels = levels,
            Dual::Chosen { kind, result } if result < 0 => {
                let line = texts.get(&format!("GAME_DUALJOB_ERR_{kind}{result}"));
                return Some(Deed::Line(line.to_owned()));
            }
            Dual::Chosen { .. } => self.shut(desktop),
            Dual::Opens {
                learns,
                levels,
                now,
                skills,
            } => {
                self.shut(desktop);
                let mut choice = Choice {
                    learns,
                    levels,
                    now,
                    series: now,
                    skills: false,
                    part: 0,
                    chosen: if learns { Vec::new() } else { skills.clone() },
                    known: skills,
                };
                let list = choice.list(jobs);
                // Without any there is nothing to choose, and the script waits.
                let Some(&first) = list.first() else {
                    return Some(Deed::Send(wire::CLOSE.to_vec()));
                };
                // That the first one is chosen when there is none yet is a guess.
                if learns || !list.contains(&now) {
                    choice.take(first);
                }
                choice.skills = !learns && list.len() == 1;
                self.choice = Some(choice);
                let (w, h) = desktop.size;
                let title = match learns {
                    true => "GAME_DUALJOB_TITLE_LEARN",
                    false => "GAME_DUALJOB_TITLE",
                };
                desktop.open(Window {
                    id: WINDOW,
                    at: ((w - SIZE.0) / 2, (h - SIZE.1) / 2),
                    size: SIZE,
                    title: Some(texts.get(title).to_owned()),
                    ..Default::default()
                });
            }
        }
        None
    }

    fn shut(&mut self, desktop: &mut Desktop) {
        self.choice = None;
        desktop.close(ASK);
        desktop.close(WINDOW);
    }

    /// Closes the window without a choice.
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.choice.as_ref()?;
        self.shut(desktop);
        Some(Deed::Send(wire::CLOSE.to_vec()))
    }

    pub fn toggle_list(&self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(LIST).is_some() {
            return;
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: LIST,
            at: ((w - 320) / 2, (h - 85) / 2),
            size: (320, 85),
            title: Some(texts.get("GAME_STATUS_DUAL_WND").to_owned()),
            ..Default::default()
        });
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        texts: &Texts,
        text: &Text,
    ) -> Option<Deed> {
        if window == LIST {
            desktop.close(LIST);
            return None;
        }
        let choice = self.choice.as_mut()?;
        match (window, control) {
            (ASK, OK) => {
                desktop.close(ASK);
                // It stays open until the server is content. Of a choice it does not like Lumeris says nothing.
                return Some(Deed::Send(wire::choose(choice.series, &choice.chosen)));
            }
            (ASK, _) => desktop.close(ASK),
            (_, OK) => {
                let none = if choice.chosen.is_empty() {
                    "NOSKILL_"
                } else {
                    ""
                };
                let what = if choice.learns { "LEARN" } else { "CHANGE" };
                let message = texts.get(&format!("GAME_DUALJOB_MSG_{none}WARNIN_{what}"));
                let message = message.replace("$r", "\n");
                desktop.open(question(ASK, &message, text, desktop.size));
            }
            (_, CANCEL | CLOSE) => return self.close(desktop),
            (_, TAB..PART) => choice.skills = control > TAB,
            (_, PART..SERIES) => choice.part = usize::from(control - PART),
            _ => {}
        }
        None
    }

    /// Skills that are chosen by two clicks or dragged to their places.
    pub fn mouse(&mut self, desktop: &mut Desktop, texts: &Texts) {
        let twice = desktop.twice.take_if(|(window, _)| *window == WINDOW);
        let drop = desktop.dropped.take_if(|d| d.from == WINDOW);
        let onto = drop.filter(|d| matches!(d.to, Some((WINDOW, Some(CHOSEN..)))));
        let Some(item) = twice.map(|(_, item)| item).or(onto.map(|d| d.item)) else {
            return;
        };
        let Some(choice) = &mut self.choice else {
            return;
        };
        let (skill, _) = skills::dropped(item);
        if let Some(at) = choice.chosen.iter().position(|s| *s == skill) {
            // Once more takes it out.
            choice.chosen.remove(at);
        } else if choice.chosen.len() < MOST {
            choice.chosen.push(skill);
        } else {
            let full = texts.get("GAME_DUALJOB_MSG_SKILLLIST_WARNIN");
            self.said = Some(full.replace("$r", "\n"));
        }
    }

    /// `own`: the present series and its level.
    pub fn prepare(
        &mut self,
        (series, level): (u16, u8),
        jobs: &Jobs,
        desktop: &mut Desktop,
        (skills, icons): (&Skills, &mut Icons),
        (texts, loader): (&Texts, &Loader),
        painter: &Painter,
    ) {
        if series == 0 {
            desktop.close(LIST);
        } else if let Some(window) = desktop.window(LIST) {
            let others = self.levels.iter().copied();
            let others = others.filter(|&(id, level)| id != series && level > 0);
            window.art.clear();
            let mut y = 25;
            for (id, level) in [(series, level)].into_iter().chain(others) {
                let name = texts.get("GAME_STATUS_DUAL_TYPE");
                let name = name.replace("%s", jobs.name(id));
                let level = numbered(texts, "STATUS_DUAL_LV", level);
                for (x, line) in [(10, name), (150, level)] {
                    let line = Art::Text(Font::Small, (x, y), line, DARK_BROWN, false);
                    window.art.push(line);
                }
                y += 16;
            }
            window.size.1 = y + 15;
            window.controls = vec![caption(CLOSE, 320, 0, false)];
        }
        let (Some(choice), Some(window)) = (&mut self.choice, desktop.window(WINDOW)) else {
            return;
        };
        let list = choice.list(jobs);
        if let Some(Kind::List(l)) = window.control(SERIES).map(|c| &c.kind)
            && let Some(&series) = list.get(l.selected)
        {
            choice.take(series);
        }
        let first = window.scrolled(SCROLL);
        let line = |y| {
            let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
            Art::Stretch(line, [1, y, SIZE.0 - 1, y + 16])
        };
        window.art = vec![line(56), line(410)];
        window.over.clear();
        let mut controls = vec![
            caption(CLOSE, SIZE.0, 0, false),
            Control::button(OK, [411, 421, 56, 16], Sheet::Buttons, (0, 0)).when(!choice.closed()),
            Control::button(CANCEL, [505, 421, 56, 16], Sheet::Buttons, (56, 0)),
        ];
        // How far apart tabs are is that of the skill window.
        let tab = |id, x, [u, v, w, h]: [i32; 4], y: i32, selected| Control {
            id,
            rect: [x, y, x + w, y + h],
            kind: Kind::Tab {
                sprite: Sprite(Sheet::Part37, [u, v, w, h]),
                selected,
            },
        };
        let single = !choice.learns && list.len() == 1;
        if !single {
            controls.push(tab(TAB, 1, [63, 0, 80, 16], 20, !choice.skills));
        }
        let x = if single { 1 } else { 84 };
        choice.skills &= !choice.closed();
        controls.push(tab(TAB + 1, x, [143, 0, 80, 16], 20, choice.skills));
        match choice.skills {
            true => choice.skills(
                jobs,
                window,
                &mut controls,
                (first, skills, icons),
                (texts, loader),
                painter,
            ),
            false => choice.series(jobs, window, &mut controls, list, texts),
        }
        window.refill(controls);
    }
}

impl Choice {
    fn series(
        &self,
        jobs: &Jobs,
        window: &mut Window,
        controls: &mut Vec<Control>,
        list: Vec<u16>,
        texts: &Texts,
    ) {
        let color = |id: &u16| match self.learns && self.level(*id) > 0 {
            true => GREY,
            false => WHITE,
        };
        let name = |id: &u16| {
            let star = match !self.learns && *id == self.now {
                true => texts.get("GAME_RECIPE_STAR"),
                false => "",
            };
            format!("{}{star}", jobs.name(*id))
        };
        controls.push(Control {
            id: SERIES,
            rect: [15, 70, 270, 397],
            kind: Kind::List(List {
                rows: list.iter().map(name).collect(),
                colors: list.iter().map(color).collect(),
                selected: list.iter().position(|id| *id == self.series).unwrap_or(0),
                ..Default::default()
            }),
        });
        window.art.push(Art::Light([290, 65, 565, 402]));
        let mut say = |y, line: String| {
            let line = Art::Text(Font::Small, (299, y), line, BROWN, false);
            window.art.push(line);
        };
        let name = texts.get("GAME_DUALJOB_NAME");
        say(74, name.replace("%s", jobs.name(self.series)));
        let level = self.level(self.series);
        if level > 0 {
            say(94, numbered(texts, "DUALJOB_JOBLV", level));
        }
        let about = jobs.names.get(&self.series);
        let mut about = about.map(|(_, about)| about.clone()).unwrap_or_default();
        if self.closed() {
            about = texts.get("GAME_DUALJOB_JOBDETAIL_NOTSELECT").to_owned();
        }
        say(119, about.replace("$r", "\n"));
    }

    fn skills(
        &self,
        jobs: &Jobs,
        window: &mut Window,
        controls: &mut Vec<Control>,
        (first, skills, icons): (usize, &Skills, &mut Icons),
        (texts, loader): (&Texts, &Loader),
        painter: &Painter,
    ) {
        let row = jobs.names.keys().position(|id| *id == self.series);
        let v = 34 + 34 * row.unwrap_or(0) as i32;
        for i in 0..4 {
            let (x, u) = (1 + 66 * i, 63 * i);
            controls.push(Control {
                id: PART + i as u16,
                rect: [x, 40, x + 63, 57],
                kind: Kind::Tab {
                    sprite: Sprite(Sheet::Part37, [u, v, 63, 17]),
                    selected: self.part == i as usize,
                },
            });
        }
        // Whoever learns it begins with its first level.
        let level = self.level(self.series).max(self.learns.into());
        let heads = [(65, 208), (274, 82), (357, 178)];
        for (i, (x, w)) in heads.into_iter().enumerate() {
            let art = &mut window.art;
            art.push(Art::Light([x, 57, x + w, 77]));
            art.push(Art::Light([x, 77, x + w, 340]));
            let head = texts.get(&format!("GAME_DUALJOB_LIST_TEXTBTN{i}"));
            let at = [x, 57, w, 20];
            art.push(text(painter, at, Font::Small, head, DARK_BROWN, At::Middle));
        }
        let rows: Vec<_> = jobs.part(self.series, self.part).collect();
        let first = first.min(rows.len().saturating_sub(ROWS));
        controls.push(Control {
            id: SCROLL,
            rect: [546, 78, 561, 340],
            kind: Kind::Scroll {
                rows: rows.len(),
                view: ROWS,
                first,
            },
        });
        for (i, row) in rows.into_iter().skip(first).take(ROWS).enumerate() {
            let y = 80 + 36 * i as i32;
            let now = row.level(level);
            let Some(skill) = skills.get(&(row.skill, now.max(1) as u8)) else {
                continue;
            };
            if now > 0 {
                controls.push(Control {
                    id: ROW + i as u16,
                    rect: [19, y, 55, y + 36],
                    kind: icon(skill, now as u8, icons, (texts, loader)),
                });
            }
            if self.chosen.contains(&row.skill) {
                outline(&mut window.over, [19, y, 55, y + 36], FRAME);
            }
            let color = if now > 0 { BROWN } else { FAR };
            let most = row.needs.len();
            let next = match (now, row.needs.get(now)) {
                (_, None) => texts.get("GAME_DUALJOB_NEXT_NONE").to_owned(),
                (0, Some(&need)) => numbered(texts, "DUALJOB_NEXT_NOT", need),
                (_, Some(&need)) => numbered(texts, "DUALJOB_NEXT_LV", need),
            };
            let now = match now {
                0 => "-".to_owned(),
                n => n.to_string(),
            };
            let red = most < usize::from(skill.most);
            for (x, line, color) in [
                (69, skill.name.clone(), color),
                (288, now, color),
                (306, "/".to_owned(), color),
                (318, most.to_string(), if red { RED } else { color }),
                (357, next, color),
            ] {
                let line = Art::Text(Font::Small, (x, y + 8), line, color, false);
                window.art.push(line);
            }
        }
        let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        let line = Art::Stretch(line, [1, 340, SIZE.0 - 1, 356]);
        let select = texts.get("GAME_DUALJOB_SELECT").to_owned();
        let select = Art::Text(Font::Small, (9, 350), select, BROWN, false);
        window.art.extend([line, select]);
        for i in 0..MOST {
            let x = 20 + 56 * i as i32;
            window.art.push(Art::Light([x - 1, 364, x + 37, 402]));
            let rows = jobs.skills.get(&self.series).into_iter().flatten();
            let chosen = self.chosen.get(i);
            let row = rows.into_iter().find(|r| Some(&r.skill) == chosen);
            let known = row.map(|r| (r.skill, r.level(level).max(1) as u8));
            let skill = known.and_then(|key| Some((skills.get(&key)?, key.1)));
            controls.push(Control {
                id: CHOSEN + i as u16,
                rect: [x, 365, x + 36, 401],
                kind: match skill {
                    Some((skill, level)) => icon(skill, level, icons, (texts, loader)),
                    None => Kind::Slot(Slot::default()),
                },
            });
        }
    }
}

fn icon(
    skill: &eco_assets::ssp::Skill,
    level: u8,
    icons: &mut Icons,
    (texts, loader): (&Texts, &Loader),
) -> Kind {
    let picture = icons.get(skill, loader);
    Kind::Slot(Slot {
        item: Some(dragged(skill.id, level)),
        picture: picture.map(|(id, size)| (id, size, WHITE)),
        level: if skill.active { level } else { 0 },
        tip: skills::tip(skill, level, texts),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::ui::Drop;
    use std::path::Path;

    #[test]
    fn a_dual_job_is_chosen() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (jobs, text) = (&tables.dual, Text::open(14).unwrap());
        assert_eq!(jobs.names.len(), 12);
        let row = jobs.part(1, 0).next().unwrap();
        assert_eq!((row.skill, row.needs.len()), (2115, 5));
        assert_eq!([0, 1, 14, 110].map(|level| row.level(level)), [0, 1, 3, 5]);
        assert!(jobs.part(1, 3).all(|r| r.job == 7));

        let (mut ui, mut desktop) = (DualUi::default(), Desktop::default());
        desktop.resize((1024, 768));
        let opens = |learns| Dual::Opens {
            learns,
            levels: vec![(1, 20), (2, 5), (3, 0)],
            now: 1,
            skills: vec![2115],
        };
        ui.hear(opens(false), jobs, &mut desktop, &texts);
        let choice = ui.choice.as_mut().unwrap();
        assert_eq!((choice.list(jobs), choice.chosen.len()), (vec![1, 2], 1));
        choice.take(2);
        assert!(choice.chosen.is_empty());
        choice.take(1);
        // Two clicks take it out, and a drag puts it in again.
        desktop.twice = Some((WINDOW, dragged(2115, 1)));
        ui.mouse(&mut desktop, &texts);
        assert!(ui.choice.as_ref().unwrap().chosen.is_empty());
        desktop.dropped = Some(Drop {
            item: dragged(100, 2),
            from: WINDOW,
            to: Some((WINDOW, Some(CHOSEN + 3))),
        });
        ui.mouse(&mut desktop, &texts);
        ui.command((WINDOW, OK), &mut desktop, &texts, &text);
        let Some(Deed::Send(sent)) = ui.command((ASK, OK), &mut desktop, &texts, &text) else {
            panic!("nothing is sent");
        };
        assert_eq!(sent, wire::choose(1, &[100]));
        assert!(desktop.window(WINDOW).is_some());
        let done = Dual::Chosen { kind: 0, result: 0 };
        ui.hear(done, jobs, &mut desktop, &texts);
        assert!(desktop.window(WINDOW).is_none() && ui.close(&mut desktop).is_none());

        // What one has already cannot be learnt again.
        ui.hear(opens(true), jobs, &mut desktop, &texts);
        let choice = ui.choice.as_mut().unwrap();
        assert!(choice.closed() && choice.list(jobs).len() == 12);
        choice.take(3);
        assert!(!choice.closed());
        assert!(ui.close(&mut desktop).is_some());
    }
}
