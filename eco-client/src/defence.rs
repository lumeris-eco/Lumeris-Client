//! The windows of the war for a city: how much of it is held, the orders of the army, and how it ended.
//!
//! From eco.exe: the packets `0x85fbd0` to `0x8602b0`; the gauge `0x5d76d0` and `0x5d7b50`; the orders: a new one `0x600080`
//! and `0x5fff50`, news of one `0x605570` and `0x6056d0`, that of another map `0x600880`, effects `0x605110`, music
//! `0x604fb0` and `0x6004a0`, areas `0x600740` and `0x600540`, the list `0x6011a0` and `0x6015a0`, details `0x605770` and
//! `0x605e60`, sorting `0x5feef0` and `0x5fef70`; the end `0x7a36a0` and `0x7a2da0`.

use crate::hud::wrap;
use crate::info::Texts;
use crate::journey::frame;
use crate::look::cell;
use crate::stall::scroll;
use crate::stock::cross;
use crate::text::BROWN;
use crate::ui::{
    Art, CLOSE, Command, Control, Desktop, Font, Kind, LOCK, Painter, SIZE, Sheet, Slot, Sprite,
    blue_digit, brown_digit, caption,
};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::war::{Order, Outcome, War};
use std::collections::{BTreeMap, HashMap};
use std::io::Result;
use std::time::{Duration, Instant};
use winit::keyboard::NamedKey;

pub const GAUGE: u16 = 0x2A30;
pub const ORDERS: u16 = 0x29CC;
const RESULT: u16 = 0x1004;
const RECOVERED: u16 = 0x100E;
pub const WINDOWS: [u16; 4] = [GAUGE, ORDERS, RESULT, RECOVERED];
const FINISHED: u16 = 0x29E2;
const BY_NUMBER: u16 = 0x29E3;
const BY_TIME: u16 = 0x29E4;
const MAPS: u16 = 0x29E5;
const FOLD: u16 = 0x28BA;
const SCROLL: u16 = 0x100;
const ROW: u16 = 0x101;
/// How much the comment needs.
const COMMENT: i32 = 75;
/// The list of orders in its small form.
const SMALL: (i32, i32) = (240, 186);
const MOST: usize = 40;
const PATIENCE: Duration = Duration::from_secs(5);
/// On these two the music is left alone, and the gauge counts whatever map it is of.
const LONE: [u32; 2] = [32_003_001, 22_197_000];

const WHITE: u32 = 0xFFFF_FFFF;
const NO_TIME: u32 = 0xFFFF_FF99;
const DONE: u32 = 0xFF00_FF00;
const FAILED: u32 = 0xFF88_8888;
const SOON: u32 = 0xFFFF_0000;
const NEW: u32 = 0xFFFF_FF00;
const IMPORTANT: u32 = 0xFF66_FFFF;
const CHOSEN: u32 = 0x7F00_00FF;

struct Condition {
    failure: bool,
    rule: i32,
    text: String,
    icon: i32,
    marks: Vec<(i32, i32)>,
}

struct Row {
    name: String,
    help: String,
    appears: [i32; 3],
    /// What happens when it appears, is done and has failed.
    effects: [Vec<i32>; 3],
    /// One condition is enough.
    any: bool,
    conditions: Vec<Condition>,
    important: bool,
}

struct Rule {
    appears: [i32; 4],
    kills: i32,
    area: [i32; 4],
    minutes: i32,
    text: Option<String>,
    music: i32,
    rank: i32,
}

/// `odwar_order_info.csv` and `odwar_order_param.csv`.
#[derive(Default)]
pub struct Orders {
    rows: HashMap<u32, Row>,
    rules: HashMap<i32, Rule>,
}

impl Orders {
    pub fn open(archive: &mut Archive) -> Result<Self> {
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let int = |r: &[String], i: usize| cell(r, i).parse().unwrap_or(-1);
        let ids = |r: &[String], from: usize| {
            let ids = (from..from + 10).map(|i| int(r, i));
            ids.take_while(|&id| id > 0).collect()
        };
        let rows = table("odwar_order_info.csv")?.into_iter().filter_map(|r| {
            let conditions = [17, 31, 45].map(|c| Condition {
                failure: int(&r, c) == 1,
                rule: int(&r, c + 1),
                text: cell(&r, c + 2).to_owned(),
                icon: int(&r, c + 3),
                marks: (0..5)
                    .map(|n| (int(&r, c + 4 + 2 * n), int(&r, c + 5 + 2 * n)))
                    .take_while(|&(x, _)| x >= 0)
                    .collect(),
            });
            let row = Row {
                name: cell(&r, 1).to_owned(),
                help: cell(&r, 2).replace("$R", "\n"),
                appears: [3, 4, 5].map(|i| int(&r, i)),
                effects: [6, 59, 69].map(|i| ids(&r, i)),
                any: int(&r, 16) == 1,
                conditions: conditions.into_iter().take_while(|c| c.rule > 0).collect(),
                important: int(&r, 79) >= 0,
            };
            Some((cell(&r, 0).parse().ok()?, row))
        });
        let rows = rows.collect();
        let rules = table("odwar_order_param.csv")?.into_iter().filter_map(|r| {
            let text = Some(cell(&r, 12)).filter(|_| int(&r, 11) >= 0);
            let rule = Rule {
                appears: [1, 2, 3, 4].map(|i| int(&r, i)),
                kills: int(&r, 5),
                area: [6, 7, 8, 9].map(|i| int(&r, i)),
                minutes: int(&r, 10),
                text: text.map(str::to_owned),
                music: int(&r, 13),
                rank: int(&r, 14),
            };
            Some((cell(&r, 0).parse().ok()?, rule))
        });
        let rules = rules.collect();
        Ok(Self { rows, rules })
    }
}

