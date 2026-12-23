//! What the owner lets the own partner say: the texts, their file and the window.
//!
//! From eco.exe: `CPartnerTalkWnd` `0x5cd1c0`, `0x5cd400` and `0x5ce690`, the file `0x5cdd60` and `0x5cfbf0`, what is said
//! `0x5d02e0`, what the server is told `0x5d0100`.

use crate::info::Texts;
use crate::look::Tables;
use crate::settings::decode;
use crate::stock::{self, Deed};
use crate::talk_show::{self, Preview};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Input, Kind, OK, Sheet, Window, message_box, question,
};
use eco_protocol::partner;
use std::path::PathBuf;

/// Neither is the number that the client gives it.
pub const TALK: u16 = 0x2A90;
pub const SURE: u16 = 0x2A91;
const LEAVE: u16 = 0x2A97;
pub const SAVE: u16 = 0x2A98;
/// The buttons that open a list.
pub const SITUATIONS: u16 = 0x2A9A;
pub const CHANCES: u16 = 0x2A9B;
const RESET: u16 = 0x2A9D;
const LINE: u16 = 0x2AA0;

const SIZE: (i32, i32) = (380, 320);
/// Bytes, as half of the letters are wide.
const LONGEST: usize = 0x7C;

#[derive(Debug, Clone, Default, PartialEq)]
struct Own {
    event: u32,
    chance: u8,
    text: String,
}

/// What is done once the question is answered.
#[derive(Clone, Copy)]
enum Asked {
    Leave,
    Situation(usize),
    Reset,
}

#[derive(Default)]
pub struct Talks {
    folder: PathBuf,
    file: PathBuf,
    pub item: u32,
    all: Vec<Own>,
    shown: usize,
    chance: u8,
    asked: Option<Asked>,
    pub preview: Preview,
}

/// Wide letters count twice.
fn cut(text: &str) -> String {
    let mut left = LONGEST;
    let fits = |c: &char| {
        let size = if c.is_ascii() { 1 } else { 2 };
        let fits = size <= left;
        left = left.saturating_sub(size);
        fits
    };
    text.chars().take_while(fits).collect()
}

/// Records end with a form feed and a line break: event, which chance, chance in percent, text.
fn read(file: &str, all: &mut [Own]) {
    for record in file.split('\x0C') {
        let mut cells = record.trim_start_matches(['\r', '\n']).splitn(4, ',');
        let mut number = || cells.next()?.trim().parse::<u32>().ok();
        let (Some(event), Some(_), Some(percent)) = (number(), number(), number()) else {
            continue;
        };
        let text = cut(cells.next().unwrap_or_default());
        if let Some(own) = all.iter_mut().find(|o| o.event == event) {
            (own.chance, own.text) = (percent.min(100) as u8, text);
        }
    }
}

