//! The windows of the character select screen and what happens after a click on them.
//!
//! From eco.exe: the window `0x6725a0`, `0x672e70` and `0x673db0`, its buttons `0x672fa0`, the deletion key `0x672170`
//! and `0x672430`, message boxes `0x68d900`, the order of everything `0x671300` and `0x671920`.

use crate::info::{Fields, Texts};
use crate::text::{BROWN, Text};
use crate::ui::{
    CANCEL, Command, Control, Desktop, Fade, Input, Kind, MESSAGE, OK, Sheet, Sprite, Window,
    message_box,
};
use eco_protocol::login::Character;
use std::rc::Rc;

const SELECT: u16 = 0x45;
const DELETE_KEY: u16 = 0x34;
const CREATE: u16 = 0x56;
const DELETE: u16 = 0x57;
/// The arrow that points left goes to the next slot, as in the client.
const NEXT: u16 = 0x58;
const PREVIOUS: u16 = 0x59;
const INPUT: u16 = 0x10;
/// Labels have their row added to this.
const FIELDS: u16 = 0x100;

const SLOTS: usize = 4;
const RED: u32 = 0xFFFF_0033;
const GREY: u32 = 0xFF80_8080;
/// The key is cut after this many letters, one less than fit in the line.
const KEY_LETTERS: usize = 128;

/// What the selected character is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    /// Goes to the front and stands there.
    Free,
    /// Stands where it is.
    Stand,
    Confirm,
    Delete,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Ask the server to delete the character in this slot.
    Delete(usize, String),
    /// Make a new character for this slot.
    Create(usize),
    /// Back to the login screen.
    Leave,
    /// Enter the game with the character in this slot. The screen is black.
    Play(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    /// The chosen character shows its motion.
    Confirming,
    /// The screen goes black before the game.
    Entering,
    /// A new character is wanted.
    Creating,
    /// Until the game or the creation screen has taken over and is done.
    Playing,
    /// The screen goes black before the deletion is sent.
    Deleting,
    /// Until the server sends the characters again. The client has no time limit here either.
    Waiting,
}

pub struct SelectUi {
    pub desktop: Desktop,
    pub fade: Fade,
    texts: Rc<Texts>,
    slots: [Option<Fields>; SLOTS],
    slot: usize,
    state: State,
    /// What was typed to confirm the deletion.
    key: String,
    /// Deleting is for good, so it needs a server that is meant for trying it out.
    can_delete: bool,
    leave: bool,
}

fn slots(texts: &Texts, characters: &[&Character]) -> [Option<Fields>; SLOTS] {
    std::array::from_fn(|i| {
        let character = characters.iter().find(|c| c.slot == i);
        character.map(|c| texts.fields(c))
    })
}

fn select_window(title: &str) -> Window {
    /// Field, then where its caption goes and where that is in the sheet.
    #[rustfmt::skip]
    const ROWS: [([i32; 4], i32, Sheet, [i32; 4]); 11] = [
        ([82, 30, 231, 48], 33, Sheet::Labels, [0, 24, 48, 12]),
        ([57, 54, 256, 72], 57, Sheet::Labels, [48, 24, 48, 12]),
        ([57, 78, 256, 96], 81, Sheet::Labels, [96, 24, 48, 12]),
        ([57, 102, 256, 120], 105, Sheet::Labels, [144, 24, 48, 12]),
        ([57, 126, 256, 144], 129, Sheet::Labels, [192, 24, 48, 12]),
        ([57, 150, 256, 168], 153, Sheet::Labels, [0, 36, 48, 12]),
        ([57, 174, 256, 192], 177, Sheet::Labels, [108, 60, 48, 12]),
        ([57, 198, 256, 216], 201, Sheet::Labels, [216, 60, 39, 12]),
        ([57, 222, 256, 240], 225, Sheet::Labels, [180, 48, 36, 12]),
        ([57, 244, 256, 264], 249, Sheet::Labels, [156, 60, 48, 12]),
        ([103, 268, 256, 288], 273, Sheet::Labels2, [0, 24, 96, 12]),
    ];
    let rows = ROWS.iter().zip(FIELDS..);
    let mut controls: Vec<Control> = rows
        .flat_map(|(&(rect, top, sheet, caption), id)| {
            let label = Kind::Label {
                text: String::new(),
                color: BROWN,
            };
            let caption_rect = [7, top, 7 + caption[2], top + caption[3]];
            [
                Control {
                    id,
                    rect,
                    kind: label,
                },
                Control {
                    id: 0,
                    rect: caption_rect,
                    kind: Kind::Picture(Sprite(sheet, caption)),
                },
            ]
        })
        .collect();
    let text = |id, x, at| Control::button(id, [x, 306, 56, 16], Sheet::Buttons, at);
    let arrow = |id, x, u| Control::button(id, [x, 31, 16, 16], Sheet::Arrows, (u, 160));
    controls.extend([
        text(OK, 10, (0, 160)),
        text(CANCEL, 72, (56, 0)),
        text(CREATE, 134, (112, 160)),
        text(DELETE, 196, (56, 160)),
        arrow(NEXT, 60, 194),
        arrow(PREVIOUS, 236, 210),
    ]);
    let mut window = Window {
        id: SELECT,
        size: (261, 332),
        title: Some(title.to_owned()),
        solid: true,
        mascot: true,
        controls,
        ..Default::default()
    };
    window.focus_on(OK);
    window
}