impl Row {
    /// 1 done, 2 failed, 0 still open.
    fn decided(&self, met: &[i8; 3]) -> i8 {
        let all = || self.conditions.iter().zip(met);
        if self.any {
            // What the server says about the condition is the result, not the kind of that.
            return all().map(|(_, &m)| m).find(|&m| m > 0).unwrap_or(0);
        }
        let of = |failure| all().filter(move |(c, _)| c.failure == failure);
        let whole = |failure| of(failure).count() > 0 && of(failure).all(|(_, &m)| m > 0);
        match (whole(false), whole(true)) {
            (true, _) => 1,
            (_, true) => 2,
            _ => 0,
        }
    }

    /// The same for an order of another map, of which only this news is known.
    fn decided_there(&self, met: &[i8; 3]) -> i8 {
        let mut told = met.iter().take(self.conditions.len());
        let result = match self.any {
            true => told.find(|&&m| m != 0),
            false if told.clone().all(|&m| m != 0) => told.next_back(),
            false => None,
        };
        result.map_or(0, |&m| m.clamp(0, 2))
    }
}

/// An order that is given. Without a number it is not given yet, and only waits for somebody in its areas.
struct Task {
    number: i8,
    id: u32,
    met: [i8; 3],
    /// Enemies killed or seconds left.
    values: [i32; 3],
    since: Instant,
    result: i8,
    fresh: bool,
    reported: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Clock {
    Unknown,
    Runs,
    Stopped,
}

pub struct Defence {
    /// Where all of this is.
    map: u32,
    percent: Option<i8>,
    clock: Clock,
    left: (i32, Instant),
    tasks: Vec<Task>,
    chosen: u32,
    /// A key for the list, until the next frame.
    pub pressed: Option<NamedKey>,
    /// The chosen order is to be in sight.
    follow: bool,
    /// Music of the orders by rank.
    songs: BTreeMap<i32, (u32, i32)>,
    playing: i32,
    play: bool,
    outcome: Option<Outcome>,
    /// Cells of a condition on the map.
    pub marks: Vec<(i32, i32)>,
    /// The large forms of gauge and orders.
    full: [bool; 2],
    finished: bool,
    by_time: bool,
    fold: bool,
}

impl Default for Defence {
    fn default() -> Self {
        Self {
            map: 0,
            percent: None,
            clock: Clock::Unknown,
            left: (0, Instant::now()),
            tasks: Vec::new(),
            chosen: 0,
            pressed: None,
            follow: false,
            songs: BTreeMap::new(),
            // As in the original, so this one does not start by itself (`0x601ed0`).
            playing: 1147,
            play: false,
            outcome: None,
            marks: Vec::new(),
            full: [false; 2],
            finished: false,
            by_time: false,
            fold: false,
        }
    }
}

fn gauge_size(full: bool) -> (i32, i32) {
    if full { (377, 99) } else { (184, 35) }
}

/// The last condition of an order that is about time.
fn timed(row: &Row, orders: &Orders) -> Option<usize> {
    let mut conditions = row.conditions.iter();
    conditions.rposition(|c| orders.rules.get(&c.rule).is_some_and(|r| r.minutes > 0))
}

fn inside([x1, y1, x2, y2]: [i32; 4], (x, y): (i32, i32)) -> bool {
    (x1..=x2).contains(&x) && (y1..=y2).contains(&y)
}

impl Defence {
    /// The player is on another map (`0x819be0`), or it is over.
    fn clear(&mut self, desktop: &mut Desktop) {
        desktop.close(GAUGE);
        desktop.close(ORDERS);
        *self = Self {
            playing: self.playing,
            outcome: self.outcome,
            full: self.full,
            finished: self.finished,
            by_time: self.by_time,
            fold: self.fold,
            ..Default::default()
        };
    }

