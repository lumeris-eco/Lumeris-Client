//! Windows about possession: the word for an item of one's own, the catalogue of items to sit in, and one of them.
//!
//! From eco.exe: the word `0x68ea70`, `0x68f290` and `0x690980`, the catalogue `0x7fe910`, `0x7fe5a0`, `0x801000`, `0x7ffa80`, `0x7ffd90`, `0x8001e0`,
//! `0x800aa0` and `0x801030`, one item `0x7fe6b0`, `0x800bf0`, `0x7ffc30`, `0x800320` and `0x7ffcf0`.

use crate::hud::wrap;
use crate::info::Texts;
use crate::places::{ABOUT, CATALOGUE};
use crate::stock::{self, Shelf, cross};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Slot,
    Sprite, Window, question, text as place_text,
};
use eco_protocol::item::Item;
use eco_protocol::possession::{About, ask_about, ask_catalogue};
use winit::keyboard::NamedKey;

const WORD: u16 = 0x34;
/// Whether to end the guide. Not a number of the client.
const ENDS: u16 = 0x2BA3;

const EDIT: u16 = 0x10;
const PLACES: u16 = 0x2B90;
const FIRST: u16 = 0x2B91;
const BACK: u16 = 0x2B92;
const NEXT: u16 = 0x2B93;
const LAST: u16 = 0x2B94;
const ROW: u16 = 0x2B95;
const REFRESH: u16 = 0x2BA2;

const ROWS: usize = 5;
const STEP: i32 = 60;
const PAGES: u16 = 400;
/// From the last press to the question for another page, and between two questions about an item.
const PAUSE_SECONDS: f32 = 0.5;
/// Different here: the client waits for ever.
const ANSWER_SECONDS: f32 = 10.0;
/// Under a title and between two parts.
const LINE: Sprite = Sprite(Sheet::Frames, [16, 84, 16, 16]);

pub enum Deed {
    Send(Vec<u8>),
    /// Into this place of an item of one's own, with a word.
    Possess(u8, String),
    /// The player chooses a place for the catalogue.
    Places,
}

struct Catalogue {
    place: u8,
    page: u16,
    /// Number on the ground, word and item.
    rows: Vec<(u32, String, Item)>,
    /// They show only once the page is complete.
    complete: bool,
    /// How long the server has not answered.
    asked: Option<f32>,
    /// Until the page is asked for.
    turns: Option<f32>,
    /// None on a page that has just come (`0x801030`).
    selected: Option<usize>,
}

#[derive(Default)]
pub struct GuestUi {
    /// The place that a word is being written for, and where that window was.
    word: Option<u8>,
    word_at: Option<(i32, i32)>,
    catalogue: Option<Catalogue>,
    /// The item that the player is guided to.
    pub about: Option<About>,
    /// How long nobody can ask about one again.
    wait: f32,
}

pub fn owns(window: u16) -> bool {
    matches!(window, WORD | CATALOGUE | ABOUT | ENDS)
}

fn input(rect: [i32; 4], max: usize, text: &Text) -> Input {
    let mut input = Input::plain(max, text);
    input.ascii = false;
    input.digits = rect[2] - rect[0] < 50;
    input
}

/// The values of an item, each only if there is one. The order in the packet is another one (`0x86c030`).
fn values(about: &About) -> [String; 12] {
    let one = |n: i64| if n > 0 { n.to_string() } else { String::new() };
    let at = |i: usize| one(about.values[i].into());
    let two = |low: usize, high: usize| match about.values[high] {
        ..=0 => String::new(),
        n => format!("{}-{n}", about.values[low]),
    };
    let most = |i: usize| one(about.most[i].into());
    [
        one(about.level.into()),
        two(0, 3),
        two(6, 7),
        at(8),
        at(9),
        at(10),
        at(11),
        at(12),
        at(13),
        most(0),
        most(1),
        most(2),
    ]
}