fn delete_window(title: &str, text: &Text, (width, height): (i32, i32)) -> Window {
    let button = |id, x, u| Control::button(id, [x, 49, 56, 16], Sheet::Buttons, (u, 0));
    let mut window = Window {
        id: DELETE_KEY,
        at: ((width - 468) / 2, (height - 71) / 2),
        size: (468, 71),
        title: Some(title.to_owned()),
        controls: vec![
            Control {
                id: INPUT,
                rect: [6, 22, 462, 44],
                kind: Kind::Input(Input::new(KEY_LETTERS + 1, text)),
            },
            button(OK, 186, 0),
            button(CANCEL, 250, 56),
        ],
        ..Default::default()
    };
    window.focus_on(INPUT);
    window
}

impl SelectUi {
    pub fn new(texts: Rc<Texts>, characters: &[&Character], can_delete: bool) -> Self {
        let mut ui = Self {
            desktop: Desktop::default(),
            fade: Fade::default(),
            slots: slots(&texts, characters),
            slot: 0,
            state: State::Idle,
            key: String::new(),
            can_delete,
            leave: false,
            texts,
        };
        let title = ui.texts.get("GAME_CHRSEL_TITLE");
        ui.desktop.open(select_window(title));
        ui.select(0);
        ui.fade.start(false);
        ui.create_first();
        ui
    }

    /// Without any character there is nothing to select (`0x671300`).
    fn create_first(&mut self) {
        if self.nobody() {
            self.select(0);
            self.create();
        }
    }

