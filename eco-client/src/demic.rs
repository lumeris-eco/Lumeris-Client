//! The panel of a DEM, on whose cells chips are laid that give values and skills.
//!
//! From eco.exe: the window `0x6a5e50` and `0x6a6440`, buttons `0x6a87f0`, drawing `0x6a9240` and `0x6a9f70`, taking `0x6aa420` and
//! letting go `0x6aaec0`, laying a chip `0x6a5200`, limits `0x6a4e00` and `0x6a4f40`, answers `0x6aba50`, tables `0x93bfc0`.
//!
//! TODO: without the effects of a second on the cells (644, 6a7 to 6ab) and the sound of a cell, add them once windows
//! can show effects. ESTIMATE does nothing: eco.exe refuses the answer that Lumeris gives.

use crate::actor::Loader;
use crate::bag::Bag;
use crate::dem_ui::{Backs, DOWN, SIZE, UP, chooser, open, turn};
use crate::info::Texts;
use crate::look::{Tables, cell, number};
use crate::stock::{Deed, Icon, Purpose, Stock};
use crate::text::Text;
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite,
    caption, digits, inside, question, text, white_digit,
};
use crate::values::Own;
use eco_assets::ssp::Skills;
use eco_protocol::dem::{self as wire, CELLS, Dem};
use eco_protocol::item::IDENTIFIED;
use std::collections::HashMap;
use std::io::Result;

pub const WINDOW: u16 = 0x1BBC;
/// The questions. Not a number of the original, which has one for each.
pub const ASK: u16 = 0x1BC0;

const CHANGE: u16 = 0x1B5B;
const ENTER: u16 = 0x1B5C;
const CLEAR: u16 = 0x1B5D;
const ESTIMATE: u16 = 0x1B5E;
const LAST: u16 = 0x1B5F;
const NEXT: u16 = 0x1B60;
const ALPHA: u16 = 0x1B86;
const BETA: u16 = 0x1B87;
/// These are not numbers of the original.
const CHIPS: u16 = 0x1B68;
const SKILLS: u16 = 0x1B69;
const ROW: u16 = 0x1C00;
const BOARD: u16 = 0x1C10;

const ROWS: usize = 3;
const SKILL_ROWS: usize = 9;
/// Normal pages. After them come alpha and beta.
const NORMAL: usize = 6;
/// Stands for a cell of an engage task among the chips.
const ENGAGE: u16 = 10000;
/// Marks an item of the board, to tell a cell from a chip of the list.
const ON_BOARD: u32 = 1 << 31;
/// Seconds after which an answer is not waited for any more. The original waits without an end.
const PATIENCE: f32 = 5.0;
const WHITE: u32 = 0xFFFF_FFFF;

/// Types of the chips in each category (`0xca35f4`).
const CATEGORIES: [u8; 11] = [10, 11, 12, 13, 14, 15, 20, 21, 22, 23, 30];

/// The cell that opens with each point of the cost limit (`0xca3540`): square after square.
fn order(k: usize) -> usize {
    let ring = k.isqrt();
    let step = k - ring * ring;
    if step <= ring {
        ring + 9 * step
    } else {
        9 * ring + 2 * ring - step
    }
}

struct Chip {
    item: u32,
    name: String,
    about: String,
    kind: u8,
    icon: String,
    /// While it is dragged.
    whole: String,
    /// Of its cells, without the shape.
    cell: u32,
    model: u32,
    level: u32,
    /// What a chip of the kind 30 becomes next to an engage task.
    better: u16,
    stack: i32,
    /// STR DEX INT VIT AGI MAG.
    values: [i32; 6],
    skills: [u16; 3],
}

impl Chip {
    fn skill(&self) -> bool {
        (20..24).contains(&self.kind)
    }
}

/// Cells of a shape from its middle, with the number of each one's border.
type Model = Vec<((i32, i32), u32)>;

pub struct Chips {
    chips: HashMap<u16, Chip>,
    /// Which chip an item is.
    items: HashMap<u32, u16>,
    models: HashMap<u32, Model>,
    /// How many more chips each further level needs.
    layers: HashMap<i32, Vec<u16>>,
}

impl Chips {
    pub fn open(table: &mut dyn FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let signed = |r: &[String], i| cell(r, i).parse().unwrap_or(0);
        let mut chips = HashMap::new();
        for r in table("demic_chip.csv")? {
            let chip = Chip {
                item: number(&r, 1),
                name: cell(&r, 2).to_owned(),
                about: cell(&r, 23).to_owned(),
                kind: number(&r, 3) as u8,
                icon: format!("{}_icon.png", cell(&r, 4)),
                whole: format!("{}.png", cell(&r, 5)),
                cell: number(&r, 6),
                model: number(&r, 7),
                level: number(&r, 8),
                better: number(&r, 9) as u16,
                stack: signed(&r, 10),
                values: [14, 17, 19, 16, 18, 15].map(|i| signed(&r, i)),
                skills: [20, 21, 22].map(|i| number(&r, i) as u16),
            };
            chips.insert(number(&r, 0) as u16, chip);
        }
        let mut models = HashMap::new();
        let rows = table("demic_chip_model.csv")?;
        for (at, head) in rows
            .iter()
            .enumerate()
            .filter(|(_, r)| cell(r, 0) == "model")
        {
            let grid = rows.iter().skip(at + 1).take(9).zip(0..);
            let cells: Vec<_> = grid
                .flat_map(|(r, y)| (0..9).map(move |x| ((x, y), number(r, x as usize))))
                .filter(|(_, n)| *n > 0)
                .collect();
            if let Some(&((cx, cy), _)) = cells.iter().find(|(_, n)| *n > 100) {
                let from_middle = cells.iter().map(|((x, y), n)| ((x - cx, y - cy), n % 100));
                models.insert(number(head, 1), from_middle.collect());
            }
        }
        let layers = table("demic_chip_layer.csv")?.into_iter();
        let layers = layers.filter(|r| !cell(r, 0).is_empty());
        Ok(Self {
            items: chips.iter().map(|(id, c)| (c.item, *id)).collect(),
            chips,
            models,
            layers: layers
                .map(|r| {
                    (
                        signed(&r, 0),
                        (1..10).map(|i| number(&r, i) as u16).collect(),
                    )
                })
                .collect(),
        })
    }