impl Catalogue {
    fn ask(&mut self) -> Deed {
        (self.asked, self.turns) = (Some(0.0), None);
        (self.complete, self.selected) = (false, None);
        self.rows.clear();
        Deed::Send(ask_catalogue(self.place, self.page))
    }

    fn shown(&self) -> &[(u32, String, Item)] {
        if self.complete {
            &self.rows[..self.rows.len().min(ROWS)]
        } else {
            &[]
        }
    }
}

impl GuestUi {
    /// Asks for the word that others read at the item (`0x68ea70`).
    pub fn write(&mut self, place: u8, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        if desktop.window(WORD).is_some() {
            return desktop.show(WORD);
        }
        self.word = Some(place);
        let (width, height) = desktop.size;
        let rect = [10, 26, 190, 64];
        let mut window = Window {
            id: WORD,
            plain: true,
            at: self
                .word_at
                .unwrap_or(((width - 264) / 2, (height - 75) / 2)),
            size: (264, 75),
            title: Some(texts.get("GAME_POSSESS_COMMENT").to_owned()),
            controls: vec![
                Control {
                    id: EDIT,
                    rect,
                    kind: Kind::Input(input(rect, 90, text)),
                },
                Control::button(OK, [202, 25, 56, 16], Sheet::Buttons, (0, 0)),
                Control::button(CANCEL, [202, 46, 56, 16], Sheet::Buttons, (56, 0)),
            ],
            ..Default::default()
        };
        window.focus_on(EDIT);
        desktop.open(window);
    }

