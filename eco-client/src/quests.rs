//! The quest of the character, its window, and the list to choose one from.
//!
//! From eco.exe: tables `0x8f5970`, `0x620af0`, `0x6206d0` and `0x620f60`, window `0x7aab30`, `0x7acd00`, `0x7afff0` and `0x7abe00`, its text
//! `0x7af3b0` and `0x7ac950`, rewards `0x7ad060` and `0x7b0570`, list `0x7a9520`, `0x7ab3a0`, `0x7a9640`, `0x7ac1e0` and `0x7ae400`.

use crate::actor::Loader;
use crate::info::Texts;
use crate::look::{Tables, cell, number};
use crate::stock::Stock;
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CANCEL, CLOSE, Command, Control, Desktop, Font, Kind, List, OK, Sheet, Sprite, Window,
};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::item::Item;
use eco_protocol::quest::{DONE, FAILED, NONE, Quest, RUNNING, Task, take};
use std::array::from_fn;
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;

pub const TASK: u16 = 0xE6;
const OFFERS: u16 = 0xFA;
pub const WINDOWS: [u16; 2] = [TASK, OFFERS];

const WORLD: u16 = 0xF1;
pub const AUTORUN: u16 = 0xF3;
/// Three, which open the notes about a monster to subjugate (`0x7abdb0`).
pub const NOTES: u16 = 0xF6;
const REWARD: u16 = 0xF5;
/// For kind 1, 2 and 4.
const KINDS: [u16; 3] = [0xFF, 0x100, 0x101];
const LIST: u16 = 0x110;
const BAR: u16 = 0x111;

const SUBJUGATE: u32 = 1;
const TRANSPORT: u32 = 4;
/// Of a [`Task`]: one of the list that is looked at.
const PREVIEW: u8 = 4;

const WHITE: u32 = 0xFFFF_FFFF;
pub const PLACE: u32 = 0xFF1C_EA3C;
pub const PERSON: u32 = 0xFFFF_5454;
/// Of a line of text, and of a reward.
pub const STEP: i32 = 15;
const REWARD_STEP: i32 = 20;

struct Offer {
    name: String,
    kind: u32,
    detail: u32,
    minutes: i32,
    /// 0 is a secret.
    reward: Option<u32>,
    count: u32,
    points: u32,
    level: i32,
}

/// What there is to do, and what for.
#[derive(Default)]
struct Detail {
    experience: [u32; 2],
    gold: u32,
    /// Experience as a share of what the level needs, in percent.
    percent: [Option<u32>; 2],
    material: u32,
    ep: u32,
    cp: u32,
    npcs: [u32; 2],
    maps: [u32; 3],
    things: [u32; 3],
    need: [u32; 3],
    most: [u32; 3],
}

/// The tables.
#[derive(Default)]
pub struct Book {
    offers: HashMap<u32, Offer>,
    details: HashMap<u32, Detail>,
}