    /// The cells of a chip with its middle there, if all are on the board.
    fn cells(&self, chip: u16, at: usize) -> Option<Vec<(usize, u32)>> {
        let model = self.models.get(&self.chips.get(&chip)?.model)?;
        let (x, y) = (at as i32 % 9, at as i32 / 9);
        let on_board = |&((dx, dy), n): &((i32, i32), u32)| {
            let (x, y) = (x + dx, y + dy);
            let on = (0..9).contains(&x) && (0..9).contains(&y);
            on.then_some(((x + 9 * y) as usize, n))
        };
        model.iter().map(on_board).collect()
    }

    /// Levels that so many chips on each other add, how many more there are, and how many the next one needs.
    fn steps(&self, chip: u16, count: u16) -> (u16, u16, u16) {
        let layer = self
            .chips
            .get(&chip)
            .and_then(|c| self.layers.get(&c.stack));
        let (mut level, mut rest) = (0, count.saturating_sub(1));
        for &next in layer.into_iter().flatten() {
            if rest < next {
                return (level, rest, next);
            }
            (level, rest) = (level + 1, rest - next);
        }
        (level, rest, 0)
    }
}

#[derive(Clone, Copy)]
struct Laid {
    chip: u16,
    count: u16,
    /// Where its middle is.
    at: usize,
}

#[derive(Default)]
struct Page {
    laid: Vec<Laid>,
    engage: Vec<usize>,
}

/// What comes after the page is as it should be.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Close,
    Turn(bool),
    Extra(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Change,
    /// The page is not paid for any more, but still has chips.
    Expired,
    Fix(Option<After>),
    Clear,
}

#[derive(Default)]
pub struct Demic {
    limit: usize,
    paid: [bool; 2],
    pages: [Page; NORMAL + 2],
    /// Chips that are not on the board. The bag does not change it while the window is open (`0x6ad920`).
    list: Vec<(u16, u16)>,
    page: usize,
    /// The page to go back to from alpha and beta.
    normal: usize,
    last: usize,
    category: usize,
    edits: bool,
    ask: Option<Ask>,
    after: Option<After>,
    waits: Option<f32>,
    /// Where the question how many is about.
    stacks: usize,
    /// Of the cells that count double.
    glow: i32,
    brighter: bool,
    ticks: f32,
    /// For a message box.
    pub said: Option<String>,
}

