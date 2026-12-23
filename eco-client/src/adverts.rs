//! Advertisements: the list of them, and the window that posts one.
//!
//! From eco.exe: list `0x7b7ef0`, `0x7b8bc0` and `0x7bad50`, posting `0x7b82a0`, `0x7b9f50` and `0x7ba710`, answers `0x7ba2a0` and `0x7ba4e0`,
//! joining `0x7ba6b0`, asking a master `0x7ba5f0`, whispering `0x7b80b0`.

use crate::info::Texts;
use crate::journey::{Deed, frame, head, spot};
use crate::quests::fill;
use crate::stock::cross;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet,
    Sprite, text,
};
use eco_protocol::journey::{self, Advert, Journey};

const LIST: u16 = 0x6A4;
const POST: u16 = 0x6F6;
pub const WINDOWS: [u16; 2] = [LIST, POST];
/// The menus of kinds, for the list and for the new one.
pub const KINDS: u16 = 0x69A;
pub const NEW_KINDS: u16 = 0x69B;

const KIND: u16 = 0x6A5;
const RIGHT: u16 = 0x6A6;
const LEFT: u16 = 0x6A7;
const UPDATE: u16 = 0x6A8;
/// Two for each row: joins or asks the master, and whispers.
const ROWS: u16 = 0x6A9;
const NEW: u16 = 0x6F4;
const TITLE: u16 = 0x101;
const TEXT: u16 = 0x102;
/// Kinds that have a party: a party, items, information. The last one is masters.
/// TODO: without chat rooms, which have packets of their own; add them with those.
const PARTY_KINDS: u8 = 3;
const LAST_KIND: u8 = 4;
/// Longest title and text, in bytes with their closing NUL (`0x7b9f50`).
const LIMITS: (usize, usize) = (0x40, 0xF0);

#[derive(Default)]
pub struct Adverts {
    /// From 1, once the window was open.
    kind: u8,
    page: i32,
    pages: i32,
    rows: Vec<Advert>,
    /// Asked for, and no answer yet.
    waits: bool,
    new_kind: u8,
    opens: Option<u16>,
}

fn typed(desktop: &mut Desktop, id: u16) -> String {
    match desktop
        .window(POST)
        .and_then(|w| w.control(id))
        .map(|c| &c.kind)
    {
        Some(Kind::Input(input)) => input.text(),
        _ => String::new(),
    }
}

impl Adverts {
    /// `0x7baa90`
    pub fn toggle(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        if desktop.window(LIST).is_some() {
            desktop.close(LIST);
            return None;
        }
        self.opens = Some(LIST);
        // An answer that never came does not keep the list shut.
        self.waits = false;
        self.ask(1, 0)
    }

    /// The list of parties (`0x7b7ef0`), from the menu of the own character.
    pub fn show(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        if desktop.window(LIST).is_none() {
            return self.toggle(desktop);
        }
        desktop.show(LIST);
        if self.kind == 1 { None } else { self.ask(1, 0) }
    }

    /// The window that posts one (`0x7b7df0`).
    pub fn show_post(&mut self, desktop: &mut Desktop) {
        if desktop.window(POST).is_some() {
            return desktop.show(POST);
        }
        self.opens = Some(POST);
        self.new_kind = 1;
    }

    fn ask(&mut self, kind: u8, page: i32) -> Option<Deed> {
        if std::mem::replace(&mut self.waits, true) {
            return None;
        }
        self.kind = kind;
        Some(Deed::Send(journey::adverts(kind, page)))
    }

    /// Something was chosen from a menu.
    pub fn turn_to(&mut self, menu: u16, kind: u32) -> Option<Deed> {
        let kind = kind as u8;
        if menu == NEW_KINDS {
            self.new_kind = kind;
            return None;
        }
        self.ask(kind, 0)
    }