impl Book {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let signed = |r: &[String], i| cell(r, i).parse().unwrap_or(-1);
        let offers = table("quest.csv")?;
        let offers = offers.iter().map(|r| {
            let (reward, count) = (number(r, 9), number(r, 10));
            // Of a chest with one of several things there is only a name.
            let secret = !cell(r, 9).is_empty() && count > 0;
            let offer = Offer {
                name: cell(r, 1).to_owned(),
                kind: number(r, 2),
                detail: number(r, 3),
                minutes: signed(r, 4),
                reward: (reward > 0 || secret).then_some(reward),
                count,
                points: number(r, 11),
                level: signed(r, 12),
            };
            (number(r, 0), offer)
        });
        // First experience, job experience, gold, then points and material, percents, things and how far apart they are.
        let layouts = [
            ("subjugate.csv", 1, [5, 6, 7], [10, 13], 22, 3),
            ("gather.csv", 1, [5, 6, 7], [9, 12], 18, 3),
            ("transport.csv", 3, [7, 8, 9], [10, 13], 19, 2),
        ];
        let mut details = HashMap::new();
        for (name, first, points, percents, things, step) in layouts {
            for r in table(name)? {
                let [ep, cp, material] = points.map(|i| number(&r, i));
                let of = |i: usize| from_fn(|n| number(&r, things + i + step * n));
                let detail = Detail {
                    experience: [number(&r, first), number(&r, first + 1)],
                    gold: number(&r, first + 2),
                    percent: percents.map(|i| {
                        // `0x7ad060` tests the first kind in both places, but not where it puts what follows.
                        (number(&r, i) == 4).then(|| number(&r, i + 1) / 10)
                    }),
                    material,
                    ep,
                    cp,
                    npcs: if first == 3 {
                        [1, 2].map(|i| number(&r, i))
                    } else {
                        [0; 2]
                    },
                    maps: if things == 22 {
                        from_fn(|n| number(&r, 19 + n))
                    } else {
                        [0; 3]
                    },
                    things: of(0),
                    need: of(1),
                    most: of(step - 1),
                };
                details.insert(number(&r, 0), detail);
            }
        }
        Ok(Self {
            offers: offers.collect(),
            details,
        })
    }

    pub fn kind(&self, quest: u32) -> u32 {
        self.offers.get(&quest).map_or(0, |o| o.kind)
    }

    /// `0x7ae400`
    fn preview(&self, id: u32) -> Option<Task> {
        let offer = self.offers.get(&id)?;
        let detail = self.details.get(&offer.detail)?;
        let [from, to] = detail.npcs;
        Some(Task {
            id,
            state: PREVIEW,
            npcs: [0, from, to],
            maps: detail.maps,
            things: detail.things,
            need: detail.need,
            most: detail.most,
            progress: [0; 3],
            minutes: offer.minutes,
            experience: detail.experience[0],
            job_experience: detail.experience[1],
            gold: detail.gold,
        })
    }
}

pub enum Deed {
    Send(Vec<u8>),
    /// Opens the map of the world.
    World,
}

/// The quest of the character, and what else the server tells about quests.
#[derive(Default)]
pub struct Tasks {
    task: Task,
    points: u32,
    hours: u32,
    offers: Vec<u32>,
}

pub struct Quests {
    /// The offer that is looked at. The client writes it over the quest itself.
    preview: Option<Task>,
    /// The only kind in the list.
    kind: Option<u32>,
    /// The window shows the reward.
    reward: bool,
    /// A window to open in the next frame.
    opens: Option<u16>,
    /// The first row the list had.
    first: usize,
}

impl Default for Quests {
    fn default() -> Self {
        Self {
            preview: None,
            kind: None,
            reward: true,
            opens: None,
            first: 0,
        }
    }
}

/// `%d` and `%s` one after the other.
pub fn fill(template: &str, values: &[&str]) -> String {
    let mut parts = template.split('%');
    let mut text = parts.next().unwrap_or("").to_owned();
    let mut values = values.iter();
    for part in parts {
        match (part.strip_prefix(['d', 's']), values.next()) {
            (Some(rest), Some(value)) => text += &format!("{value}{rest}"),
            _ => text += &format!("%{part}"),
        }
    }
    text
}

/// A text with names in braces, which have colours of their own. Gives where the next line is.
pub fn rich(
    art: &mut Vec<Art>,
    small: &Text,
    (left, y): (i32, i32),
    text: &str,
    values: &[(&str, &str, u32)],
) -> i32 {
    let (mut x, mut y) = (left, y);
    let text = text.replace("$r", "\n");
    for (i, part) in text.split(['{', '}']).enumerate() {
        let value = values.iter().find(|(name, ..)| i % 2 == 1 && *name == part);
        let (part, color) = value.map_or((part, WHITE), |(_, value, color)| (*value, *color));
        for (n, line) in part.split('\n').enumerate() {
            if n > 0 {
                (x, y) = (left, y + STEP);
            }
            art.push(Art::Text(
                Font::Small,
                (x, y),
                line.to_owned(),
                color,
                false,
            ));
            x += small.width(line);
        }
    }
    y + STEP
}

/// What is written and shown in one of the fields.
struct Page<'a> {
    art: Vec<Art>,
    icons: Vec<Control>,
    stock: &'a mut Stock,
    tables: &'a Tables,
    texts: &'a Texts,
    loader: &'a Loader,
    small: &'a Text,
}

