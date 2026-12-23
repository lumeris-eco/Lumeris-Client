//! What Ctrl and Alt with a letter stand for, and sets of that together with the shortcut bar.
//!
//! From eco.exe: the window `0x7609c0` and `0x760e30`, what is done in it `0x761ca0`, rows `0x761870`, sets `0x761360`, `0x762720` and
//! `0x762960`, the set of a character `0x761280`, previous and next `0x7d6470`.
//!
//! The sets are in a folder next to the settings and not in `config` of the game, and are written at every change and not only
//! when another one is chosen. They have the form of the original, with a number for each shortcut beside its name, which
//! several skills share.

use crate::bar::{Entry, Slots};
use crate::files;
use crate::info::Texts;
use crate::look::Tables;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CLOSE, Command, Control, Desktop, Font, Input, Kind, MORE, OK, Sheet, Sprite, Window,
    caption, question,
};
use crate::words::{self, Keys};
use eco_assets::ssp::Skills;
use std::path::PathBuf;

pub const WINDOW: u16 = 0xC8;
const DELETING: u16 = 0x489;
const RESETTING: u16 = 0x48A;
pub const WINDOWS: [u16; 3] = [WINDOW, DELETING, RESETTING];

const NAME: u16 = 0xCA;
const EDIT: u16 = 0xD2;
const SCROLL: u16 = 0xD9;
const LIST: u16 = 0xDA;
const TAB: u16 = 0x20;

const ROWS: usize = 7;
const MOST_SETS: usize = 20;
const LETTERS: usize = 48;
const NAME_LETTERS: usize = 16;

/// A row of the menus of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Set(usize),
    Reset,
    Delete,
}

/// What the names of shortcuts are in.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub skills: &'a Skills,
    pub tables: &'a Tables,
}

impl Names<'_> {
    /// The words that do the same as a shortcut.
    pub fn line(&self, entry: Entry) -> String {
        match entry {
            Entry::Item(kind) => {
                let name = self.tables.items.get(&kind).map_or("", |row| &row.name);
                format!("/useitem body {name}")
            }
            Entry::Skill(id, level) => {
                let name = self.skills.get(&(id, level.max(1))).map_or("", |s| &s.name);
                match level {
                    0 => format!("/useskill {name}"),
                    _ => format!("/useskill {name} {level}"),
                }
            }
            Entry::Gesture(id) => {
                let gesture = self.tables.words.gesture(id);
                gesture.map_or(String::new(), |g| g.word().to_owned())
            }
        }
    }
}

struct Set {
    name: String,
    file: PathBuf,
    keys: Keys,
    slots: Slots,
}

#[derive(Default)]
pub struct Macros {
    folder: PathBuf,
    /// As they are in the files.
    sets: Vec<Set>,
    pub current: usize,
    /// Of the character on the select screen.
    pub slot: usize,
    keys: Keys,
    /// What the rows show: Alt instead of Ctrl, and from which key.
    seen: (bool, usize),
    /// From the settings: Ctrl+C copies, and Ctrl+X cuts.
    pub edits: [bool; 2],
}

fn key(n: usize) -> char {
    char::from_digit(n as u32, 36).map_or(' ', |c| c.to_ascii_uppercase())
}

/// The clipboard has these (`0x760e30`). `edits`: also C and X.
fn locked(edits: [bool; 2], alt: bool, key: char) -> bool {
    !alt && (key == 'V' || key == 'C' && edits[0] || key == 'X' && edits[1])
}

impl Macros {
    /// Reads the sets, and gives the bar of the one that this character had last. `old`: what a new one starts with.
    pub fn open(
        &mut self,
        folder: PathBuf,
        slot: usize,
        wanted: &str,
        first: &Keys,
        old: Slots,
    ) -> Slots {
        (self.folder, self.slot) = (folder, slot);
        self.keys.clone_from(first);
        self.look();
        let own = format!("Chara{}", slot + 1);
        let find = |sets: &[Set], name: &str| sets.iter().position(|s| s.name == name);
        // Unlike the client, which writes the first set over an old one.
        if let Some(n) = find(&self.sets, wanted).or_else(|| find(&self.sets, &own)) {
            return self.load(n).unwrap_or_default();
        }
        if self.create(&own, &old, None) {
            return old;
        }
        self.load(0).unwrap_or_default()
    }