    /// Gives what is told in large letters.
    pub fn hear(
        &mut self,
        war: War,
        map: u32,
        desktop: &mut Desktop,
        (orders, texts): (&Orders, &Texts),
    ) -> Vec<String> {
        let mut said = Vec::new();
        self.enter(map, desktop);
        match war {
            War::Held { map: 0, .. } => self.clear(desktop),
            War::Held { map: held, percent } => {
                let mine = held == map || LONE.contains(&map);
                self.percent = Some(percent).filter(|_| mine);
                self.show(GAUGE, desktop, texts);
                self.show(ORDERS, desktop, texts);
                self.hum();
            }
            War::Left(seconds) if seconds > 0 => {
                (self.left, self.clock) = ((seconds, Instant::now()), Clock::Runs);
                (self.tasks.iter_mut()).for_each(|t| t.since = Instant::now());
            }
            War::Orders(list) => {
                for (order, values) in list {
                    // Those that were there before have nothing to say.
                    self.add(order, values, orders);
                }
                self.show(ORDERS, desktop, texts);
                self.hum();
            }
            War::Order { map: there, order } if there != map => {
                if let Some(row) = orders.rows.get(&order.id) {
                    let result = row.decided_there(&order.met);
                    said = self.affect(order.id, result, orders);
                }
            }
            War::Order { order, .. } => {
                let known = self.tasks.iter_mut().find(|t| t.id == order.id);
                match (known, orders.rows.get(&order.id)) {
                    (Some(task), Some(row)) if task.number > 0 => {
                        for (met, new) in task.met.iter_mut().zip(order.met) {
                            *met = if new == -1 { *met } else { new };
                        }
                        task.number = order.number;
                        task.result = row.decided(&task.met);
                        if task.result > 0 {
                            let result = task.result;
                            said = self.affect(order.id, result, orders);
                        }
                    }
                    _ => said = self.add(order, [-1; 3], orders),
                }
            }
            War::Counts(counts) => {
                for (id, value, n) in counts {
                    let Some(row) = orders.rows.get(&id) else {
                        continue;
                    };
                    let n = usize::from(n);
                    let rule = row.conditions.get(n).map(|c| c.rule);
                    let rule = rule.and_then(|id| orders.rules.get(&id));
                    if rule.is_some_and(|r| r.kills > 0) {
                        let tasks = self.tasks.iter_mut().filter(|t| t.id == id);
                        tasks.for_each(|t| t.values[n] = i32::from(value as i16));
                    }
                }
            }
            War::Over(outcome) => {
                let (id, title) = match outcome.kind {
                    1 => (RESULT, "GAME_SMSG_DEFWAR_RESULT"),
                    2 => (RECOVERED, "GAME_SMSG_OADWAR_RECOVER"),
                    3 => (RESULT, "GAME_SMSG_OFFWAR_RESULT"),
                    _ => return said,
                };
                if id == RESULT {
                    self.clock = Clock::Stopped;
                    self.outcome = Some(outcome);
                }
                desktop.close(id);
                let window = frame(desktop, id, (435, 140), texts.get(title), None);
                desktop.open(window);
            }
            _ => {}
        }
        said
    }

    fn enter(&mut self, map: u32, desktop: &mut Desktop) {
        if self.map != map {
            if self.map != 0 {
                self.clear(desktop);
                self.playing = Self::default().playing;
            }
            self.map = map;
        }
    }

    fn show(&mut self, id: u16, desktop: &mut Desktop, texts: &Texts) {
        if desktop.window(id).is_none() {
            let title = texts.get("GAME_WARORDERWND_TITLE");
            let size = match (id, self.full) {
                (GAUGE, [full, _]) => gauge_size(full),
                (_, [_, true]) => (390, 365 + COMMENT * i32::from(self.fold)),
                _ => SMALL,
            };
            let mut window = frame(desktop, id, size, title, None);
            window.limits = self.limits().filter(|_| id == ORDERS);
            desktop.open(window);
        }
    }

    /// Of the orders.
    fn limits(&self) -> Option<[i32; 4]> {
        let more = COMMENT * i32::from(self.fold);
        self.full[1].then_some([390, 390, 295 + more, 505 + more])
    }

    fn add(&mut self, order: Order, given: [i32; 3], orders: &Orders) -> Vec<String> {
        let Some(row) = orders
            .rows
            .get(&order.id)
            .filter(|_| self.tasks.len() < MOST)
        else {
            return Vec::new();
        };
        let mut task = Task {
            number: order.number,
            id: order.id,
            met: order.met,
            values: given,
            since: Instant::now(),
            result: 0,
            fresh: true,
            reported: None,
        };
        if order.number < 0 {
            self.tasks.push(task);
            return Vec::new();
        }
        if order.number > 0 {
            for (condition, value) in row.conditions.iter().zip(&mut task.values) {
                let rule = orders.rules.get(&condition.rule);
                let minutes = rule.map_or(-1, |r| r.minutes);
                if minutes > 0 && (*value == -1 || self.clock == Clock::Unknown) {
                    *value = minutes.saturating_mul(60);
                }
            }
            task.result = row.decided(&task.met);
        }
        let result = task.result;
        self.tasks.push(task);
        self.affect(order.id, result, orders)
    }

    /// What follows when an order appears or is decided.
    fn affect(&mut self, id: u32, result: i8, orders: &Orders) -> Vec<String> {
        let row = orders.rows.get(&id);
        let effects = row.and_then(|r| r.effects.get(result.max(0) as usize));
        let rules = effects
            .into_iter()
            .flatten()
            .filter_map(|e| orders.rules.get(e));
        let mut said = Vec::new();
        for rule in rules {
            said.extend(rule.text.clone());
            if result == 0 && rule.music > 0 {
                self.songs.insert(rule.rank, (id, rule.music));
                self.sing();
            }
        }
        if result > 0 && self.songs.values().any(|s| s.0 == id) {
            self.songs.retain(|_, s| s.0 != id);
            match self.songs.is_empty() {
                true => self.hum(),
                false => self.sing(),
            }
        }
        said
    }