impl Page<'_> {
    fn text(&mut self, at: (i32, i32), text: &str, color: u32) {
        let art = Art::Text(Font::Small, at, text.to_owned(), color, false);
        self.art.push(art);
    }

    fn rich(&mut self, at: (i32, i32), text: &str, values: &[(&str, &str, u32)]) -> i32 {
        rich(&mut self.art, self.small, at, text, values)
    }

    /// The picture of an item, and beside it a text.
    fn item(&mut self, (x, y): (i32, i32), kind: u32, text: &str) {
        if kind > 0 {
            let item = Item {
                kind,
                flags: 1,
                ..Default::default()
            };
            let mut slot = self
                .stock
                .slot(&item, false, self.tables, self.texts, self.loader);
            slot.item = None;
            self.icons.push(Control {
                id: 0,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(slot),
            });
        }
        let y = y + (36 - self.small.line()) / 2;
        self.text((x + 40 - 2, y), text, WHITE);
    }

    /// What there is to do. `0x7af3b0`
    fn work(&mut self, task: &Task, kind: u32, (x, y): (i32, i32)) {
        let (tables, texts) = (self.tables, self.texts);
        match task.state {
            DONE => return self.text((x, y), texts.get("GAME_QUEST_REPORT"), WHITE),
            RUNNING | PREVIEW => {}
            _ => return,
        }
        let amount = |i: usize| match (task.need[i], task.most[i]) {
            (need, most) if need == most => need.to_string(),
            (need, most) => fill(
                texts.get("GAME_QUEST_COND_BETWEEN"),
                &[&need.to_string(), &most.to_string()],
            ),
        };
        let item = |i: usize| {
            tables
                .items
                .get(&task.things[i])
                .map(|item| item.name.as_str())
        };
        let used = (0..3).filter(|&i| task.things[i] != 0);
        let person = |i: usize| tables.npcs.iter().find(|n| n.id == task.npcs[i]);
        match kind {
            SUBJUGATE => {
                let maps = task.maps.iter().filter(|&&m| m != 0);
                let maps: Vec<_> = maps.map(|&m| texts.map(m)).collect();
                let place = texts.get("GAME_QUEST_SUBJUGATE_PLACE");
                let mut y = self.rich((x, y), place, &[("PLACE", &maps.join("\n"), PLACE)]);
                let left = (0..3).filter(|&i| task.progress[i] < task.need[i]);
                let left: Vec<_> = left.collect();
                for (n, &i) in left.iter().enumerate() {
                    let amount = match amount(i) {
                        n if task.need[i] != task.most[i] => n,
                        _ => (task.need[i] - task.progress[i]).to_string(),
                    };
                    let enemy = match tables.monsters.get(&task.things[i]) {
                        Some(monster) => fill(
                            texts.get("GAME_QUEST_SUBJUGATE_COND"),
                            &[&monster.name, &amount],
                        ),
                        None => fill(texts.get("GAME_QUEST_SUBJUGATE_COND_UNKNOWN"), &[&amount]),
                    };
                    // The word for it was made for a language that has it at the end.
                    let line = match n + 1 == left.len() {
                        true => texts.get("GAME_QUEST_SUBJUGATE"),
                        false => "{ENEMY}",
                    };
                    // A guess: the original has the buttons at fixed places at the left (`0x7a8e40`).
                    let noted =
                        task.state == RUNNING && tables.monsters.contains_key(&task.things[i]);
                    let indent = if noted { 14 } else { 0 };
                    if noted {
                        let (id, rect) = (NOTES + i as u16, [x, y, 12, 12]);
                        let note = Control::button(id, rect, Sheet::Arrows, (200, 240));
                        self.icons.push(note.looks([0, 10, 20, 30, 0]));
                    }
                    y = self.rich((x + indent, y), line, &[("ENEMY", &enemy, PERSON)]);
                }
            }
            TRANSPORT => {
                let end = |page: &mut Self, i, y, key, names: [&str; 2]| {
                    if let Some(npc) = person(i) {
                        let place = texts.map(npc.map);
                        let values = [(names[0], &*place, PLACE), (names[1], &npc.name, PERSON)];
                        page.rich((x, y), texts.get(key), &values);
                    }
                };
                let names = ["FROM_PLACE", "FROM_PERSON"];
                end(self, 1, y, "GAME_QUEST_TRANSPORT_FROM", names);
                let mut y = y + 28;
                for i in used {
                    let n = task.need[i].to_string();
                    let line = match item(i) {
                        Some(name) => fill(texts.get("GAME_QUEST_TRANSPORT_COND"), &[name, &n]),
                        None => fill(texts.get("GAME_QUEST_TRANSPORT_COND_UNKNOWN"), &[&n]),
                    };
                    self.item((x, y), task.things[i], &line);
                    y += 40;
                }
                let names = ["TO_PLACE", "TO_PERSON"];
                end(self, 2, y, "GAME_QUEST_TRANSPORT_TO", names);
            }
            _ => {
                for (n, i) in used.enumerate() {
                    let (there, need) = (task.progress[i].to_string(), amount(i));
                    let line = match item(i) {
                        Some(name) => {
                            fill(texts.get("GAME_QUEST_GATHER_COND"), &[name, &there, &need])
                        }
                        None => fill(
                            texts.get("GAME_QUEST_GATHER_COND_UNKNOWN"),
                            &[&there, &need],
                        ),
                    };
                    self.item((x, y + 40 * n as i32), task.things[i], &line);
                }
            }
        }
    }

    /// `0x7ad060`
    fn rewards(&mut self, task: &Task, offer: &Offer, detail: &Detail, (x, y): (i32, i32)) {
        if matches!(task.state, NONE | FAILED) {
            return;
        }
        let texts = self.texts;
        let plain = |n: u32| (n > 0).then(|| n.to_string());
        let shares = [task.experience, task.job_experience];
        let [first, second] = from_fn(|i| {
            plain(shares[i]).or_else(|| {
                let percent = detail.percent[i]?.to_string();
                Some(fill(texts.get("GAME_QUEST_EXP_PER"), &[&percent]))
            })
        });
        let rows = [
            ("EXP", first),
            ("JOBEXP", second),
            ("GOLD", plain(task.gold)),
            ("MATERIAL", plain(detail.material)),
            ("EP", plain(detail.ep)),
            ("CP", plain(detail.cp)),
        ];
        let label = |key| texts.get(&format!("GAME_QUEST_REWARD_{key}"));
        let mut y = y + 4;
        for (key, value) in rows {
            if let Some(value) = value {
                self.text((x + 2, y), label(key), WHITE);
                self.text((x + 112, y), &value, WHITE);
                y += REWARD_STEP;
            }
        }
        if let Some(kind) = offer.reward {
            let middle = y + (36 - self.small.line()) / 2;
            self.text((x + 2, middle), label("ITEM"), WHITE);
            let line = match self.tables.items.get(&kind) {
                Some(item) => fill(
                    texts.get("GAME_QUEST_TRANSPORT_COND"),
                    &[&item.name, &offer.count.to_string()],
                ),
                None => label("UNKNOWN").to_owned(),
            };
            self.item((x + 112, y), kind, &line);
        }
    }

    /// Everything that both windows have, `x` pixels to the right.
    fn details(&mut self, task: Option<&Task>, book: &Book, x: i32, reward: bool) {
        let texts = self.texts;
        self.art.push(Art::Field([x + 8, 118, x + 387, 298]));
        if reward {
            self.art.push(Art::Field([x + 8, 318, x + 387, 483]));
            let label = texts.get("GAME_QUEST_REWARD");
            self.text((x + 9, 304), label, DARK_BROWN);
        }
        let Some((task, offer)) = task.and_then(|t| Some((t, book.offers.get(&t.id)?))) else {
            return;
        };
        let kind = match offer.kind {
            SUBJUGATE => Some(Sprite(Sheet::Labels, [96, 228, 96, 12])),
            2 | 5 => Some(Sprite(Sheet::Labels, [0, 240, 96, 12])),
            3 => Some(Sprite(Sheet::Labels2, [0, 0, 96, 12])),
            TRANSPORT => Some(Sprite(Sheet::Labels, [0, 228, 96, 12])),
            _ => None,
        };
        let kind = kind.map(|sprite| Art::Sprite(sprite, (x + 8, 104)));
        self.art.extend(kind);
        self.work(task, offer.kind, (x + 10, 120));
        if let Some(detail) = book.details.get(&offer.detail).filter(|_| reward) {
            self.rewards(task, offer, detail, (x + 8, 318));
        }
    }

    /// How many points are left, and when there is one more. `x` of the second pair.
    fn points(&mut self, tasks: &Tasks, x: i32) {
        let texts = self.texts;
        let y = 24;
        self.text((5, y), texts.get("GAME_QUEST_POINT_TAG"), DARK_BROWN);
        let points = fill(texts.get("GAME_QUEST_POINT"), &[&tasks.points.to_string()]);
        self.text((130, y), &points, BROWN);
        let label = texts.get("GAME_QUEST_ADJUST_TIME_TAG");
        self.text((x + 4, y), label, DARK_BROWN);
        let hours = tasks.hours.to_string();
        let hours = fill(texts.get("GAME_QUEST_ADJUST_TIME"), &[&hours]);
        self.text((x + 134, y), &hours, BROWN);
    }

    fn minutes(&self, task: &Task) -> String {
        match task.minutes {
            ..0 => self.texts.get("GAME_QUEST_TITLE_LIMIT_INF").to_owned(),
            n => fill(self.texts.get("GAME_QUEST_LIMIT_TIME"), &[&n.to_string()]),
        }
    }
}

