//! Which of the icons for states show, and in what order: the window for it, and its sets.
//!
//! From eco.exe: the window `0x5dfef0`, sorting `0x5e3500`, a set is saved `0x5e2500`, loaded `0x5e14d0`, deleted `0x5e00f0`, and
//! loaded at the start `0x5e28c0`; what the icons do with it `0x5e2f80` and `0x652470`.
//!
//! The sets have the form of the original, but are in a folder next to the settings and not in that of the game.
//! TODO: the help button is left out, it opens a page of the web; add it when the port opens such pages.

use crate::info::Texts;
use crate::settings::decode;
use crate::signs;
use crate::stock::cross;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Sprite,
    Window, question, text,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const WINDOW: u16 = 0x3EE4;
/// Of the menu with the kinds.
pub const TYPES: u16 = 0x3EE5;
const RESETTING: u16 = 0x3EE6;
const LOADING: u16 = 0x3EE7;
const DELETING: u16 = 0x3EE8;
const CLOSING: u16 = 0x3EE9;
pub const WINDOWS: [u16; 5] = [WINDOW, RESETTING, LOADING, DELETING, CLOSING];

pub const FILTER: u16 = 0x20;
const WHITE: u32 = u32::MAX;
const FILTER_UP: u16 = 0x21;
const FILTER_DOWN: u16 = 0x22;
const TIME: u16 = 0x23;
const SCROLL: u16 = 0x24;
const NAME: u16 = 0x25;
const FILE_UP: u16 = 0x26;
const FILE_DOWN: u16 = 0x27;
const SORT: u16 = 0x28;
const RESET: u16 = 0x29;
const SAVE: u16 = 0x2A;
const LOAD: u16 = 0x2B;
const DELETE: u16 = 0x2C;
const UP: u16 = 0x40;
const DOWN: u16 = 0x60;
const ROWS: usize = 20;
const SETS: usize = 20;

/// States with an icon that are not in the list of the window (`0xc9ab30`).
const UNLISTED: [State; 7] = [(0, 2), (0, 13), (1, 22), (1, 29), (2, 0), (2, 14), (8, 25)];

/// Word and bit.
pub type State = (usize, u32);
/// Those that are not 1.
pub type Priorities = BTreeMap<State, i32>;

fn of(priorities: &Priorities, state: State) -> i32 {
    priorities.get(&state).copied().unwrap_or(1)
}

/// The states with an icon, in the order of the icons. `came`: the order in which they began, if that counts.
pub fn arrange(words: &[u32], priorities: &Priorities, came: &[State]) -> Vec<State> {
    let mut states: Vec<_> = signs::seen(words)
        .filter(|&s| of(priorities, s) > 0)
        .collect();
    states.sort_by_key(|&s| {
        (
            std::cmp::Reverse(of(priorities, s)),
            came.iter().position(|&c| c == s),
        )
    });
    states
}

/// The rows of the window.
fn listed() -> impl Iterator<Item = State> {
    let all = [u32::MAX; 11];
    let states: Vec<_> = signs::seen(&all).collect();
    states.into_iter().filter(|s| !UNLISTED.contains(s))
}

/// Its row in the menu of kinds.
fn kind((word, bit): State) -> usize {
    let in_bits = |ranges: &[(u32, u32)]| ranges.iter().any(|r| (r.0..=r.1).contains(&bit));
    match word {
        0 if in_bits(&[(0, 1), (3, 8)]) => 1,
        0 if in_bits(&[(11, 12), (14, 19)]) => 2,
        2 if in_bits(&[(1, 6), (15, 20)]) => 3,
        3 => 4,
        4 => 5,
        6 if in_bits(&[(19, 30)]) => 6,
        1 if in_bits(&[(20, 21), (23, 24)]) => 7,
        5 if bit == 15 => 7,
        6 if in_bits(&[(2, 2), (14, 17)]) => 7,
        7 if bit == 17 => 7,
        _ => 8,
    }
}

fn sort(rows: &mut [(State, i32)]) {
    rows.sort_by_key(|&(state, n)| (std::cmp::Reverse(n), state));
}