    fn nobody(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    fn create(&mut self) {
        self.state = State::Creating;
        self.desktop.hide(SELECT);
    }

    /// Back from the creation screen without a new character. Without any at all there is only the way out.
    pub fn uncreated(&mut self) {
        if self.nobody() {
            self.fade.start(true);
            self.leave = true;
        } else {
            self.back();
        }
    }

    pub fn slot(&self) -> usize {
        self.slot
    }

    pub fn pose(&mut self) -> Pose {
        match self.state {
            State::Confirming => Pose::Confirm,
            State::Entering | State::Creating | State::Playing => Pose::Stand,
            State::Deleting | State::Waiting => Pose::Delete,
            State::Idle if self.desktop.window(DELETE_KEY).is_some() => Pose::Delete,
            State::Idle => Pose::Free,
        }
    }

    /// Whether a click on a character selects it.
    pub fn can_pick(&mut self) -> bool {
        self.pose() == Pose::Free
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        self.desktop.resize((width, height));
        if let Some(window) = self.desktop.window(SELECT) {
            window.at = (20, height - 352);
        }
        for id in [DELETE_KEY, MESSAGE] {
            if let Some(w) = self.desktop.window(id) {
                w.at = ((width - w.size.0) / 2, (height - w.size.1) / 2);
            }
        }
    }

    /// `0x673250` and `0x673db0`.
    pub fn select(&mut self, slot: usize) {
        self.slot = slot % SLOTS;
        let fields = self.slots[self.slot].as_ref();
        let dem_only = self.slot == SLOTS - 1;
        let empty = Fields::default();
        let mut texts = fields.unwrap_or(&empty).clone();
        if fields.is_none() && dem_only {
            texts[1] = self.texts.get("GAME_CHRSEL_FORDEM").to_owned();
        }
        let named = fields.is_some();
        let Some(window) = self.desktop.window(SELECT) else {
            return;
        };
        for ((row, id), value) in (0..).zip(FIELDS..).zip(texts) {
            if let Some(control) = window.control(id)
                && let Kind::Label { text, color } = &mut control.kind
            {
                *text = value;
                *color = match row {
                    1 if dem_only => RED,
                    7 | 8 => GREY,
                    _ => BROWN,
                };
            }
        }
        let focus = window.controls[window.focus].id;
        match focus {
            CREATE if named => window.focus_on(OK),
            DELETE if !named => window.focus_on(CREATE),
            _ => {}
        }
        window.enable(CREATE, !named);
        window.enable(DELETE, named);
    }

    pub fn message(&mut self, message: &str, text: &Text) {
        let window = message_box(message, text, self.desktop.size);
        self.desktop.open(window);
    }

    /// The server's answer to a deletion, `0x8719e0`.
    pub fn delete_result(&mut self, code: i32, text: &Text) {
        let message = match code {
            0 => return,
            -100 => self.texts.get("GAME_CHRSEL_DIFF_DEL_KEY").to_owned(),
            n => format!("delete failed {n}"),
        };
        self.message(&message, text);
    }

    /// The server has sent the characters again.
    pub fn refresh(&mut self, characters: &[&Character]) {
        self.slots = slots(&self.texts, characters);
        self.select(self.slot);
        if self.state == State::Waiting {
            self.back();
            self.create_first();
        }
    }

    /// The window again, and out of the black.
    pub fn back(&mut self) {
        self.state = State::Idle;
        self.desktop.show(SELECT);
        self.fade.start(false);
    }

    pub fn command(&mut self, (window, control): Command, text: &Text) {
        match (window, control) {
            (MESSAGE, _) => self.desktop.close(MESSAGE),
            (SELECT, NEXT) => self.select(self.slot + 1),
            (SELECT, PREVIOUS) => self.select(self.slot + SLOTS - 1),
            (SELECT, CANCEL) => self.leave = true,
            (SELECT, OK) if self.slots[self.slot].is_some() => {
                self.state = State::Confirming;
                self.desktop.hide(SELECT);
            }
            (SELECT, OK | CREATE) => self.create(),
            (SELECT, DELETE) if !self.can_delete => {
                self.message("Hapus karakter dimatikan untuk server ini.", text);
            }
            (SELECT, DELETE) => {
                self.desktop.hide(SELECT);
                let title = self.texts.get("GAME_CHRSEL_INPUT_DEL_KEY");
                let window = delete_window(title, text, self.desktop.size);
                self.desktop.open(window);
            }
            (DELETE_KEY, OK) => {
                self.key = self.take_key();
                self.state = State::Deleting;
                self.fade.start(true);
            }
            (DELETE_KEY, CANCEL) => {
                self.desktop.close(DELETE_KEY);
                self.desktop.show(SELECT);
            }
            _ => {}
        }
    }

    /// `confirmed`: the motion of [`Pose::Confirm`] is over. `held`: the left mouse button is down.
    pub fn update(&mut self, dt: f32, confirmed: bool, held: bool) -> Option<Action> {
        self.desktop.update(dt);
        self.fade.update(dt);
        if self.leave && !self.fade.running() {
            return Some(Action::Leave);
        }
        match self.state {
            State::Confirming if confirmed || held => {
                self.state = State::Entering;
                self.fade.start(true);
            }
            State::Creating if self.nobody() || !self.fade.running() => {
                self.state = State::Playing;
                return Some(Action::Create(self.slot));
            }
            State::Entering if !self.fade.running() => {
                self.state = State::Playing;
                return Some(Action::Play(self.slot));
            }
            State::Deleting if !self.fade.running() => {
                self.state = State::Waiting;
                return Some(Action::Delete(self.slot, std::mem::take(&mut self.key)));
            }
            _ => {}
        }
        None
    }

    fn take_key(&mut self) -> String {
        let window = self.desktop.window(DELETE_KEY);
        let key = match window.and_then(|w| w.control(INPUT)).map(|c| &c.kind) {
            Some(Kind::Input(input)) => input.text.iter().take(KEY_LETTERS).collect(),
            _ => String::new(),
        };
        self.desktop.close(DELETE_KEY);
        key
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use winit::keyboard::NamedKey;

    fn named(slot: usize) -> Character {
        Character {
            slot,
            name: "Aragon".into(),
            ..Default::default()
        }
    }

    fn screen(can_delete: bool) -> (SelectUi, Text) {
        let texts = Rc::new(Texts::open(Path::new("../../data")).unwrap());
        let mut ui = SelectUi::new(texts, &[&named(0), &named(2)], can_delete);
        ui.resize(1024, 768);
        (ui, Text::open(crate::text::LINE).unwrap())
    }

    fn press(ui: &mut SelectUi, text: &Text, x: i32, y: i32) {
        ui.desktop.mouse_move(x, y);
        ui.desktop.mouse_down();
        if let Some(command) = ui.desktop.mouse_up() {
            ui.command(command, text);
        }
    }

    /// The next thing the screen asks for within ten seconds.
    fn wait(ui: &mut SelectUi) -> Option<Action> {
        (0..100).find_map(|_| ui.update(0.1, true, false))
    }

    fn enabled(ui: &mut SelectUi, id: u16) -> bool {
        let control = ui.desktop.window(SELECT).unwrap().control(id).unwrap();
        matches!(control.kind, Kind::Button { enabled: true, .. })
    }

    #[test]
    fn arrows_go_round_the_slots() {
        let (mut ui, text) = screen(true);
        press(&mut ui, &text, 88, 455);
        assert_eq!(ui.slot(), 1);
        assert!(enabled(&mut ui, CREATE) && !enabled(&mut ui, DELETE));
        press(&mut ui, &text, 264, 455);
        press(&mut ui, &text, 264, 455);
        assert_eq!(ui.slot(), 3);
        let race = ui.desktop.window(SELECT).unwrap().control(FIELDS + 1);
        let Kind::Label { text: race, color } = &race.unwrap().kind else {
            panic!()
        };
        assert_eq!((race.as_str(), *color), ("DEM only", RED));
    }

    #[test]
    fn deleting_asks_for_the_key_and_waits_for_the_server() {
        let (mut ui, text) = screen(true);
        ui.select(2);
        press(&mut ui, &text, 240, 730);
        assert_eq!(ui.pose(), Pose::Delete);
        ui.desktop.typed("12345");
        ui.desktop.key_down(NamedKey::Backspace, false);
        let enter = ui.desktop.key_down(NamedKey::Enter, false);
        ui.command(enter.unwrap(), &text);
        assert_eq!(wait(&mut ui), Some(Action::Delete(2, "1234".into())));
        assert_eq!(wait(&mut ui), None);
        ui.delete_result(-100, &text);
        ui.refresh(&[&named(0), &named(2)]);
        assert_eq!(ui.pose(), Pose::Free);
        // The message is in front: Enter closes it, and then no window has the keys.
        ui.desktop.key_down(NamedKey::Enter, false);
        let close = ui.desktop.key_up(NamedKey::Enter);
        assert_eq!(close, Some((MESSAGE, OK)));
        ui.command(close.unwrap(), &text);
        assert!(ui.desktop.idle());
    }

    #[test]
    fn an_empty_slot_leads_to_a_new_character() {
        let (mut ui, text) = screen(true);
        assert_eq!(wait(&mut ui), None);
        ui.select(1);
        press(&mut ui, &text, 180, 730);
        assert_eq!(wait(&mut ui), Some(Action::Create(1)));
        ui.uncreated();
        assert_eq!((ui.pose(), wait(&mut ui)), (Pose::Free, None));
        // The last one is deleted: at once to a new one, and from there only out.
        ui.state = State::Waiting;
        ui.refresh(&[]);
        assert_eq!(ui.update(0.0, false, false), Some(Action::Create(0)));
        ui.uncreated();
        assert_eq!(wait(&mut ui), Some(Action::Leave));
    }

    #[test]
    fn deleting_can_be_cancelled_or_be_off() {
        let (mut ui, text) = screen(true);
        press(&mut ui, &text, 240, 730);
        press(&mut ui, &text, 550, 400);
        assert_eq!(ui.pose(), Pose::Free);
        assert_eq!(wait(&mut ui), None);
        let (mut ui, text) = screen(false);
        press(&mut ui, &text, 240, 730);
        assert!(ui.desktop.window(DELETE_KEY).is_none());
        assert!(ui.desktop.window(MESSAGE).is_some());
        assert_eq!(wait(&mut ui), None);
    }

    #[test]
    fn cancel_leaves() {
        let (mut ui, text) = screen(true);
        press(&mut ui, &text, 120, 730);
        assert_eq!(wait(&mut ui), Some(Action::Leave));
    }

    #[test]
    fn choosing_shows_the_motion_first() {
        let (mut ui, text) = screen(true);
        press(&mut ui, &text, 40, 730);
        assert_eq!(ui.pose(), Pose::Confirm);
        ui.update(0.1, false, false);
        assert_eq!(ui.pose(), Pose::Confirm);
        ui.update(0.1, true, false);
        assert_eq!(ui.pose(), Pose::Stand);
        assert_eq!(wait(&mut ui), Some(Action::Play(0)));
        assert_eq!(ui.pose(), Pose::Stand);
        ui.back();
        assert_eq!(ui.pose(), Pose::Free);
    }
}