    /// Opens the catalogue, with the first page for the right hand. It stays as it is if it is open.
    pub fn open(&mut self, desktop: &mut Desktop, texts: &Texts) -> Option<Deed> {
        if desktop.window(CATALOGUE).is_some() {
            return None;
        }
        desktop.open(Window {
            id: CATALOGUE,
            at: (desktop.size.0 - 8 - 294, 176),
            size: (294, 368),
            title: Some(texts.get("GAME_TRANSCATALOGWND_TITLE").to_owned()),
            ..Default::default()
        });
        self.catalogue = None;
        self.choose(0)
    }

    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts) -> Option<Deed> {
        if desktop.window(CATALOGUE).is_some() {
            self.close(desktop);
            return None;
        }
        self.open(desktop, texts)
    }

    /// The first page for a place.
    pub fn choose(&mut self, place: u8) -> Option<Deed> {
        let catalogue = self.catalogue.insert(Catalogue {
            place,
            page: 1,
            rows: Vec::new(),
            complete: false,
            asked: None,
            turns: None,
            selected: None,
        });
        Some(catalogue.ask())
    }

    /// The catalogue, and with it what it has led to.
    pub fn close(&mut self, desktop: &mut Desktop) {
        desktop.close(CATALOGUE);
        self.catalogue = None;
        self.forget(desktop);
    }

    /// Ends the guide.
    pub fn forget(&mut self, desktop: &mut Desktop) {
        desktop.close(ABOUT);
        desktop.close(ENDS);
        self.about = None;
    }

    pub fn row(&mut self, ground: u32, word: String, item: Item) {
        if let Some(catalogue) = &mut self.catalogue {
            catalogue.rows.push((ground, word, item));
        }
    }

    pub fn page(&mut self, page: u16) {
        if let Some(catalogue) = &mut self.catalogue {
            (catalogue.page, catalogue.complete, catalogue.asked) = (page, true, None);
        }
    }

    pub fn tell(&mut self, about: About, desktop: &mut Desktop, texts: &Texts) {
        if desktop.window(ABOUT).is_none() {
            desktop.open(Window {
                id: ABOUT,
                at: (200, 200),
                size: (182, 310),
                title: Some(texts.get("GAME_TRANSSTATUSWND_TITLE").to_owned()),
                ..Default::default()
            });
        }
        self.about = Some(about);
    }

    fn ask(&mut self, ground: u32, item: u32) -> Option<Deed> {
        if self.wait > 0.0 {
            return None;
        }
        self.wait = PAUSE_SECONDS;
        Some(Deed::Send(ask_about(ground, item)))
    }

    /// `forbids`: whether a word may not be said. Gives the name of a text for a message box as an error.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        (texts, text): (&Texts, &Text),
        forbids: impl Fn(&str) -> bool,
    ) -> Result<Option<Deed>, &'static str> {
        match (window, control) {
            (WORD, OK) => {
                let Some(window) = desktop.window(WORD) else {
                    return Ok(None);
                };
                let mut word = String::new();
                if let Some(Kind::Input(input)) = window.control(EDIT).map(|c| &mut c.kind) {
                    word = input.text();
                    if forbids(&word) {
                        input.set("");
                        window.focus_on(EDIT);
                        return Err("GAME_NGWORD_FIND");
                    }
                }
                let place = self.leave_word(desktop);
                return Ok(place.map(|place| Deed::Possess(place, word)));
            }
            (WORD, _) => {
                self.leave_word(desktop);
            }
            // The guide goes on without it (`0x7ffc80`).
            (CATALOGUE, CLOSE) => {
                desktop.close(CATALOGUE);
                self.catalogue = None;
            }
            (CATALOGUE, PLACES) => return Ok(Some(Deed::Places)),
            (CATALOGUE, _) => return Ok(self.turn(control, desktop)),
            (ABOUT, REFRESH) => {
                if let Some((ground, item)) = self.about.as_ref().map(|a| (a.ground, a.item)) {
                    return Ok(self.ask(ground, item));
                }
            }
            (ABOUT, CLOSE) => {
                let message = texts.get("GAME_TRANSSTATUSWND_CLOSE");
                desktop.open(question(ENDS, message, text, desktop.size));
            }
            (ENDS, OK) => self.forget(desktop),
            (ENDS, _) => desktop.close(ENDS),
            _ => {}
        }
        Ok(None)
    }

    /// Everything, on the way to another map (`0x606f20`).
    pub fn leave(&mut self, desktop: &mut Desktop) {
        self.leave_word(desktop);
        self.close(desktop);
    }

    fn leave_word(&mut self, desktop: &mut Desktop) -> Option<u8> {
        let window = desktop.take(WORD);
        self.word_at = window.map(|w| w.at).or(self.word_at);
        self.word.take()
    }

    /// Another page, or another place.
    fn turn(&mut self, control: u16, desktop: &mut Desktop) -> Option<Deed> {
        let catalogue = self.catalogue.as_mut().filter(|c| c.asked.is_none())?;
        match control {
            FIRST => catalogue.page = 1,
            LAST => catalogue.page = 0,
            BACK | NEXT => {
                let page = catalogue.page;
                let page = if control == NEXT {
                    page.saturating_add(1)
                } else {
                    page.saturating_sub(1)
                };
                catalogue.page = page.clamp(1, PAGES);
                catalogue.turns = Some(PAUSE_SECONDS);
                return None;
            }
            // Enter in the number.
            OK => {
                let window = desktop.window(CATALOGUE)?;
                if let Kind::Input(input) = &mut window.control(EDIT)?.kind {
                    let page: u16 = input.text().parse().unwrap_or(1);
                    catalogue.page = page.clamp(1, PAGES);
                    input.set(&catalogue.page.to_string());
                }
            }
            _ => return None,
        }
        Some(catalogue.ask())
    }

    /// Up or down in the catalogue, from the last row to the first.
    /// TODO: as often as the system repeats a key, not after 10 and then every 5 frames.
    pub fn key(&mut self, key: NamedKey) {
        let Some(catalogue) = &mut self.catalogue else {
            return;
        };
        let last = catalogue.shown().len().checked_sub(1);
        catalogue.selected = match (key, catalogue.selected) {
            (NamedKey::ArrowUp, Some(row @ 1..)) => Some(row - 1),
            (NamedKey::ArrowUp, _) => last,
            (NamedKey::ArrowDown, Some(row)) if Some(row) < last => Some(row + 1),
            (NamedKey::ArrowDown, _) => last.and(Some(0)),
            _ => return,
        };
    }

    /// What was clicked, and what runs out.
    pub fn update(&mut self, dt: f32, desktop: &mut Desktop) -> Option<Deed> {
        self.wait -= dt;
        desktop.dropped.take_if(|d| d.from == CATALOGUE);
        let twice = desktop.twice.take_if(|(window, _)| *window == CATALOGUE);
        let catalogue = self.catalogue.as_mut()?;
        if let Some(asked) = &mut catalogue.asked {
            *asked += dt;
            if *asked > ANSWER_SECONDS {
                catalogue.asked = None;
            }
        }
        let of = |id| catalogue.rows.iter().position(|(ground, ..)| *ground == id);
        let pressed = desktop.carried().filter(|(window, _)| *window == CATALOGUE);
        if let Some(row) = pressed.or(twice).and_then(|(_, id)| of(id)) {
            catalogue.selected = Some(row);
        }
        if let Some(turns) = &mut catalogue.turns {
            *turns -= dt;
            if *turns <= 0.0 {
                return Some(catalogue.ask());
            }
        }
        let (ground, _, item) = &catalogue.rows[twice.and_then(|(_, id)| of(id))?];
        let (ground, item) = (*ground, item.kind);
        self.ask(ground, item)
    }

    /// Fills the windows just before they are drawn.
    pub fn prepare(
        &mut self,
        map: &str,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let active = desktop.active() == Some(CATALOGUE);
        let pressed = desktop.pressed();
        // Font 1 (`0x68f290`).
        let word = desktop.window(WORD).and_then(|w| w.control(EDIT));
        if let Some(Kind::Input(input)) = word.map(|c| &mut c.kind) {
            input.shrink(&painter.small);
        }
        if let Some((window, catalogue)) = desktop.window(CATALOGUE).zip(self.catalogue.as_ref()) {
            catalogue.fill(window, active, pressed, map, shelf, painter);
        }
        if let Some((window, about)) = desktop.window(ABOUT).zip(self.about.as_ref()) {
            fill(window, about, shelf.texts, &painter.tiny);
        }
    }
}