fn read(text: &str) -> Option<(String, Priorities)> {
    let mut lines = text.lines();
    let name = lines.next().filter(|n| !n.is_empty())?.to_owned();
    let rows = lines.filter_map(|line| {
        let mut cells = line.split(',').map(|c| c.trim().parse::<i32>().ok());
        let [word, bit, n] = [cells.next()??, cells.next()??, cells.next()??];
        Some(((word as usize, bit as u32), n.clamp(0, 100)))
    });
    Some((name, rows.filter(|r| r.1 != 1).collect()))
}

fn write(name: &str, rows: &[(State, i32)]) -> Vec<u8> {
    let mut text = format!("\u{FEFF}{name}\n");
    for ((word, bit), n) in rows {
        text += &format!("{word},{bit},{n}\n");
    }
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[derive(Default)]
pub struct Icons {
    folder: PathBuf,
    /// Names by the numbers of their files.
    sets: BTreeMap<usize, String>,
    /// Of the character on the select screen, and what is kept for it: its set, -1 for none, and whether the time counts.
    pub slot: usize,
    pub kept: (i32, bool),
    pub priorities: Priorities,
    /// What the window shows, and whether it has changed.
    rows: Vec<(State, i32)>,
    changed: bool,
    /// Row of the menu with the kinds.
    kind: usize,
    /// The own states in the order in which they began.
    came: Vec<State>,
}

impl Icons {
    /// What a character had last (`0x5e28c0`).
    pub fn open(&mut self, folder: PathBuf, slot: usize, kept: (i32, bool)) {
        (self.folder, self.slot, self.kept) = (folder, slot, kept);
        self.sets = (0..SETS)
            .filter_map(|n| Some((n, self.read(n)?.0)))
            .collect();
        let set = usize::try_from(kept.0).ok().and_then(|n| self.read(n));
        self.priorities = set.map(|s| s.1).unwrap_or_default();
    }

    fn file(&self, n: usize) -> PathBuf {
        self.folder.join(format!("STATUSICON{n:02}.dat"))
    }

    fn read(&self, n: usize) -> Option<(String, Priorities)> {
        read(&decode(&std::fs::read(self.file(n)).ok()?))
    }

    fn fill(&mut self) {
        self.rows = listed().map(|s| (s, of(&self.priorities, s))).collect();
        sort(&mut self.rows);
        self.changed = false;
    }

    /// The row of the menu, or its word (`0x5e2a70`).
    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts, letters: &Text) {
        if desktop.window(WINDOW).is_some() {
            return self.leave(desktop, texts, letters);
        }
        // Guess: what was changed and not saved is gone when the window opens again.
        self.fill();
        self.kind = 0;
        desktop.open(Window {
            id: WINDOW,
            at: (100, 100),
            size: (443, 545),
            title: Some(texts.get("GAME_STATUSICONWND_TITLE").to_owned()),
            limits: Some([443, 443, 185, 945]),
            ..Default::default()
        });
    }

    fn ask(&self, id: u16, name: &str, desktop: &mut Desktop, texts: &Texts, letters: &Text) {
        let key = match id {
            RESETTING => "RESET",
            LOADING => "LOAD",
            DELETING => "DEL",
            _ => "CLOSE",
        };
        let text = texts.get(&format!("GAME_STATUSICONWND_{key}_CONFIRM"));
        let text = text.replace("%s", name).replace("$r", "\n");
        desktop.open(question(id, &text, letters, desktop.size));
    }

    fn leave(&self, desktop: &mut Desktop, texts: &Texts, letters: &Text) {
        match self.changed {
            true => self.ask(CLOSING, "", desktop, texts, letters),
            false => desktop.close(WINDOW),
        }
    }

    pub fn turn_to(&mut self, kind: usize) {
        self.kind = kind.min(8);
    }

    pub fn kinds(texts: &Texts) -> Vec<String> {
        let name = |n| texts.get(&format!("GAME_STATUSICONWND_TYPE_{n}"));
        (0..9).map(|n| name(n).to_owned()).collect()
    }

    fn numbered(&self, name: &str) -> Option<usize> {
        self.sets.iter().find(|s| s.1 == name).map(|s| *s.0)
    }

    fn save(&mut self, name: &str) -> &'static str {
        if name.is_empty() {
            return "NAME_ERROR";
        }
        let free = || (0..SETS).find(|n| !self.sets.contains_key(n));
        let Some(n) = self.numbered(name).or_else(free) else {
            return "FILENUM_ERROR";
        };
        let folder = std::fs::create_dir_all(&self.folder);
        let done = folder.and_then(|()| std::fs::write(self.file(n), write(name, &self.rows)));
        if let Err(e) = done {
            eprintln!("{}: {e}", self.file(n).display());
            return "SAVE_ERROR";
        }
        self.sets.insert(n, name.to_owned());
        self.kept.0 = n as i32;
        self.priorities = self.rows.iter().copied().filter(|r| r.1 != 1).collect();
        self.changed = false;
        "SAVE"
    }

    fn load(&mut self, name: &str) -> Option<&'static str> {
        if name.is_empty() {
            return Some("NAME_ERROR");
        }
        let Some((n, set)) = self.numbered(name).and_then(|n| Some((n, self.read(n)?))) else {
            return Some("LOAD_ERROR");
        };
        (self.kept.0, self.priorities) = (n as i32, set.1);
        self.fill();
        None
    }

    fn delete(&mut self, name: &str) -> &'static str {
        let gone = self
            .numbered(name)
            .filter(|&n| std::fs::remove_file(self.file(n)).is_ok());
        match gone {
            Some(n) => {
                self.sets.remove(&n);
                "DEL"
            }
            None => "DEL_ERROR",
        }
    }

    /// Gives the end of the name of a text for the chat.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        texts: &Texts,
        letters: &Text,
    ) -> Option<&'static str> {
        let open = desktop.window(WINDOW)?;
        let input = open.control(NAME).map(|c| &mut c.kind);
        let Some(Kind::Input(input)) = input else {
            return None;
        };
        let name = input.text();
        match (window, control) {
            (WINDOW, FILE_UP | FILE_DOWN) => {
                let names: Vec<_> = self.sets.values().collect();
                let at = names.iter().position(|n| **n == name);
                let next = match at {
                    None => Some(0),
                    Some(at) if control == FILE_UP => at.checked_sub(1),
                    Some(at) => Some(at + 1),
                };
                if let Some(name) = next.and_then(|n| names.get(n)) {
                    input.set(name);
                }
            }
            (WINDOW, CLOSE) => self.leave(desktop, texts, letters),
            (WINDOW, FILTER_UP) => self.kind = self.kind.saturating_sub(1),
            (WINDOW, FILTER_DOWN) => self.turn_to(self.kind + 1),
            (WINDOW, TIME) => self.kept.1 = !self.kept.1,
            (WINDOW, SORT) => sort(&mut self.rows),
            (WINDOW, SAVE) => return Some(self.save(&name)),
            (WINDOW, RESET) if self.changed => self.ask(RESETTING, "", desktop, texts, letters),
            (WINDOW, RESET) => self.reset(),
            (WINDOW, LOAD) if self.changed => self.ask(LOADING, "", desktop, texts, letters),
            (WINDOW, LOAD) => return self.load(&name),
            (WINDOW, DELETE) if name.is_empty() => return Some("NAME_ERROR"),
            (WINDOW, DELETE) => self.ask(DELETING, &name, desktop, texts, letters),
            (WINDOW, UP..) => {
                let (first, step) = match control {
                    DOWN.. => (DOWN, -1),
                    _ => (UP, 1),
                };
                let at = open.scrolled(SCROLL) + usize::from(control - first);
                let chosen = self.kind;
                let mut rows = self.rows.iter_mut();
                let row = rows
                    .by_ref()
                    .filter(|r| chosen == 0 || kind(r.0) == chosen)
                    .nth(at);
                if let Some(row) = row {
                    let next = (row.1 + step).clamp(0, 100);
                    self.changed |= next != row.1;
                    row.1 = next;
                }
            }
            (WINDOW, _) => {}
            _ => {
                desktop.close(window);
                match window {
                    _ if control != OK => {}
                    RESETTING => self.reset(),
                    LOADING => return self.load(&name),
                    DELETING => return Some(self.delete(&name)),
                    _ => desktop.close(WINDOW),
                }
            }
        }
        None
    }

    /// The icons themselves stay as they are until this is saved.
    fn reset(&mut self) {
        self.rows.iter_mut().for_each(|r| r.1 = 1);
        sort(&mut self.rows);
        self.changed = false;
    }

    /// The own icons.
    pub fn own(&mut self, words: &[u32]) -> Vec<State> {
        self.came
            .retain(|&(word, bit)| words.get(word).is_some_and(|w| w >> bit & 1 != 0));
        for state in signs::seen(words) {
            if !self.came.contains(&state) {
                self.came.push(state);
            }
        }
        let came: &[State] = if self.kept.1 { &self.came } else { &[] };
        arrange(words, &self.priorities, came)
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let word = |key: &str| texts.get(&format!("GAME_STATUSICONWND_{key}"));
        let line = |rect, font, word: &str, color| text(painter, rect, font, word, color, At::Left);
        let h = window.size.1;
        let view = (((h - 185) / 40 + 1).max(1) as usize).min(ROWS);
        let rows: Vec<_> = self
            .rows
            .iter()
            .filter(|r| self.kind == 0 || kind(r.0) == self.kind)
            .collect();
        let first = window.scrolled(SCROLL).min(rows.len().saturating_sub(view));
        let name = match window.control(NAME).map(|c| &mut c.kind) {
            Some(Kind::Input(input)) => std::mem::take(input),
            _ => {
                let mut input = Input::plain(32, &painter.small);
                input.ascii = false;
                let set = usize::try_from(self.kept.0).ok();
                input.set(set.and_then(|n| self.sets.get(&n)).map_or("", |n| n));
                input
            }
        };
        let button = |id, rect, sheet, from| Control::button(id, rect, sheet, from);
        let tip = |rect, key: &str| Control {
            id: 0,
            rect,
            kind: Kind::Tip(word(key).replace("$r", "\n")),
        };
        let part = |u, w| Sprite(Sheet::Part22, [u, 80, w, 19]);
        let mut art = vec![
            Art::Sprite(part(200, 10), (28, 23)),
            Art::Stretch(part(210, 4), [38, 23, 210, 42]),
            Art::Sprite(part(214, 18), (210, 23)),
        ];
        let kinds = Self::kinds(texts);
        let filter = kinds.get(self.kind).map_or("", String::as_str);
        art.push(line([32, 23, 190, 14], Font::Small, filter, BROWN));
        art.push(line([251, 22, 120, 14], Font::Small, word("TIME"), BROWN));
        // Pictures 0x597 to 0x599 (`0x6ed610`).
        let ground = |u, w| Sprite(Sheet::Leave, [u, 144, w, 19]);
        for (n, x, w) in [(0, 9, 110), (1, 119, 214), (2, 333, 84)] {
            let place = [x, 48, w, 18];
            let middle = [x + 8, 48, x + w - 20, 67];
            art.push(Art::Sprite(ground(200, 8), (x, 48)));
            art.push(Art::Stretch(ground(208, 6), middle));
            art.push(Art::Sprite(ground(212, 20), (x + w - 20, 48)));
            let head = word(&format!("LIST{n}"));
            art.push(text(painter, place, Font::Small, head, WHITE, At::Middle));
        }
        let up = |id, x, y| button(id, [x, y, 14, 14], Sheet::Buttons, (224, 136));
        let down = |id, x, y| button(id, [x, y, 14, 14], Sheet::Buttons, (238, 136));
        let world =
            |id, y, u| button(id, [10, y, 18, 13], Sheet::World01, (u, 48)).looks([0, 1, 0, 2, 0]);
        let mut controls = vec![
            cross(443),
            // Under the parts of its picture. TODO: they do not light up, add that when a button can be stretched.
            Control {
                id: FILTER,
                rect: [28, 23, 228, 42],
                kind: Kind::Row {
                    icon: None,
                    text: String::new(),
                    more: false,
                },
            },
            world(FILTER_UP, 20, 100),
            world(FILTER_DOWN, 33, 118),
            Control {
                id: TIME,
                rect: [240, 27, 252, 39],
                kind: Kind::Check(self.kept.1),
            },
            tip([240, 22, 371, 40], "TOOL_TIME"),
            Control {
                id: SCROLL,
                rect: [417, 65, 433, 65 + 40 * view as i32 + 10],
                kind: Kind::Scroll {
                    rows: rows.len(),
                    view,
                    first,
                },
            },
        ];
        window.over.clear();
        for (i, (state, n)) in rows.into_iter().skip(first).take(view).enumerate() {
            let (y, i) = (40 * i as i32, i as u16);
            let (pictures, icon) = signs::icon(*state, 0, (52, 81 + y), texts);
            art.extend(pictures);
            if let Kind::Slot(slot) = &icon.kind {
                art.push(line([121, 80 + y, 204, 14], Font::Small, &slot.tip, BROWN));
            }
            art.push(line([343, 83 + y, 20, 14], Font::Small, word("LV"), BROWN));
            let place = [363, 83 + y, 30, 20];
            let number = n.to_string();
            art.push(text(painter, place, Font::Small, number, BROWN, At::Middle));
            controls.push(up(UP + i, 394, 79 + y));
            controls.push(down(DOWN + i, 394, 94 + y));
            controls.push(tip([343, 79 + y, 408, 108 + y], "TOOL_PRI"));
            if *n < 1 {
                // Guess: how dark.
                (window.over).push(Art::Fill([9, 72 + y, 417, 112 + y], 0x8000_0000));
            }
        }
        let place = [96, h - 66, 70, 14];
        art.push(line(place, Font::Small, word("FILE"), BROWN));
        controls.extend([
            Control {
                id: NAME,
                rect: [173, h - 60, 393, h - 40],
                kind: Kind::Input(name),
            },
            up(FILE_UP, 394, h - 66),
            down(FILE_DOWN, 394, h - 51),
            button(SORT, [18, h - 60, 56, 17], Sheet::Screenshot, (0, 0)),
            button(RESET, [85, h - 32, 73, 21], Sheet::Samples, (73, 0)),
            button(SAVE, [164, h - 30, 80, 16], Sheet::Worlds, (0, 96)).looks([0, 3, 1, 2, 0]),
            button(LOAD, [249, h - 30, 80, 16], Sheet::Worlds, (80, 96)).looks([0, 3, 1, 2, 0]),
            button(DELETE, [334, h - 30, 56, 17], Sheet::Buttons, (56, 160)).looks([0, 1, 3, 2, 0]),
        ]);
        window.art = art;
        let focus = window.focused_id();
        window.controls = controls;
        focus.into_iter().for_each(|id| window.focus_on(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_an_order() {
        let mut words = [0; 11];
        (words[0], words[3]) = (0b11, 1);
        let mut icons = Icons::default();
        assert_eq!(icons.own(&words), [(0, 0), (0, 1), (3, 0)]);
        icons.priorities = [((3, 0), 2), ((0, 0), 0)].into();
        assert_eq!(icons.own(&words), [(3, 0), (0, 1)]);
        // Equal ones can stand in the order in which they came.
        (icons.priorities, icons.kept.1) = (Priorities::new(), true);
        words[0] = 0b10;
        icons.own(&words);
        words[0] = 0b11;
        assert_eq!(icons.own(&words), [(0, 1), (3, 0), (0, 0)]);
    }

    #[test]
    fn states_have_kinds() {
        let count = |n| listed().filter(|s| kind(*s) == n).count();
        assert_eq!([1, 2, 3, 6].map(count), [8, 8, 12, 12]);
        assert_eq!((0..9).map(count).sum::<usize>(), 240);
    }

    #[test]
    fn a_set_is_kept() {
        let folder = std::env::temp_dir().join(format!("eco-icons-{}", std::process::id()));
        let mut icons = Icons::default();
        icons.open(folder.clone(), 1, (-1, false));
        icons.fill();
        icons.rows[0].1 = 7;
        icons.rows[3].1 = 0;
        assert_eq!((icons.save(""), icons.save("Mine")), ("NAME_ERROR", "SAVE"));
        let bytes = std::fs::read(folder.join("STATUSICON00.dat")).unwrap();
        assert_eq!(bytes[..4], [0xFF, 0xFE, b'M', 0]);
        let mut again = Icons::default();
        again.open(folder.clone(), 1, icons.kept);
        assert_eq!((again.kept, again.priorities.len()), ((0, false), 2));
        assert_eq!(again.load("Mine"), None);
        assert_eq!(again.rows[0], ((0, 0), 7));
        assert_eq!(again.load("Yours"), Some("LOAD_ERROR"));
        assert_eq!(
            (again.delete("Mine"), again.delete("Mine")),
            ("DEL", "DEL_ERROR")
        );
        std::fs::remove_dir_all(folder).unwrap();
        // Whatever is in a file.
        assert!(read("").is_none());
        assert!(read("x\n-1,99,5\n3,1\n0,0,900").unwrap().1.len() <= 2);
    }
}