    fn tune(&mut self, music: i32) {
        self.play |= std::mem::replace(&mut self.playing, music) != music;
    }

    fn sing(&mut self) {
        if let Some((_, &(_, music))) = self.songs.last_key_value() {
            self.tune(music);
        }
    }

    /// Without music of an order it goes by the gauge.
    fn hum(&mut self) {
        let quiet = self.songs.keys().all(|&rank| rank < 1);
        if let Some(percent) = self.percent.filter(|_| quiet && !LONE.contains(&self.map)) {
            self.tune(match percent {
                ..30 => 1090,
                30..101 => 1147,
                _ => 1024,
            });
        }
    }

    /// Once in a frame. Gives the areas the player is in: the order, whether it is given, and which of its three.
    pub fn update(
        &mut self,
        map: u32,
        at: (i32, i32),
        desktop: &mut Desktop,
        orders: &Orders,
    ) -> Vec<(u32, u8, u8)> {
        self.enter(map, desktop);
        if let Some((_, id)) = desktop.twice.take_if(|(window, _)| *window == ORDERS) {
            self.choose(id);
        }
        let pressed = self.pressed.take();
        if let Some(key) = pressed.filter(|_| desktop.active() == Some(ORDERS)) {
            self.step(key, orders);
        }
        let mut found = Vec::new();
        if self.clock != Clock::Runs || desktop.window(ORDERS).is_none() {
            return found;
        }
        for task in self.tasks.iter_mut().filter(|t| t.result < 1) {
            let Some(row) = orders.rows.get(&task.id) else {
                continue;
            };
            let given = task.number >= 0;
            for n in 0..3 {
                let id = match given {
                    true => row.conditions.get(n).map_or(-1, |c| c.rule),
                    false => row.appears[n],
                };
                let rule = orders.rules.get(&id);
                let area = rule.map(|r| if given { r.area } else { r.appears });
                let area = area.filter(|a| a[2] > a[0]);
                let waits = task.reported.is_some_and(|t| t.elapsed() <= PATIENCE);
                if area.is_some_and(|a| inside(a, at)) && !waits {
                    task.reported = Some(Instant::now());
                    found.push((task.id, given.into(), n as u8));
                }
            }
        }
        found
    }

    /// Music that is to begin.
    pub fn music(&mut self) -> Option<u32> {
        let play = std::mem::take(&mut self.play);
        self.playing.try_into().ok().filter(|_| play)
    }

    fn choose(&mut self, id: u32) {
        (self.chosen, self.follow) = (id, true);
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            task.fresh = false;
        }
    }

    /// The arrows go through the list (`0x600b00`).
    fn step(&mut self, key: NamedKey, orders: &Orders) {
        let list: Vec<u32> = self.shown(orders).iter().map(|t| t.id).collect();
        let at = list.iter().position(|&id| id == self.chosen);
        let next = match key {
            NamedKey::ArrowUp | NamedKey::ArrowLeft => at.and_then(|i| i.checked_sub(1)),
            NamedKey::ArrowDown | NamedKey::ArrowRight => at.map(|i| i + 1),
            _ => None,
        };
        if let Some(&id) = next.and_then(|i| list.get(i)) {
            self.choose(id);
        }
    }