impl Catalogue {
    fn fill(
        &self,
        window: &mut Window,
        active: bool,
        pressed: Option<Command>,
        map: &str,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let (font, small, texts) = (&painter.text, &painter.small, shelf.texts);
        let free = self.asked.is_none();
        let button = |id, x, sheet, (u, v), looks| {
            Control::button(id, [x, 21, 16, 16], sheet, (u, v)).looks(looks)
        };
        let page = [184, 19, 219, 37];
        let mut number = input(page, 3, font);
        number.set(&self.page.to_string());
        let list = Control::button(PLACES, [118, 21, 18, 19], Sheet::World01, (0, 112));
        let mut controls = vec![
            cross(window.size.0),
            list.looks([0, 1, 2, 3, 0]).across(),
            button(FIRST, 148, Sheet::Part36, (192, 0), [0, 20, 0, 21, 0]),
            button(BACK, 166, Sheet::Part23, (0, 240), [0, 40, 0, 0, 0]),
            button(NEXT, 252, Sheet::Part23, (32, 240), [0, 40, 0, 0, 0]),
            button(LAST, 270, Sheet::Part36, (208, 0), [0, 20, 0, 21, 0]),
        ];
        for control in &mut controls[1..] {
            let held = pressed == Some((CATALOGUE, control.id));
            if let Kind::Button {
                sprite,
                enabled,
                looks,
                ..
            } = &mut control.kind
            {
                // A place can be chosen at any time (`0x7ffa80`).
                *enabled = free || control.id == PLACES;
                // Pressed, these two are in another file.
                let u = [(BACK, 130), (NEXT, 162)]
                    .iter()
                    .find(|(id, _)| *id == control.id);
                if let Some((_, u)) = u.filter(|_| held) {
                    (*sprite, *looks) = (Sprite(Sheet::Part22, [*u, 219, 16, 16]), [0; 5]);
                }
            }
        }
        controls.push(Control {
            id: EDIT,
            rect: page,
            kind: Kind::Input(number),
        });
        controls.push(Control {
            id: 0,
            rect: [8, 41, 252, 55],
            kind: Kind::Tip(map.to_owned()),
        });
        let text = |font, x, y, line: String| Art::Text(font, (x, y), line, BROWN, false);
        let place = texts.get(&format!("GAME_POSSESS_PLACE_{}", self.place));
        window.art = vec![
            Art::Stretch(LINE, [1, 59, 293, 76]),
            // `0x7ffd90`
            Art::Light([4, 20, 119, 39]),
            text(Font::Small, 9, 25, small.shorten(place, 113)),
            text(Font::Usual, 8, 41, font.shorten(map, 244)),
            text(Font::Usual, 220, 22, "/".into()),
            place_text(
                painter,
                [230, 22, 14, 14],
                Font::Usual,
                PAGES.to_string(),
                BROWN,
                At::Middle,
            ),
        ];
        for (i, (ground, word, item)) in self.shown().iter().enumerate() {
            let y = STEP * i as i32;
            if Some(i) == self.selected {
                let color = if active { 0xC000_00FF } else { 0x8000_00FF };
                window
                    .art
                    .push(Art::Fill([10, y + 60, 280, y + 120], color));
            }
            let frame = Sprite(Sheet::Part28, [167, 79, 36, 36]);
            window.art.push(Art::Sprite(frame, (16, y + 64)));
            if let Some((picture, (w, h), tint)) = shelf.slot(item, false).picture {
                let (x, y) = (34 - w / 2, y + 82 - h / 2);
                let to = [x, y, x + w, y + h];
                window
                    .art
                    .push(Art::Picture(picture, to, [0, 0, w, h], tint));
            }
            let name = stock::name(item, shelf.tables, texts);
            window.art.extend([
                text(Font::Small, 57, y + 75, small.shorten(&name, 212)),
                text(Font::Usual, 57, y + 100, font.cut(word, 200).to_owned()),
            ]);
            let mut lines = wrap(word, 181, font);
            lines.truncate(3);
            let what = texts.get("GAME_POSSESS_ITEM");
            controls.push(Control {
                id: ROW + i as u16,
                rect: [10, y + 60, 280, y + 120],
                kind: Kind::Slot(Slot {
                    item: Some(*ground),
                    tip: format!("{what}\n{name}\n{}", lines.join("\n")),
                    ..Default::default()
                }),
            });
        }
        window.refill(controls);
    }
}