    pub fn hear(&mut self, news: &Journey) -> Option<Deed> {
        let line = match *news {
            Journey::Adverts {
                kind,
                page,
                pages,
                ref rows,
            } => {
                let [page, pages] = [page, pages].map(|n| n.clamp(0, i32::MAX - 1));
                (self.kind, self.page, self.pages) = (kind, page, pages);
                self.rows = rows.iter().take(15).cloned().collect();
                self.waits = false;
                return None;
            }
            Journey::Posted(0..) => "GAME_RECRUIT_ADD_SUCCESS",
            Journey::Posted(-2) => "GAME_RECRUIT_ADD_ERR2",
            Journey::Posted(_) => "GAME_RECRUIT_ADD_ERR",
            Journey::Unposted(0..) => "GAME_RECRUIT_DEL_SUCCESS",
            Journey::Unposted(_) => "GAME_RECRUIT_DEL_ERR",
            Journey::Joined(result) => match result {
                0 => "GAME_RECRUIT_ERR_0",
                -1 => "GAME_RECRUIT_ERR_1",
                -2 => "GAME_RECRUIT_ERR_2",
                -3 => "GAME_RECRUIT_ERR_3",
                -4 => "GAME_RECRUIT_ERR_4",
                -5 => "GAME_RECRUIT_ERR_5",
                -6 => "GAME_RECRUIT_ERR_6",
                -7 => "GAME_RECRUIT_ERR_7",
                _ => return None,
            },
            Journey::WantsToJoin(person, ref name) => {
                return Some(Deed::LetIn(person, name.clone()));
            }
            _ => return None,
        };
        Some(Deed::Line(line))
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        in_party: bool,
        texts: &Texts,
    ) -> Vec<Deed> {
        let kinds = |menu| {
            let kinds = 0..u32::from(LAST_KIND);
            let name = |n| texts.get(&format!("GAME_RECRUIT_TYPE_{n}")).to_owned();
            Some(Deed::Menu(menu, kinds.map(|n| (name(n), n + 1)).collect()))
        };
        let last = (self.pages - 1).max(0);
        let deed = match (window, control) {
            (LIST, KIND) => kinds(KINDS),
            (LIST, UPDATE) => self.ask(self.kind, self.page),
            // The original asks for one page too many.
            (LIST, LEFT) if self.page <= 0 => self.ask(self.kind, last),
            (LIST, LEFT) => self.ask(self.kind, self.page - 1),
            (LIST, RIGHT) if self.page >= last => self.ask(self.kind, 0),
            (LIST, RIGHT) => self.ask(self.kind, self.page + 1),
            (LIST, NEW) => {
                self.show_post(desktop);
                None
            }
            (LIST, ROWS..NEW) => {
                let n = usize::from(control - ROWS);
                let row = self.rows.get(n / 2);
                row.map(|row| match n % 2 {
                    0 if self.kind == LAST_KIND => Deed::Bond(row.person),
                    0 if in_party => Deed::Line("GAME_SMSG_PARTY_JOINERR10"),
                    0 => Deed::Send(journey::join(row.person)),
                    _ => Deed::Whisper(row.name.clone()),
                })
            }
            (POST, KIND) => kinds(NEW_KINDS),
            (POST, OK) => {
                let (title, text) = (typed(desktop, TITLE), typed(desktop, TEXT));
                desktop.close(POST);
                return self.post(&title, &text);
            }
            (_, CLOSE | CANCEL) => {
                desktop.close(window);
                None
            }
            _ => None,
        };
        deed.into_iter().collect()
    }