fn line(to: [i32; 4]) -> Art {
    Art::Stretch(Sprite(Sheet::Frames, [16, 84, 16, 16]), to)
}

fn world_button(x: i32) -> Control {
    Control::button(WORLD, [x + 295, 69, 94, 18], Sheet::MapButtons, (0, 0))
}

impl Tasks {
    /// Gives back what is not about the quest.
    pub fn hear(&mut self, news: Quest) -> Option<Quest> {
        match news {
            Quest::Offers(offers) => self.offers = offers,
            Quest::Task(task) => self.task = *task,
            Quest::Open => {}
            Quest::Points(points, hours) => (self.points, self.hours) = (points, hours),
            Quest::Hours(hours) => self.hours = hours,
            Quest::Progress(progress) => self.task.progress = progress,
            Quest::Minutes(minutes) => self.task.minutes = minutes,
            Quest::State(state) => self.task.state = state,
            Quest::Over => self.task = Task::default(),
            other => return Some(other),
        }
        None
    }
}

impl Quests {
    /// The quest that the windows are about, for the marks on the map of the world too.
    pub fn shown<'a>(&'a self, tasks: &'a Tasks) -> Option<&'a Task> {
        let task = self.preview.as_ref().unwrap_or(&tasks.task);
        (task.state != NONE).then_some(task)
    }