fn fill(window: &mut Window, about: &About, texts: &Texts, tiny: &Text) {
    let info = texts.get("GAME_TRANSSTATUSWND_INFO").replace("$r", "\n");
    let info: Vec<_> = info.lines().flat_map(|l| wrap(l, 162, tiny)).collect();
    let refresh = Control::button(REFRESH, [50, 280, 78, 17], Sheet::Sort, (129, 70));
    window.refill(vec![cross(window.size.0), refresh.looks([0, 1, 0, 3, 0])]);
    window.art = vec![
        Art::Stretch(LINE, [1, 200, 181, 216]),
        Art::Text(Font::Tiny, (14, 209), info.join("\n"), BROWN, false),
    ];
    for (i, value) in values(about).into_iter().enumerate() {
        let y = 24 + 14 * i as i32;
        let label = texts
            .get(&format!("GAME_TRANSSTATUSWND_PARAM{i}"))
            .to_owned();
        for (x, line) in [(14, label), (114, value)] {
            window
                .art
                .push(Art::Text(Font::Small, (x, y), line, BROWN, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn sent(deed: Option<Deed>) -> Vec<u8> {
        match deed {
            Some(Deed::Send(packet)) => packet,
            _ => Vec::new(),
        }
    }

    #[test]
    fn pages_of_the_catalogue() {
        let data = Path::new("../../data");
        let (texts, text) = (Texts::open(data).unwrap(), Text::open(14).unwrap());
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let mut ui = GuestUi::default();
        assert_eq!(sent(ui.open(&mut desktop, &texts)), ask_catalogue(0, 1));
        assert!(ui.open(&mut desktop, &texts).is_none(), "it is open");
        let mut use_it = |ui: &mut GuestUi, control| {
            let used = (CATALOGUE, control);
            let deed = ui.command(used, &mut desktop, (&texts, &text), |_| false);
            sent(deed.unwrap())
        };
        assert!(
            use_it(&mut ui, LAST).is_empty(),
            "the server has not answered"
        );
        ui.row(1_000_000_001, "Hi".into(), Item::default());
        assert!(ui.catalogue.as_ref().unwrap().shown().is_empty());
        ui.page(1);
        assert_eq!(ui.catalogue.as_ref().unwrap().shown().len(), 1);
        for control in [BACK, NEXT, NEXT] {
            assert!(use_it(&mut ui, control).is_empty());
        }
        let mut other = Desktop::default();
        assert!(ui.update(0.4, &mut other).is_none());
        assert_eq!(sent(ui.update(0.2, &mut other)), ask_catalogue(0, 3));
        ui.update(ANSWER_SECONDS + 0.1, &mut other);
        assert_eq!(use_it(&mut ui, LAST), ask_catalogue(0, 0));
        ui.page(7);
        for n in 0..9 {
            ui.row(n, String::new(), Item::default());
        }
        assert_eq!(ui.catalogue.as_ref().unwrap().shown().len(), ROWS);
        let mut key = |key| {
            ui.key(key);
            ui.catalogue.as_ref().unwrap().selected
        };
        assert_eq!(key(NamedKey::ArrowUp), Some(4), "none is selected at first");
        assert_eq!(key(NamedKey::ArrowDown), Some(0));
        assert_eq!(key(NamedKey::ArrowDown), Some(1));
        assert_eq!(key(NamedKey::ArrowUp), Some(0));
        // Two clicks ask, but not again at once.
        other.twice = Some((CATALOGUE, 3));
        assert_eq!(sent(ui.update(0.0, &mut other)), ask_about(3, 0));
        other.twice = Some((CATALOGUE, 3));
        assert!(ui.update(0.1, &mut other).is_none());
        // Any page of the server is taken.
        ui.page(u16::MAX);
        assert!(use_it(&mut ui, NEXT).is_empty());
        assert_eq!(ui.catalogue.as_ref().unwrap().page, PAGES);
        // The guide stays without the catalogue, but not on another map.
        ui.about = Some(About {
            ground: 3,
            item: 1,
            level: 1,
            most: [0; 3],
            values: [0; 14],
            cell: (1, 2),
        });
        use_it(&mut ui, CLOSE);
        assert!(ui.catalogue.is_none() && ui.about.is_some());
        (ui.word, ui.catalogue) = (Some(1), None);
        ui.leave(&mut other);
        assert!(ui.word.is_none() && ui.about.is_none());
    }

    #[test]
    fn values_that_show() {
        let mut about = About {
            ground: 1,
            item: 1,
            level: 50,
            most: [0, 5, 0],
            values: [0; 14],
            cell: (1, 2),
        };
        (about.values[0], about.values[3], about.values[6]) = (3, 9, 4);
        let shown = values(&about);
        assert_eq!((shown[0].as_str(), shown[1].as_str()), ("50", "3-9"));
        assert_eq!((shown[2].as_str(), shown[10].as_str()), ("", "5"));
    }
}