    /// Nothing at all takes away the one that is there.
    fn post(&self, title: &str, text: &str) -> Vec<Deed> {
        if title.is_empty() && text.is_empty() {
            return vec![Deed::Send(journey::UNPOST.to_vec())];
        }
        let long = title.len() + 1 > LIMITS.0 || text.len() + 1 > LIMITS.1;
        let packet = journey::post(self.new_kind, title, text);
        let line = long.then_some(Deed::Line("GAME_RECRUIT_ADD_ERR"));
        // A text that is only a bit too long is sent all the same.
        line.into_iter().chain(packet.map(Deed::Send)).collect()
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let small = &painter.small;
        if let Some(id) = self.opens.take() {
            desktop.close(id);
            let mut window = match id {
                LIST => frame(
                    desktop,
                    id,
                    (715, 403),
                    texts.get("GAME_RECRUIT_TITLE"),
                    Some((80, 80)),
                ),
                _ => frame(
                    desktop,
                    id,
                    (208, 200),
                    texts.get("GAME_RECRUIT_SET_TITLE"),
                    None,
                ),
            };
            if id == LIST {
                window.at = (5, 50);
            } else {
                window.plain = true;
                window.controls = fields(&painter.small);
                window.focus_on(TITLE);
            }
            desktop.open(window);
        }
        let put = |place, line: &str, at| text(painter, place, Font::Small, line, BROWN, at);
        // In a field (`0x7b9c40`, `0x7b9d30`).
        let boxed = |[x, y, w, h]: [i32; 4]| Art::Light([x, y, x + w, y + h]);
        let kind = |n: u8| texts.get(&format!("GAME_RECRUIT_TYPE_{}", n.max(1) - 1));
        if let Some(window) = desktop.window(POST) {
            let label = |u, w, at| Art::Sprite(Sprite(Sheet::Labels, [u, 156, w, 12]), at);
            let line = texts.get("GAME_RECRUIT_TYPETEXT");
            window.art = vec![
                boxed([55, 20, 93, 16]),
                put([7, 24, 45, 10], line, At::Middle),
                put([55, 20, 93, 16], kind(self.new_kind), At::Middle),
                label(108, 36, (8, 42)),
                label(216, 24, (8, 78)),
            ];
        }
        let Some(window) = desktop.window(LIST) else {
            return;
        };
        let pages = [self.page + 1, self.pages].map(|n| n.to_string());
        let page = fill(
            texts.get("GAME_RECRUIT_PAGE"),
            &pages.each_ref().map(|p| &**p),
        );
        let mut art = vec![
            boxed([60, 24, 100, 16]),
            boxed([634, 24, 50, 16]),
            put(
                [10, 28, 45, 10],
                texts.get("GAME_RECRUIT_TYPETEXT"),
                At::Middle,
            ),
            put([60, 24, 100, 16], kind(self.kind), At::Middle),
            put([634, 24, 50, 16], &page, At::Middle),
        ];
        let word = |x, y, w| Some(Sprite(Sheet::Load, [x, y, w, 12]));
        let heads = [
            ([9, 48, 195, 66], word(94, 12, 25)),
            ([196, 48, 353, 66], word(0, 0, 25)),
            ([354, 48, 568, 66], word(195, 12, 25)),
            ([569, 48, 705, 66], word(0, 12, 48)),
        ];
        for (rect, label) in heads {
            head(&mut art, rect, label);
        }
        let mut controls = Vec::new();
        let button = |id, rect, sheet, at| Control::button(id, rect, sheet, at);
        for (i, row) in self.rows.iter().enumerate() {
            let y = 66 + 22 * i as i32;
            let parties = self.kind <= PARTY_KINDS;
            let name = match parties {
                true => format!("{}({})", small.cut(&row.name, 90), row.members),
                false => row.name.clone(),
            };
            let map = texts.map(row.map);
            // The buttons are in the field of the name.
            let cells = [
                (8, 188, 0, &row.title, At::Middle),
                (195, 124, 35, &name, At::Left),
                (353, 216, 0, &row.text, At::Middle),
                (568, 138, 0, &map, At::Middle),
            ];
            for (x, w, more, line, at) in cells {
                art.push(boxed([x, y, w + more, 23]));
                art.push(put([x, y, w, 23], &small.shorten(line, w), at));
            }
            controls.push(spot(0, [8, y, 706, y + 22], row.text.clone()));
            let at = |x| [x, y + 4, 18, 18];
            let id = ROWS + 2 * i as u16;
            let first = match parties {
                true => button(id, at(316), Sheet::Chat, (18, 180)).looks([0, 1, 0, 2, 3]),
                false => button(id, at(316), Sheet::Part27, (24, 100))
                    .looks([0, 1, 0, 2, 3])
                    .across(),
            };
            controls.push(first);
            controls.push(button(id + 1, at(334), Sheet::Chat, (54, 180)).looks([0, 1, 0, 2, 3]));
        }
        controls.extend([
            button(KIND, [162, 26, 14, 14], Sheet::Buttons, (238, 136)),
            button(NEW, [405, 23, 140, 17], Sheet::MapButtons, (0, 133)).looks([0, 1, 2, 3, 0]),
            button(UPDATE, [550, 23, 56, 17], Sheet::Screenshot, (0, 0)).looks([0, 1, 2, 3, 0]),
            button(LEFT, [615, 24, 16, 16], Sheet::Arrows, (194, 160)).looks([0, 1, 2, 3, 0]),
            button(RIGHT, [688, 24, 16, 16], Sheet::Arrows, (210, 160)).looks([0, 1, 2, 3, 0]),
            cross(715),
        ]);
        window.art = art;
        window.controls = controls;
    }
}