fn write(all: &[Own]) -> Vec<u8> {
    let mut file = "\u{FEFF}".to_owned();
    for own in all {
        let (which, percent) = (own.chance / 20, own.chance);
        file += &format!("{},{which},{percent},{}\x0C\r\n", own.event, own.text);
    }
    file.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

impl Talks {
    /// Where the files are.
    /// TODO: by the number of the character, not its name; add the server's when one plays on two servers.
    pub fn keep_in(&mut self, folder: PathBuf) {
        self.folder = folder;
    }

    /// Another partner is worn.
    pub fn of(&mut self, item: u32, me: u32, tables: &Tables) {
        let events = tables.pets.talks.get(&item).into_iter().flatten();
        let own = |&event| Own {
            event,
            ..Default::default()
        };
        self.all = events.map(own).collect();
        self.item = item;
        self.file = self.folder.join(format!("{me}/{item}.txt"));
        if !self.all.is_empty() {
            let file = std::fs::read(&self.file).unwrap_or_default();
            read(&decode(&file), &mut self.all);
        }
    }

    /// Whether this partner can be told what to say.
    pub fn any(&self) -> bool {
        !self.all.is_empty()
    }

    /// How often each is said, for the server.
    pub fn told(&self) -> Vec<u8> {
        let said = self.all.iter().filter(|o| o.chance > 0);
        let chances: Vec<_> = said.map(|o| (o.event, o.chance)).collect();
        partner::talks(self.item, &chances)
    }

    /// The text of the owner for this, empty if there is none. None: this partner does not have the situation, and then
    /// nothing is answered. What the server says by itself comes in any case.
    pub fn say(&self, item: u32, event: u32) -> Option<&str> {
        if item != self.item {
            return Some("");
        }
        let own = self.all.iter().find(|o| o.event == event);
        own.map(|o| o.text.as_str())
    }

    pub fn open(&mut self, desktop: &mut Desktop, texts: &Texts, tables: &Tables, text: &Text) {
        if self.all.is_empty() {
            return;
        }
        // `0x5cd1c0`
        if desktop.window(TALK).is_some() {
            return desktop.show(TALK);
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: TALK,
            at: ((w - SIZE.0) / 2, (h - SIZE.1) / 2),
            size: SIZE,
            title: Some(texts.get("GAME_PARTNERTALKWND_TITTLE").to_owned()),
            ..Default::default()
        });
        self.asked = None;
        self.preview = Preview::default();
        self.situation(0, desktop, texts, tables, text);
    }

    /// The rows of a list. The situation that shows is not one of them.
    pub fn choices(&self, control: u16, texts: &Texts, tables: &Tables) -> Vec<(String, u16)> {
        if control == CHANCES {
            let name = |n| texts.get(&format!("GAME_PARTNERTALKWND_PROBABILITY{n}"));
            return (0..6).map(|n| (name(n).to_owned(), n)).collect();
        }
        let all = self.all.iter().zip(0..);
        let others = all.filter(|(_, n)| usize::from(*n) != self.shown);
        others.map(|(o, n)| (name(o.event, tables), n)).collect()
    }

    pub fn choose(
        &mut self,
        control: u16,
        row: usize,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
        text: &Text,
    ) {
        if control == CHANCES {
            self.chance = (row.min(5) * 20) as u8;
            let typed = typed(desktop);
            self.show(&typed, desktop, texts, tables, text);
        } else if self.changed(desktop) {
            let asked = Asked::Situation(row);
            self.ask(asked, "CHANGE_WARNING", desktop, texts, text);
        } else {
            self.situation(row, desktop, texts, tables, text);
        }
    }

    fn ask(&mut self, asked: Asked, line: &str, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        self.asked = Some(asked);
        let line = texts.get(&format!("GAME_PARTNERTALKWND_{line}"));
        desktop.open(question(SURE, line, text, desktop.size));
    }

    fn changed(&self, desktop: &mut Desktop) -> bool {
        let own = self.all.get(self.shown);
        own.is_some_and(|o| o.chance != self.chance || o.text != typed(desktop))
    }

    pub fn command(
        &mut self,
        (window, control): (u16, u16),
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
        text: &Text,
    ) -> Option<Deed> {
        if window == SURE {
            desktop.close(SURE);
            match self.asked.take().filter(|_| control == OK)? {
                Asked::Leave => desktop.close(TALK),
                Asked::Situation(n) => self.situation(n, desktop, texts, tables, text),
                Asked::Reset => {
                    for own in &mut self.all {
                        (own.chance, own.text) = Default::default();
                    }
                    self.situation(self.shown, desktop, texts, tables, text);
                    self.save(desktop, texts, text);
                    return Some(Deed::Send(self.told()));
                }
            }
            return None;
        }
        match control {
            CLOSE | LEAVE if self.changed(desktop) => {
                self.ask(Asked::Leave, "SAVE_WARNING", desktop, texts, text);
            }
            CLOSE | LEAVE => desktop.close(TALK),
            RESET => self.ask(Asked::Reset, "RESET_CONFIRM", desktop, texts, text),
            talk_show::TOGGLE => {
                self.preview.open = !self.preview.open;
                let typed = typed(desktop);
                self.show(&typed, desktop, texts, tables, text);
            }
            SAVE => {
                let own = self.all.get_mut(self.shown)?;
                (own.chance, own.text) = (self.chance, cut(&typed(desktop)));
                self.situation(self.shown, desktop, texts, tables, text);
                if self.save(desktop, texts, text) {
                    let line = texts.get("GAME_PARTNERTALKWND_SAVE_OK");
                    return Some(Deed::Line(line.to_owned()));
                }
            }
            _ => self.preview.command(control, &typed(desktop)),
        }
        None
    }

    /// Gives whether it worked.
    fn save(&self, desktop: &mut Desktop, texts: &Texts, text: &Text) -> bool {
        let folder = self.file.parent().unwrap_or(&self.folder);
        let done = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&self.file, write(&self.all)));
        if done.is_err() {
            let line = texts.get("GAME_PARTNERTALKWND_SAVE_NG2");
            desktop.open(message_box(line, text, desktop.size));
        }
        done.is_ok()
    }

    fn situation(
        &mut self,
        n: usize,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
        text: &Text,
    ) {
        let Some(own) = self.all.get(n) else {
            return;
        };
        (self.shown, self.chance) = (n, own.chance);
        let words = own.text.clone();
        self.show(&words, desktop, texts, tables, text);
    }

    fn show(
        &self,
        words: &str,
        desktop: &mut Desktop,
        texts: &Texts,
        tables: &Tables,
        text: &Text,
    ) {
        let (Some(window), Some(own)) = (desktop.window(TALK), self.all.get(self.shown)) else {
            return;
        };
        let get = |name: &str| texts.get(&format!("GAME_PARTNERTALKWND_{name}"));
        // `0x5ce9c0`
        let wide = |[l, t, r, b]: [i32; 4]| [l - 1, t - 1, r + 1, b + 1];
        let mut art = Vec::new();
        for (at, name) in [
            ((14, 64), "STC_SITUATION"),
            ((14, 99), "STC_PROBABILITY"),
            ((350, 99), "STC_PERCENT"),
            ((8, 134), "STC_EDIT"),
        ] {
            art.push(Art::Text(
                Font::Usual,
                at,
                get(name).to_owned(),
                DARK_BROWN,
                false,
            ));
        }
        for (n, line) in get("STC_COMMENT").split("$r").enumerate() {
            let at = (44, 219 + text.line() * n as i32);
            art.push(Art::Text(Font::Usual, at, line.to_owned(), BROWN, false));
        }
        let item = tables.items.get(&self.item);
        let partner = item.map_or(String::new(), |i| i.name.clone());
        art.push(Art::Text(Font::Usual, (14, 29), partner, BROWN, false));
        let often = get(&format!("PROBABILITY{}", self.chance / 20)).to_owned();
        for (rect, line) in [
            ([80, 60, 340, 80], name(own.event, tables)),
            ([80, 95, 280, 115], often),
            ([310, 95, 345, 115], self.chance.to_string()),
        ] {
            art.push(Art::Dark(wide(rect)));
            let at = (rect[0] + 4, rect[1] + 4);
            art.push(Art::Text(Font::Usual, at, line, u32::MAX, false));
        }
        art.push(Art::Dark(wide([80, 130, 340, 205])));
        let width = SIZE.0
            + if self.preview.open {
                talk_show::MORE
            } else {
                0
            };
        window.size.0 = width;
        let button = |id, x, y, w, h, sheet, from| {
            Control::button(id, [x, y, w, h], sheet, from).looks([0, 1, 0, 3, 2])
        };
        let mut controls = vec![
            stock::cross(width),
            button(SITUATIONS, 342, 60, 18, 19, Sheet::World01, (0, 112)).across(),
            button(CHANCES, 282, 95, 18, 19, Sheet::World01, (0, 112)).across(),
            button(RESET, 20, 285, 73, 21, Sheet::Samples, (73, 0)),
            button(SAVE, 210, 285, 73, 21, Sheet::Samples, (0, 0)),
            button(LEAVE, 290, 285, 73, 21, Sheet::Samples, (0, 84)),
        ];
        controls.extend(self.preview.controls());
        let mut input = Input::several(LONGEST, (260, 75), text);
        (input.bare, input.bytes, input.most) = (true, true, 5);
        input.set(words);
        controls.push(Control {
            id: LINE,
            rect: [80, 130, 340, 205],
            kind: Kind::Input(input),
        });
        (window.art, window.controls) = (art, controls);
        self.preview.show(window);
        window.focus_on(LINE);
    }
}

