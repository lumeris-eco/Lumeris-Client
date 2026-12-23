//! The strip with seven buttons at the bottom of a map, and the lists that they open.
//!
//! From eco.exe: placing the strip `0x5dacf0`, `0x5dcce0` and `0x5db680`, folding it `0x5ddd10` and `0x5d9ba0`, the mark `0x5dc580`, lists `0x5da6f0`, `0x5daa10`, `0x5dc820` and `0x5dced0`,
//! which rows show `0x5daf30`, what they do `0x5dd370`.

use crate::info::Texts;
use crate::text::Text;
use crate::ui::{Art, Command, Control, Desktop, Kind, Sheet, Sprite, Window};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use std::io::Result;
use std::path::Path;
use std::rc::Rc;

pub const STRIP: u16 = 0x300C;
const TOGGLE: u16 = 0x300D;
const CATEGORY: u16 = 0x3016;
const LIST: u16 = 0x3025;
const SUBLIST: u16 = 0x3026;

const WIDTH: i32 = 1147;
const HALF: i32 = 573;
/// How far the strip may leave the screen before it changes sides.
const SPARE: i32 = 53;
const STEP: i32 = 65;
const ROW: i32 = 30;
const LINGER_SECONDS: f32 = 0.5;
const FOLD_SECONDS: f32 = 0.3;
const TURN_SECONDS: f32 = 0.15;

/// The window and the control under the mouse.
type Under = (u16, Option<u16>);

/// What a row does: its number in the client.
pub const STATUS: u16 = 0x00;
pub const SKILLS: u16 = 0x01;
pub const ITEMS: u16 = 0x02;
pub const EQUIPMENT: u16 = 0x03;
pub const FRIENDS: u16 = 0x04;
pub const QUEST: u16 = 0x05;
pub const MAIL: u16 = 0x06;
pub const ADVERTS: u16 = 0x07;
pub const EVENTS: u16 = 0x08;
pub const NOTE: u16 = 0x0E;
pub const OWN_SHOP: u16 = 0x10;
pub const PARTY: u16 = 0x11;
pub const RING: u16 = 0x12;
pub const MISSION: u16 = 0x16;
pub const AUTORUN: u16 = 0x17;
pub const WORLD_MAP: u16 = 0x19;
pub const STATE_ICONS: u16 = 0x2D;
pub const RECYCLING: u16 = 0x20;
pub const FACTIONS: u16 = 0x21;
pub const ALLOWED: u16 = 0x22;
pub const MACROS: u16 = 0x0A;
pub const OPTIONS: u16 = 0x0B;
/// Both are asked for with a word, as if the player had typed it.
pub const ECO_SHOP: u16 = 0x09;
pub const NC_SHOP: u16 = 0x2B;
pub const MINI_MAP: u16 = 0x18;
pub const LOG_OUT: u16 = 0x23;
pub const STAMPS: u16 = 0x28;
pub const MASTER: u16 = 0x14;
pub const PARTY_TALK: u16 = 0x15;
pub const RELEASE: u16 = 0x1E;
pub const ROOM: u16 = 0x29;
pub const CHANGE_FORM: u16 = 0x24;
/// Possession: an own item, to leave, to throw somebody out, and the catalogue.
pub const POSSESS: u16 = 0x1A;
pub const LEAVE: u16 = 0x1B;
pub const FREE: u16 = 0x1C;
pub const CATALOGUE: u16 = 0x1D;
const DAILY: Entry = Entry::Command(0x2E);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Command(u16),
    /// Opens another list.
    More(usize),
}

/// `shortcut_menu.csv`.
#[derive(Default)]
pub struct Rows {
    categories: [Vec<Entry>; 7],
    more: [Vec<Entry>; 3],
}

impl Rows {
    pub fn open(data: &Path) -> Result<Self> {
        let table = Archive::open(&data.join("xls/table"))?.read("shortcut_menu.csv")?;
        Ok(Self::new(&parse_table(&table.unwrap_or_default())))
    }

    fn new(table: &[Vec<String>]) -> Self {
        let mut rows = Self::default();
        for row in table {
            let entry = |text: &String| match text.strip_prefix('S') {
                Some(n) => Some(Entry::More(n.parse::<usize>().ok()?.checked_sub(1)?)),
                None => Some(Entry::Command(text.parse::<u16>().ok()?.checked_sub(1)?)),
            };
            let Some((first, rest)) = row.split_first() else {
                continue;
            };
            let place = match entry(first) {
                Some(Entry::More(n)) => rows.more.get_mut(n),
                _ => first
                    .parse()
                    .ok()
                    .and_then(|n: usize| rows.categories.get_mut(n)),
            };
            if let Some(place) = place {
                *place = rest.iter().filter_map(entry).collect();
            }
        }
        rows
    }
}