impl Demic {
    pub fn hear(
        &mut self,
        news: &Dem,
        bag: &Bag,
        desktop: &mut Desktop,
        (tables, texts): (&Tables, &Texts),
    ) -> Vec<Deed> {
        match news {
            Dem::Panel { cl, paid } => {
                let limit = (*cl).clamp(0, (NORMAL * CELLS) as i32) as usize;
                (*self, self.limit, self.paid) = (Self::default(), limit, *paid);
                for item in bag.items.iter().filter(|i| i.flags & IDENTIFIED != 0) {
                    if let Some(&chip) = tables.demic.items.get(&item.kind) {
                        self.put_back(chip, item.count);
                    }
                }
            }
            Dem::Page { page, cells } => {
                let number = usize::from(*page);
                let Some(page) = self.pages.get_mut(number) else {
                    return Vec::new();
                };
                *page = Page::default();
                for (at, &(chip, count)) in cells.iter().enumerate().take(CELLS) {
                    match chip {
                        0 => {}
                        ENGAGE => page.engage.push(at),
                        _ => page.laid.push(Laid {
                            chip,
                            count: count.max(1),
                            at,
                        }),
                    }
                }
                if number < NORMAL {
                    self.last = self.last.max(number);
                }
            }
            Dem::PanelOpens => open(WINDOW, "GAME_DEMIC_TITLE", desktop, texts),
            Dem::Edits {
                page,
                result,
                engaged,
            } => {
                self.waits = None;
                if *result < 0 {
                    return self.error("RESET", *result, texts);
                }
                self.edits = true;
                // If the answer was late, the player may have turned the page.
                if usize::from(*page) < self.pages.len() {
                    self.page = (*page).into();
                }
                // Without the new cells of the tasks, which the original does not read, chips on them would be lost.
                if !engaged.is_empty() {
                    let page = &mut self.pages[self.page];
                    page.engage = engaged.iter().map(|c| usize::from(*c)).collect();
                    let on_task = |l: &Laid| {
                        let cells = tables.demic.cells(l.chip, l.at).unwrap_or_default();
                        cells.iter().any(|(c, _)| page.engage.contains(c))
                    };
                    let (off, laid) = page.laid.iter().partition(|l| on_task(l));
                    page.laid = laid;
                    let off: Vec<Laid> = off;
                    off.iter().for_each(|l| self.put_back(l.chip, l.count));
                }
            }
            Dem::Fixed { result, .. } => {
                self.waits = None;
                let after = self.after.take();
                if *result != 0 {
                    return self.error("LOCK", *result, texts);
                }
                self.edits = false;
                if let Some(after) = after {
                    return self.go(after, desktop).into_iter().collect();
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn error(&mut self, what: &str, result: i8, texts: &Texts) -> Vec<Deed> {
        let number = match (what, -i32::from(result)) {
            ("RESET", n @ 1..=3) | ("LOCK", n @ 1..=8) => n - 1,
            ("LOCK", 10) => 8,
            (_, n) => {
                self.said = Some((-n).to_string());
                return Vec::new();
            }
        };
        let key = format!("GAME_DEMIC_{what}_ERROR_{number}");
        vec![Deed::Line(texts.get(&key).to_owned())]
    }

    fn go(&mut self, after: After, desktop: &mut Desktop) -> Option<Deed> {
        match after {
            After::Close => return self.close(desktop),
            After::Turn(up) => self.page = turn(self.page, up, self.last + 1),
            After::Extra(page) if self.page == page => self.page = self.normal,
            After::Extra(page) => {
                if self.page < NORMAL {
                    self.normal = self.page;
                }
                self.page = page;
            }
        }
        None
    }

    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        desktop.close(ASK);
        (self.ask, self.waits, self.after) = (None, None, None);
        desktop.take(WINDOW)?;
        Some(Deed::Send(wire::PANEL_CLOSED.to_vec()))
    }

    fn put_back(&mut self, chip: u16, count: u16) {
        match self.list.iter_mut().find(|(c, _)| *c == chip) {
            Some((_, n)) => *n = n.saturating_add(count),
            None => self.list.push((chip, count)),
        }
    }

    fn take(&mut self, chip: u16, count: u16) {
        if let Some(at) = self.list.iter().position(|(c, _)| *c == chip) {
            self.list[at].1 = self.list[at].1.saturating_sub(count);
            if self.list[at].1 == 0 {
                self.list.remove(at);
            }
        }
    }

    fn clear(&mut self) {
        for laid in std::mem::take(&mut self.pages[self.page].laid) {
            self.put_back(laid.chip, laid.count);
        }
    }

    fn open_cell(&self, page: usize, at: usize) -> bool {
        match page.checked_sub(NORMAL) {
            Some(extra) => self.paid[extra],
            None => (0..CELLS).any(|k| order(k) == at && page * CELLS + k < self.limit),
        }
    }

    pub fn choose(&mut self, row: u32) {
        self.category = (row as usize).min(CATEGORIES.len() - 1);
    }

    pub fn names(texts: &Texts) -> Vec<(String, u32)> {
        let name = |n| texts.get(&format!("GAME_DEMIC_CHIP_LIST_{n}")).to_owned();
        (0..CATEGORIES.len() as u32).map(|n| (name(n), n)).collect()
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        texts: &Texts,
        text: &Text,
    ) -> Option<Deed> {
        if window == ASK {
            desktop.close(ASK);
            let ask = self.ask.take().filter(|_| control == OK)?;
            return self.answer(ask);
        }
        if self.waits.is_some() {
            return None;
        }
        let expired = self.page.checked_sub(NORMAL).is_some_and(|n| !self.paid[n])
            && !self.pages[self.page].laid.is_empty();
        let leave = match control {
            CLOSE => After::Close,
            LAST | NEXT => After::Turn(control == LAST),
            ALPHA | BETA => After::Extra(NORMAL + usize::from(control - ALPHA)),
            _ => {
                let (ask, key) = match control {
                    CHANGE if expired => (Ask::Expired, "PANEL_VCASH_ERROR"),
                    CHANGE => (Ask::Change, "PANEL_CHANGE_ERROR"),
                    ENTER => (Ask::Fix(None), "PANEL_LOCK_ERROR"),
                    CLEAR => (Ask::Clear, "PANEL_INIT_ERROR"),
                    UP | DOWN => {
                        self.category = turn(self.category, control == UP, CATEGORIES.len());
                        return None;
                    }
                    _ => return None,
                };
                self.ask(ask, key, desktop, texts, text);
                return None;
            }
        };
        if self.edits {
            self.ask(
                Ask::Fix(Some(leave)),
                "LOCK_PAGEM_MOVE",
                desktop,
                texts,
                text,
            );
            return None;
        }
        self.go(leave, desktop)
    }

    fn ask(&mut self, ask: Ask, key: &str, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        let line = texts.get(&format!("GAME_DEMIC_{key}"));
        desktop.open(question(ASK, line, text, desktop.size));
        self.ask = Some(ask);
    }

    fn answer(&mut self, ask: Ask) -> Option<Deed> {
        let packet = match ask {
            Ask::Clear => {
                self.clear();
                return None;
            }
            Ask::Change | Ask::Expired => {
                if ask == Ask::Expired {
                    self.clear();
                }
                wire::edit_page(self.page as u8)
            }
            Ask::Fix(after) => {
                self.after = after;
                let mut cells = [(0, 0); CELLS];
                for laid in &self.pages[self.page].laid {
                    cells[laid.at] = (laid.chip, laid.count);
                }
                wire::fix_page(self.page as u8, &cells)
            }
        };
        self.waits = Some(0.0);
        Some(Deed::Send(packet))
    }

    /// The chip on that cell of the page.
    fn on(&self, cell: usize, chips: &Chips) -> Option<Laid> {
        let covers = |l: &&Laid| {
            let cells = chips.cells(l.chip, l.at).unwrap_or_default();
            cells.iter().any(|(c, _)| *c == cell)
        };
        self.pages[self.page].laid.iter().find(covers).copied()
    }

    /// Whether the chip can have its middle there. `but`: where the one is that moves.
    fn fits(&self, chip: u16, at: usize, but: Option<usize>, chips: &Chips) -> bool {
        let free = |&(c, _): &(usize, u32)| {
            self.open_cell(self.page, c)
                && !self.pages[self.page].engage.contains(&c)
                && self.on(c, chips).is_none_or(|l| Some(l.at) == but)
        };
        chips
            .cells(chip, at)
            .is_some_and(|cells| cells.iter().all(free))
    }

    /// Why the chip may not be on the board (`0x6a4f40`, `0x6a4e00`).
    fn limit(&self, id: u16, level: u32, (tables, skills): (&Tables, &Skills)) -> Option<u8> {
        let chip = tables.demic.chips.get(&id)?;
        let laid = || self.pages.iter().flat_map(|p| &p.laid);
        let limits = laid().filter_map(|l| tables.demic.chips.get(&l.chip));
        match chip.kind {
            _ if chip.level > level => Some(3),
            10..=15 if laid().filter(|l| l.chip == id).count() > 9 => Some(0),
            20..=23 if self.skills(&tables.demic, skills).len() >= 40 => Some(4),
            30 if limits.filter(|c| c.kind == 30).count() > 0 => Some(2),
            _ => None,
        }
    }

    /// Lets go of a chip of the list over a cell. Gives how many can go on the same one there, if one has to say so.
    fn lay(
        &mut self,
        id: u16,
        at: usize,
        level: u32,
        alone: bool,
        (tables, skills, texts): (&Tables, &Skills, &Texts),
    ) -> Option<u16> {
        let chip = tables.demic.chips.get(&id)?;
        let have = self.list.iter().find(|(c, _)| *c == id)?.1;
        if let Some(why) = self.limit(id, level, (tables, skills)) {
            let key = format!("GAME_DEMIC_PANEL_IN_ERROR_{why}");
            self.said = Some(texts.get(&key).to_owned());
            return None;
        }
        let same = |l: &&mut Laid| l.at == at && l.chip == id && chip.skill();
        if let Some(laid) = self.pages[self.page].laid.iter_mut().find(same) {
            let most = skills.get(&(chip.skills[0], 1))?.most;
            let layer = tables.demic.layers.get(&chip.stack)?;
            let needed: u16 = layer.iter().take(usize::from(most).saturating_sub(1)).sum();
            let room = (needed + 1).saturating_sub(laid.count).min(have);
            if room > 1 && !alone {
                return Some(room);
            }
            if room > 0 {
                laid.count += 1;
                self.take(id, 1);
            }
        } else if self.fits(id, at, None, &tables.demic) {
            self.pages[self.page].laid.push(Laid {
                chip: id,
                count: 1,
                at,
            });
            self.take(id, 1);
        }
        None
    }

    /// So many more on the chip that the question was about.
    pub fn stack(&mut self, item: u32, count: u16, tables: &Tables) {
        let Some(&chip) = tables.demic.items.get(&item) else {
            return;
        };
        let at = self.stacks;
        let have = self
            .list
            .iter()
            .find(|(c, _)| *c == chip)
            .map_or(0, |l| l.1);
        let count = count.min(have);
        let laid = &mut self.pages[self.page].laid;
        if let Some(laid) = laid.iter_mut().find(|l| l.at == at && l.chip == chip) {
            laid.count += count;
            self.take(chip, count);
        }
    }

    /// Dragging, and two clicks on the board, which take a chip off. `alone`: Ctrl is held (`0x54e260` with 17), then a chip
    /// goes on another one without a question.
    pub fn mouse(
        &mut self,
        dt: f32,
        (level, alone): (u32, bool),
        desktop: &mut Desktop,
        stock: &mut Stock,
        (tables, skills, texts, text): (&Tables, &Skills, &Texts, &Text),
    ) -> Option<Deed> {
        self.waits = self.waits.map(|t| t + dt);
        if self.waits.is_some_and(|t| t > PATIENCE) {
            self.waits = None;
            // Whoever wants to leave can, answer or not.
            if self.after.take() == Some(After::Close) {
                return self.close(desktop);
            }
        }
        self.shine(dt);
        let twice = desktop.twice.take_if(|(window, _)| *window == WINDOW);
        let dropped = desktop.dropped.take_if(|d| d.from == WINDOW);
        if !self.edits || self.waits.is_some() {
            return None;
        }
        let held = |item: u32| (item & ON_BOARD != 0).then_some((item & !ON_BOARD) as usize);
        if let Some(at) = twice.and_then(|(_, item)| held(item)) {
            self.take_off(at);
            return None;
        }
        let dropped = dropped?;
        let onto = match dropped.to {
            Some((WINDOW, Some(to))) => to.checked_sub(BOARD).map(usize::from),
            _ => None,
        };
        let onto = onto.filter(|to| *to < CELLS);
        let [x, y] = desktop.window(WINDOW)?.at.into();
        let (x, y) = (desktop.cursor.0 - x, desktop.cursor.1 - y);
        match (held(dropped.item), onto) {
            (Some(from), Some(to)) => {
                let laid = self.pages[self.page].laid.iter().find(|l| l.at == from);
                let chip = laid?.chip;
                if self.fits(chip, to, Some(from), &tables.demic) {
                    let laid = &mut self.pages[self.page].laid;
                    laid.iter_mut().find(|l| l.at == from)?.at = to;
                }
            }
            // `0x6a8740`
            (Some(from), None) if inside([338, 90, 615, 290], (x, y)) => self.take_off(from),
            (None, Some(to)) => {
                let chip = dropped.item as u16;
                let room = self.lay(chip, to, level, alone, (tables, skills, texts))?;
                self.stacks = to;
                let item = tables.demic.chips.get(&chip)?.item;
                stock.ask_how_many(
                    (item, item, room, Purpose::Chips),
                    desktop,
                    tables,
                    texts,
                    text,
                );
            }
            _ => {}
        }
        None
    }

    fn take_off(&mut self, at: usize) {
        let laid = &mut self.pages[self.page].laid;
        if let Some(i) = laid.iter().position(|l| l.at == at) {
            let laid = laid.remove(i);
            self.put_back(laid.chip, laid.count);
        }
    }

    /// 3 up and down in each tick of the client, of which there are 30 in a second.
    fn shine(&mut self, dt: f32) {
        self.ticks = (self.ticks + dt * 30.0).min(30.0);
        while self.ticks >= 1.0 {
            self.ticks -= 1.0;
            self.glow = (self.glow + if self.brighter { 3 } else { -3 }).clamp(0, 127);
            if self.glow == 0 || self.glow == 127 {
                self.brighter = self.glow == 0;
            }
        }
    }

    /// A chip with a cell beside one of an engage task counts double (`0x6abf40`), if all its cells are open.
    fn doubled(&self, page: usize, laid: &Laid, chips: &Chips) -> bool {
        let beside = |a: usize, b: usize| (a % 9).abs_diff(b % 9) + (a / 9).abs_diff(b / 9) == 1;
        let cells = chips.cells(laid.chip, laid.at).unwrap_or_default();
        let tasks = &self.pages[page].engage;
        cells
            .iter()
            .any(|(c, _)| tasks.iter().any(|t| beside(*c, *t)))
            && cells.iter().all(|(c, _)| self.open_cell(page, *c))
    }

    fn all(&self) -> impl Iterator<Item = (usize, &Laid)> {
        let pages = self.pages.iter().enumerate();
        pages.flat_map(|(n, p)| p.laid.iter().map(move |l| (n, l)))
    }

    fn sums(&self, chips: &Chips) -> [i32; 6] {
        let mut sums = [0; 6];
        for (page, laid) in self.all() {
            if let Some(chip) = chips.chips.get(&laid.chip).filter(|c| c.kind < 20) {
                let times = 1 + i32::from(self.doubled(page, laid, chips));
                (0..6).for_each(|i| sums[i] += times * chip.values[i]);
            }
        }
        sums.map(|n| n.min(120))
    }

    /// What the chip of the kind 30 adds beside an engage task, and whether there is one.
    fn bonus(&self, level: u32, chips: &Chips) -> Option<[i32; 6]> {
        let limit = |(page, laid): (usize, &Laid)| {
            let chip = chips.chips.get(&laid.chip).filter(|c| c.kind == 30)?;
            self.doubled(page, laid, chips).then_some(chip)
        };
        let chip = self.all().find_map(limit)?;
        let better = chips.chips.get(&chip.better);
        let better = better.filter(|_| level >= chip.level);
        Some(better.map_or([0; 6], |c| c.values))
    }

    /// Skills of all chips with their levels, in the order in which they came.
    fn skills(&self, chips: &Chips, skills: &Skills) -> Vec<(u16, u16)> {
        let mut found: Vec<(u16, u16)> = Vec::new();
        for (page, laid) in self.all() {
            let Some(chip) = chips.chips.get(&laid.chip).filter(|c| c.skill()) else {
                continue;
            };
            let more = 1 + u16::from(self.doubled(page, laid, chips));
            for (i, &skill) in chip.skills.iter().enumerate().filter(|(_, s)| **s != 0) {
                // More of them on each other help the first skill only (`0x6adcd0`).
                let steps = if i == 0 {
                    chips.steps(laid.chip, laid.count).0
                } else {
                    0
                };
                match found.iter_mut().find(|(s, _)| *s == skill) {
                    Some((_, level)) => *level += more + steps,
                    None => found.push((skill, more + steps)),
                }
            }
        }
        for (skill, level) in &mut found {
            let most = skills.get(&(*skill, 1)).map_or(1, |s| s.most);
            *level = (*level).min(most.into());
        }
        found
    }

    /// Kind of the item that a place holds, for the window that describes it.
    pub fn item(&self, held: u32, tables: &Tables) -> Option<u32> {
        let chip = if held & ON_BOARD != 0 {
            let at = (held & !ON_BOARD) as usize;
            self.pages[self.page].laid.iter().find(|l| l.at == at)?.chip
        } else {
            held as u16
        };
        Some(tables.demic.chips.get(&chip)?.item)
    }

    pub fn prepare(
        &mut self,
        own: &Own,
        desktop: &mut Desktop,
        (backs, stock): (&mut Backs, &mut Stock),
        picture: &mut dyn FnMut(String) -> Icon,
        (tables, texts, skills, loader): (&Tables, &Texts, &Skills, &Loader),
        painter: &mut Painter,
    ) {
        let (cursor, carried) = (desktop.cursor, desktop.carried());
        let (under, pressed) = (desktop.under(), desktop.pressed());
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let chips = &tables.demic;
        let back = backs.art("demic", (1, 16), loader, painter);
        let mut art: Vec<_> = back.into_iter().collect();
        let painter = &*painter;
        let small = |[x, y, w, h]: [i32; 4], line: &str, color| {
            let line = painter.small.shorten(line, w);
            text(painter, [x, y, w, h], Font::Small, line, color, At::Left)
        };
        let mut whole = |name: String, (x, y): (i32, i32), color, art: &mut Vec<Art>| {
            if let Some((id, (w, h))) = picture(name) {
                art.push(Art::Picture(id, [x, y, x + w, y + h], [0, 0, w, h], color));
            }
        };
        let place = |cell: usize| (31 + 32 * (cell % 9) as i32, 72 + 32 * (cell / 9) as i32);
        // Always there for the right button, but only then can they be taken (`0x6aa420`).
        let edits = self.edits && self.waits.is_none();
        let held = carried.filter(|(window, _)| edits && *window == WINDOW);
        let held = held.map(|c| c.1);

        // The board.
        let page = &self.pages[self.page];
        let mut owners = [None; CELLS];
        for laid in page
            .laid
            .iter()
            .filter(|l| held != Some(l.at as u32 | ON_BOARD))
        {
            let Some(chip) = chips.chips.get(&laid.chip) else {
                continue;
            };
            let stacked = if laid.count > 1 { 100_000 } else { 0 };
            let doubled = self.doubled(self.page, laid, chips);
            for (cell, shape) in chips.cells(laid.chip, laid.at).unwrap_or_default() {
                let name = format!("{}.png", chip.cell + stacked + shape);
                whole(name, place(cell), WHITE, &mut art);
                if doubled {
                    let (x, y) = place(cell);
                    let glow = (self.glow as u32) << 24 | 0xFF_FFFF;
                    art.push(Art::Fill([x, y, x + 32, y + 32], glow));
                }
                owners[cell] = Some((laid, chip));
            }
        }
        for &cell in &page.engage {
            whole("10000000.png".into(), place(cell), WHITE, &mut art);
        }
        let board = (0..CELLS).map(|cell| {
            let (x, y) = place(cell);
            let owner = owners[cell];
            Control {
                id: BOARD + cell as u16,
                rect: [x, y, x + 32, y + 32],
                kind: Kind::Slot(Slot {
                    item: owner.map(|(l, _)| l.at as u32 | ON_BOARD),
                    tip: owner.map_or(String::new(), |(_, c)| c.name.clone()),
                    ..Slot::default()
                }),
            }
        });
        for cell in (0..CELLS).filter(|c| !self.open_cell(self.page, *c)) {
            let (x, y) = place(cell);
            art.push(Art::Fill([x, y, x + 32, y + 32], 0xC000_0000));
        }
        if !self.edits {
            whole("demic_frame.png".into(), (12, 68), WHITE, &mut art);
        }
        let bonus = self.bonus(own.levels.level, chips);
        if bonus.is_some() {
            let sprite = Sprite(Sheet::Part25, [144, 136, 108, 25]);
            art.push(Art::Sprite(sprite, (11, 39)));
        }

        // The buttons.
        let button = |id, rect, sheet, from| Control::button(id, rect, sheet, from);
        let mut controls = vec![
            caption(CLOSE, SIZE.0, 0, false),
            if self.edits {
                button(ENTER, [137, 378, 78, 36], Sheet::Part26, (100, 148))
            } else {
                button(CHANGE, [137, 378, 78, 36], Sheet::Part26, (178, 148))
            }
            .looks([0, 1, 0, 2, 0]),
            button(CLEAR, [218, 379, 53, 35], Sheet::Sort, (129, 0))
                .looks([0, 10, 0, 1, 11])
                .when(self.edits),
            button(ESTIMATE, [274, 379, 53, 35], Sheet::Part26, (130, 0))
                .looks([0, 10, 0, 1, 11])
                .when(self.edits),
        ];
        for (i, id, x, top) in [(0, ALPHA, 126, 70), (1, BETA, 174, 90)] {
            // The chosen one looks as if it could not be used, but it goes back.
            let rect = [x, 42, 46, 20];
            controls.push(match self.page == NORMAL + i {
                true => button(id, rect, Sheet::Part26, (130, top)).looks([0; 5]),
                false => {
                    button(id, rect, Sheet::Part26, (46 * i as i32, 132)).looks([0, 1, 0, 2, 0])
                }
            });
        }
        if self.page < NORMAL {
            for (id, x, u, other) in [(LAST, 231, 0, 130), (NEXT, 305, 32, 162)] {
                if pressed == Some((WINDOW, id)) {
                    // That look is in another picture.
                    art.push(Art::Sprite(
                        Sprite(Sheet::Part22, [other, 219, 16, 16]),
                        (x, 44),
                    ));
                }
                controls.push(
                    button(id, [x, 44, 16, 16], Sheet::Part23, (u, 240)).looks([0, 40, 0, 40, 0]),
                );
            }
            art.push(small(
                [256, 41, 20, 21],
                &(self.page + 1).to_string(),
                WHITE,
            ));
            art.push(small(
                [284, 41, 20, 21],
                &(self.last + 1).to_string(),
                WHITE,
            ));
        }

        // The chips that are left.
        controls.extend(chooser((338, 62), (594, 68)));
        let name = texts.get(&format!("GAME_DEMIC_CHIP_LIST_{}", self.category));
        art.push(small([357, 67, 236, 21], name, WHITE));
        let of_kind = |(id, count): &(u16, u16)| {
            let chip = chips.chips.get(id)?;
            (chip.kind == CATEGORIES[self.category]).then_some((*id, *count, chip))
        };
        let list: Vec<_> = self.list.iter().filter_map(of_kind).collect();
        let first = window.scrolled(CHIPS).min(list.len().saturating_sub(ROWS));
        controls.push(Control {
            id: CHIPS,
            rect: [595, 97, 611, 283],
            kind: Kind::Scroll {
                rows: list.len(),
                view: ROWS,
                first,
            },
        });
        for row in 0..ROWS {
            let y = 98 + 64 * row as i32;
            let Some((id, count, chip)) = list.get(first + row) else {
                let sprite = Sprite(Sheet::Part25, [0, 198, 249, 58]);
                art.push(Art::Sprite(sprite, (342, y - 1)));
                continue;
            };
            // For the question how many.
            stock.picture(chip.item, tables, loader);
            whole(chip.icon.clone(), (343, y), WHITE, &mut art);
            // Without a border, by the look of the lines behind them.
            art.push(small([398, y - 1, 186, 18], &chip.name, WHITE));
            art.push(small([398, y + 17, 184, 16], &chip.about, WHITE));
            let laid: u16 = self
                .all()
                .filter(|(_, l)| l.chip == *id)
                .map(|(_, l)| l.count)
                .sum();
            for (n, x) in [((*count).min(999), 125), (laid, 216)] {
                digits(&mut art, n.into(), 3, (343 + x, y + 40), white_digit);
            }
            controls.push(Control {
                id: ROW + row as u16,
                rect: [343, y, 399, y + 56],
                kind: Kind::Slot(Slot {
                    item: Some((*id).into()),
                    ..Slot::default()
                }),
            });
        }

        // What all of them give.
        let (sums, bonus) = (self.sums(chips), bonus.unwrap_or_default());
        for (i, y) in (0..6).zip((338..).step_by(14)) {
            let name = texts.get(&format!("GAME_DEMIC_CHIP_STATUS_{i}")).to_owned();
            art.push(text(
                painter,
                // Drawn as it is, not in a field, which has a border of 4.
                [336, y - 4, 22, 16],
                Font::Tiny,
                name,
                WHITE,
                At::Left,
            ));
            for (n, x) in [(sums[i], 359), (bonus[i], 383)] {
                digits(&mut art, n.max(0) as u64, 3, (x, y), white_digit);
            }
        }
        let known = self.skills(chips, skills);
        let first = window
            .scrolled(SKILLS)
            .min(known.len().saturating_sub(SKILL_ROWS));
        controls.push(Control {
            id: SKILLS,
            rect: [595, 332, 611, 422],
            kind: Kind::Scroll {
                rows: known.len(),
                view: SKILL_ROWS,
                first,
            },
        });
        let shown = known.iter().skip(first).take(SKILL_ROWS);
        for ((skill, level), y) in shown.zip((327..).step_by(10)) {
            let Some(skill) = skills.get(&(*skill, 1)) else {
                continue;
            };
            art.push(text(
                painter,
                [420, y, 134, 10],
                Font::Tiny,
                painter.font(Font::Tiny).shorten(&skill.name, 134),
                WHITE,
                At::Left,
            ));
            digits(&mut art, (*level).into(), 2, (558, y + 4), white_digit);
            art.push(text(
                painter,
                [572, y + 1, 10, 12],
                Font::Tiny,
                "/",
                WHITE,
                At::Left,
            ));
            digits(&mut art, skill.most.into(), 2, (574, y + 4), white_digit);
        }

        // The skill of the chip under the mouse, and how far its next level is.
        let cell = under.filter(|u| u.0 == WINDOW).and_then(|u| u.1);
        let cell = cell.and_then(|c| c.checked_sub(BOARD));
        let owner = cell.and_then(|c| owners.get(usize::from(c)).copied().flatten());
        art.push(Art::Sprite(
            Sprite(Sheet::Sort, [0, 189, 107, 15]),
            (13, 415),
        ));
        if let Some((laid, chip)) = owner.filter(|(_, c)| c.skill() && held.is_none()) {
            let skill = skills.get(&(chip.skills[0], 1));
            art.push(small(
                [7, 375, 124, 14],
                skill.map_or("", |s| &s.name),
                WHITE,
            ));
            let (level, rest, next) = chips.steps(laid.chip, laid.count);
            if next == 0 || skill.is_some_and(|s| level + 1 >= s.most.into()) {
                art.push(Art::Sprite(
                    Sprite(Sheet::Sort, [0, 204, 107, 15]),
                    (13, 415),
                ));
            } else {
                art.push(small([10, 390, 60, 14], &format!("{rest}/{next}"), WHITE));
                let far = 14 + 105 * i32::from(rest) / i32::from(next);
                let filled = Sprite(Sheet::Sort, [107, 189, 1, 15]);
                art.push(Art::Stretch(filled, [14, 415, far, 430]));
            }
        }
        controls.extend(board);

        // The one that is dragged hangs with its middle at the mouse.
        window.over.clear();
        let id = held.and_then(|h| match h & ON_BOARD {
            0 => Some(h as u16),
            _ => page
                .laid
                .iter()
                .find(|l| l.at as u32 | ON_BOARD == h)
                .map(|l| l.chip),
        });
        if let Some(chip) = id.and_then(|id| chips.chips.get(&id)) {
            let model = chips.models.get(&chip.model);
            let corner = |axis: fn(&(i32, i32)) -> i32| {
                let cells = model.into_iter().flatten();
                32 * cells.map(|(c, _)| axis(c)).min().unwrap_or(0) - 16
            };
            let (x, y) = (cursor.0 - window.at.0, cursor.1 - window.at.1);
            let at = (x + corner(|c| c.0), y + corner(|c| c.1));
            whole(chip.whole.clone(), at, WHITE, &mut window.over);
        }
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn at(x: usize, y: usize) -> usize {
        x + 9 * y
    }

    #[test]
    fn cells_open_in_squares() {
        let first: Vec<_> = (0..16).map(order).collect();
        assert_eq!(
            first,
            [0, 1, 10, 9, 2, 11, 20, 19, 18, 3, 12, 21, 30, 29, 28, 27]
        );
        assert_eq!((order(80), order(72), order(64)), (72, 80, 8));
        let demic = Demic {
            limit: CELLS + 2,
            paid: [false, true],
            ..Demic::default()
        };
        let open = |page| (0..CELLS).filter(|c| demic.open_cell(page, *c)).count();
        assert_eq!([0, 1, 2, 6, 7].map(open), [81, 2, 0, 0, 81]);
    }

    #[test]
    fn chips_on_the_board() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let ssp = std::fs::read(data.join("effect/effect.ssp")).unwrap();
        let skills = eco_assets::ssp::parse_skills(&ssp);
        let of = (&tables, &skills, &texts);
        let mut demic = Demic {
            limit: 81,
            ..Demic::default()
        };
        demic.put_back(1000, 12);
        // STR+1, on one cell.
        assert_eq!(demic.lay(1000, at(0, 0), 60, false, of), None);
        assert_eq!((demic.list[0].1, demic.sums(&tables.demic)[0]), (11, 1));
        // Not on another one, and beside a task it counts double.
        demic.lay(1000, at(0, 0), 60, false, of);
        assert_eq!(demic.pages[0].laid.len(), 1);
        demic.pages[0].engage.push(at(0, 1));
        demic.lay(1000, at(0, 1), 60, false, of);
        assert_eq!((demic.list[0].1, demic.sums(&tables.demic)[0]), (11, 2));
        for x in 1..9 {
            demic.lay(1000, at(x, 2), 60, false, of);
        }
        demic.lay(1000, at(0, 3), 60, false, of);
        assert_eq!(demic.said.take(), None);
        demic.lay(1000, at(0, 4), 60, false, of);
        assert_eq!(
            demic.said.as_deref(),
            Some(texts.get("GAME_DEMIC_PANEL_IN_ERROR_0"))
        );
        demic.clear();
        assert_eq!((demic.list[0].1, demic.sums(&tables.demic)), (12, [0; 6]));

        // Skills on each other: 2 more for the second level, 5 more for the third.
        let (id, chip) = tables
            .demic
            .chips
            .iter()
            .find(|(_, c)| {
                let skill = skills.get(&(c.skills[0], 1));
                c.skill() && c.stack == 0 && skill.is_some_and(|s| s.most == 3)
            })
            .unwrap();
        let steps = |n| tables.demic.steps(*id, n);
        assert_eq!(
            [1, 2, 3, 7, 8].map(steps),
            [(0, 0, 2), (0, 1, 2), (1, 0, 5), (1, 4, 5), (2, 0, 8)]
        );
        demic.put_back(*id, 20);
        let free = (0..CELLS)
            .find(|c| demic.fits(*id, *c, None, &tables.demic))
            .unwrap();
        demic.lay(*id, free, 200, false, of);
        assert_eq!(demic.lay(*id, free, 200, false, of), Some(7));
        demic.stacks = free;
        demic.stack(chip.item, 7, &tables);
        assert_eq!(demic.skills(&tables.demic, &skills)[0], (chip.skills[0], 3));
        assert_eq!(demic.lay(*id, free, 200, false, of), None);
        assert_eq!(demic.pages[0].laid[0].count, 8);
    }

    #[test]
    fn a_page_is_changed_and_fixed() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (bag, mut desktop) = (Bag::default(), Desktop::default());
        let mut demic = Demic::default();
        let mut hear =
            |demic: &mut Demic, news| demic.hear(&news, &bag, &mut desktop, (&tables, &texts));
        hear(
            &mut demic,
            Dem::Panel {
                cl: 9,
                paid: [false; 2],
            },
        );
        let mut cells = vec![(0, 0); CELLS];
        (cells[0], cells[1]) = ((1000, 1), (ENGAGE, 0));
        hear(&mut demic, Dem::Page { page: 0, cells });
        hear(&mut demic, Dem::PanelOpens);
        let packet = demic.answer(Ask::Change);
        assert!(matches!(packet, Some(Deed::Send(p)) if p == wire::edit_page(0)));
        // The new task is where the chip was, which goes back to the list.
        hear(
            &mut demic,
            Dem::Edits {
                page: 0,
                result: 0,
                engaged: vec![0],
            },
        );
        assert!(demic.edits && demic.pages[0].laid.is_empty());
        assert_eq!(
            (demic.list[0], &demic.pages[0].engage[..]),
            ((1000, 1), &[0][..])
        );
        // It closes once the server has the page.
        demic.answer(Ask::Fix(Some(After::Close)));
        let deeds = hear(&mut demic, Dem::Fixed { page: 0, result: 0 });
        assert!(matches!(&deeds[..], [Deed::Send(p)] if *p == wire::PANEL_CLOSED));
        let refused = Dem::Fixed {
            page: 0,
            result: -3,
        };
        let deeds = hear(&mut demic, refused);
        let why = texts.get("GAME_DEMIC_LOCK_ERROR_2");
        assert!(matches!(&deeds[..], [Deed::Line(line)] if line == why));
        // An answer that comes late is still about its page.
        let late = Dem::Edits {
            page: 7,
            result: 0,
            engaged: vec![],
        };
        hear(&mut demic, late);
        assert_eq!(demic.page, 7);
    }
}
