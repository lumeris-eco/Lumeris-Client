//! The windows of the character creation screen, what can be chosen in them, and what happens then.
//!
//! From eco.exe: the windows `0x6616f0`, `0x660ad0`, `0x6609b0` and `0x6615a0`, what they show `0x663090`, clicks
//! `0x6623f0`, the name `0x662250`, looks `0x663910`, samples `0x661a50`, the order of everything `0x65f9f0` and
//! `0x65fc30`, the server's answer `0x871670`.

use crate::character::need;
use crate::info::Texts;
use crate::look::{cell, number};
use crate::text::{BROWN, Text};
use crate::ui::{
    CANCEL, Command, Control, Desktop, Fade, Input, Kind, MESSAGE, OK, Sheet, Sprite, Window,
    message_box,
};
use eco_assets::archive::Archive;
use eco_assets::table::{parse_table, parse_words};
use eco_protocol::login::{self, Character};
use std::io::Result;
use std::path::Path;
use std::rc::Rc;
use std::slice::from_mut;

const COMMENT: u16 = 0xAA;
const MAIN: u16 = 0xAD;
/// The client gives it the id of the main window too.
const ROTATE: u16 = 0xAE;

const NAME: u16 = 0x46;
/// The arrow to the next race. The one to the previous comes after it, and then those of the other rows.
const NEXT: u16 = 0x4C;
/// Between the three races and all the choices.
const SWITCH: u16 = 0x2AF8;
const MALE: u16 = 0x2AF9;
const FEMALE: u16 = 0x2AFA;
const SAMPLE: u16 = 0x2AFB;
const LEFT: u16 = 0xAF;
const RIGHT: u16 = 0xB0;
/// What is chosen in each row, and in the comment window the race and the lines about it.
const VALUES: u16 = 0x100;
const HINT: u16 = 0x110;

/// Race, gender, face, hair style, hair colour.
const COUNTS: [usize; 5] = [4, 2, 20, 9, 3];
const RACE: usize = 0;
const GENDER: usize = 1;
const DEM: usize = 3;
/// The slot that only a DEM can have.
const DEM_SLOT: usize = 3;
const RED: u32 = 0xFFFF_0033;
const HAIR: [[u32; 9]; 2] = [[7, 4, 0, 2, 5, 8, 1, 6, 3], [14, 0, 7, 1, 9, 2, 3, 4, 8]];
const NAME_LETTERS: usize = 16;

/// What cannot be chosen but only looked at, and what no name may contain.
pub struct Lists {
    /// Number, look, and the item ids it wears.
    samples: Vec<(usize, Character, Vec<u32>)>,
    forbidden: Vec<String>,
}

impl Lists {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut read = |name: &str| need(from_mut(&mut archive), name.as_bytes());
        let samples = parse_table(&read("sample_chara.csv")?);
        let words = parse_words(&read("ngword.csv")?);
        Ok(Self {
            samples: samples.iter().map(|row| sample(row)).collect(),
            forbidden: words.iter().map(|w| fold(w)).collect(),
        })
    }

    pub fn forbids(&self, text: &str) -> bool {
        let folded = fold(text);
        self.forbidden.iter().any(|word| folded.contains(word))
    }
}

fn sample(row: &[String]) -> (usize, Character, Vec<u32>) {
    let look = Character {
        race: number(row, 1),
        gender: number(row, 2),
        face: number(row, 3),
        hair_style: number(row, 4),
        wig: cell(row, 5).parse().unwrap_or(0xFFFF),
        hair_color: number(row, 6),
        ..Default::default()
    };
    let worn = (8..row.len()).map(|i| number(row, i));
    let worn = worn.take_while(|&id| id > 0).collect();
    (number(row, 0) as usize, look, worn)
}

/// So that capitals, full-width letters and half-width katakana are no way around a forbidden word (`0x9b0e50`).
fn fold(text: &str) -> String {
    /// From U+FF61.
    const KATAKANA: &str = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン゛゜";
    let mut out = String::new();
    for c in text.chars() {
        let code = c as u32;
        let before = out.chars().last().unwrap_or(' ');
        // A sound mark goes together with the letter before it, which comes right before that sound.
        let marked = match (c, before) {
            ('\u{FF9E}', 'ウ') => Some('ヴ'),
            ('\u{FF9E}', 'カ'..='ト' | 'ハ'..='ホ') => char::from_u32(before as u32 + 1),
            ('\u{FF9F}', 'ハ'..='ホ') => char::from_u32(before as u32 + 2),
            _ => None,
        };
        if let Some(marked) = marked {
            out.pop();
            out.push(marked);
            continue;
        }
        out.extend(match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(code - 0xFEE0),
            '\u{FF61}'..='\u{FF9F}' => KATAKANA.chars().nth((code - 0xFF61) as usize),
            '\u{3000}' => Some(' '),
            c => Some(c),
        });
    }
    out.to_uppercase()
}