/// Sheet and corner of a button as it is, and with the mouse on it or its list open; where its word is.
const LOOKS: [[(Sheet, i32, i32); 3]; 7] = {
    use Sheet::{Digits as U1, Menu as U2};
    [
        [(U2, 0, 0), (U1, 120, 57), (U2, 180, 50)],
        [(U2, 50, 0), (U2, 100, 0), (U2, 180, 65)],
        [(U2, 150, 0), (U1, 170, 57), (U2, 180, 80)],
        [(U2, 200, 0), (U1, 0, 156), (U2, 180, 95)],
        [(U2, 0, 50), (U1, 50, 156), (U2, 180, 125)],
        [(U2, 50, 50), (U1, 0, 206), (U2, 180, 140)],
        [(U2, 100, 50), (U1, 50, 206), (U2, 180, 155)],
    ]
};

/// `spr.csv` from 0xcbe on.
fn icon(command: u16) -> Sprite {
    let (sheet, u, v) = match command {
        0..=2 => (Sheet::Menu, 30 * i32::from(command), 100),
        3 => (Sheet::Menu, 60, 100),
        4 => (Sheet::Menu, 30, 130),
        5 => (Sheet::Menu, 120, 160),
        6..=8 => (Sheet::Menu, 30 * i32::from(command - 5), 160),
        9 | 0x2B => (Sheet::Menu, 30, 220),
        10 | 11 | 0x22 => (Sheet::Menu, 120, 220),
        12 => (Sheet::Menu2, 0, 0),
        14 => (Sheet::Menu, 90, 190),
        15 => (Sheet::Menu, 150, 100),
        16 => (Sheet::Menu, 0, 130),
        17..=20 => (Sheet::Menu, 60 + 30 * i32::from(command - 17), 130),
        21 => (Sheet::Menu, 0, 160),
        22 => (Sheet::Menu, 150, 160),
        23..=25 => (Sheet::Menu, 30 * i32::from(command - 23), 190),
        26..=29 => (Sheet::Menu, 120 + 30 * i32::from(command - 26), 190),
        30 => (Sheet::Menu, 0, 220),
        31 => (Sheet::Menu, 60, 220),
        32 | 33 => (Sheet::Menu, 90, 220),
        35 => (Sheet::Menu, 150, 220),
        36 => (Sheet::Menu, 90, 100),
        40 => (Sheet::Menu, 180, 220),
        41 => (Sheet::Menu, 210, 220),
        42 => (Sheet::Menu, 150, 70),
        44 => (Sheet::Digits, 220, 96),
        45 => (Sheet::Menu, 0, 100),
        46 => (Sheet::Menu2, 30, 0),
        47 => (Sheet::Menu2, 114, 0),
        _ => (Sheet::Menu, 120, 100),
    };
    Sprite(sheet, [u, v, 30, 30])
}

fn more_icon(n: usize) -> Sprite {
    let (u, v) = [(90, 220), (120, 220), (120, 100)][n.min(2)];
    Sprite(Sheet::Menu, [u, v, 30, 30])
}

/// Where the strip is while it unfolds: its left end, how wide and how solid it is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Strip {
    left: i32,
    width: i32,
    alpha: f32,
}

impl Strip {
    fn new(folded: bool, right: bool) -> Self {
        let width = if folded { SPARE } else { HALF };
        Self {
            left: if right { HALF } else { HALF - width },
            width,
            alpha: if folded { 0.0 } else { 1.0 },
        }
    }
}

/// From where the strip moves, how long it takes and for how long it has.
struct Motion {
    from: Strip,
    seconds: f32,
    time: f32,
}

pub struct Menu {
    rows: Rc<Rows>,
    folded: bool,
    /// To the right of the round button instead of the left.
    right: bool,
    placed: bool,
    strip: Strip,
    motion: Option<Motion>,
    /// It folds to change to the other side.
    turning: bool,
    /// The dungeon of the day is still to be had, which a mark tells (`0x5de270`).
    pub daily: bool,
    mark: Pulse,
    /// The category that is open, and for how long the mouse has been away.
    open: Option<(usize, f32)>,
    /// The row whose own list is open.
    more: Option<usize>,
    /// Rows that do not show now.
    hidden: Vec<u16>,
}