fn name(event: u32, tables: &Tables) -> String {
    let event = tables.pets.events.iter().find(|e| e.0 == event);
    event.map_or(String::new(), |e| e.1.clone())
}

/// The text in the window.
pub fn typed(desktop: &mut Desktop) -> String {
    let window = desktop.window(TALK);
    match window.and_then(|w| w.control(LINE)).map(|c| &c.kind) {
        Some(Kind::Input(input)) => input.text(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_keeps_the_texts() {
        let own = |event, chance, text: &str| Own {
            event,
            chance,
            text: text.to_owned(),
        };
        let all = [own(10_000, 40, "Hi, name!\nAgain"), own(10_002, 0, "")];
        let mut read_back = [own(10_000, 0, ""), own(10_002, 100, "x")];
        read(&decode(&write(&all)), &mut read_back);
        assert_eq!(read_back, all);
        // Situations that it does not have, and rubbish.
        read(
            "5,1,20,no\x0C\r\nabc\x0C\r\n10002,1,900,yes",
            &mut read_back,
        );
        assert_eq!(read_back[1], own(10_002, 100, "yes"));
        assert_eq!(cut(&"é".repeat(70)).chars().count(), 62);
    }

    #[test]
    fn what_it_says() {
        let own = |event, text: &str| Own {
            event,
            text: text.to_owned(),
            ..Default::default()
        };
        let talks = Talks {
            item: 7,
            all: vec![own(10_000, "Hi"), own(10_002, "")],
            ..Default::default()
        };
        assert_eq!(talks.say(7, 10_000), Some("Hi"));
        assert_eq!(talks.say(7, 10_002), Some(""));
        assert_eq!(talks.say(7, 10_003), None);
        assert_eq!(talks.say(8, 10_003), Some(""));
    }
}