    pub fn hear(&mut self, news: &Quest) {
        match news {
            Quest::Offers(_) => {
                (self.kind, self.preview) = (None, None);
                self.opens = Some(OFFERS);
            }
            Quest::Open => self.opens = Some(TASK),
            _ => {}
        }
    }
    pub fn toggle(&mut self, desktop: &mut Desktop) {
        match desktop.window(TASK).is_some() {
            true => desktop.close(TASK),
            false => self.opens = Some(TASK),
        }
    }

    /// The offers that show, in their order (`0x7a9640`).
    fn rows<'a>(
        &'a self,
        tasks: &'a Tasks,
        book: &'a Book,
    ) -> impl Iterator<Item = (u32, &'a Offer)> {
        let offers = tasks.offers.iter();
        let offers = offers.filter_map(|id| Some((*id, book.offers.get(id)?)));
        offers.filter(|(_, o)| self.kind.is_none_or(|kind| kind == o.kind))
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        tasks: &Tasks,
        desktop: &mut Desktop,
        book: &Book,
    ) -> Option<Deed> {
        if control == WORLD {
            return Some(Deed::World);
        }
        if window == TASK {
            match control {
                REWARD => self.reward = !self.reward,
                CLOSE => desktop.close(TASK),
                _ => {}
            }
            return None;
        }
        if let Some(i) = KINDS.iter().position(|&k| k == control) {
            let kind = [1, 2, TRANSPORT][i];
            self.kind = (self.kind != Some(kind)).then_some(kind);
            self.preview = None;
            if let Some(Kind::List(list)) = desktop
                .window(OFFERS)
                .and_then(|w| w.control(LIST))
                .map(|c| &mut c.kind)
            {
                *list = empty();
            }
            return None;
        }
        let chosen = match control {
            // `0x7ac1e0` may take one that is out of sight when none is chosen.
            OK => Some(
                self.preview
                    .as_ref()
                    .filter(|t| self.rows(tasks, book).any(|r| r.0 == t.id))?
                    .id,
            ),
            CANCEL => None,
            _ => return None,
        };
        self.preview = None;
        desktop.close(OFFERS);
        Some(Deed::Send(take(chosen)))
    }

    fn open(&mut self, id: u16, desktop: &mut Desktop, texts: &Texts) {
        let (size, title, at) = match id {
            TASK => ((395, 492), "GAME_QUEST_TITLE", (400, 250)),
            _ => {
                let (width, height) = desktop.size;
                let at = ((width - 715) / 2, (height - 490) / 2);
                ((715, 490), "GAME_QUEST_LIST_TITLE", at)
            }
        };
        let mut window = Window {
            id,
            at,
            size,
            title: Some(texts.get(title).to_owned()),
            icon: id == TASK,
            badge: Some((160, 80)),
            ..Default::default()
        };
        if id == OFFERS {
            let button = |id, x, u| Control::button(id, [x, 464, 56, 16], Sheet::Buttons, (u, 0));
            window.controls = vec![
                Control {
                    id: LIST,
                    rect: [10, 74, 295, 446],
                    kind: Kind::List(empty()),
                },
                Control {
                    id: BAR,
                    rect: [301, 70, 317, 449],
                    kind: Kind::Scroll {
                        rows: 0,
                        view: 23,
                        first: 0,
                    },
                },
                button(OK, 74, 0),
                button(CANCEL, 186, 56),
                world_button(320),
            ];
            for (i, id) in KINDS.into_iter().enumerate() {
                let (x, u) = (10 + 43 * i as i32, 40 * i as i32);
                window.controls.push(
                    Control::button(id, [x, 48, 40, 17], Sheet::Presets, (u, 0))
                        .looks([0, 1, 0, 3, 0]),
                );
            }
            window.focus_on(LIST);
        }
        desktop.open(window);
    }

    /// Fills the windows that are open. `level`: of the character.
    pub fn prepare(
        &mut self,
        tasks: &Tasks,
        level: u32,
        stock: &mut Stock,
        desktop: &mut Desktop,
        (tables, texts, loader): (&Tables, &Texts, &Loader),
        small: &Text,
    ) {
        if let Some(id) = self.opens.take() {
            // The place where it was stays.
            if id == OFFERS || desktop.window(id).is_none() {
                self.open(id, desktop, texts);
            }
        }
        let mut page = Page {
            art: Vec::new(),
            icons: Vec::new(),
            stock,
            tables,
            texts,
            loader,
            small,
        };
        let book = &tables.quests;
        if let Some(window) = desktop.window(OFFERS) {
            self.prepare_list(window, tasks, book, level, texts);
            page.points(tasks, 192);
            page.art.extend([
                line([0, 40, 715, 56]),
                line([320, 300, 715, 316]),
                line([0, 455, 320, 471]),
                Art::Fill([8, 72, 297, 448], crate::ui::plain(0xFFE0_E0E0)),
                Art::Fill([9, 73, 296, 447], 0xFF00_0000),
                Art::Stretch(Sprite(Sheet::Frames, [32, 84, 16, 16]), [320, 40, 336, 490]),
            ]);
            page.details(self.preview.as_ref(), book, 320, true);
            let task = self.preview.as_ref();
            if let Some((task, offer)) = task.and_then(|t| Some((t, book.offers.get(&t.id)?))) {
                let points = offer.points.to_string();
                let label = |key| texts.get(key);
                page.text((329, 68), label("GAME_QUEST_TITLE_USEPOINT"), BROWN);
                page.text((462, 68), &points, BROWN);
                page.text((329, 86), label("GAME_QUEST_TITLE_LIMIT"), BROWN);
                let minutes = page.minutes(task);
                page.text((392, 86), &minutes, BROWN);
            }
            title(window, task, book, 320);
            window.enable(WORLD, task.is_some());
            window.controls.append(&mut page.icons);
            window.art = std::mem::take(&mut page.art);
        }
        if let Some(window) = desktop.window(TASK) {
            window.size.1 = if self.reward { 492 } else { 322 };
            window.controls.clear();
            let task = self.shown(tasks);
            let look = if self.reward { 149 } else { 93 };
            window.controls = vec![
                world_button(0),
                Control::button(AUTORUN, [295, 89, 94, 18], Sheet::Part38, (162, 166)),
                Control::button(REWARD, [370, 303, 14, 14], Sheet::Part40, (186, look))
                    .looks([0, 1, 0, 3, 2]),
                crate::stock::cross(395),
            ];
            // Whether there is a way shows when it is clicked. The original looks for one here already.
            window.enable(AUTORUN, task.is_some());
            window.enable(WORLD, task.is_some());
            title(window, task, book, 0);
            page.points(tasks, 212);
            let label = |v, u| Sprite(Sheet::Labels, [u, v, 96, 12]);
            page.art.extend([
                line([0, 40, 395, 56]),
                Art::Sprite(label(216, 0), (8, 68)),
                Art::Sprite(label(216, 96), (8, 86)),
            ]);
            if self.reward {
                page.art.push(line([0, 300, 395, 316]));
            }
            if let Some(task) = task {
                let client = tables.npcs.iter().find(|n| n.id == task.npcs[0]);
                if let Some(client) = client {
                    page.text((73, 68), &client.name, BROWN);
                }
                if matches!(task.state, RUNNING | PREVIEW) {
                    let minutes = page.minutes(task);
                    page.text((73, 85), &minutes, BROWN);
                }
                let state = match task.state {
                    RUNNING => Some((96, 0)),
                    DONE => Some((96, 12)),
                    FAILED => Some((0, 12)),
                    _ => None,
                };
                page.art.extend(
                    state.map(|(u, v)| {
                        Art::Sprite(Sprite(Sheet::Labels2, [u, v, 96, 12]), (140, 104))
                    }),
                );
            }
            page.details(task, book, 0, self.reward);
            window.controls.append(&mut page.icons);
            window.art = page.art;
        }
    }

    fn prepare_list(
        &mut self,
        window: &mut Window,
        tasks: &Tasks,
        book: &Book,
        level: u32,
        texts: &Texts,
    ) {
        // What was only for the last frame.
        window.controls.retain(|c| c.id != 0);
        let mut colors = Vec::new();
        let rows = self.rows(tasks, book).map(|(_, offer)| {
            let above = (level as i32).saturating_sub(offer.level);
            let (key, color) = match offer.level {
                ..1 => ("GAME_QUEST_LV_NO", WHITE),
                _ if above < 4 => ("GAME_QUEST_LV", 0xFFFF_FF99),
                _ if above < 10 => ("GAME_QUEST_LV", WHITE),
                _ => ("GAME_QUEST_LV", 0xFF80_8080),
            };
            colors.push(color);
            let level = offer.level.to_string();
            match offer.level {
                ..1 => fill(texts.get(key), &[&offer.name]),
                _ => fill(texts.get(key), &[&level, &offer.name]),
            }
        });
        let texts: Vec<String> = rows.collect();
        let count = texts.len();
        let mut first = match window.control(BAR).map(|c| &c.kind) {
            Some(Kind::Scroll { first, .. }) => *first,
            _ => 0,
        };
        let mut selected = usize::MAX;
        if let Some(Kind::List(list)) = window.control(LIST).map(|c| &mut c.kind) {
            if list.rows.len() != count {
                list.selected = usize::MAX;
            }
            // Keys move the list, and the mouse the bar.
            match list.first == self.first {
                true => list.first = first,
                false => first = list.first,
            }
            self.first = first;
            (list.rows, list.colors) = (texts, colors);
            selected = list.selected;
        }
        if let Some(Kind::Scroll { rows, first: f, .. }) = window.control(BAR).map(|c| &mut c.kind)
        {
            (*rows, *f) = (count, first);
        }
        let chosen = self.rows(tasks, book).nth(selected).map(|(id, _)| id);
        if chosen != self.preview.as_ref().map(|t| t.id) {
            self.preview = chosen.and_then(|id| book.preview(id));
        }
        for (i, id) in KINDS.into_iter().enumerate() {
            let on = self.kind == Some([1, 2, TRANSPORT][i]);
            if let Some(Kind::Button { looks, .. }) = window.control(id).map(|c| &mut c.kind) {
                *looks = if on { [3; 5] } else { [0, 1, 0, 3, 0] };
            }
        }
    }
}