/// How solid the mark is: a tenth more or less every 50 ms, between 0.1 and 1 (`0x5dcce0`).
struct Pulse {
    tenths: i32,
    rising: bool,
    time: f32,
}

impl Pulse {
    fn update(&mut self, dt: f32) {
        self.time += dt;
        if self.time < 0.05 {
            return;
        }
        self.time = 0.0;
        self.tenths += if self.rising { 1 } else { -1 };
        if self.tenths >= 10 || self.tenths <= 1 {
            self.rising = self.tenths <= 1;
        }
    }

    fn art(&self, at: (i32, i32)) -> Art {
        let color = ((self.tenths * 255 / 10) as u32) << 24 | 0xFF_FFFF;
        Art::Tint(Sprite(Sheet::Menu2, [60, 0, 24, 24]), at, color)
    }
}

impl Menu {
    pub fn new(rows: Rc<Rows>) -> Self {
        Self {
            rows,
            folded: false,
            right: false,
            placed: false,
            strip: Strip::new(false, false),
            motion: None,
            turning: false,
            daily: false,
            mark: Pulse {
                tenths: 10,
                rising: false,
                time: 0.0,
            },
            open: None,
            more: None,
            hidden: Vec::new(),
        }
    }

    pub fn window((width, height): (i32, i32)) -> Window {
        Window {
            id: STRIP,
            at: (width - WIDTH - 10, height - 110),
            size: (WIDTH, 100),
            bare: true,
            no_tabs: true,
            ..Default::default()
        }
    }

    /// Where the button of a category starts.
    fn place(&self, i: usize) -> i32 {
        let first = match self.right {
            true => self.strip.left + self.strip.width - SPARE - 7 * STEP + 8,
            false => self.strip.left + SPARE + 8,
        };
        first + STEP * i as i32
    }

    /// Whether the strip is wide enough for a button already (`0x5d9ba0`).
    fn seen(&self, i: usize) -> bool {
        let n = if self.right { 6 - i } else { i } as i32;
        match self.motion {
            Some(_) => self.strip.width >= STEP * (n + 1) + SPARE,
            None => !self.folded,
        }
    }

    /// `0x5de2b0`
    fn start(&mut self, seconds: f32) {
        self.motion = Some(Motion {
            from: self.strip,
            seconds,
            time: 0.0,
        });
    }

    fn slide(&mut self, dt: f32) {
        let Some(motion) = &mut self.motion else {
            return;
        };
        motion.time += dt;
        let to = Strip::new(self.folded || self.turning, self.right);
        if motion.time < motion.seconds {
            let from = motion.from;
            let part = 1.0 - 0.01_f32.powf(motion.time / motion.seconds) + 0.01;
            let along = |from: i32, to: i32| (part * (to - from) as f32 + from as f32) as i32;
            self.strip = Strip {
                left: along(from.left, to.left),
                width: along(from.width, to.width),
                alpha: (from.alpha + part * (to.alpha - from.alpha)).min(1.0),
            };
            return;
        }
        // `0x5da280`
        (self.strip, self.motion) = (to, None);
        if std::mem::take(&mut self.turning) {
            self.right = !self.right;
            self.strip = Strip::new(true, self.right);
            self.start(TURN_SECONDS);
        }
    }

    /// Changes sides at once if the strip would leave the screen.
    fn settle(&mut self, right: bool) {
        self.right = right;
        self.strip = Strip::new(self.folded, right);
    }

    /// Keeps the round button on the screen, and shows what is open. Just before it is drawn.
    pub fn prepare(&mut self, desktop: &mut Desktop) {
        let (width, height) = desktop.size;
        let lit = desktop.under();
        let Some(window) = desktop.window(STRIP) else {
            return;
        };
        let (left, top) = window.at;
        let left = left.min(width - HALF - 50).max(50 - HALF);
        // The button may not go into the uppermost 50 pixels.
        window.at = (left, top.min(height - 100).max(13));
        let outside = left <= -SPARE;
        let right = match self.right {
            false => outside && left + WIDTH < width + SPARE,
            true => left + WIDTH < width + SPARE,
        };
        if !std::mem::replace(&mut self.placed, true) {
            self.folded = desktop.places.folds.menu;
            self.settle(right);
        } else if right != self.right && !self.turning {
            if self.folded {
                self.settle(right);
            } else {
                self.turning = true;
                self.start(TURN_SECONDS);
            }
        }
        (desktop.places.folds.menu, desktop.places.folds.menu_right) = (self.folded, self.right);
        self.draw(desktop, lit);
        self.mark_row(desktop, lit);
    }

