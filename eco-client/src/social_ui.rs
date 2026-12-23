//! Windows about other players: the menu of the right button, questions, party and friends, whispering, emotions.
//!
//! From eco.exe: menus `0x68d150`, `0x9179a0`, `0x916fe0`, `0x918100` and what they do `0x91d590`, questions `0x68d540`, `0x68fe00`, `0x690760` and
//! `0x6e39c0`, inviting by name `0x6e94c0` and `0x6ed080`, own sign `0x68e970`, name of the party `0x6e3880`, HP of others `0x667db0`, `0x66abf0` and `0x667740`, community `0x6e3480`, `0x6e2400`,
//! `0x6ef860`, `0x6ee820`, `0x6efee0` and `0x6ec330`, whispering `0x8136a0` and `0x813890`, emotions `0x6ba180`, `0x961e40` and `0x71fe60`.

use crate::actor::Loader;
use crate::bonds::Question;
use crate::field::Row;
use crate::fight::FEIGNS;
use crate::icons::{Priorities, arrange};
use crate::info::Texts;
use crate::macros::Pick;
use crate::menu;
use crate::signs;
use crate::social::{Asked, Change, Circle, Person};
use crate::stock::cross;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CANCEL, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, SIZE, Sheet,
    Slot, Sprite, Window, caption, outline, question,
};
use crate::waits::{self, Waits};
use crate::words::{Gesture, SIT, TOGETHER, Words};
use eco_assets::tex::Texture;
use eco_protocol::bond::block;
use eco_protocol::dem::change_form;
use eco_protocol::social::{self, Request};
use eco_protocol::stall::visit;
use eco_render::ui::{Rect, TextureId};
use std::collections::{HashMap, VecDeque};

pub const POPUP: u16 = 0x2700;
/// The menu of the own character as a [`Choice::Journey`]. Its rows have the numbers of the original (`0x91d590`).
pub const OWN_MENU: u16 = 0x543;
pub const POST_ADVERT: u32 = 0xA6;
pub const SHOW_ADVERTS: u32 = 0xA7;
pub const NOTE: u32 = 0xBD;
pub const FACTIONS: u32 = 0xBE;
pub const RECYCLING: u32 = 0xAF;
pub const AUTORUN: u32 = 0xBF;
const ENTRY: u16 = 0xA5;
const ASK: u16 = 0x2710;
const ASKS: u16 = 0x2720;
const PANEL: u16 = 0x2720;
const PANELS: u16 = 0x2734;
const WHISPER: u16 = 0x2740;
const WHISPERS: u16 = 0x2754;
const COMMUNITY: u16 = 900;
pub const EMOTIONS: u16 = 0x726;

/// Of the emotion window at first: the small one, and the large one (`0x6ba180`).
const EMOTION_SIZES: [(i32, i32); 2] = [(405, 240), (424, 240)];
/// Where nobody sees the tabs of the small one.
const TABS_AWAY: i32 = -10_000;
const EDIT: u16 = 0x10;
const TO: u16 = 0x11;
const SCROLL: u16 = 0x12;
const REGISTER: u16 = 0x13;
/// Those one whispered with before.
const RECENT: u16 = 0x17;
/// Opens the mail, from the title (`0x6eb900`).
const POST: u16 = 9;
const COMMENT: u16 = 0x15;
const SWAP: u16 = 0x16;
const TAB: u16 = 0x20;
const ROW: u16 = 0x100;
/// Icons in a panel.
const STATES: u16 = 0x200;

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_0033;
const GREEN: u32 = 0xFF00_AA00;
/// Whoever is asked has this long.
const ASK_SECONDS: f32 = 30.0;
const TITLE: &str = "GAME_CONFIRM";
/// Between two questions about what somebody wears.
const LOOK_SECONDS: f32 = 1.0;

/// By number in the party: in titles, and on the brown of the list.
const COLORS: [u32; 8] = [
    0xFFFF_FFFF,
    0xFF66_FFFF,
    0xFF00_99FF,
    0xFF00_33FF,
    0xFF66_00FF,
    0xFF66_FF66,
    0xFF00_CC00,
    0xFFFF_FF99,
];
const LIST_COLORS: [u32; 8] = [
    BROWN,
    0xFFFF_3A3A,
    0xFFFF_6600,
    0xFF00_AA00,
    0xFF00_9999,
    0xFF3A_6EFF,
    0xFF99_33FF,
    0xFFFF_53F0,
];

/// Tabs of the community window.
const FRIENDS: usize = 0;
const RING: usize = 1;
const PARTY: usize = 2;
/// Their pictures: the bright one is below.
const TABS: [(i32, i32); 3] = [(50, 114), (100, 114), (200, 114)];

/// Left end and width of the columns, for friends and the party, and for the ring.
const COLUMNS: [(i32, i32); 5] = [(9, 108), (118, 108), (227, 87), (315, 167), (483, 78)];
const RING_COLUMNS: [(i32, i32); 5] = [(9, 108), (207, 77), (285, 121), (407, 109), (517, 45)];

/// What a row of a menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Opens the menu of one of several under the mouse.
    Whom(u32),
    Panel(u32),
    Trade(u32),
    Friend(u32),
    Party(u32),
    /// And whether that one is in a ring already.
    Ring(u32, bool),
    Copy(String),
    Greet(u32),
    Worn(u32),
    LeaveParty,
    EndParty,
    NameParty,
    Sit,
    Allowed,
    /// Bit of what others may do.
    Allow(u32),
    Sign,
    NoSign,
    Emotions,
    /// The same as this row of the menu at the bottom.
    Row(u16),
    Whisper(String),
    /// This name for that whisper window.
    Recent(u16, String),
    EndFriendship(u32, String),
    KickParty(u32),
    KickRing(u32, String),
    LeaveRing,
    State(u8),
    Possess(Row),
    /// Something to send.
    Tell(Vec<u8>),
    /// A question, and what is sent then.
    EndBond(String, Vec<Vec<u8>>),
    Block(String),
    OwnShop,
    Golem(u32),
    /// Of a menu of missions, navigation and the like: which one, and the row.
    Journey(u16, u32),
    Macro(Pick),
    /// Sends this packet.
    Ask(Vec<u8>),
}

pub enum Deed {
    Send(Vec<u8>),
    /// To the login server.
    Login(Vec<u8>),
    Line(String),
    Circle(Change),
    /// The menu of this actor.
    Menu(u32),
    /// A row of the menu at the bottom.
    Row(u16),
    /// As if it was typed.
    Run(String),
    Possess(Row),
    OwnShop,
    Golem(u32),
    /// See [`Choice::Journey`].
    Journey(u16, u32),
    Macro(Pick),
}

struct Ask {
    id: u16,
    what: Option<Request>,
    person: u32,
    left: f32,
    login: bool,
    yes: Vec<u8>,
    /// More of that.
    also: Vec<Vec<u8>>,
    no: Option<Vec<u8>>,
    /// If nobody answers.
    late: Option<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Sign,
    PartyName,
    /// Name of someone to invite to this.
    Find(Request),
}

struct Talk {
    id: u16,
    name: String,
    /// The name cannot be changed any more.
    locked: bool,
    lines: Vec<(u32, String)>,
    /// What was said, the newest first, and how much of it was brought back.
    said: VecDeque<String>,
    back: usize,
}

/// HP of someone. For one of the party by the number of the character, else by that of the actor.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Member(u32),
    Actor(u32),
}

/// What is known of an actor for its panel: name, HP and the most, and its states.
pub type Seen = (String, u64, u64, [u32; 11]);

pub type Emblem = Option<(TextureId, (i32, i32))>;

#[derive(Default)]
pub struct SocialUi {
    popup: Vec<Choice>,
    asks: Vec<Ask>,
    entry: Option<Entry>,
    talks: Vec<Talk>,
    /// Where the last of these windows was closed.
    talk_at: Option<(i32, i32)>,
    /// Names, the newest first.
    recent: VecDeque<String>,
    panels: Vec<(u16, Of)>,
    /// Of the icons of states.
    pub priorities: Priorities,
    /// The actor with whom shows how long the last meal of the own partner works, whether it does, and the words.
    pub recovers: Option<(u32, bool, [String; 2])>,
    /// Members whose panel was closed by hand, until the server tells of the party again.
    closed: Vec<u32>,
    /// Where the panel of a member was.
    spots: HashMap<u32, (i32, i32)>,
    /// For what the server was asked who has a name (`0xca6224`).
    wanted: Option<Request>,
    /// Whether friends show their comment instead of job, level and map.
    comments: bool,
    /// The own comment is being changed.
    writing: bool,
    looked: Option<f32>,
    /// Seconds, for icons that take turns.
    pub clock: f32,
    emblems: HashMap<String, Emblem>,
    fresh: Vec<(String, Texture)>,
    pub waits: Waits,
}

pub fn owns(window: u16) -> bool {
    matches!(window, POPUP..WHISPERS | ENTRY | COMMUNITY | EMOTIONS)
}

/// Everything around that these windows need.
pub struct Around<'a> {
    pub circle: &'a Circle,
    pub desktop: &'a mut Desktop,
    pub texts: &'a Texts,
    pub text: &'a Text,
}

fn input(id: u16, rect: Rect, max: usize, text: &Text) -> Control {
    let mut input = Input::plain(max, text);
    input.ascii = false;
    Control {
        id,
        rect,
        kind: Kind::Input(input),
    }
}

fn edit(window: &mut Window, id: u16) -> Option<&mut Input> {
    match &mut window.control(id)?.kind {
        Kind::Input(input) => Some(input),
        _ => None,
    }
}

/// The same bar as before, for another number of rows. Gives the first one that shows.
fn bar(window: &Window, id: u16, rows: usize, view: usize, end: bool) -> (Kind, usize) {
    let old = window.controls.iter().find(|c| c.id == id).map(|c| &c.kind);
    let last = rows.saturating_sub(view);
    let first = match old {
        Some(Kind::Scroll {
            rows: before,
            view: seen,
            first,
        }) if !end || first + seen < *before => (*first).min(last),
        _ if end => last,
        _ => 0,
    };
    (Kind::Scroll { rows, view, first }, first)
}