    fn look(&mut self) {
        files::settle();
        let files = std::fs::read_dir(&self.folder).into_iter().flatten();
        let mut files: Vec<_> = files.flatten().map(|f| f.path()).collect();
        files.retain(|f| f.extension().is_some_and(|e| e == "xml"));
        files.sort();
        let sets = files.into_iter().filter_map(read);
        self.sets = sets.take(MOST_SETS).collect();
    }

    /// None leaves the present set, so that it is not saved empty.
    fn load(&mut self, n: usize) -> Option<Slots> {
        let set = self.sets.get(n)?;
        (self.current, self.keys) = (n, set.keys.clone());
        Some(set.slots)
    }

    pub fn save(&mut self, slots: &Slots, names: Names) {
        if let Some(set) = self.sets.get_mut(self.current) {
            (set.keys, set.slots) = (self.keys.clone(), *slots);
            set.put(Some(names));
        }
    }

    /// False if there are too many.
    fn create(&mut self, name: &str, slots: &Slots, names: Option<Names>) -> bool {
        if self.sets.len() >= MOST_SETS {
            return false;
        }
        let mut files = (1..).map(|n| self.folder.join(format!("Macro{n}.xml")));
        // One may not be written yet.
        let free = |f: &PathBuf| !f.exists() && self.sets.iter().all(|s| s.file != *f);
        let set = Set {
            name: name.to_owned(),
            file: files.find(free).expect("there is no end"),
            keys: self.keys.clone(),
            slots: *slots,
        };
        set.put(names);
        self.sets.push(set);
        self.current = self.sets.len() - 1;
        true
    }

    /// Another set, and the present one is kept.
    pub fn change(&mut self, n: usize, slots: &mut Slots, names: Names) {
        self.save(slots, names);
        *slots = self.load(n).unwrap_or_else(|| std::mem::take(slots));
    }

    /// To the next set or the one before, round and round.
    pub fn step(&mut self, on: bool, slots: &mut Slots, names: Names) {
        let count = self.sets.len().max(1);
        let step = if on { 1 } else { count - 1 };
        self.change((self.current + step) % count, slots, names);
    }

    pub fn name(&self) -> &str {
        self.sets.get(self.current).map_or("Default", |s| &s.name)
    }