fn fields(text: &Text) -> Vec<Control> {
    let field = |id, rect, input| {
        let kind = Kind::Input(input);
        Control { id, rect, kind }
    };
    let mut title = Input::plain(30, text);
    title.ascii = false;
    let lines = Input::several(90, (188, 42), text);
    vec![
        Control::button(KIND, [152, 21, 14, 14], Sheet::Buttons, (238, 136)),
        field(TITLE, [11, 57, 199, 73], title),
        field(TEXT, [11, 93, 199, 135], lines),
        Control::button(OK, [33, 177, 56, 16], Sheet::Buttons, (0, 0)),
        Control::button(CANCEL, [119, 177, 56, 16], Sheet::Buttons, (56, 0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn pages_and_posting() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut desktop = Desktop::default();
        let mut adverts = Adverts::default();
        let asks = |kind, page| Deed::Send(journey::adverts(kind, page));
        assert_eq!(adverts.toggle(&mut desktop), Some(asks(1, 0)));
        let mut click = |adverts: &mut Adverts, control, party| {
            let mut deeds = adverts.command((LIST, control), &mut desktop, party, &texts);
            (deeds.len() < 2).then(|| deeds.pop()).flatten()
        };
        // Not before the answer.
        assert_eq!(click(&mut adverts, RIGHT, false), None);
        let row = Advert {
            person: 7,
            name: "Bea".into(),
            ..Default::default()
        };
        let hear = |adverts: &mut Adverts, page| {
            adverts.hear(&Journey::Adverts {
                kind: 2,
                page,
                pages: 3,
                rows: vec![row.clone()],
            })
        };
        hear(&mut adverts, 0);
        assert_eq!(click(&mut adverts, LEFT, false), Some(asks(2, 2)));
        hear(&mut adverts, 2);
        assert_eq!(click(&mut adverts, RIGHT, false), Some(asks(2, 0)));
        let join = Deed::Send(journey::join(7));
        assert_eq!(click(&mut adverts, ROWS, false), Some(join));
        let refused = Deed::Line("GAME_SMSG_PARTY_JOINERR10");
        assert_eq!(click(&mut adverts, ROWS, true), Some(refused));
        let whisper = Deed::Whisper("Bea".into());
        assert_eq!(click(&mut adverts, ROWS + 1, true), Some(whisper));
        assert_eq!(click(&mut adverts, ROWS + 2, false), None);
        adverts.kind = LAST_KIND;
        let asked = Some(Deed::Bond(7));
        assert_eq!(click(&mut adverts, ROWS, true), asked);

        assert_eq!(adverts.post("", ""), [Deed::Send(journey::UNPOST.to_vec())]);
        adverts.turn_to(NEW_KINDS, 3);
        let sent = Deed::Send(journey::post(3, "T", "").unwrap());
        assert_eq!(adverts.post("T", ""), [sent]);
        let refused = || Deed::Line("GAME_RECRUIT_ADD_ERR");
        assert_eq!(adverts.post(&"T".repeat(63), "").len(), 1);
        assert_eq!(adverts.post(&"T".repeat(64), ""), [refused()]);
        assert_eq!(adverts.post("T", &"T".repeat(255)).len(), 2);
        assert_eq!(adverts.post("T", &"T".repeat(256)), [refused()]);
    }
}