/// Size of text with letters that count twice (`0x6eb730`).
fn weight(text: &str) -> usize {
    text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

impl SocialUi {
    /// Shows rows to choose from where the mouse is.
    pub fn open_menu(
        &mut self,
        rows: Vec<(String, u32, Choice)>,
        desktop: &mut Desktop,
        text: &Text,
    ) {
        if rows.is_empty() {
            return;
        }
        let step = text.line();
        let widths = rows.iter().map(|(line, ..)| text.width(line));
        let width = widths.max().unwrap_or(0) + 16;
        let height = rows.len() as i32 * step + 16;
        let (x, y) = desktop.cursor;
        let (w, h) = desktop.size;
        let mut window = Window {
            id: POPUP,
            at: (x.min(w - width).max(0), y.min(h - height).max(0)),
            size: (width, height),
            no_tabs: true,
            ..Default::default()
        };
        self.popup.clear();
        for ((line, color, choice), i) in rows.into_iter().zip(0..) {
            let y = 8 + step * i;
            window.controls.push(Control {
                id: ROW + i as u16,
                rect: [4, y, width - 4, y + step],
                // Its text has a colour, so it is drawn on top.
                kind: Kind::Row {
                    icon: None,
                    text: String::new(),
                    more: false,
                },
            });
            let art = Art::Text(Font::Usual, (8, y), line, color, false);
            window.over.push(art);
            self.popup.push(choice);
        }
        desktop.open(window);
    }

    pub fn rows(texts: &Texts, rows: Vec<(&str, Choice)>) -> Vec<(String, u32, Choice)> {
        let row = |(key, choice)| (texts.get(key).to_owned(), BROWN, choice);
        rows.into_iter().map(row).collect()
    }

    /// The menu of another player. `party` and `ring`: whether it is in one.
    pub fn menu_of(
        &mut self,
        (actor, person, name): (u32, u32, String),
        (party, ring, shop): (bool, bool, bool),
        around: &mut Around,
    ) {
        let circle = &around.circle;
        let mut rows = Vec::new();
        if shop {
            rows.push(("GAME_RMENU_STALL", Choice::Tell(visit(actor))));
        }
        rows.push(("GAME_RMENU_DISPDATA", Choice::Panel(actor)));
        let guests = &circle.stance;
        let possess = guests.rows.iter();
        rows.extend(possess.map(|&(key, row)| (key, Choice::Possess(row))));
        if guests.host {
            let rows = Self::rows(around.texts, rows);
            return self.open_menu(rows, around.desktop, around.text);
        }
        rows.extend([
            ("GAME_RMENU_TRADE", Choice::Trade(actor)),
            ("GAME_RMENU_FRIEND", Choice::Friend(person)),
        ]);
        if !party && circle.may_invite() {
            rows.push(("GAME_RMENU_INVITE_PARTY", Choice::Party(person)));
        }
        if circle.may_invite_to_ring() {
            rows.push(("GAME_RMENU_INVITE_RING", Choice::Ring(person, ring)));
        }
        rows.extend(circle.bonds.row(circle.me, person, around.texts));
        rows.extend([
            ("GAME_RMENU_COPY_NAME", Choice::Copy(name.clone())),
            ("GAME_RMENU_GREET", Choice::Greet(actor)),
        ]);
        if circle.bonds.may_block(&name) {
            rows.push(("GAME_RMENU_BLOCKLIST", Choice::Block(name)));
        }
        rows.push(("GAME_RMENU_EQUIPDATA", Choice::Worn(person)));
        let rows = Self::rows(around.texts, rows);
        self.open_menu(rows, around.desktop, around.text);
    }

    /// The row of a golem (`0x916a30`).
    pub fn golem_menu(&mut self, golem: u32, row: &str, around: &mut Around) {
        let rows = Self::rows(around.texts, vec![(row, Choice::Golem(golem))]);
        self.open_menu(rows, around.desktop, around.text);
    }

    /// By the button in the equipment window (`0x6beae0`).
    pub fn sign_menu(&mut self, has_sign: bool, around: &mut Around) {
        if !has_sign {
            return self.enter(Entry::Sign, around);
        }
        let rows = [("0", Choice::Sign), ("1", Choice::NoSign)].map(|(n, choice)| {
            let line = around.texts.get(&format!("GAME_EQUIP_SIGN_MENU_{n}"));
            (line.to_owned(), BROWN, choice)
        });
        self.open_menu(rows.into(), around.desktop, around.text);
    }

    /// The menu of the own character (`0x916fe0`). `sells`: it can have a shop. `walks`: the map has a way to others.
    /// `rides`: its own number, if it rides a partner. `form`: the one that a DEM can turn into.
    /// TODO: without chat rooms and the daily stamps (`0x817d40`), add each with its windows.
    pub fn own_menu(
        &mut self,
        (has_sign, sells, walks): (bool, bool, bool),
        rides: Option<u32>,
        form: Option<u8>,
        around: &mut Around,
    ) {
        let guests = &around.circle.stance;
        let inside = guests.inside;
        let possess = guests.rows.iter();
        let form = form.map(|f| ("GAME_RMENU_FORMCHANGE", Choice::Tell(change_form(f))));
        let mut rows: Vec<_> = form.into_iter().collect();
        rows.extend(possess.map(|&(key, row)| (key, Choice::Possess(row))));
        if around.circle.leads() {
            rows.push(("GAME_RMENU_PARTY_LLEAVE", Choice::EndParty));
            rows.push(("GAME_RMENU_PARTY_CHGNAME", Choice::NameParty));
        } else if around.circle.party.is_some() {
            rows.push(("GAME_RMENU_PARTY_LEAVE", Choice::LeaveParty));
        }
        let circle = &around.circle;
        rows.extend(circle.bonds.row(circle.me, circle.me, around.texts));
        if !inside {
            rows.push(("GAME_SIT", Choice::Sit));
        }
        rows.push(("GAME_RMENU_OPTION", Choice::Allowed));
        if !inside {
            rows.push(match has_sign {
                true => ("GAME_RMENU_SIGNBOARD_CLOSE", Choice::NoSign),
                false => ("GAME_RMENU_SIGNBOARD", Choice::Sign),
            });
        }
        if sells {
            rows.push(("GAME_RMENU_SETSTALL", Choice::OwnShop));
        }
        let more = |row| Choice::Journey(OWN_MENU, row);
        rows.extend([
            ("GAME_RMENU_EMOTION", Choice::Emotions),
            ("GAME_RMENU_RECRUIT_SETUP", more(POST_ADVERT)),
            ("GAME_RMENU_RECRUIT_COMMENT", more(SHOW_ADVERTS)),
            ("GAME_RMENU_RECYCLE", more(RECYCLING)),
            ("GAME_RMENU_MONSTERGUIDE", more(NOTE)),
            ("GAME_RMENU_MILITARYGAGE", more(FACTIONS)),
        ]);
        if walks {
            rows.push(("GAME_RMENU_AUTORUN", more(AUTORUN)));
        }
        if let Some(own) = rides {
            rows.push(("GAME_RMENU_DISPDATA", Choice::Panel(own)));
            rows.push(("GAME_RMENU_MYPARTNER_STATUS", Choice::Row(0x25)));
        }
        let rows = Self::rows(around.texts, rows);
        self.open_menu(rows, around.desktop, around.text);
    }

    /// What others may do to the own character.
    pub fn allowed_menu(&mut self, around: &mut Around) {
        let bits = around.circle.allows;
        let row = |i: u32| {
            let bit = if i < 6 { i } else { i + 2 };
            let off = u32::from(bits >> bit & 1 == 0);
            let text = around
                .texts
                .get(&format!("GAME_RMENU_OPTION_{}", 2 * i + off));
            (text.to_owned(), BROWN, Choice::Allow(1 << bit))
        };
        let rows = (0..10).map(row).collect();
        self.open_menu(rows, around.desktop, around.text);
    }

    pub fn close_menu(&mut self, desktop: &mut Desktop) -> bool {
        self.popup.clear();
        desktop.take(POPUP).is_some()
    }

    fn ask(&mut self, ask: Ask, title: &str, message: &str, desktop: &mut Desktop, text: &Text) {
        let mut window = question(ask.id, message, text, desktop.size);
        window.modal = false;
        window.title = Some(title.to_owned()).filter(|t| !t.is_empty());
        desktop.open(window);
        self.asks.push(ask);
    }

    fn free(&self) -> Option<u16> {
        (ASK..ASKS).find(|id| self.asks.iter().all(|a| a.id != *id))
    }

    /// Somebody asks for something.
    pub fn asked(&mut self, asked: &Asked, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        let Asked {
            what,
            person,
            name,
            group,
        } = asked;
        let same = |a: &&Ask| (a.what, a.person) == (Some(*what), *person);
        if let Some(ask) = self.asks.iter().find(same) {
            return desktop.show(ask.id);
        }
        let Some(id) = self.free() else { return };
        let (title, message) = match what {
            Request::Trade => ("", "GAME_TRADE_REQ"),
            Request::Party if group.is_empty() => ("GAME_PARTY_REQ_TITLE", "GAME_PARTY_REQ"),
            Request::Party => ("GAME_PARTY_REQ_TITLE", "GAME_PARTY_REQ_PARTY"),
            Request::Friend => ("GAME_FRIEND_REQ_TITLE", "GAME_FRIEND_REQ"),
            Request::Ring => ("GAME_RING_INVITED_TITLE", "GAME_RING_INVITED"),
        };
        let (first, second) = match what {
            Request::Party if !group.is_empty() => (group, name),
            _ => (name, group),
        };
        let message = texts.get(message).replacen("%s", first, 1);
        let message = message.replacen("%s", second, 1);
        let no = social::reply(*what, *person, false);
        let ask = Ask {
            id,
            what: Some(*what),
            person: *person,
            left: ASK_SECONDS,
            login: *what == Request::Friend,
            // The client sends its refusal after this as well, which only works as long as the server ignores that; not here.
            yes: social::reply(*what, *person, true),
            also: Vec::new(),
            late: matches!(what, Request::Party | Request::Ring).then(|| no.clone()),
            no: Some(no),
        };
        self.ask(ask, texts.get(title), &message, desktop, text);
    }

    /// Somebody who saw an advertisement wants to join (`0x7b7d50`).
    pub fn wants_in(&mut self, person: u32, name: &str, around: &mut Around) {
        let answer = |yes| eco_protocol::journey::let_join(yes, person, name);
        let (Some(id), yes, no) = (self.free(), answer(true), Some(answer(false))) else {
            return;
        };
        let ask = Ask {
            id,
            what: None,
            person,
            left: ASK_SECONDS,
            login: false,
            yes,
            also: Vec::new(),
            late: no.clone(),
            no,
        };
        let texts = around.texts;
        let message = texts.get("GAME_PARTY_REQ").replace("%s", name);
        let title = texts.get("GAME_PARTY_REQ_TITLE");
        self.ask(ask, title, &message, around.desktop, around.text);
    }

    pub fn not_asked(&mut self, person: u32, desktop: &mut Desktop) {
        let of = |a: &Ask| (a.what, a.person) == (Some(Request::Party), person);
        for ask in self.asks.iter().filter(|a| of(a)) {
            desktop.close(ask.id);
        }
        self.asks.retain(|a| !of(a));
    }

    /// Something of the player's own that cannot be undone.
    fn confirm(
        &mut self,
        title: &str,
        message: &str,
        yes: Vec<u8>,
        left: f32,
        login: bool,
        around: &mut Around,
    ) {
        let Some(id) = self.free() else { return };
        let ask = Ask {
            id,
            what: None,
            person: 0,
            left,
            login,
            yes,
            also: Vec::new(),
            no: None,
            late: None,
        };
        let title = around.texts.get(title);
        self.ask(ask, title, message, around.desktop, around.text);
    }

    /// Somebody wants to be the master or the pupil (`0x68dc80`).
    pub fn asked_for_bond(&mut self, asked: Question, around: &mut Around) {
        if let Some(ask) = self.asks.iter().find(|a| a.yes == asked.yes) {
            return around.desktop.show(ask.id);
        }
        if self.free().is_none() {
            return;
        }
        let Question { text, yes, no } = asked;
        self.confirm(
            "GAME_BOND_REQ_TITLE",
            &text,
            yes,
            ASK_SECONDS,
            false,
            around,
        );
        if let Some(ask) = self.asks.last_mut() {
            (ask.no, ask.late) = (Some(no.clone()), Some(no));
        }
    }

    /// A small window with a line to write in.
    fn enter(&mut self, entry: Entry, around: &mut Around) {
        let (title, (width, height), line, max, (ok, cancel, y)) = match entry {
            Entry::Sign => (
                "GAME_SIGN_COMMENT",
                (245, 72),
                [10, 23, 234, 43],
                32,
                (117, 183, 49),
            ),
            Entry::PartyName => (
                "GAME_PARTY_INPUT_NAME",
                (286, 52),
                [10, 23, 143, 43],
                16,
                (156, 220, 25),
            ),
            // `0x6e33b0`, `0x6e37b0`, `0x6e3cc0` and `0x6e6db0`
            Entry::Find(what) => (
                match what {
                    Request::Party => "GAME_PARTY_LIST_REGISTERWND",
                    Request::Ring => "GAME_RING_LIST_REGISTERWND",
                    _ => "GAME_FRIEND_LIST_REGISTERWND",
                },
                (352, 48),
                [6, 22, 220, 42],
                32,
                (222, 282, 24),
            ),
        };
        let (w, h) = around.desktop.size;
        let (x, top) = around.desktop.cursor;
        let mut window = Window {
            id: ENTRY,
            at: match entry {
                Entry::Find(_) => (x - 176, top),
                _ => ((w - width) / 2, (h - height) / 2),
            },
            size: (width, height),
            // `0x6cb600` and `0x6e6db0`, but not `0x68f130`.
            plain: !matches!(entry, Entry::Sign),
            fine: matches!(entry, Entry::Find(_)),
            title: Some(around.texts.get(title).to_owned()),
            controls: vec![
                input(EDIT, line, max, around.text),
                Control::button(OK, [ok, y, 56, 16], Sheet::Buttons, (0, 0)),
                Control::button(CANCEL, [cancel, y, 56, 16], Sheet::Buttons, (56, 0)),
            ],
            ..Default::default()
        };
        window.focus_on(EDIT);
        around.desktop.open(window);
        self.entry = Some(entry);
    }

    fn entered(&mut self, control: u16, around: &mut Around) -> Option<Deed> {
        let entry = self.entry?;
        let line = edit(around.desktop.window(ENTRY)?, EDIT)?.text();
        if control == OK && entry == Entry::PartyName && weight(&line) >= 17 {
            let text = around.texts.get("GAME_PARTY_TOO_LONG_NAME");
            return Some(Deed::Line(text.to_owned()));
        }
        around.desktop.close(ENTRY);
        self.entry = None;
        if control != OK || line.is_empty() {
            return None;
        }
        match entry {
            Entry::Sign => social::put_sign(&line).map(Deed::Send),
            Entry::PartyName => social::name_party(&line).map(Deed::Send),
            Entry::Find(what) => {
                let question = match what {
                    Request::Party => "GAME_PARTY_LIST_REGISTER_SET_STR",
                    Request::Ring => "GAME_RING_LIST_REGISTER_SET_STR",
                    _ => "GAME_FRIEND_LIST_REGISTER_SET_STR",
                };
                let question = around.texts.get(question).replace("%s", &line);
                self.wanted = Some(what);
                self.confirm(
                    "",
                    &question,
                    social::find(&line)?,
                    f32::INFINITY,
                    true,
                    around,
                );
                None
            }
        }
    }

    /// The server knows who has the name that was asked for: that one is invited (`0x6ed080`).
    pub fn found(&mut self, person: u32) -> Option<Deed> {
        Some(invite(self.wanted.take()?, person))
    }

    pub fn choose(&mut self, choice: Choice, around: &mut Around) -> Vec<Deed> {
        let texts = around.texts;
        let text = |key: &str| Deed::Line(texts.get(key).to_owned());
        vec![match choice {
            Choice::Whom(actor) => Deed::Menu(actor),
            Choice::Row(row) => Deed::Row(row),
            Choice::Journey(menu, row) => Deed::Journey(menu, row),
            Choice::Panel(actor) => {
                self.show_panel(Of::Actor(actor), around.desktop);
                return Vec::new();
            }
            // `0x9139b0`
            Choice::Trade(_) if around.circle.stance.inside => return Vec::new(),
            Choice::Trade(_) if around.circle.trading => text("GAME_SMSG_TRADE_REQERR1"),
            Choice::Trade(actor) => {
                let ask = Deed::Send(social::ask(Request::Trade, actor));
                return vec![Deed::Circle(Change::Trading(true)), ask];
            }
            Choice::Friend(person) => invite(Request::Friend, person),
            Choice::Party(person) => invite(Request::Party, person),
            Choice::Ring(_, true) => text("GAME_RING_ERR_4"),
            Choice::Ring(person, _) => invite(Request::Ring, person),
            Choice::Copy(name) => {
                crate::clipboard::copy(name);
                return Vec::new();
            }
            Choice::Greet(actor) => Deed::Send(social::greet(actor)),
            Choice::Worn(person) => {
                if self.looked.is_some_and(|since| since < LOOK_SECONDS) {
                    text("GAME_CHARAEQUIPINFO_ERR1")
                } else {
                    self.looked = Some(0.0);
                    Deed::Send(social::ask_worn(person))
                }
            }
            Choice::LeaveParty | Choice::EndParty => {
                let key = match choice {
                    Choice::EndParty => "GAME_PARTY_BREAKUP",
                    _ => "GAME_PARTY_LEAVE",
                };
                let packet = social::LEAVE_PARTY.to_vec();
                self.confirm(TITLE, texts.get(key), packet, f32::INFINITY, false, around);
                return Vec::new();
            }
            Choice::NameParty => {
                self.enter(Entry::PartyName, around);
                return Vec::new();
            }
            Choice::Sit => Deed::Send(social::SIT.to_vec()),
            Choice::Allowed => {
                self.allowed_menu(around);
                return Vec::new();
            }
            Choice::Allow(bit) => {
                let bits = around.circle.allows ^ bit;
                let packet = Deed::Send(social::allow(bits));
                return vec![Deed::Circle(Change::Allows(bits)), packet];
            }
            Choice::Sign => {
                self.enter(Entry::Sign, around);
                return Vec::new();
            }
            Choice::NoSign => return social::put_sign("").map(Deed::Send).into_iter().collect(),
            Choice::Macro(pick) => return vec![Deed::Macro(pick)],
            Choice::Ask(packet) => return vec![Deed::Send(packet)],
            Choice::Emotions => {
                self.toggle_emotions(around.desktop, texts);
                return Vec::new();
            }
            Choice::Whisper(name) => {
                self.talk(&name, around.desktop, texts, around.text);
                return Vec::new();
            }
            Choice::Recent(id, name) => {
                self.pick(id, &name, around.desktop);
                return Vec::new();
            }
            Choice::EndFriendship(person, name) => {
                // `0x90ecf0`
                let question = texts.get("GAME_FRIEND_DEL").replace("%s", &name);
                let packet = social::end_friendship(person);
                self.confirm("", &question, packet, ASK_SECONDS, true, around);
                return Vec::new();
            }
            Choice::KickParty(person) => {
                let question = texts.get("GAME_PARTY_FORCE_LEAVE_MEM");
                let packet = social::kick(Request::Party, person);
                self.confirm(TITLE, question, packet, f32::INFINITY, false, around);
                return Vec::new();
            }
            Choice::KickRing(person, name) => {
                let question = texts.get("GAME_RING_KICK_Q").replace("%s", &name);
                let packet = social::kick(Request::Ring, person);
                self.confirm(TITLE, &question, packet, f32::INFINITY, false, around);
                return Vec::new();
            }
            Choice::LeaveRing => {
                let packet = social::LEAVE_RING.to_vec();
                let question = texts.get("GAME_RING_LEAVE_Q");
                self.confirm(TITLE, question, packet, f32::INFINITY, false, around);
                return Vec::new();
            }
            Choice::Possess(row) => Deed::Possess(row),
            Choice::State(state) => Deed::Login(social::my_state(state)),
            Choice::Tell(packet) => Deed::Send(packet),
            Choice::EndBond(question, mut packets) => {
                if !packets.is_empty() && self.free().is_some() {
                    let first = packets.remove(0);
                    self.confirm(TITLE, &question, first, ASK_SECONDS, false, around);
                    if let Some(ask) = self.asks.last_mut() {
                        ask.also = packets;
                    }
                }
                return Vec::new();
            }
            Choice::Block(name) => {
                // `0x68db80`. A name that is too long is never sent.
                let question = texts
                    .get("GAME_BLOCK_LIST_REGISTER_SET_STR")
                    .replace("%s", &name);
                let Some(packet) = block(&name) else {
                    return Vec::new();
                };
                self.confirm("", &question, packet, f32::INFINITY, false, around);
                Deed::Circle(Change::Blocks(name))
            }
            Choice::OwnShop => Deed::OwnShop,
            Choice::Golem(golem) => Deed::Golem(golem),
        }]
    }

    /// Asks which of several players under the mouse is meant.
    pub fn whom(&mut self, names: Vec<(u32, String)>, around: &mut Around) {
        let row = |(actor, name)| (name, BROWN, Choice::Whom(actor));
        let rows = names.into_iter().map(row).collect();
        self.open_menu(rows, around.desktop, around.text);
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        words: &Words,
        around: &mut Around,
    ) -> Vec<Deed> {
        match window {
            POPUP => {
                let row = control.checked_sub(ROW).map(usize::from);
                let choice = row.and_then(|row| self.popup.get(row)).cloned();
                self.close_menu(around.desktop);
                choice.map_or(Vec::new(), |choice| self.choose(choice, around))
            }
            ENTRY => self.entered(control, around).into_iter().collect(),
            ASK..ASKS => {
                around.desktop.close(window);
                let Some(at) = self.asks.iter().position(|a| a.id == window) else {
                    return Vec::new();
                };
                let ask = self.asks.remove(at);
                let over = ask.what == Some(Request::Trade) && control != OK;
                let over = over.then_some(Deed::Circle(Change::Trading(false)));
                let deed = if ask.login { Deed::Login } else { Deed::Send };
                if control != OK {
                    return over.into_iter().chain(ask.no.map(deed)).collect();
                }
                [ask.yes].into_iter().chain(ask.also).map(deed).collect()
            }
            PANEL..PANELS => {
                if let Some(at) = self.panels.iter().position(|p| p.0 == window) {
                    let closed = around.desktop.take(window);
                    if let (_, Of::Member(person)) = self.panels.remove(at) {
                        self.closed.push(person);
                        self.spots.extend(closed.map(|w| (person, w.at)));
                    }
                }
                Vec::new()
            }
            WHISPER..WHISPERS => self.whispered(window, control, around),
            COMMUNITY => self.used(control, around),
            _ => {
                if control == CLOSE {
                    around.desktop.close(EMOTIONS);
                    return Vec::new();
                }
                if control == SIZE {
                    resize_emotions(around.desktop);
                    return Vec::new();
                }
                let tab = emotion_tab(around.desktop);
                let cell = control.checked_sub(ROW).map(usize::from);
                let Some(gesture) =
                    cell.and_then(|cell| cells(words, tab, &self.waits).get(cell).copied())
                else {
                    return Vec::new();
                };
                if gesture.learnt {
                    // Numbers of motions and of emotions are not the same.
                    let emotion = words.emotions.iter().any(|g| g.id == gesture.id);
                    let key = if emotion {
                        "GAME_EMOCMD_ERR"
                    } else {
                        "GAME_ACTCMD_ERR"
                    };
                    return vec![Deed::Line(around.texts.get(key).to_owned())];
                }
                // Without the motion that the word sends after it.
                if gesture.id == u32::from(SIT) {
                    return vec![Deed::Send(social::SIT.to_vec())];
                }
                vec![Deed::Run(gesture.word().to_owned())]
            }
        }
    }

    pub fn update(&mut self, dt: f32, around: &mut Around) -> Vec<Deed> {
        let Around {
            circle, desktop, ..
        } = around;
        if let Some(looked) = &mut self.looked {
            *looked += dt;
        }
        self.clock += dt;
        // It goes when something else is clicked.
        if !self.popup.is_empty() && desktop.active() != Some(POPUP) {
            self.close_menu(desktop);
        }
        let mut deeds = Vec::new();
        self.asks.retain_mut(|ask| {
            ask.left -= dt;
            if ask.left > 0.0 {
                return true;
            }
            desktop.close(ask.id);
            if ask.what == Some(Request::Trade) {
                deeds.push(Deed::Circle(Change::Trading(false)));
            }
            deeds.extend(ask.late.take().map(Deed::Send));
            false
        });
        // The own comment counts when the line loses the keys.
        let writes = |w: &mut Window| w.controls.get(w.focus).is_some_and(|c| c.id == COMMENT);
        let here = desktop.active() == Some(COMMUNITY);
        if self.writing && !(here && desktop.window(COMMUNITY).is_some_and(writes)) {
            deeds.extend(self.commented(circle, desktop).into_iter().flatten());
        }
        deeds
    }

    fn commented(&mut self, circle: &Circle, desktop: &mut Desktop) -> Option<[Deed; 2]> {
        if !std::mem::take(&mut self.writing) {
            return None;
        }
        let line = edit(desktop.window(COMMUNITY)?, COMMENT)?.text();
        if line == circle.my_comment {
            return None;
        }
        let packet = social::my_comment(&line)?;
        Some([Deed::Circle(Change::Comment(line)), Deed::Login(packet)])
    }

    // HP of the party.

    fn show_panel(&mut self, of: Of, desktop: &mut Desktop) {
        if let Some((id, _)) = self.panels.iter().find(|p| p.1 == of) {
            return desktop.show(*id);
        }
        let free = (PANEL..PANELS).find(|id| self.panels.iter().all(|p| p.0 != *id));
        let Some(id) = free else { return };
        let before = match of {
            Of::Member(person) => self.spots.get(&person).copied(),
            Of::Actor(_) => None,
        };
        // Where it was, or the first place that is free, one below the other.
        let places = (0..20).map(|n| (20, 160 + 48 * n));
        let taken: Vec<_> = self.panels.iter().map(|p| p.0).collect();
        let taken: Vec<_> = taken
            .into_iter()
            .filter_map(|id| Some(desktop.window(id)?.at))
            .collect();
        let at = before.or_else(|| places.into_iter().find(|at| !taken.contains(at)));
        // Without taking the keys from what is written.
        desktop.put_behind(Window {
            id,
            at: at.unwrap_or((20, 160)),
            size: (144, 48),
            plain: true,
            // `0x66a0e0`: wide enough for all icons.
            limits: Some([144, 144 + 696, 48, 48]),
            title: Some(String::new()),
            ..Default::default()
        });
        self.panels.push((id, of));
    }

    /// Every news of who is in the party and where opens the panels that were closed by hand again (`0x910c20`).
    pub fn party_changed(&mut self) {
        self.closed.clear();
    }

    /// One for each of the party who is in this map (`0x6678c0`). `opens`: whether they come by themselves.
    fn follow_party(&mut self, circle: &Circle, map: u32, opens: bool, desktop: &mut Desktop) {
        let others = circle.members.iter().filter(|p| p.id != circle.me);
        let here = others.filter(|p| p.state != 0 && p.map == map);
        let here: Vec<u32> = here.map(|p| p.id).collect();
        let spots = &mut self.spots;
        self.panels.retain(|(id, of)| match of {
            Of::Member(person) if !here.contains(person) => {
                spots.extend(desktop.take(*id).map(|w| (*person, w.at)));
                false
            }
            _ => true,
        });
        for person in here.into_iter().filter(|_| opens) {
            let open = self.panels.iter().any(|p| p.1 == Of::Member(person));
            if !open && !self.closed.contains(&person) {
                self.show_panel(Of::Member(person), desktop);
            }
        }
    }

    /// `seen`: what is known of an actor, None once it is gone.
    fn prepare_panels(
        &mut self,
        circle: &Circle,
        (map, opens): (u32, bool),
        desktop: &mut Desktop,
        seen: impl Fn(u32) -> Option<Seen>,
        texts: &Texts,
        small: &Text,
    ) {
        self.follow_party(circle, map, opens, desktop);
        for (id, of) in &self.panels {
            let (name, color, bars, words) = match of {
                Of::Member(person) => {
                    let Some(p) = circle.members.iter().find(|p| p.id == *person) else {
                        continue;
                    };
                    let bar = |i: usize| Some((u64::from(p.points[i]), u64::from(p.most[i])));
                    let color = COLORS[p.index.clamp(0, 7) as usize];
                    (p.name.clone(), color, [bar(0), bar(1), bar(2)], p.words)
                }
                Of::Actor(actor) => {
                    let (name, now, most, words) = seen(*actor).unwrap_or_default();
                    (name, WHITE, [Some((now, most)), None, None], words)
                }
            };
            let Some(window) = desktop.window(*id) else {
                continue;
            };
            window.controls = vec![
                Control::button(CLOSE, [144 - 18, -5, 14, 14], Sheet::Arrows, (124, 160))
                    .looks([0, 1, 0, 3, 0]),
            ];
            let mut art = Vec::new();
            for (i, bar) in bars.into_iter().enumerate() {
                let Some((now, most)) = bar else { continue };
                let y = 20 + 8 * i as i32;
                let part = |u, v, w, h| Sprite(Sheet::Frames, [u, v, w, h]);
                let (v, u) = [(195, 48), (213, 66), (207, 60)][i];
                art.push(Art::Sprite(part(71, v, 102, 6), (6, y)));
                let share = (now.saturating_mul(100) / most.max(1)).min(100) as i32;
                // `0x66abf0`
                if i == 0 && words[5] & FEIGNS != 0 {
                    continue;
                }
                if share > 0 && most > 0 {
                    let to = [7, y + 1, 7 + share, y + 5];
                    art.push(Art::Stretch(part(u, 96, 6, 4), to));
                }
                let gloss = Sprite(Sheet::Part38, [0, 170, 102, 6]);
                art.push(Art::Sprite(gloss, (6, y)));
            }
            // Those that find no room take turns (`0x66b110`, `0x66a060`).
            let room = ((window.size.0 - 146) / 24 + 1) as usize;
            let mut states = arrange(&words, &self.priorities, &[]);
            states.truncate(30);
            let turn = (self.clock / if room > 1 { 2.0 } else { 1.0 }) as usize;
            let turn = turn % states.len().div_ceil(room).max(1);
            for (i, state) in states.into_iter().skip(turn * room).take(room).enumerate() {
                let at = (111 + 24 * i as i32, 19);
                let (pictures, control) = signs::icon(state, STATES + i as u16, at, texts);
                art.extend(pictures);
                window.controls.push(control);
            }
            window.size.1 = 48;
            if let Some((actor, works, words)) = &self.recovers
                && *of == Of::Actor(*actor)
            {
                window.size.1 = 66;
                let color = if *works { BROWN } else { 0xFF50_5050 };
                for (x, word) in [2, 56].into_iter().zip(words) {
                    let at = (x + 4, 50);
                    art.push(Art::Text(Font::Small, at, word.clone(), color, false));
                }
            }
            let line = small.cut(&name, 114).to_owned();
            window.art = art;
            window.over = vec![Art::Text(Font::Small, (20, -4), line, color, true)];
        }
    }

    // Community.

    /// `0x6ed8d0`: opens it, changes to another tab, or closes it.
    pub fn toggle(&mut self, tab: usize, desktop: &mut Desktop, texts: &Texts) {
        let open = desktop.window(COMMUNITY).is_some();
        if open && selected(desktop, COMMUNITY) == tab {
            return desktop.close(COMMUNITY);
        }
        if let Some(window) = desktop.window(COMMUNITY) {
            return select(window, tab);
        }
        let tabs = TABS.iter().enumerate().map(|(i, (u, v))| Control {
            id: TAB + i as u16,
            rect: [1 + 50 * i as i32, 16, 51 + 50 * i as i32, 35],
            kind: Kind::Tab {
                sprite: Sprite(Sheet::Tabs, [*u, *v, 50, 19]),
                selected: i == tab,
            },
        });
        desktop.open(Window {
            id: COMMUNITY,
            at: (242, 64),
            size: (586, 310),
            title: Some(texts.get("GAME_FRIEND_TITLE").to_owned()),
            icon: true,
            badge: Some((40, 40)),
            limits: Some([586, 586, 150, 450]),
            controls: tabs.collect(),
            ..Default::default()
        });
        self.comments = false;
    }

    fn list(circle: &Circle, tab: usize) -> &[Person] {
        match tab {
            FRIENDS => &circle.friends,
            RING => &circle.ring_members,
            _ => &circle.members,
        }
    }

    fn used(&mut self, control: u16, around: &mut Around) -> Vec<Deed> {
        match control {
            CLOSE => {
                let deed = self.commented(around.circle, around.desktop);
                around.desktop.close(COMMUNITY);
                return deed.into_iter().flatten().collect();
            }
            // Enter in the comment.
            OK => {
                let deed = self.commented(around.circle, around.desktop);
                around.desktop.leave();
                return deed.into_iter().flatten().collect();
            }
            REGISTER => {
                let entry = match selected(around.desktop, COMMUNITY) {
                    FRIENDS => Request::Friend,
                    RING => Request::Ring,
                    _ => Request::Party,
                };
                // Whether one may is only for the server to say (`0x6e95b0`).
                self.enter(Entry::Find(entry), around);
            }
            POST => return vec![Deed::Row(menu::MAIL)],
            SWAP => {
                let deed = self.commented(around.circle, around.desktop);
                self.comments = !self.comments;
                return deed.into_iter().flatten().collect();
            }
            _ => {}
        }
        Vec::new()
    }

    /// The right button on a row.
    pub fn right_click(&mut self, around: &mut Around) {
        let Some((COMMUNITY, Some(control @ ROW..))) = around.desktop.under() else {
            return;
        };
        let tab = selected(around.desktop, COMMUNITY);
        let circle = &around.circle;
        let texts = around.texts;
        let word = |key: &str, choice| (texts.get(key).to_owned(), BROWN, choice);
        let red = |key: &str, choice| (texts.get(key).to_owned(), RED, choice);
        let row = usize::from(control - ROW);
        // The first row of the friends is the own one.
        let person = match tab {
            FRIENDS => row
                .checked_sub(1)
                .and_then(|row| circle.friends.get(row))
                .cloned(),
            _ => Self::list(circle, tab).get(row).cloned(),
        };
        let mut rows = Vec::new();
        match person {
            None if tab == FRIENDS && row == 0 => {
                let state = |n: u8| word(&format!("GAME_FRIEND_STATE_{n}"), Choice::State(n));
                rows.extend((0..=12).map(state));
            }
            None => {}
            Some(p) if p.id == circle.me && tab == PARTY => {
                if circle.leads() {
                    rows.push(word("GAME_PARTY_LEADER_MENU_0", Choice::NameParty));
                    rows.push(red("GAME_PARTY_LEADER_MENU_1", Choice::EndParty));
                } else {
                    rows.push(red("GAME_PARTY_MENU_0", Choice::LeaveParty));
                }
            }
            Some(p) if p.id == circle.me => {
                rows.push(red("GAME_RING_MENU_0", Choice::LeaveRing));
            }
            Some(p) => {
                rows.push(word("GAME_FRIEND_MENU_0", Choice::Whisper(p.name.clone())));
                match tab {
                    FRIENDS => rows.push(red(
                        "GAME_FRIEND_MENU_2",
                        Choice::EndFriendship(p.id, p.name.clone()),
                    )),
                    RING if circle.may_kick_from_ring() => rows.push(red(
                        "GAME_RING_MASTER_MENU_1",
                        Choice::KickRing(p.id, p.name.clone()),
                    )),
                    PARTY if circle.leads() => {
                        rows.push(red("GAME_PARTY_LEADER_MEM_MENU_1", Choice::KickParty(p.id)));
                    }
                    _ => {}
                }
                if p.state != 0 {
                    if tab != FRIENDS {
                        rows.push(word("GAME_FRIEND_INVITE_FRIEND", Choice::Friend(p.id)));
                    }
                    if tab != PARTY && circle.may_invite() {
                        rows.push(word("GAME_FRIEND_INVITE_PARTY", Choice::Party(p.id)));
                    }
                    if tab != RING && circle.may_invite_to_ring() {
                        rows.push(word("GAME_FRIEND_INVITE_RING", Choice::Ring(p.id, false)));
                    }
                }
            }
        }
        self.open_menu(rows, around.desktop, around.text);
    }

    fn prepare_community(
        &mut self,
        circle: &Circle,
        own: &Person,
        desktop: &mut Desktop,
        texts: &Texts,
        painter: &Painter,
    ) {
        let small = &painter.small;
        let tab = selected(desktop, COMMUNITY);
        let editing = desktop.active() == Some(COMMUNITY);
        let Some(window) = desktop.window(COMMUNITY) else {
            return;
        };
        let height = window.size.1;
        let list = Self::list(circle, tab);
        let step = if tab == RING { 18 } else { 16 };
        let view = match tab {
            RING => (height - 150) / 18 + 2,
            FRIENDS => (height - 310).div_euclid(15) + 12,
            _ => (height - 310).div_euclid(15) + 13,
        };
        let view = view.max(1) as usize;
        let (scroll, first) = bar(window, SCROLL, list.len(), view, false);
        let focus = window.controls.get(window.focus).map(|c| c.id);
        let mut line = None;
        let writes = tab == FRIENDS && self.comments;
        window.controls.retain_mut(|c| {
            if c.id == COMMENT && writes {
                line = Some(std::mem::replace(c, cross(586)));
            }
            (TAB..ROW).contains(&c.id)
        });
        window
            .controls
            .extend([cross(586), caption(POST, 586, 1, false)]);
        window.controls.push(Control {
            id: SCROLL,
            rect: [566, 82, 582, height - 10],
            kind: scroll,
        });
        let (u, v) = [(279, 333), (279, 413), (355, 333)][tab];
        window.controls.push(
            Control::button(REGISTER, [502, 42, 77, 16], Sheet::Private, (u, v))
                .looks([0, 1, 2, 3, 4]),
        );
        let columns = if tab == RING { RING_COLUMNS } else { COLUMNS };
        let mut art = Vec::new();
        // Guess: which of the words stands over which column.
        let heads = [
            (0, 24, 48),
            (144, 24, 36),
            (108, 60, 48),
            (156, 60, 48),
            (192, 36, 48),
        ];
        let heads = match tab {
            RING => [heads[0], heads[2], heads[1], (0, 0, 0), heads[4]],
            _ => heads,
        };
        for ((x, w), (u, v, width)) in columns.into_iter().zip(heads) {
            // `0x6e4270`
            art.push(Art::Light([x - 1, 62, x + w + 1, height - 9]));
            outline(&mut art, [x, 63, x + w, 81], WHITE);
            if width > 0 {
                let sprite = Sprite(Sheet::Labels, [u, v, width, 12]);
                art.push(Art::Sprite(sprite, (x + 3, 66)));
            }
        }
        let title = match tab {
            RING => circle.ring.as_deref().unwrap_or(""),
            PARTY => circle.party.as_deref().unwrap_or(""),
            _ => "",
        };
        art.push(Art::Text(
            Font::Small,
            (10, 46),
            title.to_owned(),
            BROWN,
            false,
        ));
        let mut write = |y: i32, p: &Person, [name, others]: [u32; 2], comment: bool| {
            let level = match p.level {
                0 => String::new(),
                level => format!("{level}/{}", p.job_level),
            };
            let state = match tab {
                FRIENDS => texts.get(&format!("GAME_FRIEND_STATE_{}", p.state)),
                _ if p.state != 0 => "ON",
                _ => "OFF",
            };
            let job = texts.job(p.job);
            let map = if p.map == 0 {
                String::new()
            } else {
                texts.map(p.map)
            };
            let cells = match tab {
                RING => [p.name.clone(), level, job, String::new(), state.to_owned()],
                _ if comment => {
                    let empty = String::new;
                    [p.name.clone(), p.comment.clone(), empty(), empty(), empty()]
                }
                _ => [p.name.clone(), job, level, map, state.to_owned()],
            };
            for (i, ((x, w), text)) in columns.into_iter().zip(cells).enumerate() {
                let w = if comment && i == 1 { 364 } else { w };
                if comment && matches!(i, 2 | 3) {
                    continue;
                }
                let text = small.shorten(&text, w).clone();
                let color = if i == 0 { name } else { others };
                art.push(Art::Text(Font::Small, (x + 4, y + 3), text, color, false));
            }
        };
        let hit = |row: usize, y: i32| Control {
            id: ROW + row as u16,
            rect: [9, y, 562, y + step],
            kind: Kind::Slot(Slot::default()),
        };
        let mut top = if tab == RING { 81 } else { 83 };
        if tab == FRIENDS {
            let own = Person {
                state: circle.my_state.max(1),
                comment: String::new(),
                ..own.clone()
            };
            write(top, &own, [GREEN; 2], self.comments);
            window.controls.push(hit(0, top));
            top += step;
            if self.comments {
                let rect = [118, 83, 482, 101];
                let mut line = line.unwrap_or_else(|| input(COMMENT, rect, 48, small));
                self.writing = editing && focus == Some(COMMENT);
                if !self.writing
                    && let Kind::Input(input) = &mut line.kind
                    && input.text() != circle.my_comment
                {
                    input.set(&circle.my_comment);
                }
                window.controls.push(line);
            }
            let swap = Control::button(SWAP, [566, 64, 14, 14], Sheet::Arrows, (82, 160));
            window.controls.push(swap.looks([0; 5]));
        }
        for (n, p) in list.iter().enumerate().skip(first).take(view) {
            let y = top + step * (n - first) as i32;
            let color = match tab {
                PARTY => LIST_COLORS[p.index.clamp(0, 7) as usize],
                _ => BROWN,
            };
            write(y, p, [color, BROWN], tab == FRIENDS && self.comments);
            let row = n + usize::from(tab == FRIENDS);
            window.controls.push(hit(row, y));
        }
        window.focus_on(focus.unwrap_or(TAB));
        window.art = art;
    }

    // Whispering.

    /// Brings the window for a name to the front, or opens one.
    pub fn talk(&mut self, name: &str, desktop: &mut Desktop, texts: &Texts, text: &Text) {
        if let Some(talk) = self.talks.iter().find(|t| t.name == name) {
            return desktop.show(talk.id);
        }
        let free = (WHISPER..WHISPERS).find(|id| self.talks.iter().all(|t| t.id != *id));
        let Some(id) = free else { return };
        self.remember(name);
        let mut line = input(EDIT, [6, 42, 342, 60], 54, text);
        if let Kind::Input(input) = &mut line.kind {
            input.bare = true;
        }
        let mut window = Window {
            id,
            // Where the last one was closed (`0xccfab8`).
            at: self.talk_at.unwrap_or((342, 64)),
            size: (360, 130),
            title: Some(texts.get("GAME_WHIS_TITLE").to_owned()),
            limits: Some([360, 360, 130, 390]),
            controls: vec![input(TO, [6, 20, 334, 38], 18, text), line],
            ..Default::default()
        };
        window.focus_on(if name.is_empty() { TO } else { EDIT });
        desktop.open(window);
        self.talks.push(Talk {
            id,
            name: name.to_owned(),
            locked: !name.is_empty(),
            lines: Vec::new(),
            said: VecDeque::new(),
            back: 0,
        });
    }

    /// Whom one whispered with last. A name that is there keeps its place (`0x813b40`).
    fn remember(&mut self, name: &str) {
        if !name.is_empty() && self.recent.iter().all(|n| n != name) {
            self.recent.push_front(name.to_owned());
            self.recent.truncate(11);
        }
    }

    /// The first of these windows gets the letters that nothing else takes (`0x812c10`).
    pub fn begin_whisper(&self, desktop: &mut Desktop) -> bool {
        let Some(id) = self.talks.iter().map(|t| t.id).min() else {
            return false;
        };
        desktop.show(id);
        if let Some(window) = desktop.window(id) {
            window.focus_on(EDIT);
        }
        true
    }

    /// The line before this one that was said (`0x813a90`). There is no way back.
    pub fn recall(&mut self, desktop: &mut Desktop) {
        let active = desktop.active();
        if let Some(talk) = self.talks.iter_mut().find(|t| Some(t.id) == active)
            && let Some(window) = desktop.window(talk.id)
            && window.focused_id() == Some(EDIT)
            && let (Some(line), Some(input)) = (talk.said.get(talk.back), edit(window, EDIT))
        {
            input.set(line);
            talk.back += 1;
        }
    }

    /// A line of somebody, or an error about a name, in its window. False if there is none.
    pub fn heard(&mut self, name: &str, line: &str, error: bool) -> bool {
        let Some(talk) = self.talks.iter_mut().find(|t| t.name == name) else {
            return false;
        };
        let color = if error { RED } else { 0xFF00_FF7F };
        talk.lines.push((color, line.to_owned()));
        true
    }

    /// Opens a window with the first line of somebody. False if there is no room for one.
    pub fn whispered_first(&mut self, name: &str, line: &str, around: &mut Around) -> bool {
        self.talk(name, around.desktop, around.texts, around.text);
        self.heard(name, line, false)
    }

    fn end_talk(&mut self, id: u16, desktop: &mut Desktop) {
        let closed = desktop.take(id);
        self.talk_at = closed.map(|w| w.at).or(self.talk_at);
        self.talks.retain(|t| t.id != id);
    }

    fn talk_with(&self, name: &str) -> Option<usize> {
        self.talks.iter().position(|t| t.name == name)
    }

    /// `0x813270` and `0x812460`.
    fn whispered(&mut self, id: u16, control: u16, around: &mut Around) -> Vec<Deed> {
        let desktop = &mut *around.desktop;
        if control == CLOSE {
            self.end_talk(id, desktop);
            return Vec::new();
        }
        let (Some(at), Some(window)) = (
            self.talks.iter().position(|t| t.id == id),
            desktop.window(id),
        ) else {
            return Vec::new();
        };
        if control == RECENT {
            let (x, y) = window.at;
            let recent = self.recent.iter().take(10);
            let rows = recent.map(|n| (n.clone(), BROWN, Choice::Recent(id, n.clone())));
            self.open_menu(rows.collect(), desktop, around.text);
            if let Some(menu) = desktop.window(POPUP) {
                menu.at = (x + 336, y + 40);
            }
            return Vec::new();
        }
        let name = match self.talks[at].locked {
            true => self.talks[at].name.clone(),
            false => edit(window, TO).map_or(String::new(), |i| i.text()),
        };
        if name.is_empty() {
            return Vec::new();
        }
        let other = self.talk_with(&name);
        if window.focused_id() == Some(TO) {
            if let Some(other) = other {
                // Twice with the same name closes the window itself.
                let other = self.talks[other].id;
                self.end_talk(id, desktop);
                desktop.show(other);
                return Vec::new();
            }
            window.focus_on(EDIT);
            self.remember(&name);
            self.talks[at].name = name;
            return Vec::new();
        }
        let Some(line) = edit(window, EDIT) else {
            return Vec::new();
        };
        let said = line.text();
        line.set("");
        let to = other.unwrap_or(at);
        let mut packet = None;
        if !said.is_empty() {
            packet = social::whisper(&name, &said);
            self.remember(&name);
            let talk = &mut self.talks[to];
            (talk.name, talk.locked, talk.back) = (name, true, 0);
            talk.lines.push((0xFF7F_AFFF, said.clone()));
            talk.said.push_front(said);
            talk.said.truncate(20);
        }
        if to != at {
            let other = self.talks[to].id;
            self.end_talk(id, desktop);
            desktop.show(other);
        }
        packet.map(Deed::Login).into_iter().collect()
    }

    /// A name from the list of the arrow button (`0x813d40`).
    fn pick(&mut self, id: u16, name: &str, desktop: &mut Desktop) {
        if let Some(other) = self.talk_with(name) {
            let other = self.talks[other].id;
            if other != id {
                self.end_talk(id, desktop);
            }
            return desktop.show(other);
        }
        desktop.show(id);
        if let Some(window) = desktop.window(id) {
            if let Some(input) = edit(window, TO) {
                input.set(name);
            }
            window.focus_on(EDIT);
        }
    }

    fn prepare_talks(&mut self, desktop: &mut Desktop, texts: &Texts, small: &Text) {
        for talk in &self.talks {
            let Some(window) = desktop.window(talk.id) else {
                continue;
            };
            let bottom = window.size.1;
            let view = ((bottom - 66) / 15).max(1) as usize;
            let (scroll, first) = bar(window, SCROLL, talk.lines.len(), view, true);
            let focus = window.focused_id();
            window
                .controls
                .retain(|c| c.id == EDIT || c.id == TO && !talk.locked);
            window.controls.push(cross(360));
            window.controls.push(Control {
                id: SCROLL,
                rect: [338, 66, 354, bottom - 16],
                kind: scroll,
            });
            window.controls.push(
                Control::button(RECENT, [336, 20, 20, 20], Sheet::Arrows, (226, 160))
                    .when(!talk.locked),
            );
            window.focus_on(focus.filter(|f| *f == TO).unwrap_or(EDIT));
            window.over.clear();
            window.art = vec![
                Art::Dark([6, 42, 354, 60]),
                Art::Log([5, 64, 336, bottom - 5]),
            ];
            for (id, at, key, wanted) in [
                (TO, (26, 23), "GAME_WHIS_INPUT_SEND_NAME", true),
                (
                    EDIT,
                    (26, 45),
                    "GAME_WHIS_INPUT_COMMENT",
                    talk.lines.is_empty(),
                ),
            ] {
                let Some(input) = edit(window, id) else {
                    continue;
                };
                input.shrink(small);
                if input.text.is_empty() && wanted {
                    let hint = texts.get(key).to_owned();
                    (window.over).push(Art::Text(Font::Small, at, hint, WHITE, false));
                }
            }
            if talk.locked {
                let name = talk.name.clone();
                window.art.push(Art::Light([6, 20, 334, 38]));
                (window.art).push(Art::Text(Font::Small, (10, 23), name, BROWN, false));
            }
            let lines = talk.lines.iter().skip(first).take(view);
            for ((color, line), y) in lines.zip((66..).step_by(15)) {
                let line = small.cut(line, 325).to_owned();
                (window.art).push(Art::Text(Font::Small, (7, y), line, *color, true));
            }
        }
    }

    // Emotions.

    pub fn toggle_emotions(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(EMOTIONS).is_some() {
            return;
        }
        let tabs = [
            (Sheet::Screenshot, (78, 216), false),
            (Sheet::Screenshot, (150, 216), false),
            (Sheet::Part30, (0, 0), false),
            (Sheet::Part30, (72, 0), false),
            (Sheet::Part37, (0, 238), true),
        ];
        let small = desktop.places.folds.emotions;
        let tabs = tabs.into_iter().zip(0..).map(|((sheet, (u, v), _), i)| {
            let x = 5 + 72 * i;
            Control {
                id: TAB + i as u16,
                rect: [x, 21, x + 72, 38],
                kind: Kind::Tab {
                    sprite: Sprite(sheet, [u, v, 72, 17]),
                    selected: i == 0,
                },
            }
        });
        desktop.open(Window {
            id: EMOTIONS,
            at: (225, 35),
            size: EMOTION_SIZES[usize::from(!small)],
            title: Some(texts.get("GAME_EMOTION_TITLE").to_owned()),
            limits: Some(emotion_limits(small)),
            controls: tabs.collect(),
            ..Default::default()
        });
    }

    pub fn loaded(&mut self, file: String, picture: Option<Texture>) {
        self.fresh.extend(picture.map(|p| (file, p)));
    }

    fn prepare_emotions(
        &mut self,
        desktop: &mut Desktop,
        words: &Words,
        texts: &Texts,
        loader: &Loader,
    ) {
        let tab = emotion_tab(desktop);
        // Without the tabs their place is for rows.
        let top = if tab.is_none() { 22 } else { 42 };
        let Some(window) = desktop.window(EMOTIONS) else {
            return;
        };
        let (w, h) = window.size;
        let columns = ((w - 27) / 42).max(1);
        let rows = ((h - top) / 42).max(1);
        let all = cells(words, tab, &self.waits);
        let lines = all.len().div_ceil(columns as usize);
        let (scroll, first) = bar(window, SCROLL, lines, rows as usize, false);
        window.controls.retain(|c| (TAB..ROW).contains(&c.id));
        // The last tab has its looks beside each other.
        if let Some(Control {
            kind: Kind::Tab { sprite, selected },
            ..
        }) = window.control(TAB + 4)
        {
            let v = if *selected { 238 - 17 } else { 238 };
            *sprite = Sprite(Sheet::Part37, [if *selected { 0 } else { 72 }, v, 72, 17]);
        }
        for control in &mut window.controls {
            control.rect[1] = if tab.is_none() { TABS_AWAY } else { 21 };
            control.rect[3] = control.rect[1] + 17;
        }
        window.controls.push(cross(w));
        let from = if tab.is_none() { (24, 160) } else { (112, 124) };
        let mut size = caption(SIZE, w, 1, false);
        if let Kind::Button { sprite, .. } = &mut size.kind {
            *sprite = Sprite(Sheet::Title, [from.0, from.1, 24, 24]);
        }
        window.controls.push(size);
        window.controls.push(Control {
            id: SCROLL,
            rect: [w - 25, top - 1, w - 9, h - 16],
            kind: scroll,
        });
        let skip = first * columns as usize;
        let shown = all.iter().enumerate().skip(skip);
        for (n, gesture) in shown.take((rows * columns) as usize) {
            let i = (n - skip) as i32;
            let (x, y) = (9 + 42 * (i % columns), top + 42 * (i / columns));
            let shown = self.gesture(gesture, words, texts, loader);
            window.controls.push(Control {
                id: ROW + n as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(Slot {
                    frame: Some(Sprite(Sheet::Frames, [104, 0, 36, 36])),
                    item: (!gesture.learnt).then_some(gesture.id),
                    button: true,
                    ..shown
                }),
            });
        }
    }

    pub fn emblem(&mut self, file: String, loader: &Loader) -> Emblem {
        *self.emblems.entry(file).or_insert_with_key(|file| {
            loader.emblem(file);
            None
        })
    }

    /// Its picture, and what it says about itself, also on the shortcut bar.
    pub fn gesture(
        &mut self,
        gesture: &Gesture,
        words: &Words,
        texts: &Texts,
        loader: &Loader,
    ) -> Slot {
        let file = match self.waits.picture(&words.waits, gesture.id) {
            Some(file) => file,
            None if gesture.id >= TOGETHER => format!("PLM_0{}.TGA", gesture.id - TOGETHER + 1),
            None => format!("EM_{}.TGA", gesture.id),
        };
        let picture = self.emblem(file, loader);
        let tint = if gesture.learnt { 0x60FF_FFFF } else { WHITE };
        let tip = if gesture.learnt {
            gesture.how.clone()
        } else {
            let tip = texts
                .get("GAME_EMOTION_TOOLTIP")
                .replacen("%s", &gesture.title(texts), 1);
            tip.replacen("%s", gesture.word(), 1)
        };
        Slot {
            picture: picture.map(|(id, size)| (id, size, tint)),
            tip,
            ..Default::default()
        }
    }

    /// Fills the windows that are open. `own`: what the own row shows.
    pub fn prepare(
        &mut self,
        circle: &Circle,
        (own, opens): (&Person, bool),
        desktop: &mut Desktop,
        (words, texts, loader): (&Words, &Texts, &Loader),
        painter: &mut Painter,
        seen: impl Fn(u32) -> Option<Seen>,
    ) {
        for (file, picture) in std::mem::take(&mut self.fresh) {
            let size = (picture.width as i32, picture.height as i32);
            let id = painter.ui.add(&picture);
            self.emblems.insert(file, Some((id, size)));
        }
        self.prepare_panels(
            circle,
            (own.map, opens),
            desktop,
            seen,
            texts,
            &painter.small,
        );
        self.prepare_community(circle, own, desktop, texts, painter);
        self.prepare_talks(desktop, texts, &painter.small);
        self.prepare_emotions(desktop, words, texts, loader);
    }
}

fn invite(what: Request, person: u32) -> Deed {
    let packet = social::ask(what, person);
    if what == Request::Friend {
        Deed::Login(packet)
    } else {
        Deed::Send(packet)
    }
}

/// Which tab of a window is chosen.
fn selected(desktop: &mut Desktop, id: u16) -> usize {
    let tabs = desktop.window(id).into_iter().flat_map(|w| &w.controls);
    let mut tabs = tabs.filter_map(|c| match c.kind {
        Kind::Tab { selected, .. } => Some(selected),
        _ => None,
    });
    tabs.position(|on| on).unwrap_or(0)
}

fn select(window: &mut Window, tab: usize) {
    for control in &mut window.controls {
        if let Kind::Tab { selected, .. } = &mut control.kind {
            *selected = control.id == TAB + tab as u16;
        }
    }
}

/// The tab of the emotion window that shows. The small one has none.
fn emotion_tab(desktop: &mut Desktop) -> Option<usize> {
    (!desktop.places.folds.emotions).then(|| selected(desktop, EMOTIONS))
}

/// The large one is always as wide (`0x6bb020`).
fn emotion_limits(small: bool) -> [i32; 4] {
    [if small { 122 } else { 424 }, 424, 128, 424]
}

/// Each form keeps its own size (`0x6bb140`).
fn resize_emotions(desktop: &mut Desktop) {
    let mut folds = desktop.places.folds;
    folds.emotions = !folds.emotions;
    let limits = emotion_limits(folds.emotions);
    if let Some(window) = desktop.window(EMOTIONS) {
        let usual = EMOTION_SIZES[usize::from(!folds.emotions)];
        let (w, h) = folds.other_emotions.replace(window.size).unwrap_or(usual);
        window.size = (w.clamp(limits[0], limits[1]), h.clamp(limits[2], limits[3]));
        window.limits = Some(limits);
    }
    desktop.places.folds = folds;
}

/// Tabs 0 and 2 have emotions, the others motions (`0x961e40`), and the small window everything. In the order of
/// `0x6ba680`: what is still to be learnt comes after the rest, and those that have only a number at the end.
fn cells<'a>(words: &'a Words, tab: Option<usize>, waits: &Waits) -> Vec<&'a Gesture> {
    let emotions = words.emotions.iter().zip(0..).map(|(g, row)| {
        let key = match (g.tab, g.learnt) {
            (0, false) => row,
            (0, true) => row + 1000,
            (_, false) => row - 1000,
            (_, true) => row + 1100,
        };
        (key, 2 * g.tab, g)
    });
    let numbered = words.motions.iter().filter(|g| g.id >= waits::FIRST);
    let rows = -(numbered.count() as i32)..;
    let motions = words.motions.iter().zip(rows).map(|(g, row)| {
        let key = match g.id {
            waits::FIRST.. => g.id as i32,
            _ if g.learnt => row + 1300,
            _ => row + 200,
        };
        (key, if g.tab == 2 { 4 } else { 2 * g.tab + 1 }, g)
    });
    let all = emotions.chain(motions);
    let all = all.filter(|(_, _, g)| g.tab >= 0 && waits.offers(&words.waits, g.id));
    let mut all: Vec<_> = all
        .filter(|(_, on, _)| tab.is_none_or(|tab| tab as i32 == *on))
        .collect();
    all.sort_by_key(|(key, ..)| *key);
    all.into_iter().map(|(.., g)| g).collect()
}