    fn draw(&self, desktop: &mut Desktop, lit: Option<Under>) {
        let Some(window) = desktop.window(STRIP) else {
            return;
        };
        let lit = lit.filter(|(id, _)| *id == STRIP);
        let lit = lit.and_then(|(_, control)| control);
        window.art.clear();
        window.over.clear();
        window.controls.clear();
        let round = [HALF - 50, 37, 100, 63];
        let mut control = Control::button(TOGGLE, round, Sheet::Title, (0, 33));
        if let Kind::Button { sprite, looks, .. } = &mut control.kind {
            // The look with the mouse on it stands beside the others.
            if lit == Some(TOGGLE) {
                *sprite = Sprite(Sheet::Title, [100, 33, 100, 63]);
                *looks = [0; 5];
            } else {
                *looks = [0, 0, 0, 1, 0];
            }
        }
        window.controls.push(control);
        if self.folded && self.daily {
            window.over.push(self.mark.art((HALF - 50, 37)));
        }
        let Strip { left, width, alpha } = self.strip;
        let end = left + width;
        window.handle = Some([left, 48, end, 76]);
        // `0x5dc680`
        let color = ((alpha * 255.0) as u32) << 24 | 0xFF_FFFF;
        let part = |u, w, x| Art::Tint(Sprite(Sheet::Title, [u, 0, w, 28]), (x, 48), color);
        let (cap, middle) = match self.right {
            false => (part(62, 53, left), left + SPARE..end),
            true => (part(180, 54, end - 54), left..end - 54),
        };
        window.art.push(cap);
        let tiles = middle.clone().step_by(65);
        let tiles = tiles.map(|x| part(115, (middle.end - x).min(65), x));
        window.art.extend(tiles);
        for (i, looks) in LOOKS.iter().enumerate().filter(|(i, _)| self.seen(*i)) {
            let [(sheet, u, v), bright, (words, wu, wv)] = *looks;
            let (id, x) = (CATEGORY + i as u16, self.place(i));
            let is_open = self.open.is_some_and(|(n, _)| n == i);
            let (sheet, u, v) = match is_open || lit == Some(id) {
                true => bright,
                false => (sheet, u, v),
            };
            let button = Control::button(id, [x, 8, 50, 50], sheet, (u, v));
            window.controls.push(button.looks([0; 5]));
            // `0x5dc580`
            let marked = self.rows.categories[i].contains(&DAILY);
            if marked && self.daily && !self.folded && !is_open {
                window.over.push(self.mark.art((x - 10, -2)));
            }
            let (y, h) = if i == 3 { (46, 30) } else { (53, 15) };
            let word = Sprite(words, [wu, wv, 63, h]);
            window.over.push(Art::Sprite(word, (x - 6, y)));
        }
    }

    /// The mark beside a row in the open list, while the mouse is not on it (`0x5dc820`).
    fn mark_row(&self, desktop: &mut Desktop, lit: Option<Under>) {
        let Some((open, _)) = self.open.filter(|_| self.daily) else {
            return;
        };
        // All rows before this one always show, see `shown`.
        let rows = &self.rows.categories[open];
        let row = rows.iter().position(|e| *e == DAILY);
        let Some((row, list)) = row.zip(desktop.window(LIST)) else {
            return;
        };
        list.over.clear();
        if lit != Some((LIST, Some(row as u16))) {
            let at = (-2, 3 + ROW * row as i32);
            list.over.push(self.mark.art(at));
        }
    }

    fn shown(entry: Entry, race: u32) -> bool {
        entry != Entry::Command(CHANGE_FORM) || race == 3
    }

    fn list(id: u16, entries: &[Entry], texts: &Texts, text: &Text) -> Window {
        let icons = id == LIST;
        let lines = entries.iter().map(|entry| match entry {
            Entry::Command(n) => texts.get(&format!("GAME_SHORTCUTMENU_POPUPMENU_{n}")),
            Entry::More(n) => texts.get(&format!("GAME_SHORTCUTMENU_SUBMENU_{n}")),
        });
        let lines: Vec<&str> = lines.collect();
        let widest = lines.iter().map(|line| text.width(line)).max().unwrap_or(0);
        let width = widest + 16 + if icons { 40 } else { 0 };
        let controls = entries
            .iter()
            .zip(lines)
            .zip(0..)
            .map(|((entry, line), i)| Control {
                id: i as u16,
                rect: [4, 8 + ROW * i, width - 4, 8 + ROW * (i + 1)],
                kind: Kind::Row {
                    icon: icons.then(|| match *entry {
                        Entry::Command(n) => icon(n),
                        Entry::More(n) => more_icon(n),
                    }),
                    text: line.to_owned(),
                    more: matches!(entry, Entry::More(_)),
                },
            });
        Window {
            id,
            size: (width, entries.len() as i32 * ROW + 16),
            plain: true,
            controls: controls.collect(),
            no_tabs: true,
            ..Default::default()
        }
    }