/// The list lies on black, which the window draws.
fn empty() -> List {
    List {
        selected: usize::MAX,
        plain: true,
        ..Default::default()
    }
}

/// The name of the quest, in its field.
fn title(window: &mut Window, task: Option<&Task>, book: &Book, x: i32) {
    let name = task.and_then(|t| book.offers.get(&t.id));
    window.controls.push(Control {
        id: 0,
        rect: [x + 6, 47, x + 389, 65],
        kind: Kind::Value(name.map_or(String::new(), |o| o.name.clone()), 0),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quest_is_offered_and_shown() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (loader, small) = (Loader::start(data.into()), Text::open(12).unwrap());
        let (mut quests, mut stock) = (Quests::default(), Stock::default());
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let book = &tables.quests;
        // Every quest has something to do.
        assert!(book.offers.keys().all(|&id| book.preview(id).is_some()));

        // One to kill, one to bring, one that is not in the table.
        let mut tasks = Tasks::default();
        let hear = |quests: &mut Quests, tasks: &mut Tasks, news| {
            quests.hear(&news);
            assert!(tasks.hear(news).is_none());
        };
        let offers = Quest::Offers(vec![10_000_001, 5, 12_000_001]);
        hear(&mut quests, &mut tasks, offers);
        let all = (&tables, &texts, &loader);
        let mut draw = |quests: &mut Quests, tasks: &Tasks, desktop: &mut Desktop| {
            quests.prepare(tasks, 1, &mut stock, desktop, all, &small);
        };
        draw(&mut quests, &tasks, &mut desktop);
        let list = |desktop: &mut Desktop| match &mut desktop.window(OFFERS)?.control(LIST)?.kind {
            Kind::List(list) => Some((list.rows.clone(), std::mem::replace(&mut list.selected, 1))),
            _ => None,
        };
        let (rows, _) = list(&mut desktop).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], "LV- Kota Acronia Eastern Plains");
        // Without a choice OK does nothing.
        assert!(
            quests
                .command((OFFERS, OK), &tasks, &mut desktop, book)
                .is_none()
        );
        draw(&mut quests, &tasks, &mut desktop);
        let task = quests.shown(&tasks).unwrap();
        assert_eq!(
            (task.id, task.things, task.need),
            (12_000_001, [10_032_800, 0, 0], [3, 0, 0])
        );
        let sent = match quests.command((OFFERS, OK), &tasks, &mut desktop, book) {
            Some(Deed::Send(packet)) => packet,
            _ => Vec::new(),
        };
        assert_eq!(sent, take(Some(12_000_001)));
        assert!(quests.shown(&tasks).is_none() && desktop.window(OFFERS).is_none());

        let task = Task {
            state: RUNNING,
            progress: [2, 0, 0],
            ..book.preview(10_000_001).unwrap()
        };
        hear(&mut quests, &mut tasks, Quest::Task(Box::new(task)));
        hear(&mut quests, &mut tasks, Quest::Open);
        draw(&mut quests, &tasks, &mut desktop);
        let window = desktop.window(TASK).unwrap();
        let lines = window.art.iter().filter_map(|art| match art {
            Art::Text(_, _, text, _, _) => Some(text.as_str()),
            _ => None,
        });
        let lines: Vec<_> = lines.collect();
        let monster = &tables.monsters[&10_000_000].name;
        let enemy = format!("{monster} 3 units");
        for line in ["60 minutes", "Defeat ", &enemy, "495", "Item"] {
            assert!(lines.contains(&line), "{line} in {lines:?}");
        }
        assert_eq!(fill("%d～%d", &["2", "3"]), "2～3");
    }
}