/// Rows of the menu at the bottom that open a tab here.
pub fn tab_of(row: u16) -> Option<usize> {
    match row {
        menu::FRIENDS => Some(FRIENDS),
        menu::RING => Some(RING),
        menu::PARTY => Some(PARTY),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Desktop;
    use std::path::Path;

    /// Everything that the windows need, with nobody known yet.
    fn try_out(circle: Circle, f: impl FnOnce(&mut SocialUi, &mut Around, &Words)) {
        let data = Path::new("../../data");
        let (texts, text) = (Texts::open(data).unwrap(), Text::open(14).unwrap());
        let (words, mut desktop) = (Words::open(data).unwrap(), Desktop::default());
        desktop.resize((1024, 768));
        let mut around = Around {
            circle: &circle,
            desktop: &mut desktop,
            texts: &texts,
            text: &text,
        };
        f(&mut SocialUi::default(), &mut around, &words);
    }

    fn packets(deeds: Vec<Deed>) -> Vec<Vec<u8>> {
        let packet = |deed| match deed {
            Deed::Send(packet) | Deed::Login(packet) => Some(packet),
            _ => None,
        };
        deeds.into_iter().filter_map(packet).collect()
    }

    #[test]
    fn someone_is_invited_by_name() {
        try_out(Circle::default(), |ui, around, words| {
            assert!(ui.found(7).is_none());
            for what in [Request::Friend, Request::Party, Request::Ring] {
                ui.enter(Entry::Find(what), around);
                edit(around.desktop.window(ENTRY).unwrap(), EDIT)
                    .unwrap()
                    .set("Bea");
                assert!(ui.command((ENTRY, OK), words, around).is_empty());
                // It is asked again first.
                let sent = packets(ui.command((ASK, OK), words, around));
                assert_eq!(sent, [social::find("Bea").unwrap()]);
                let sent = packets(ui.found(7).into_iter().collect());
                assert_eq!(sent, [social::ask(what, 7)]);
            }
            for key in ["FRIEND", "PARTY", "RING"] {
                let key = format!("GAME_{key}_LIST_REGISTER_SET_STR");
                assert!(around.texts.get(&key).contains("%s"), "{key}");
            }
            for key in ["GAME_FRIEND_DEL", "GAME_SMSG_FRIEND_INVITE_ERR-1"] {
                assert!(!around.texts.get(key).is_empty(), "{key}");
            }
        });
    }

    #[test]
    fn only_rows_are_chosen() {
        try_out(Circle::default(), |ui, around, words| {
            ui.whom(vec![(7, "Bea".into())], around);
            assert!(ui.command((POPUP, 1), words, around).is_empty());
            // The tabs of the emotion window have the numbers below those of its cells.
            assert!(ui.command((EMOTIONS, 1), words, around).is_empty());
            assert_eq!(ui.command((EMOTIONS, ROW), words, around).len(), 1);
        });
    }

    #[test]
    fn the_own_menu_has_the_order_of_the_original() {
        try_out(Circle::default(), |ui, around, _| {
            ui.own_menu((false, true, true), None, Some(1), around);
            assert_eq!(ui.popup[0], Choice::Tell(change_form(1)));
            let more = |row| Choice::Journey(OWN_MENU, row);
            let last = [
                Choice::OwnShop,
                Choice::Emotions,
                more(POST_ADVERT),
                more(SHOW_ADVERTS),
                more(RECYCLING),
                more(NOTE),
                more(FACTIONS),
                more(AUTORUN),
            ];
            assert_eq!(ui.popup[ui.popup.len() - 8..], last);
            ui.own_menu((false, false, false), None, None, around);
            assert_eq!(ui.popup[0], Choice::Sit);
            assert_eq!(ui.popup.last(), Some(&more(FACTIONS)));
            ui.own_menu((false, false, true), Some(7), None, around);
            let last = [more(AUTORUN), Choice::Panel(7), Choice::Row(0x25)];
            assert_eq!(ui.popup[ui.popup.len() - 3..], last);
        });
    }

    #[test]
    fn possession_changes_the_menus() {
        let who = || (7, 8, "Bea".to_owned());
        let leave = Choice::Possess(Row::Unlock);
        let mut circle = Circle::default();
        circle.stance.rows = vec![("GAME_RMENU_POSSESS_UNLOCK_MENU", Row::Unlock)];
        circle.stance.inside = true;
        let mut host = Circle::default();
        host.stance.rows.clone_from(&circle.stance.rows);
        (host.stance.inside, host.stance.host) = (true, true);
        try_out(circle, |ui, around, _| {
            ui.own_menu((false, true, false), None, None, around);
            assert_eq!(ui.popup[0], leave);
            assert!(!ui.popup.contains(&Choice::Sit) && !ui.popup.contains(&Choice::Sign));
            // Whoever is possessed has nothing else (`0x9179a0`), anybody else first the shop.
            ui.menu_of(who(), (false, false, true), around);
            assert_eq!(ui.popup[..2], [Choice::Tell(visit(7)), Choice::Panel(7)]);
            assert!(ui.popup.contains(&Choice::Trade(7)));
        });
        try_out(host, |ui, around, _| {
            ui.menu_of(who(), (false, false, false), around);
            assert_eq!(ui.popup, [Choice::Panel(7), leave]);
        });
    }

    #[test]
    fn the_small_emotion_window_has_everything() {
        try_out(Circle::default(), |ui, around, words| {
            ui.toggle_emotions(around.desktop, around.texts);
            assert_eq!(emotion_tab(around.desktop), Some(0));
            assert_eq!(around.desktop.window(EMOTIONS).unwrap().size, (424, 240));
            ui.command((EMOTIONS, SIZE), words, around);
            assert_eq!(emotion_tab(around.desktop), None);
            let window = around.desktop.window(EMOTIONS).unwrap();
            assert_eq!(window.size, (405, 240));
            window.size = (130, 140);
            ui.command((EMOTIONS, SIZE), words, around);
            ui.command((EMOTIONS, SIZE), words, around);
            assert_eq!(around.desktop.window(EMOTIONS).unwrap().size, (130, 140));
            let all = cells(words, None, &ui.waits);
            let tabs: usize = (0..5).map(|i| cells(words, Some(i), &ui.waits).len()).sum();
            assert_eq!(all.len(), tabs);
            // What is known, what is not, and those with the partner.
            let place = |what: &dyn Fn(&Gesture) -> bool| all.iter().position(|g| what(g));
            let (known, not) = (place(&|g| !g.learnt), place(&|g| g.learnt));
            let numbered = [waits::FIRST, TOGETHER, waits::SPECIAL];
            let numbered = numbered.map(|id| place(&|g| g.id == id));
            assert!(known < not && not < numbered[0] && numbered.is_sorted());
            // A Titania has one way to wait more.
            ui.waits.race = 1;
            assert_eq!(cells(words, None, &ui.waits).len(), all.len() + 1);
        });
    }

    #[test]
    fn questions_run_out() {
        try_out(Circle::default(), |ui, around, words| {
            let ask = |ui: &mut SocialUi, around: &mut Around, what, person| {
                let asked = Asked {
                    what,
                    person,
                    name: "Bea".into(),
                    group: String::new(),
                };
                ui.asked(&asked, around.desktop, around.texts, around.text);
            };
            // Nothing is sent about a trade, and no to a party.
            ask(ui, around, Request::Trade, 0);
            ask(ui, around, Request::Party, 7);
            assert!(ui.update(29.0, around).is_empty());
            let deeds = ui.update(2.0, around);
            assert!(matches!(deeds[0], Deed::Circle(Change::Trading(false))));
            assert_eq!(packets(deeds), [social::reply(Request::Party, 7, false)]);
            assert!(around.desktop.window(ASK).is_none());
            ask(ui, around, Request::Friend, 8);
            let sent = packets(ui.command((ASK, CANCEL), words, around));
            assert_eq!(sent, [social::reply(Request::Friend, 8, false)]);
        });
    }

    #[test]
    fn panels_follow_the_party() {
        let member = |id, map| Person {
            id,
            map,
            state: 1,
            ..Default::default()
        };
        let circle = Circle {
            me: 1,
            members: vec![member(1, 5), member(2, 5), member(3, 6)],
            ..Default::default()
        };
        try_out(circle, |ui, around, words| {
            let follow = |ui: &mut SocialUi, around: &mut Around, map, opens| {
                ui.follow_party(around.circle, map, opens, around.desktop);
                ui.panels.len()
            };
            assert_eq!(follow(ui, around, 5, false), 0);
            assert_eq!(follow(ui, around, 5, true), 1);
            around.desktop.window(PANEL).unwrap().at = (300, 300);
            // It stays closed only until the next news.
            ui.command((PANEL, CLOSE), words, around);
            assert_eq!(follow(ui, around, 5, true), 0);
            ui.party_changed();
            assert_eq!(follow(ui, around, 5, true), 1);
            assert_eq!(around.desktop.window(PANEL).unwrap().at, (300, 300));
            // On another map there is someone else.
            assert_eq!(follow(ui, around, 6, true), 1);
            assert!(ui.panels[0].1 == Of::Member(3));
        });
    }

    #[test]
    fn panels_show_states() {
        let mut words = [0; 11];
        words[0] = 1 | 8;
        let one = Person {
            id: 2,
            map: 5,
            state: 1,
            words,
            ..Default::default()
        };
        let circle = Circle {
            members: vec![one],
            ..Default::default()
        };
        try_out(circle, |ui, around, _| {
            let mut tips = |ui: &mut SocialUi, width| {
                if let Some(window) = around.desktop.window(PANEL) {
                    window.size.0 = width;
                }
                let of = (5, true);
                let desktop = &mut *around.desktop;
                ui.prepare_panels(
                    around.circle,
                    of,
                    desktop,
                    |_| None,
                    around.texts,
                    around.text,
                );
                let controls = &desktop.window(PANEL).unwrap().controls;
                let tips = controls.iter().filter_map(|c| match &c.kind {
                    Kind::Slot(slot) => Some(slot.tip.clone()),
                    _ => None,
                });
                tips.collect::<Vec<_>>()
            };
            assert_eq!(tips(ui, 144), ["Poison"]);
            ui.clock = 1.0;
            assert_eq!(tips(ui, 144), ["Sleep"]);
            assert_eq!(tips(ui, 170), ["Poison", "Sleep"]);
        });
    }

    #[test]
    fn a_whisper_opens_its_window() {
        try_out(Circle::default(), |ui, around, words| {
            assert!(!ui.heard("Bea", "Hi", false));
            assert!(ui.whispered_first("Bea", "Hi", around));
            assert!(ui.heard("Bea", "again", false));
            edit(around.desktop.window(WHISPER).unwrap(), EDIT)
                .unwrap()
                .set("yes");
            let sent = packets(ui.command((WHISPER, OK), words, around));
            assert_eq!(sent, [social::whisper("Bea", "yes").unwrap()]);
            assert_eq!(ui.talks[0].lines.len(), 3);
        });
    }

    #[test]
    fn a_name_belongs_to_one_whisper_window() {
        try_out(Circle::default(), |ui, around, words| {
            const NEXT: u16 = WHISPER + 1;
            let set = |around: &mut Around, id, control, text: &str| {
                let window = around.desktop.window(id).unwrap();
                edit(window, control).unwrap().set(text);
                window.focus_on(control);
            };
            ui.whispered_first("Bea", "Hi", around);
            ui.talk("", around.desktop, around.texts, around.text);
            // Without a name nothing happens.
            set(around, NEXT, EDIT, "yes");
            assert!(ui.command((NEXT, OK), words, around).is_empty());
            assert!(ui.talks[1].lines.is_empty());
            // What is said to a name that has a window goes there.
            set(around, NEXT, TO, "Bea");
            set(around, NEXT, EDIT, "yes");
            let sent = packets(ui.command((NEXT, OK), words, around));
            assert_eq!(sent, [social::whisper("Bea", "yes").unwrap()]);
            assert_eq!((ui.talks.len(), ui.talks[0].lines.len()), (1, 2));
            assert_eq!(around.desktop.active(), Some(WHISPER));
            // Letters that nothing takes go there.
            around.desktop.leave();
            assert!(!around.desktop.takes("a") && ui.begin_whisper(around.desktop));
            assert!(around.desktop.takes("a"));
            ui.recall(around.desktop);
            let line = edit(around.desktop.window(WHISPER).unwrap(), EDIT).unwrap();
            assert_eq!(line.text(), "yes");

            // Enter after a name goes on to the text, and closes the window the second time.
            around.desktop.window(WHISPER).unwrap().at = (9, 80);
            ui.command((WHISPER, CLOSE), words, around);
            ui.talk("", around.desktop, around.texts, around.text);
            assert_eq!(around.desktop.window(WHISPER).unwrap().at, (9, 80));
            set(around, WHISPER, TO, "Cid");
            assert!(ui.command((WHISPER, OK), words, around).is_empty());
            let window = around.desktop.window(WHISPER).unwrap();
            assert_eq!(window.focused_id(), Some(EDIT));
            assert_eq!(ui.recent, ["Cid", "Bea"]);
            window.focus_on(TO);
            ui.command((WHISPER, OK), words, around);
            assert!(ui.talks.is_empty());

            // The arrow offers the names.
            ui.talk("", around.desktop, around.texts, around.text);
            ui.command((WHISPER, RECENT), words, around);
            ui.command((POPUP, ROW + 1), words, around);
            let name = edit(around.desktop.window(WHISPER).unwrap(), TO).unwrap();
            assert_eq!(name.text(), "Bea");
        });
    }
}