    /// Leaves these rows out. A list that is open stays as it is.
    pub fn hide(&mut self, rows: Vec<u16>) {
        if self.open.is_none() {
            self.hidden = rows;
        }
    }

    fn entries(&self, race: u32) -> Vec<Entry> {
        let rows = self.open.map(|(i, _)| &self.rows.categories[i]);
        let rows = rows.into_iter().flatten().copied();
        let hidden = |e: &Entry| matches!(e, Entry::Command(n) if self.hidden.contains(n));
        rows.filter(|&e| Self::shown(e, race) && !hidden(&e))
            .collect()
    }

    fn close(&mut self, desktop: &mut Desktop) {
        (self.open, self.more) = (None, None);
        desktop.close(LIST);
        desktop.close(SUBLIST);
    }

    /// Closes the lists once the mouse has been away from them, and opens those of the rows under it.
    pub fn update(
        &mut self,
        dt: f32,
        desktop: &mut Desktop,
        race: u32,
        texts: &Texts,
        text: &Text,
    ) {
        self.mark.update(dt);
        self.slide(dt);
        let Some((_, away)) = &mut self.open else {
            return;
        };
        let under = desktop.under();
        *away = match under {
            Some((LIST | SUBLIST, _)) => 0.0,
            _ => *away + dt,
        };
        if *away > LINGER_SECONDS {
            return self.close(desktop);
        }
        let Some((LIST, Some(row))) = under else {
            return;
        };
        let more = Some(usize::from(row));
        let Some(Entry::More(n)) = self.entries(race).get(usize::from(row)).copied() else {
            self.more = None;
            desktop.close(SUBLIST);
            return;
        };
        if self.more == more {
            return;
        }
        self.more = more;
        let mut window = Self::list(SUBLIST, &self.rows.more[n], texts, text);
        let Some(list) = desktop.window(LIST) else {
            return;
        };
        let ((x, y), (w, _)) = (list.at, list.size);
        let (own, height) = window.size;
        // To the right if there is room.
        window.at.0 = if x + w + own <= desktop.size.0 {
            x + w
        } else {
            x - own
        };
        // Its last row is beside the one that opened it.
        let top = y + ROW * i32::from(row) - (height - 16) + ROW;
        window.at.1 = if top < 21 {
            y + ROW * i32::from(row)
        } else {
            top
        };
        desktop.open(window);
    }