    /// True if the map is wanted for the marks.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        orders: &Orders,
    ) -> bool {
        match (window, control) {
            (GAUGE, SIZE) => self.full[0] = !self.full[0],
            (ORDERS, SIZE) => {
                self.full[1] = !self.full[1];
                self.shape(365 + COMMENT * i32::from(self.fold), desktop);
            }
            (ORDERS, FOLD) => {
                self.fold = !self.fold;
                let height = desktop.window(ORDERS).map_or(0, |w| w.size.1);
                let more = if self.fold { COMMENT } else { -COMMENT };
                self.shape(height + more, desktop);
            }
            (ORDERS, FINISHED) => self.finished = !self.finished,
            (ORDERS, BY_NUMBER) => self.by_time = false,
            (ORDERS, BY_TIME) => self.by_time = true,
            (ORDERS, _) => {
                let row = orders.rows.get(&self.chosen);
                let n = control.wrapping_sub(MAPS);
                let condition = row.and_then(|r| r.conditions.get(usize::from(n)));
                if let Some(condition) = condition {
                    self.marks.clone_from(&condition.marks);
                    return true;
                }
            }
            (_, CLOSE) => desktop.close(window),
            _ => {}
        }
        false
    }

    fn shape(&self, height: i32, desktop: &mut Desktop) {
        if let Some(window) = desktop.window(ORDERS) {
            window.limits = self.limits();
            window.size = if self.full[1] { (390, height) } else { SMALL };
        }
    }

    /// In the order of the list.
    fn shown(&self, orders: &Orders) -> Vec<&Task> {
        let tasks = self.tasks.iter();
        let mut tasks: Vec<_> = tasks
            .filter(|t| t.number > 0 && (self.finished || t.result < 1))
            .collect();
        tasks.sort_by_key(|t| t.number);
        if self.by_time {
            // Those with a time first.
            let time = |t: &Task| {
                let n = timed(orders.rows.get(&t.id)?, orders)?;
                Some(t.values[n])
            };
            tasks.sort_by_key(|t| (t.result, time(t).unwrap_or(i32::MAX)));
        }
        tasks
    }

    fn seconds(&self, value: i32, since: Instant) -> i32 {
        let gone = since.elapsed().as_secs().min(i32::MAX as u64) as i32;
        match self.clock {
            Clock::Runs => value.saturating_sub(gone),
            _ => value,
        }
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        (orders, texts): (&Orders, &Texts),
        painter: &Painter,
    ) {
        self.draw_gauge(desktop, texts, painter);
        self.draw_orders(desktop, (orders, texts), painter);
        self.draw_result(desktop, texts, painter);
    }

    fn draw_gauge(&self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let Some(window) = desktop.window(GAUGE) else {
            return;
        };
        let word = |key: &str| texts.get(&format!("GAME_RECAPTUREGAUGEWND_TITLE{key}"));
        window.title = Some(match self.clock {
            // Days are lost (`0x601d1b`).
            Clock::Runs => match self.seconds(self.left.0, self.left.1).max(0) % 86_400 / 60 {
                0 => word("_PARAM_LAST").to_owned(),
                minutes => word("_PARAM").replace("%2d", &format!("{minutes:2}")),
            },
            _ => word("").to_owned(),
        });
        let mut art = Vec::new();
        let part = |u, v, w, h| Sprite(Sheet::Part40, [u, v, w, h]);
        let piece = |sprite, [x, y, w, h]: [i32; 4]| Art::Stretch(sprite, [x, y, x + w, y + h]);
        let name = texts.map(self.map);
        let percent = self.percent.map_or(0, i32::from);
        let wide = |all: i32| (all as f32 * percent as f32 * 0.01) as i32;
        let more = i32::from(percent >= 100);
        let color = 0xFF00_88FF;
        window.size = gauge_size(self.full[0]);
        if self.full[0] {
            let ground = Sprite(Sheet::Back, [0, 243, 361, 62]);
            art.push(Art::Sprite(ground, (8, 26)));
            let fill = [51, 61, wide(275).max(0), 20];
            art.push(piece(part(238 + 3 * more, 0, 3, 20), fill));
            let gloss = Sprite(Sheet::Back, [0, 386, 275, 20]);
            art.push(Art::Sprite(gloss, (51, 61)));
            if self.percent.is_some() {
                let x = 80 + (216 - painter.text.width(&name)) / 2;
                art.push(Art::Text(Font::Usual, (x, 40), name, color, false));
            }
        } else {
            let ends = [
                (250, 2, [73, 17, 2, 14]),
                (252, 1, [75, 17, 101, 14]),
                (253, 2, [176, 17, 2, 14]),
            ];
            art.extend(ends.map(|(u, w, at)| piece(part(u, 2, w, 14), at)));
            let fill = [74, 18, wide(103).max(0), 12];
            art.push(piece(part(244 + 3 * more, 0, 3, 12), fill));
            let gloss = Sprite(Sheet::Back, [275, 386, 103, 12]);
            art.push(Art::Sprite(gloss, (74, 18)));
            if self.percent.is_some() {
                let name = painter.small.cut(&name, 68).to_owned();
                art.push(Art::Text(Font::Small, (6, 18), name, color, false));
            }
        }
        window.art = art;
        let width = window.size.0;
        window.refill(vec![
            caption(SIZE, width, 0, false),
            caption(LOCK, width, 1, false),
        ]);
    }

    fn draw_orders(
        &mut self,
        desktop: &mut Desktop,
        (orders, texts): (&Orders, &Texts),
        painter: &Painter,
    ) {
        let word = |key: &str| texts.get(&format!("GAME_WARORDERWND_{key}"));
        let Some(window) = desktop.window(ORDERS) else {
            return;
        };
        let full = self.full[1];
        let (w, h) = window.size;
        // The bottom without the comment.
        let base = h - COMMENT * i32::from(full && self.fold);
        let line = |at, text: String, color| Art::Text(Font::Small, at, text, color, false);
        let tip = |[x, y, w, h]: [i32; 4], text: &str| Control {
            id: 0,
            rect: [x, y, x + w, y + h],
            kind: Kind::Tip(text.to_owned()),
        };
        let rule = |c: &Condition| orders.rules.get(&c.rule);
        // Minutes left of an open order, less than one if the time is over.
        let minutes = |t: &Task| {
            let n = timed(orders.rows.get(&t.id)?, orders)?;
            let left = self.seconds(t.values[n], t.since);
            Some(match left {
                ..1 => -1,
                _ => left % 86_400 / 60,
            })
        };
        let standing = |t: &Task| match t.result {
            _ if orders.rows.get(&t.id).is_some_and(|r| r.important) => IMPORTANT,
            2 => FAILED,
            1 => DONE,
            _ if minutes(t).is_some_and(|m| m < 4) => SOON,
            _ => WHITE,
        };

        let shown = self.shown(orders);
        let (bar, field) = match full {
            true => ([364, 21, 380, base - 196], [13, 21, 362, base - 196]),
            false => ([115, 19, 131, 179], [8, 19, 114, 179]),
        };
        let view = match full {
            true => ((bar[3] - bar[1] - 4) / 14).clamp(5, 20) as usize,
            false => 11,
        };
        let mut top = window.scrolled(SCROLL);
        if let Some(at) = shown.iter().position(|t| t.id == self.chosen)
            && self.follow
        {
            top = top.min(at).max((at + 1).saturating_sub(view));
        }
        top = top.min(shown.len().saturating_sub(view));

        let mut art = vec![Art::Dark(field)];
        let mut controls = vec![caption(SIZE, w, 0, false), caption(LOCK, w, 1, false)];
        let (x, right, mark, result) = match full {
            true => (15, 361, 28, 336),
            false => (11, 115, 24, 90),
        };
        for (n, task) in (0..).zip(shown.iter().skip(top).take(view)) {
            let Some(row) = orders.rows.get(&task.id) else {
                continue;
            };
            let y = if full { 25 } else { 24 } + 14 * i32::from(n);
            let mut color = standing(task);
            if task.fresh && task.result < 1 && color != IMPORTANT {
                color = NEW;
            }
            if task.id == self.chosen {
                art.push(Art::Fill([x - 1, y - 1, right, y + 13], CHOSEN));
            }
            let text = format!("{:02}\u{3000}{}", task.number, row.name);
            let text = painter.small.cut(&text, result - x).to_owned();
            art.push(line((x, y), text, color));
            if timed(row, orders).is_some() {
                let clock = Sprite(Sheet::Part40, [163, 93, 12, 12]);
                art.push(Art::Sprite(clock, (mark, y)));
            }
            if task.result > 0 {
                let key = format!("LIST_RESULT{}", task.result - 1);
                art.push(line((result, y), word(&key).to_owned(), color));
            }
            controls.push(Control {
                id: ROW + n,
                rect: [x, y, right, y + 14],
                kind: Kind::Slot(Slot {
                    item: Some(task.id),
                    tip: row.name.clone(),
                    ..Default::default()
                }),
            });
        }
        controls.push(scroll(SCROLL, bar, shown.len(), view, top));

        // The details.
        let (left, mut y, step) = match full {
            true => (18, base - 145, 14),
            false => (140, 46, 12),
        };
        if full {
            art.push(line((27, base - 191), word("FILTERTAG").to_owned(), BROWN));
            controls.push(Control {
                id: FINISHED,
                rect: [51, base - 191, 63, base - 179],
                kind: Kind::Check(self.finished),
            });
            for (id, x, v, looks) in [
                (BY_NUMBER, 80, 305, [0, 11, 1, 10, 0]),
                (BY_TIME, 182, 343, [0, 11, 1, 10, 0]),
            ] {
                let button = Control::button(id, [x, base - 194, 90, 19], Sheet::Back, (251, v));
                controls.push(button.looks(looks));
            }
            art.push(Art::Dark([11, base - 167, 380, base - 17]));
        } else {
            art.push(Art::Dark([136, 19, 233, 179]));
        }
        let task = self.tasks.iter().find(|t| t.id == self.chosen);
        let chosen = task.and_then(|t| Some((t, orders.rows.get(&t.id)?)));
        let head = if full { (15, base - 163) } else { (140, 24) };
        if full {
            // Folded 48, open 88 (`0x6065e0`).
            let from = if self.fold { 88 } else { 48 };
            let at = [365, base - 15, 10, 10];
            let button = Control::button(FOLD, at, Sheet::Buttons, (from, 240));
            controls.push(button.across().looks([0, 1, 0, 2, 0]));
        }
        if full && self.fold {
            art.push(Art::Dark([14, h - 78, 377, h - 6]));
            let help = chosen.map_or("", |(_, row)| &row.help);
            for (n, text) in (0..5).zip(wrap(help, 354, &painter.small)) {
                art.push(line((17, h - 76 + 13 * n), text, WHITE));
            }
        }
        let Some((task, row)) = chosen else {
            art.push(line(head, word("DETAIL_TAG").to_owned(), WHITE));
            art.push(line((left, y), word("DETAIL0").to_owned(), WHITE));
            window.art = art;
            window.refill(controls);
            return;
        };
        let name = format!("{}{:02}", word("DETAIL_TAG"), task.number);
        let name = match full {
            true => format!("{name}\u{3000}{}", row.name),
            false => name,
        };
        art.push(line(
            head,
            painter.small.cut(&name, 336).to_owned(),
            standing(task),
        ));
        let mut before = None;
        for (n, condition) in row.conditions.iter().enumerate() {
            let rule = rule(condition);
            let met = task.met[n] > 0;
            let open = !met && task.result < 1;
            let lit = if condition.failure { FAILED } else { DONE };
            let (heading, color) = match self.clock {
                Clock::Unknown => (NO_TIME, NO_TIME),
                _ => (lit, if met { lit } else { WHITE }),
            };
            // Only the first of those that belong together has a heading.
            if row.any || before != Some(condition.failure) {
                let key = match full {
                    true => format!("DETAIL{}", u8::from(condition.failure)),
                    false => format!("DETAIL_MINI_TAG{n}"),
                };
                if full {
                    let dots = Sprite(Sheet::Frames, [16, 84, 16, 16]);
                    art.push(Art::Stretch(dots, [11, y - 2, 380, y + 14]));
                }
                art.push(line((left, y), word(&key).to_owned(), heading));
            }
            before = Some(condition.failure);
            let text = match !row.any && met && task.result < 1 {
                true => word("DETAIL_RESULT"),
                false => &condition.text,
            };
            let width = if full { 300 } else { 60 };
            let short = painter.small.cut(text, width).to_owned();
            art.push(line((left, y + step), short, color));
            controls.push(tip([left, y, width, 3 * step], &condition.text));
            let kills = rule.map_or(0, |r| r.kills);
            let rest = if !open {
                None
            } else if kills > 0 {
                // What the server sends is what is done.
                let value = task.values[n];
                let done = if full { value.max(0) } else { value };
                let key = if full {
                    "DETAIL_ENEMY"
                } else {
                    "DETAIL_MINI_PARAM0"
                };
                Some(word(key).replace("%d", &(kills - done).to_string()))
            } else {
                minutes(task)
                    .filter(|_| timed(row, orders) == Some(n))
                    .map(|m| match m {
                        ..0 => String::new(),
                        0 => word("DETAIL_MINI_PARAM1_LAST").to_owned(),
                        _ if full => word("DETAIL_TIME").replace("%d", &m.to_string()),
                        _ => word("DETAIL_MINI_PARAM1").replace("%2d", &format!("{m:2}")),
                    })
            };
            if let Some(rest) = rest {
                let rest = painter.small.cut(&rest, width).to_owned();
                art.push(line((left, y + 2 * step), rest, color));
            }
            if open && condition.icon >= 0 && self.clock == Clock::Runs {
                let at = match full {
                    true => [334, base - 140 + 42 * n as i32, 32, 32],
                    false => [196, 50 + 40 * n as i32, 32, 32],
                };
                // TODO: under the mouse it has the look of a pressed one, take that of `winparts_40` 170,34 when a
                // button can have looks of two sheets.
                let button = Control::button(MAPS + n as u16, at, Sheet::Places, (48, 80));
                controls.push(button.looks([0, 1, 1, 1, 2]));
            }
            y += if full { 42 } else { 43 };
        }
        window.art = art;
        window.refill(controls);
        self.follow = false;
    }

    fn draw_result(&self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let words = |key: &str, y| {
            let lines = wrap(texts.get(key), 108, &painter.small);
            let lines = (0..).zip(lines);
            let line =
                move |(n, text)| Art::Text(Font::Small, (293, y + 12 * n), text, BROWN, false);
            lines.map(line).collect::<Vec<_>>()
        };
        let picture = |from: (i32, i32)| {
            let picture = Sprite(Sheet::Back, [from.0, from.1, 251, 81]);
            Art::Sprite(picture, (15, 35))
        };
        if let Some(window) = desktop.window(RECOVERED) {
            window.art = words("GAME_SMSG_OADWAR_RECOVERSTR", 48);
            window.art.push(picture((0, 305)));
            window.refill(vec![cross(435)]);
        }
        let (Some(outcome), Some(window)) = (self.outcome, desktop.window(RESULT)) else {
            return;
        };
        let offence = outcome.kind == 3;
        let (key, pictures) = match offence {
            true => (
                "OFFWAR",
                [(251, 0), (0, 81), (0, 162), (251, 162)].as_slice(),
            ),
            false => ("DEFWAR", [(0, 0), (251, 81)].as_slice()),
        };
        let mut art = words(&format!("GAME_SMSG_{key}_RESULTSTR"), 30);
        art.extend(pictures.get(usize::from(outcome.won)).map(|&p| picture(p)));
        for (label, value, y) in [
            (Sprite(Sheet::Labels2, [180, 240, 18, 12]), outcome.cp, 74),
            (Sprite(Sheet::Labels, [216, 120, 24, 12]), outcome.exp, 94),
            (
                Sprite(Sheet::Labels, [216, 132, 39, 12]),
                outcome.job_exp,
                114,
            ),
        ] {
            art.push(Art::Sprite(label, (285, y)));
            art.push(Art::Sprite(blue_digit(11), (340, y)));
            art.push(Art::Light([348, y - 2, 420, y + 14]));
            let digit = if value == 0 { brown_digit } else { blue_digit };
            for (n, c) in (0..).zip(value.max(0).to_string().bytes().rev()) {
                art.push(Art::Sprite(digit(i32::from(c - b'0')), (408 - 6 * n, y)));
            }
        }
        window.art = art;
        window.refill(vec![cross(435)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const MAP: u32 = 12_021_001;

    fn order(id: u32, met: [i8; 3]) -> Order {
        Order { number: 1, id, met }
    }

    fn open() -> (Orders, Texts, Desktop) {
        let data = Path::new("../../data");
        let mut archive = Archive::open(&data.join("xls/table")).unwrap();
        let desktop = Desktop::default();
        let orders = Orders::open(&mut archive).unwrap();
        (orders, Texts::open(data).unwrap(), desktop)
    }

    #[test]
    fn an_order_is_decided() {
        let condition = |failure| Condition {
            failure,
            rule: 1,
            text: String::new(),
            icon: -1,
            marks: Vec::new(),
        };
        let row = |any, kinds: &[bool]| Row {
            name: String::new(),
            help: String::new(),
            appears: [-1; 3],
            effects: Default::default(),
            any,
            conditions: kinds.iter().map(|&k| condition(k)).collect(),
            important: false,
        };
        let one = row(true, &[true, false]);
        assert_eq!(
            [[0, 0, 0], [-1, 1, 0], [2, 1, 0], [0, 0, 1]].map(|m| one.decided(&m)),
            [0, 1, 2, 0]
        );
        let all = row(false, &[false, false, true]);
        assert_eq!(
            [[1, 0, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1]].map(|m| all.decided(&m)),
            [0, 1, 2, 2]
        );
        assert_eq!(
            [[1, 0, 1], [1, 1, 2]].map(|m| all.decided_there(&m)),
            [0, 2]
        );
        assert_eq!(one.decided_there(&[-1, 1, 0]), 0);
    }

    #[test]
    fn a_war() {
        let (orders, texts, mut desktop) = open();
        assert!(orders.rows.len() > 800 && orders.rules.len() > 3000);
        let mut war = Defence::default();
        let about = (&orders, &texts);
        let mut hear = |war: &mut Defence, news| war.hear(news, MAP, &mut desktop, about);
        let held = |map, percent| War::Held { map, percent };
        hear(&mut war, held(0, 0));
        hear(&mut war, held(MAP, 100));
        // The music of most of a war is that of its map.
        assert_eq!(war.music(), None);
        hear(&mut war, held(MAP, 29));
        assert_eq!((war.music(), war.music()), (Some(1090), None));
        hear(&mut war, War::Left(1800));

        // Ten minutes, or half of the points of somebody.
        let list = vec![(order(10_000_015, [0; 3]), [-1, 0, 0])];
        assert_eq!(hear(&mut war, War::Orders(list)), Vec::<String>::new());
        assert_eq!(war.tasks[0].values[0], 600);
        let met = |met| War::Order {
            map: MAP,
            order: order(10_000_015, met),
        };
        hear(&mut war, met([-1, 2, -1]));
        assert_eq!((war.tasks[0].result, war.shown(&orders).len()), (2, 0));
        war.finished = true;
        assert_eq!(war.shown(&orders).len(), 1);

        // Enemies: what is told is what is done.
        let killing = |r: &&Row| orders.rules.get(&r.conditions[0].rule);
        let mut rows = orders.rows.iter().filter(|(_, r)| !r.conditions.is_empty());
        let found = rows
            .find(|(_, r)| timed(r, &orders).is_none() && killing(r).is_some_and(|r| r.kills > 2));
        let id = *found.unwrap().0;
        hear(&mut war, War::Orders(vec![(order(id, [0; 3]), [1, 0, 0])]));
        hear(
            &mut war,
            War::Counts(vec![(id, 2, 0), (id, 9, 200), (0, 0, 0)]),
        );
        assert_eq!(war.tasks[1].values[0], 2);
        // The arrows go the way of the list: the one with a time is the first here.
        for task in &mut war.tasks {
            (task.result, task.number) = (0, i8::from(task.id == 10_000_015) + 1);
        }
        war.by_time = true;
        war.choose(10_000_015);
        desktop.show(ORDERS);
        war.pressed = Some(NamedKey::ArrowDown);
        war.update(MAP, (0, 0), &mut desktop, &orders);
        assert_eq!(war.chosen, id);

        // On another map nothing of it is left.
        war.update(1, (0, 0), &mut desktop, &orders);
        assert!(war.tasks.is_empty() && desktop.window(ORDERS).is_none());
    }

    #[test]
    fn areas_are_told_every_five_seconds() {
        let (orders, texts, mut desktop) = open();
        let mut war = Defence::default();
        let about = (&orders, &texts);
        let areas = |r: &Row| orders.rules.get(&r.appears[0]).map(|r| r.appears);
        let mut rows = orders.rows.iter();
        let (&id, row) = rows
            .find(|(_, r)| areas(r).is_some_and(|a| a[2] > a[0]))
            .unwrap();
        let area = areas(row).unwrap();
        let mut waiting = order(id, [0; 3]);
        waiting.number = -1;
        war.hear(
            War::Orders(vec![(waiting, [0; 3])]),
            MAP,
            &mut desktop,
            about,
        );
        let mut at = |war: &mut Defence, x, y| war.update(MAP, (x, y), &mut desktop, &orders);
        assert_eq!(at(&mut war, area[2], area[3]), []);
        (war.clock, war.left) = (Clock::Runs, (100, Instant::now()));
        assert_eq!(at(&mut war, area[2] + 1, area[3]), []);
        assert_eq!(at(&mut war, area[2], area[3]), [(id, 0, 0)]);
        assert_eq!(at(&mut war, area[2], area[3]), []);
        assert!(war.shown(&orders).is_empty());
    }
}