/// The look for a choice in each row. Lumeris bans accounts for hair that does not fit, so every packet starts here.
fn look([race, gender, face, hair, color]: [usize; 5]) -> Character {
    Character {
        race: race as u32,
        gender: gender as u32,
        face: ([0, 10, 20, 100][face / 5] + face % 5) as u32,
        hair_style: HAIR[gender][hair],
        hair_color: (50 + 10 * race + color) as u32,
        wig: 0xFFFF,
        ..Default::default()
    }
}

/// Only for the picture; the server decides what a new character gets.
fn clothes(race: usize, gender: usize) -> Vec<u32> {
    let n = race as u32;
    match (race, gender) {
        (DEM, 0) => vec![50000900, 50068500, 50060300, 50111700],
        (DEM, _) => vec![50000950, 50068550, 50060350, 50111700],
        _ => vec![60156400 + n, 50240500 + n, 50240600],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Three races and two genders.
    Simple,
    /// Everything, for one figure.
    Detail,
    /// Index into the samples.
    Sample(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    /// For the server's answer. The client has no time limit here either.
    Waiting,
    /// The screen goes black, and then the game starts with the new character.
    Created,
    /// The screen goes black, and then the characters are back.
    Leaving,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Send this to the login server.
    Create(Vec<u8>),
    /// Enter the game with the new character. The screen is black.
    Play(usize),
    Back,
}

/// What is to be seen in the scene.
pub struct Shown {
    pub looks: Vec<(Character, Vec<u32>)>,
    /// The figures stand and the camera is as in the beginning.
    pub fresh: bool,
}

pub struct CreateUi {
    pub desktop: Desktop,
    pub fade: Fade,
    texts: Rc<Texts>,
    lists: Rc<Lists>,
    slot: usize,
    mode: Mode,
    /// Where a sample leads back to.
    before: Mode,
    state: State,
    choices: [usize; 5],
    /// The race in [`Mode::Simple`]; the other modes have their own.
    selected: usize,
    /// The scene has to change, and whether from the beginning.
    changed: Option<bool>,
    packet: Option<Vec<u8>>,
}

fn label(id: u16, rect: [i32; 4]) -> Control {
    let kind = Kind::Label {
        text: String::new(),
        color: BROWN,
    };
    Control { id, rect, kind }
}

fn caption(id: u16, rect: [i32; 4], text: &str) -> Control {
    let kind = Kind::Caption(text.to_owned());
    Control { id, rect, kind }
}

fn picture([x, y]: [i32; 2], (u, v): (i32, i32)) -> Control {
    Control {
        id: 0,
        rect: [x, y, x + 48, y + 12],
        kind: Kind::Picture(Sprite(Sheet::Labels, [u, v, 48, 12])),
    }
}

/// The two arrows that turn or step.
fn arrows(left: (u16, i32), right: (u16, i32), y: i32) -> [Control; 2] {
    [(left, 194), (right, 210)]
        .map(|((id, x), u)| Control::button(id, [x, y, 16, 16], Sheet::Arrows, (u, 160)))
}

fn rotate_window(texts: &Texts) -> Window {
    let mut controls = vec![caption(0, [8, 8, 112, 24], texts.get("GAME_CHR_ROT"))];
    controls.extend(arrows((LEFT, 23), (RIGHT, 80), 30));
    let mut window = Window {
        id: ROTATE,
        size: (120, 55),
        solid: true,
        no_tabs: true,
        controls,
        ..Default::default()
    };
    window.focus_on(RIGHT);
    window
}

fn comment_window(texts: &Texts) -> Window {
    let lines = (0..9).map(|i| Control {
        id: VALUES + 1 + i,
        rect: [11, 58 + 15 * i32::from(i), 255, 70 + 15 * i32::from(i)],
        kind: Kind::Note(String::new()),
    });
    Window {
        id: COMMENT,
        size: (261, 207),
        title: Some(texts.get("GAME_CHRMAKE_RACE_CHARACTERISTIC").to_owned()),
        solid: true,
        mascot: true,
        controls: [label(VALUES, [8, 26, 255, 44])]
            .into_iter()
            .chain(lines)
            .collect(),
        ..Default::default()
    }
}

impl CreateUi {
    pub fn new(
        texts: Rc<Texts>,
        lists: Rc<Lists>,
        slot: usize,
        (width, height): (i32, i32),
        text: &Text,
    ) -> Self {
        let mut ui = Self {
            desktop: Desktop::default(),
            fade: Fade::default(),
            texts,
            lists,
            slot,
            mode: Mode::Detail,
            before: Mode::Detail,
            state: State::Idle,
            choices: [0, 0, 0, 2, 0],
            selected: 0,
            changed: None,
            packet: None,
        };
        ui.desktop.resize((width, height));
        if slot == DEM_SLOT {
            ui.choices[RACE] = DEM;
            ui.set_mode(Mode::Detail, text);
        } else {
            ui.set_mode(Mode::Simple, text);
        }
        ui.desktop.show(MAIN);
        ui.fade.start(false);
        ui
    }

    /// Builds the windows again, so what was typed is gone.
    fn set_mode(&mut self, mode: Mode, text: &Text) {
        let sample = |mode| matches!(mode, Mode::Sample(_));
        if self.slot != DEM_SLOT && !sample(mode) && !sample(self.mode) {
            self.choices[GENDER] = 1;
        }
        self.mode = mode;
        self.desktop.close(COMMENT);
        if !sample(mode) {
            self.desktop.open(comment_window(&self.texts));
        }
        let window = self.main_window(text);
        self.desktop.open(window);
        self.desktop.open(rotate_window(&self.texts));
        let (width, height) = self.desktop.size;
        self.resize(width, height);
        self.refresh();
        self.changed = Some(true);
    }

    fn main_window(&self, text: &Text) -> Window {
        const OK_LOOK: (i32, i32) = (112, 160);
        let get = |key| self.texts.get(key);
        let dem = self.slot == DEM_SLOT;
        let sample = matches!(self.mode, Mode::Sample(_));
        let mut controls = Vec::new();
        let button = |id, x, y, at| Control::button(id, [x, y, 56, 16], Sheet::Buttons, at);
        if sample {
            controls.push(Control {
                id: 0,
                rect: [16, 24, 246, 162],
                kind: Kind::Message(get("GAME_CHRMAKE_SAMPLE").to_owned()),
            });
            controls.push(button(CANCEL, 160, 180, (56, 0)));
        } else {
            let mut input = Input::plain(NAME_LETTERS, text);
            input.ascii = false;
            controls.push(Control {
                id: NAME,
                rect: [56, 26, 252, 44],
                kind: Kind::Input(input),
            });
            controls.push(picture([9, 29], (0, 24)));
        }
        if self.mode == Mode::Detail {
            const ROWS: [(i32, (i32, i32)); 5] = [
                (54, (48, 24)),
                (76, (96, 24)),
                (104, (192, 24)),
                (126, (48, 36)),
                (148, (0, 36)),
            ];
            for ((y, name), row) in ROWS.into_iter().zip(0..) {
                controls.push(label(VALUES + row, [78, y, 230, y + 18]));
                controls.push(picture([9, y + 3], name));
                if !(dem && row == 0) {
                    let next = NEXT + 2 * row;
                    controls.extend(arrows((next + 1, 56), (next, 236), y + 1));
                }
            }
        }
        if dem {
            controls.push(button(OK, 59, 180, OK_LOOK));
            controls.push(button(CANCEL, 150, 180, (56, 0)));
        } else if !sample {
            let simple = self.mode == Mode::Simple;
            let u = if simple { 0 } else { 56 };
            controls.push(button(OK, 39, 230, OK_LOOK));
            controls.push(button(CANCEL, 100, 230, (56, 0)));
            let place = [160, 230, 56, 16];
            controls.push(Control::button(SWITCH, place, Sheet::Choices, (u, 176)));
            if simple {
                let gender = |id, x, u| {
                    let button = Control::button(id, [x, 80, 52, 52], Sheet::Choices, (u, 0));
                    button.looks([0, 1, 0, 2, 0])
                };
                controls.extend([
                    gender(MALE, 60, 0),
                    gender(FEMALE, 145, 52),
                    caption(0, [60, 60, 112, 78], get("GAME_CHRMAKE_SEX_MALE2")),
                    caption(0, [145, 60, 197, 78], get("GAME_CHRMAKE_SEX_FEMALE2")),
                    caption(HINT, [38, 148, 230, 166], ""),
                    picture([14, 102], (96, 24)),
                ]);
            }
            controls.extend((0..3).map(|n| {
                let (x, v) = (60 + 50 * i32::from(n), 84 + 40 * i32::from(n));
                let place = [x, 185, 40, 40];
                Control::button(SAMPLE + n, place, Sheet::Samples, (73, v))
                    .looks([0, 1, 2, 3, 0])
                    .across()
            }));
        }
        // The keys stay with the line for the name, which is not there for a sample.
        let focus = if sample { usize::MAX } else { 0 };
        Window {
            id: MAIN,
            focus,
            size: (261, if dem || sample { 207 } else { 257 }),
            title: Some(get("GAME_CHRMAKE_TITLE").to_owned()),
            solid: true,
            mascot: true,
            controls,
            ..Default::default()
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        self.desktop.resize((width, height));
        for (id, right, up) in [(COMMENT, true, 22), (MAIN, false, 22)] {
            if let Some(w) = self.desktop.window(id) {
                let x = if right { width - 283 } else { 22 };
                w.at = (x, height - up - w.size.1);
            }
        }
        if let Some(w) = self.desktop.window(ROTATE) {
            w.at = ((width - 120) / 2, height - 77);
        }
        if let Some(w) = self.desktop.window(MESSAGE) {
            w.at = ((width - w.size.0) / 2, (height - w.size.1) / 2);
        }
    }

    /// The figure that is turned and that a packet is made from.
    pub fn figure(&self) -> usize {
        match self.mode {
            Mode::Simple => self.selected,
            _ => 0,
        }
    }

    /// In [`Mode::Simple`] only race and gender can be chosen; the rest is always the same.
    fn chosen(&self, race: usize) -> [usize; 5] {
        match self.mode {
            Mode::Simple => [race, self.choices[GENDER], 0, 2, 0],
            _ => self.choices,
        }
    }

    fn race(&self) -> usize {
        match self.mode {
            Mode::Simple => self.selected,
            _ => self.choices[RACE],
        }
    }

    fn set(&mut self, window: u16, id: u16, value: &str, dye: u32) {
        let control = self.desktop.window(window).and_then(|w| w.control(id));
        match control.map(|c| &mut c.kind) {
            Some(Kind::Label { text, color }) => (*text, *color) = (value.to_owned(), dye),
            Some(Kind::Caption(text) | Kind::Note(text)) => value.clone_into(text),
            _ => {}
        }
    }

    fn refresh(&mut self) {
        const RACES: [&str; 4] = ["HUMAN", "ANGEL", "DEVIL", "DEM"];
        let texts = self.texts.clone();
        let race = RACES[self.race()];
        let name = texts.get(&format!("GAME_RACE_{race}"));
        self.set(COMMENT, VALUES, name, BROWN);
        for i in 0..9 {
            let line = texts.get(&format!("GAME_CHRMAKE_{race}_COMMENT_{i}"));
            self.set(COMMENT, VALUES + 1 + i, line, BROWN);
        }
        let look = look(self.choices);
        let [_, gender, _, hair, _] = self.choices;
        let sex = ["MALE", "FEMALE"][gender];
        let values = [
            name.to_owned(),
            texts.get(&format!("GAME_CHRMAKE_SEX_{sex}")).to_owned(),
            texts.face(look.face),
            texts
                .get(&format!(
                    "GAME_CHRMAKE_HAIR_{}{}",
                    ["M", "F"][gender],
                    hair + 1
                ))
                .to_owned(),
            texts.hair_color(look.hair_color, look.gender),
        ];
        for (value, id) in values.iter().zip(VALUES..) {
            let red = id == VALUES && self.slot == DEM_SLOT;
            self.set(MAIN, id, value, if red { RED } else { BROWN });
        }
        let hint = texts.get(&format!("GAME_CHRMAKE_COMMENT_{sex}"));
        self.set(MAIN, HINT, hint, BROWN);
    }

    /// Whether a click on a figure chooses its race.
    pub fn can_pick(&self) -> bool {
        self.mode == Mode::Simple && self.state == State::Idle
    }

    pub fn choose(&mut self, race: usize) {
        self.selected = race;
        self.refresh();
    }

    /// How the scene has to look from now on, if it changes.
    pub fn changed(&mut self) -> Option<Shown> {
        let fresh = self.changed.take()?;
        let dressed = |race| {
            let choices = self.chosen(race);
            (look(choices), clothes(choices[RACE], choices[GENDER]))
        };
        let looks = match self.mode {
            Mode::Simple => (0..3).map(dressed).collect(),
            Mode::Detail => vec![dressed(0)],
            Mode::Sample(i) => {
                let (_, look, worn) = &self.lists.samples[i];
                vec![(look.clone(), worn.clone())]
            }
        };
        Some(Shown { looks, fresh })
    }

    /// Which way the figure turns: 1 is left, -1 right.
    pub fn turning(&self) -> f32 {
        match self.desktop.pressed() {
            Some((ROTATE, LEFT)) => 1.0,
            Some((ROTATE, RIGHT)) => -1.0,
            _ => 0.0,
        }
    }

    fn message(&mut self, key: &str, text: &Text) {
        let window = message_box(self.texts.get(key), text, self.desktop.size);
        self.desktop.open(window);
    }

    pub fn command(&mut self, (window, control): Command, text: &Text) {
        match (window, control) {
            (MESSAGE, _) => self.desktop.close(MESSAGE),
            (MAIN, OK) => self.create(text),
            (MAIN, CANCEL) if matches!(self.mode, Mode::Sample(_)) => {
                self.set_mode(self.before, text);
            }
            (MAIN, CANCEL) => {
                self.hide();
                self.leave(State::Leaving);
            }
            (MAIN, SWITCH) => {
                let simple = self.mode == Mode::Simple;
                let mode = if simple { Mode::Detail } else { Mode::Simple };
                self.set_mode(mode, text);
            }
            (MAIN, MALE | FEMALE) => {
                let gender = usize::from(control - MALE);
                if self.choices[GENDER] != gender {
                    self.choices[GENDER] = gender;
                    self.refresh();
                    self.changed.get_or_insert(false);
                }
            }
            (MAIN, SAMPLE..) => {
                let want = (usize::from(control - SAMPLE), self.race());
                let gender = self.choices[GENDER];
                let mut samples = self.lists.samples.iter();
                let found = samples.position(|(n, look, _)| {
                    (*n, look.race as usize) == want && look.gender as usize == gender
                });
                if let Some(i) = found {
                    self.before = self.mode;
                    self.set_mode(Mode::Sample(i), text);
                }
            }
            (MAIN, NEXT..) => {
                let button = usize::from(control - NEXT);
                let Some(count) = COUNTS.get(button / 2) else {
                    return;
                };
                // The arrow to the left is the second one, and goes back.
                let step = if button % 2 == 0 { 1 } else { count - 1 };
                let choice = &mut self.choices[button / 2];
                *choice = (*choice + step) % count;
                self.refresh();
                self.changed.get_or_insert(false);
            }
            _ => {}
        }
    }

    fn name(&mut self) -> Option<&mut Input> {
        let window = self.desktop.window(MAIN)?;
        match &mut window.control(NAME)?.kind {
            Kind::Input(input) => Some(input),
            _ => None,
        }
    }

    fn create(&mut self, text: &Text) {
        let lists = self.lists.clone();
        let Some(input) = self.name() else {
            return;
        };
        let name = input.text();
        // The text says three letters, the client wants two.
        if name.encode_utf16().count() < 2 {
            return self.message("GAME_CHRMAKE_NAME_MIN_ERR", text);
        }
        if lists.forbids(&name) {
            input.set("");
            if let Some(window) = self.desktop.window(MAIN) {
                window.focus_on(NAME);
            }
            return self.message("GAME_NGWORD_FIND", text);
        }
        let width: usize = name.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
        let character = Character {
            slot: self.slot,
            name,
            ..look(self.chosen(self.selected))
        };
        let packet = login::create_character(&character).filter(|_| width <= 18);
        let Some(packet) = packet else {
            return self.message("GAME_NAME_TOO_LONG", text);
        };
        self.packet = Some(packet);
        self.state = State::Waiting;
        self.hide();
    }

    fn hide(&mut self) {
        self.desktop.hide(COMMENT);
        self.desktop.hide(MAIN);
    }

    fn leave(&mut self, state: State) {
        self.state = state;
        self.fade.start(true);
    }

    /// The server's answer. Where the client would stay without windows for good, they come back here.
    pub fn result(&mut self, code: i32, text: &Text) {
        if self.state != State::Waiting {
            return;
        }
        let reason = match code {
            0 => return self.leave(State::Created),
            -100 => "NAME_TOO_LONG",
            -99 => "ALREADY_SLOT",
            -98 => "NAME_CONFLICT",
            -97 => "NAME_TOO_SHORT",
            -96 => "NAME_BADCHAR",
            -90 => "RACE",
            -89 => "SEX",
            -88 => "FACE",
            -87 => "HAIR_TYPE",
            -86 => "HAIR_COLOR",
            _ => "ERROR",
        };
        if code == -99 {
            self.leave(State::Leaving);
        } else {
            self.state = State::Idle;
            self.desktop.show(COMMENT);
            self.desktop.show(MAIN);
        }
        let key = format!("GAME_SMSG_CHRCREATE_E_{reason}");
        let message = self.texts.get(&key).replace("%d", &code.to_string());
        let window = message_box(&message, text, self.desktop.size);
        self.desktop.open(window);
    }

    pub fn update(&mut self, dt: f32) -> Option<Action> {
        self.desktop.update(dt);
        self.fade.update(dt);
        if let Some(packet) = self.packet.take() {
            return Some(Action::Create(packet));
        }
        match self.state {
            State::Created if !self.fade.running() => Some(Action::Play(self.slot)),
            State::Leaving if !self.fade.running() => Some(Action::Back),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(slot: usize) -> (CreateUi, Text) {
        let data = Path::new("../../data");
        let texts = Rc::new(Texts::open(data).unwrap());
        let lists = Rc::new(Lists::open(data).unwrap());
        let text = Text::open(crate::text::LINE).unwrap();
        (CreateUi::new(texts, lists, slot, (1024, 768), &text), text)
    }

    fn press(ui: &mut CreateUi, text: &Text, (x, y): (i32, i32)) {
        ui.desktop.mouse_move(x, y);
        ui.desktop.mouse_down();
        if let Some(command) = ui.desktop.mouse_up() {
            ui.command(command, text);
        }
    }

    fn wait(ui: &mut CreateUi) -> Option<Action> {
        (0..20).find_map(|_| ui.update(0.1))
    }

    fn message(ui: &mut CreateUi) -> String {
        let window = ui.desktop.take(MESSAGE).expect("a message");
        match &window.controls[0].kind {
            Kind::Message(text) => text.clone(),
            _ => panic!(),
        }
    }

    const CREATE: (i32, i32) = (80, 725);
    const SWITCH_AT: (i32, i32) = (200, 725);

    /// Lumeris bans the account otherwise (`char_rules.rs`).
    #[test]
    fn hair_always_fits_race_and_gender() {
        for n in 0..4 * 2 * 20 * 9 * 3 {
            let at = |size: usize, count: usize| n / size % count;
            let choices = [at(1080, 4), at(540, 2), at(27, 20), at(3, 9), at(1, 3)];
            let c = look(choices);
            assert!(c.hair_style <= 9 || (c.hair_style, c.gender) == (14, 1));
            assert!((50 + 10 * c.race..53 + 10 * c.race).contains(&c.hair_color));
        }
        assert_eq!(look([1, 1, 19, 0, 2]).face, 104);
    }

    #[test]
    fn the_first_choice_is_a_woman_and_her_name_is_sent() {
        let (mut ui, text) = screen(1);
        assert_eq!(ui.changed().unwrap().looks.len(), 3);
        // The line has the keys from the start.
        ui.desktop.typed("Hero");
        ui.choose(1);
        assert!(ui.changed().is_none());
        press(&mut ui, &text, CREATE);
        let packet = b"\0\xA0\x01\x05Hero\0\x01\x01\0\x07\x3C\0\0".to_vec();
        assert_eq!(wait(&mut ui), Some(Action::Create(packet)));
        assert!(!ui.can_pick());
        ui.result(-98, &text);
        assert_eq!(message(&mut ui), "This character name is already in use");
        // The name is still there for another try.
        assert_eq!(ui.name().unwrap().text(), "Hero");
        press(&mut ui, &text, CREATE);
        assert!(matches!(wait(&mut ui), Some(Action::Create(_))));
        ui.result(0, &text);
        assert_eq!(wait(&mut ui), Some(Action::Play(1)));
    }

    #[test]
    fn modes_keep_what_the_client_keeps() {
        let (mut ui, text) = screen(0);
        press(&mut ui, &text, (108, 595));
        assert_eq!(ui.choices[GENDER], 0);
        ui.desktop.typed("x");
        ui.choose(2);
        press(&mut ui, &text, SWITCH_AT);
        // A woman again, no name, and a race of its own.
        assert_eq!((ui.mode, ui.choices), (Mode::Detail, [0, 1, 0, 2, 0]));
        assert_eq!(ui.name().unwrap().text(), "");
        // The race goes from the first to the last, and its hair with it.
        press(&mut ui, &text, (86, 552));
        assert_eq!(ui.choices[RACE], DEM);
        let hair = ui.desktop.window(MAIN).unwrap().control(VALUES + 4);
        let Kind::Label { text: hair, .. } = &hair.unwrap().kind else {
            panic!()
        };
        assert_eq!(hair, "Ceramic White");
        press(&mut ui, &text, (86, 574));
        press(&mut ui, &text, (102, 690));
        assert!(matches!(ui.mode, Mode::Sample(_)));
        let shown = ui.changed().unwrap();
        assert_eq!((shown.looks[0].0.race, shown.looks[0].0.gender), (3, 0));
        press(&mut ui, &text, SWITCH_AT);
        assert_eq!((ui.mode, ui.choices[GENDER]), (Mode::Detail, 0));
        press(&mut ui, &text, SWITCH_AT);
        assert_eq!((ui.mode, ui.race()), (Mode::Simple, 2));
        press(&mut ui, &text, (150, 725));
        assert_eq!(wait(&mut ui), Some(Action::Back));
    }

    #[test]
    fn the_last_slot_is_for_dem() {
        let (mut ui, text) = screen(DEM_SLOT);
        ui.desktop.typed("Dem");
        press(&mut ui, &text, (109, 727));
        let packet = b"\0\xA0\x03\x04Dem\0\x03\0\0\0\x50\0\0".to_vec();
        assert_eq!(wait(&mut ui), Some(Action::Create(packet)));
        ui.result(-99, &text);
        assert_eq!(wait(&mut ui), Some(Action::Back));
    }

    #[test]
    fn katakana_are_the_same_in_both_widths() {
        assert_eq!(fold("ｶﾞﾊﾟｳﾞｱﾞ a　Ｂ"), "ガパヴア゛ A B");
        assert_eq!(fold("ﾜﾝ゛"), "ワン゛");
    }

    #[test]
    fn names_are_checked() {
        let (mut ui, text) = screen(0);
        let long = "This character name is too long";
        for (name, answer) in [
            ("a", Some("at least")),
            ("xrmTx", Some("not recognized")),
            ("ｒｍｔ", Some("not recognized")),
            ("チョン", Some("not recognized")),
            ("ああああああああああ", Some("too long")),
            ("ab", None),
            ("ききききききききき", None),
            (long, None),
        ] {
            ui.name().unwrap().set("");
            ui.desktop.show(MAIN);
            ui.desktop.window(MAIN).unwrap().focus_on(NAME);
            ui.desktop.typed(name);
            press(&mut ui, &text, CREATE);
            match answer {
                Some(part) => assert!(message(&mut ui).contains(part), "{name}"),
                None => {
                    let sent = wait(&mut ui);
                    assert!(matches!(sent, Some(Action::Create(_))), "{name}");
                    ui.result(-96, &text);
                    message(&mut ui);
                }
            }
        }
        // As much as the line takes.
        assert_eq!(ui.name().unwrap().text(), long[..NAME_LETTERS]);
    }

    #[test]
    fn a_held_arrow_turns_the_figure() {
        let (mut ui, _) = screen(0);
        for (x, way) in [(483, 1.0), (540, -1.0), (512, 0.0)] {
            ui.desktop.mouse_move(x, 729);
            ui.desktop.mouse_down();
            assert_eq!(ui.turning(), way);
            ui.desktop.mouse_up();
            assert_eq!(ui.turning(), 0.0);
        }
    }
}