    /// Gives the number of what was chosen from the lists.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        race: u32,
        texts: &Texts,
        text: &Text,
    ) -> Option<u16> {
        let chosen = match (window, control) {
            (STRIP, TOGGLE) => {
                self.folded = !self.folded;
                self.turning = false;
                self.start(FOLD_SECONDS);
                self.close(desktop);
                desktop.leave();
                return None;
            }
            (STRIP, id) => {
                let i = usize::from(id - CATEGORY);
                let again = self.open.is_some_and(|(n, _)| n == i);
                self.close(desktop);
                desktop.leave();
                // This one has a single row that it stands for.
                if let [Entry::Command(only)] = self.rows.categories[i][..] {
                    return Some(only);
                }
                if again {
                    return None;
                }
                self.open = Some((i, 0.0));
                let entries = self.entries(race);
                let mut list = Self::list(LIST, &entries, texts, text);
                let (left, top) = desktop.window(STRIP)?.at;
                let height = entries.len() as i32 * ROW;
                let x = left + self.place(i) + 25 - 70;
                let above = top + 8 - height - 8;
                let y = if above < 21 { top + 58 + 8 } else { above };
                let ((w, h), (width, all)) = (list.size, desktop.size);
                list.at = ((x - 8).min(width - w).max(0), (y - 8).min(all - h).max(0));
                desktop.open(list);
                return None;
            }
            (LIST, row) => self.entries(race).get(usize::from(row)).copied(),
            (SUBLIST, row) => {
                let Entry::More(n) = *self.entries(race).get(self.more?)? else {
                    return None;
                };
                self.rows.more[n].get(usize::from(row)).copied()
            }
            _ => return None,
        };
        let Some(Entry::Command(command)) = chosen else {
            return None;
        };
        self.close(desktop);
        Some(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_folds_and_changes_sides() {
        let data = Path::new("../../data");
        let (texts, text) = (Texts::open(data).unwrap(), Text::open(14).unwrap());
        let mut menu = Menu::new(Rc::new(Rows::open(data).unwrap()));
        let mut desktop = Desktop::default();
        desktop.resize((1680, 1050));
        desktop.put_behind(Menu::window(desktop.size));
        menu.prepare(&mut desktop);
        assert!(!menu.right && menu.seen(6));
        let frame = |menu: &mut Menu, desktop: &mut Desktop, dt| {
            menu.update(dt, desktop, 0, &texts, &text);
            menu.prepare(desktop);
        };
        // Dragged to the left edge it folds, turns and opens again.
        desktop.window(STRIP).unwrap().at.0 = -300;
        frame(&mut menu, &mut desktop, 0.0);
        frame(&mut menu, &mut desktop, 0.05);
        assert!(!menu.right && menu.strip.width < HALF && !menu.seen(6));
        frame(&mut menu, &mut desktop, 0.2);
        assert_eq!((menu.right, menu.strip.width), (true, SPARE));
        frame(&mut menu, &mut desktop, 0.2);
        assert_eq!(menu.strip, Strip::new(false, true));
        let fold = (STRIP, TOGGLE);
        menu.command(fold, &mut desktop, 0, &texts, &text);
        frame(&mut menu, &mut desktop, 0.4);
        assert_eq!(menu.strip.alpha, 0.0);
        assert!(!menu.seen(0) && desktop.places.folds.menu);
        assert_eq!(desktop.window(STRIP).unwrap().controls.len(), 1);
        // The quest list has the dungeon of the day, and only that is marked.
        menu.daily = true;
        menu.command(fold, &mut desktop, 0, &texts, &text);
        frame(&mut menu, &mut desktop, 0.4);
        let window = desktop.window(STRIP).unwrap();
        let marks = window.over.iter().filter_map(|art| match art {
            Art::Tint(_, at, _) => Some(*at),
            _ => None,
        });
        assert_eq!(marks.collect::<Vec<_>>(), [(menu.place(3) - 10, -2)]);
    }

    #[test]
    fn lists_lead_to_commands() {
        let data = Path::new("../../data");
        let (texts, text) = (Texts::open(data).unwrap(), Text::open(14).unwrap());
        let mut menu = Menu::new(Rc::new(Rows::open(data).unwrap()));
        assert_eq!(menu.rows.categories[1], [Entry::Command(2)]);
        assert_eq!(menu.rows.more[0], [Entry::Command(33), Entry::Command(32)]);
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        desktop.put_behind(Menu::window(desktop.size));
        menu.prepare(&mut desktop);
        assert!(menu.right, "no room to the left");
        let use_it = |menu: &mut Menu, desktop: &mut Desktop, command| {
            menu.command(command, desktop, 0, &texts, &text)
        };
        assert_eq!(
            use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 1)),
            Some(2)
        );
        assert_eq!(use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6)), None);
        // Log out is the first row; the options are in the list of the third one.
        let list = desktop.window(LIST).unwrap();
        let (at, rect) = (list.at, list.controls[2].rect);
        assert_eq!(use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6)), None);
        assert!(desktop.window(LIST).is_none(), "a second click closes it");
        use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6));
        desktop.mouse_move(at.0 + rect[0] + 3, at.1 + rect[1] + 3);
        menu.update(0.1, &mut desktop, 0, &texts, &text);
        assert_eq!(use_it(&mut menu, &mut desktop, (SUBLIST, 0)), Some(10));
        use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6));
        assert_eq!(use_it(&mut menu, &mut desktop, (LIST, 0)), Some(LOG_OUT));
        use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6));
        menu.hide(vec![LOG_OUT]);
        assert!(menu.hidden.is_empty(), "its rows are being read");
        desktop.mouse_move(1, 1);
        menu.update(0.6, &mut desktop, 0, &texts, &text);
        assert!(desktop.window(LIST).is_none());
        menu.hide(vec![LOG_OUT]);
        use_it(&mut menu, &mut desktop, (STRIP, CATEGORY + 6));
        assert!(!menu.entries(0).contains(&Entry::Command(LOG_OUT)));
    }
}