    /// What a key stands for with Alt, or with Ctrl.
    pub fn key(&self, alt: bool, key: char) -> Option<&str> {
        let text = self.keys.get(&(alt, key.to_ascii_uppercase()))?;
        (!text.is_empty()).then_some(text)
    }

    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(WINDOW).is_some() {
            return;
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: WINDOW,
            at: ((w - 300) / 2, (h - 256) / 2),
            size: (300, 256),
            title: Some(texts.get("GAME_MACRO_TITLE").to_owned()),
            ..Default::default()
        });
        self.seen = (false, 0);
    }

    fn set(&mut self, row: usize, text: &str) {
        let (alt, first) = self.seen;
        let text: String = text.chars().take(LETTERS).collect();
        if !locked(self.edits, alt, key(first + row)) {
            self.keys.insert((alt, key(first + row)), text);
        }
    }

    /// Something was dropped on the window.
    pub fn drop(&mut self, control: Option<u16>, entry: Entry, slots: &Slots, names: Names) {
        if let Some(row @ 0..=6) = control.and_then(|c| c.checked_sub(EDIT)) {
            self.set(row.into(), &names.line(entry));
            self.save(slots, names);
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        let active = desktop.active() == Some(WINDOW);
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let tab = window.control(TAB + 1).map(|c| &c.kind);
        let alt = matches!(tab, Some(Kind::Tab { selected: true, .. }));
        let first = window.scrolled(SCROLL).min(36 - ROWS);
        // Only Enter keeps what is typed.
        if !active || self.seen != (alt, first) {
            window.focus = 0;
        }
        self.seen = (alt, first);
        let input = |id, [x, y, w]: [i32; 3], most, value: &str| {
            let mut input = Input::plain(most, text);
            input.ascii = false;
            input.set(value);
            Control {
                id,
                rect: [x, y, x + w, y + 20],
                kind: Kind::Input(input),
            }
        };
        let tab = |id, x, u, selected| Control {
            id,
            rect: [x, 53, x + 40, 72],
            kind: Kind::Tab {
                sprite: Sprite(Sheet::Tabs, [u, 57, 40, 19]),
                selected,
            },
        };
        let tip = |rect, name| Control {
            id: 0,
            rect,
            kind: Kind::Tip(texts.get(name).to_owned()),
        };
        let mut controls = vec![
            caption(CLOSE, 300, 0, false),
            caption(MORE, 300, 1, false),
            tip([20, 26, 220, 46], "GAME_MACRO_TOOLTIP_NAMEEDIT"),
            tip([220, 26, 240, 46], "GAME_MACRO_TOOLTIP_LISTBTN"),
            input(NAME, [20, 26, 200], NAME_LETTERS, self.name()),
            Control::button(LIST, [220, 26, 20, 20], Sheet::Arrows, (226, 160))
                .looks([0, 1, 0, 3, 2]),
            tab(TAB, 0, 40, !alt),
            tab(TAB + 1, 40, 80, alt),
            Control {
                id: SCROLL,
                rect: [277, 58, 293, 248],
                kind: Kind::Scroll {
                    rows: 36,
                    view: ROWS,
                    first,
                },
            },
        ];
        let mut art = Vec::new();
        for row in 0..ROWS {
            let (letter, y) = (key(first + row), 77 + 25 * row as i32);
            art.push(Art::Light([11, y, 31, y + 20]));
            controls.push(Control {
                id: 0xCB + row as u16,
                rect: [11, y, 31, y + 20],
                kind: Kind::Caption(letter.to_string()),
            });
            let value = self.keys.get(&(alt, letter)).map_or("", String::as_str);
            if locked(self.edits, alt, letter) {
                let grey = 0xFFC0_C0C0;
                art.push(Art::Text(
                    Font::Usual,
                    (40, y + 3),
                    value.into(),
                    grey,
                    false,
                ));
            } else {
                controls.push(input(EDIT + row as u16, [36, y, 230], LETTERS, value));
            }
        }
        window.art = art;
        window.refill(controls);
    }

    /// Gives the rows of a menu to open. Fails with what is to be said about it.
    pub fn command(
        &mut self,
        (window, control): Command,
        slots: &mut Slots,
        desktop: &mut Desktop,
        texts: &Texts,
        first: &Keys,
        names: Names,
    ) -> Result<Vec<(String, u32, Pick)>, &'static str> {
        match (window, control) {
            (DELETING | RESETTING, _) => {
                desktop.close(window);
                match window {
                    _ if control != OK => {}
                    RESETTING => {
                        self.keys.clone_from(first);
                        self.save(slots, names);
                    }
                    _ => self.delete(slots),
                }
            }
            (_, CLOSE) => desktop.close(WINDOW),
            (_, LIST) => {
                let others = self.sets.iter().enumerate();
                let others = others.filter(|(n, _)| *n != self.current);
                return Ok(others
                    .map(|(n, set)| (set.name.clone(), BROWN, Pick::Set(n)))
                    .collect());
            }
            (_, MORE) => {
                return Ok(vec![
                    (
                        texts.get("GAME_MACRO_MENU_INIT").to_owned(),
                        BROWN,
                        Pick::Reset,
                    ),
                    (
                        texts.get("GAME_MACRO_MENU_DEL").to_owned(),
                        BROWN,
                        Pick::Delete,
                    ),
                ]);
            }
            (_, OK) => {
                let Some(window) = desktop.window(WINDOW) else {
                    return Ok(Vec::new());
                };
                let id = window.focused_id().unwrap_or(0);
                let Some(Kind::Input(input)) = window.control(id).map(|c| &c.kind) else {
                    return Ok(Vec::new());
                };
                let typed = input.text();
                window.focus = 0;
                if id != NAME {
                    self.set(usize::from(id - EDIT), &typed);
                    self.save(slots, names);
                } else if typed.is_empty() || typed == self.name() {
                } else if let Some(n) = self.sets.iter().position(|s| s.name == typed) {
                    *slots = self.load(n).unwrap_or_else(|| std::mem::take(slots));
                } else if !self.create(&typed, slots, Some(names)) {
                    return Err("GAME_MACRO_NUM_FILE_OVER");
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    /// The only set stays.
    fn delete(&mut self, slots: &mut Slots) {
        let Some(other) = (0..self.sets.len()).find(|n| *n != self.current) else {
            return;
        };
        files::remove(self.sets.remove(self.current).file);
        self.current = other.saturating_sub(usize::from(other > self.current));
        *slots = self.load(self.current).unwrap_or_default();
    }

    pub fn pick(
        &mut self,
        pick: Pick,
        slots: &mut Slots,
        desktop: &mut Desktop,
        (texts, text): (&Texts, &Text),
        names: Names,
    ) {
        let (id, message) = match pick {
            Pick::Set(n) => return self.change(n, slots, names),
            Pick::Reset => (RESETTING, "GAME_MACRO_MENU_RSTMSG_MES"),
            Pick::Delete => (DELETING, "GAME_MACRO_MENU_DELMSG_MES"),
        };
        let message = format!("{} {}", self.name(), texts.get(message));
        desktop.open(question(id, &message, text, desktop.size));
    }
}

impl Set {
    fn put(&self, names: Option<Names>) {
        let text = write(&self.name, &self.keys, &self.slots, names);
        files::write(self.file.clone(), text);
    }
}

/// In the order of the file: Alt and Ctrl for the keys, and pages 0, 1 and 2 of the bar.
const PAGES: [&str; 3] = ["NONE", "ALT", "CTR"];

fn write(name: &str, keys: &Keys, slots: &Slots, names: Option<Names>) -> String {
    let escape = |text: &str| {
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        text.replace('>', "&gt;").replace('"', "&quot;")
    };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<Config>\n    <Name>{}</Name>\n    <MacroCode Version=\"1.0\">\n",
        escape(name)
    );
    for (alt, part) in [(true, "ALT"), (false, "CTR")] {
        out += &format!("        <{part}>\n");
        for key in (0..36).map(key) {
            let text = keys.get(&(alt, key)).map_or("", String::as_str);
            out += &format!("            <CODE KEY=\"{key}\">{}</CODE>\n", escape(text));
        }
        out += &format!("        </{part}>\n");
    }
    out += "    </MacroCode>\n    <ShortcutCode Version=\"1.0\">\n";
    for (page, part) in slots.iter().zip(PAGES) {
        out += &format!("        <{part}>\n");
        for (n, entry) in page.iter().zip(1..).filter_map(|(e, n)| Some((n, (*e)?))) {
            let id = match entry {
                Entry::Item(kind) => format!("item {kind}"),
                Entry::Skill(id, level) => format!("skill {id} {level}"),
                Entry::Gesture(id) => format!("gesture {id}"),
            };
            let line = names.map_or(String::new(), |names| names.line(entry));
            let line = escape(&line);
            out += &format!("            <CODE KEY=\"{n}\" ID=\"{id}\">{line}</CODE>\n");
        }
        out += &format!("        </{part}>\n");
    }
    out + "    </ShortcutCode>\n</Config>\n"
}

fn read(file: PathBuf) -> Option<Set> {
    let text = std::fs::read_to_string(&file).ok()?;
    let name = text.split_once("<Name>")?.1.split_once("</Name>")?.0;
    Some(Set {
        name: words::unescape(name),
        keys: words::keys(&text),
        slots: slots(&text),
        file,
    })
}

/// TODO: of files that the original wrote only the keys are taken, since its shortcuts have names and no numbers; look the names
/// up when somebody wants to bring such a file.
fn slots(text: &str) -> Slots {
    let mut slots = Slots::default();
    let Some((_, text)) = text.split_once("<ShortcutCode") else {
        return slots;
    };
    let mut page = None;
    for line in text.lines().map(str::trim) {
        let tag = line.strip_prefix('<').and_then(|l| l.strip_suffix('>'));
        if let Some(n) = PAGES.iter().position(|p| tag == Some(p)) {
            page = Some(n);
        }
        let part = |name: &str| line.split_once(&format!("{name}=\""))?.1.split('"').next();
        let (Some(n), Some(id)) = (part("KEY"), part("ID")) else {
            continue;
        };
        let words: Vec<_> = id.split(' ').collect();
        let entry = match words[..] {
            ["skill", id, level] => {
                let skill = id.parse().ok().zip(level.parse().ok());
                skill.map(|(id, level)| Entry::Skill(id, level))
            }
            ["item", kind] => kind.parse().ok().map(Entry::Item),
            ["gesture", id] => id.parse().ok().map(Entry::Gesture),
            _ => None,
        };
        let n = n.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        let slot = page.zip(n).and_then(|(page, n)| slots[page].get_mut(n));
        if let Some(slot) = slot {
            *slot = entry;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn typed(macros: &mut Macros, desktop: &mut Desktop, id: u16, text: &str) {
        let (texts, small) = (texts(), Text::open(14).unwrap());
        macros.prepare(desktop, &texts, &small);
        let window = desktop.window(WINDOW).unwrap();
        window.focus_on(id);
        if let Some(Kind::Input(input)) = window.control(id).map(|c| &mut c.kind) {
            input.set(text);
        }
        macros.prepare(desktop, &texts, &small);
    }

    fn texts() -> Texts {
        Texts::open(Path::new("../../data")).unwrap()
    }

    #[test]
    fn sets_are_kept_and_changed() {
        let folder = std::env::temp_dir().join(format!("eco-macros-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (tables, skills) = (
            Tables::open(Path::new("../../data")).unwrap(),
            Skills::new(),
        );
        let names = Names {
            skills: &skills,
            tables: &tables,
        };
        let first = &tables.words.keys;
        let mut macros = Macros::default();
        let mut slots = macros.open(folder.clone(), 1, "", first, Slots::default());
        assert_eq!(
            (macros.name(), macros.key(false, 's')),
            ("Chara2", Some("/ui_skill"))
        );
        slots[0][11] = Some(Entry::Skill(3001, 2));
        slots[2][0] = Some(Entry::Gesture(4504));
        slots[1][4] = Some(Entry::Item(10_000_000));

        let (mut desktop, texts) = (Desktop::default(), texts());
        desktop.resize((1024, 768));
        macros.toggle(&mut desktop, &texts);
        let mut enter = |macros: &mut Macros, slots: &mut Slots, id, text: &str| {
            typed(macros, &mut desktop, id, text);
            let done = macros.command((WINDOW, OK), slots, &mut desktop, &texts, first, names);
            done.map(|rows| rows.len())
        };
        enter(&mut macros, &mut slots, EDIT + 3, "a <b> & \"c\"").unwrap();
        assert_eq!(macros.key(false, '3'), Some("a <b> & \"c\""));
        enter(&mut macros, &mut slots, NAME, "Two & more").unwrap();
        assert_eq!((macros.name(), macros.sets.len()), ("Two & more", 2));
        macros.drop(Some(EDIT), Entry::Gesture(4504), &slots, names);
        assert_eq!(macros.key(false, '0'), Some("/*smile"));
        slots[0][0] = Some(Entry::Skill(1, 1));
        macros.step(true, &mut slots, names);
        assert_eq!((macros.name(), slots[0][0]), ("Chara2", None));
        assert_eq!(slots[2][0], Some(Entry::Gesture(4504)));
        // The name of another set goes there.
        enter(&mut macros, &mut slots, NAME, "Two & more").unwrap();
        assert_eq!(slots[0][0], Some(Entry::Skill(1, 1)));

        // The next start.
        let mut macros = Macros::default();
        let mut slots = macros.open(folder.clone(), 0, "Chara2", first, Slots::default());
        assert_eq!(slots[0][11], Some(Entry::Skill(3001, 2)));
        assert_eq!(slots[1][4], Some(Entry::Item(10_000_000)));
        assert_eq!(macros.key(false, '3'), Some("a <b> & \"c\""));
        macros.delete(&mut slots);
        assert_eq!((macros.name(), macros.sets.len()), ("Two & more", 1));
        macros.delete(&mut slots);
        assert_eq!(macros.sets.len(), 1);
        while macros.create("more", &slots, None) {}
        assert_eq!(macros.sets.len(), MOST_SETS);
        // With no room for a set of its own the first one is used, and not emptied.
        let mut macros = Macros::default();
        let slots = macros.open(folder.clone(), 2, "", first, Slots::default());
        assert_eq!((macros.current, slots[0][0]), (0, Some(Entry::Skill(1, 1))));
        assert_eq!(macros.load(MOST_SETS), None);
        files::settle();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_typed_counts_with_enter_only() {
        let (texts, small) = (texts(), Text::open(14).unwrap());
        let (mut macros, mut desktop) = (Macros::default(), Desktop::default());
        desktop.resize((1024, 768));
        macros.toggle(&mut desktop, &texts);
        let text = |desktop: &mut Desktop| match &desktop.window(WINDOW)?.control(EDIT)?.kind {
            Kind::Input(input) => Some(input.text()),
            _ => None,
        };
        typed(&mut macros, &mut desktop, EDIT, "half");
        assert_eq!(text(&mut desktop).as_deref(), Some("half"));
        desktop.leave();
        macros.prepare(&mut desktop, &texts, &small);
        assert_eq!(text(&mut desktop).as_deref(), Some(""));
        let off = [false; 2];
        assert!(locked(off, false, 'V') && !locked(off, true, 'V'));
        assert!(!locked(off, false, 'C') && locked([true, false], false, 'C'));
        assert!(!locked([true, false], false, 'X'));
        assert_eq!([key(0), key(9), key(10), key(35)], ['0', '9', 'A', 'Z']);
    }
}
