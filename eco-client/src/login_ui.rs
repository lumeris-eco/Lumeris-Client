//! The login window: first the servers of `server.lst` with name and password, then, if there is more than one, the
//! worlds that the server lists.
//!
//! From eco.exe: the window `0x759d60` (sizes from `UI_LOGINDLG`), its two forms `0x75d290`, filling the list
//! `0x75d400`, the buttons `0x75cda0` and `0x75b0f0`, the pictures around it `0x75dcd0` and `0x75df60`.

use crate::info::Texts;
use crate::online::{Failure, Order};
use crate::settings::{Server, Settings};
use crate::text::Text;
use crate::ui::{
    CANCEL, Command, Control, Desktop, Fade, Input, Kind, List, MESSAGE, OK, Sheet, Sprite, Window,
    message_box,
};
use eco_protocol::login::ServerEntry;
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;

const LOGIN: u16 = 0xDD9;
const LIST: u16 = 0xDD6;
const KEEP: u16 = 0xDD7;
const USER: u16 = 0xDD4;
const PASSWORD: u16 = 0xDD5;

const WIDTH: i32 = 248;
/// With the lines for name and password, and without.
const FULL: i32 = 248;
const COMPACT: i32 = 194;

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    /// Choosing a server and typing the account.
    Servers,
    Worlds,
}

pub enum Action {
    Order(Order),
    Quit,
}

pub struct LoginUi {
    pub desktop: Desktop,
    pub fade: Fade,
    pub settings: Settings,
    texts: Rc<Texts>,
    servers: Vec<Server>,
    worlds: Vec<ServerEntry>,
    phase: Phase,
    /// As it was typed last, for when the login fails.
    password: String,
}

fn window(title: &str, names: Vec<String>, selected: usize, full: bool) -> Window {
    let height = if full { FULL } else { COMPACT };
    let control = |id, rect, kind| Control { id, rect, kind };
    let mut controls = vec![control(
        LIST,
        [12, 28, 236, 156],
        Kind::List(List::new(names, selected)),
    )];
    let label = |x| Kind::Picture(Sprite(Sheet::Labels, [x, 204, 48, 12]));
    if full {
        controls.extend([
            control(KEEP, [4, 172, 16, 184], Kind::Check(false)),
            control(0, [20, 172, 68, 184], label(144)),
            control(USER, [60, 166, 240, 188], Kind::Input(Input::default())),
            control(0, [20, 198, 68, 210], label(96)),
            control(PASSWORD, [60, 192, 240, 214], Kind::Input(Input::default())),
        ]);
    }
    let button =
        |id, x, u| Control::button(id, [x, height - 26, 56, 16], Sheet::Buttons2, (u, 170));
    controls.extend([button(OK, 52, 78), button(CANCEL, 140, 134)]);
    Window {
        id: LOGIN,
        size: (WIDTH, height),
        title: Some(title.to_owned()),
        mascot: true,
        controls,
        ..Default::default()
    }
}

/// The key of the client's text for a failure, `0x878e90`.
fn reason(texts: &Texts, failure: Failure) -> String {
    let key = match failure {
        Failure::Connect | Failure::Lost => "CONNECTERROR_SAVER",
        Failure::MapLost => "RECV_DISCONNECT_GAMESV_TEXT",
        Failure::NoMapServer => return texts.get("GAME_LOGIN_NOT_FOUND_GMSV").to_owned(),
        Failure::Timeout => "LOGIN_ERR_TIMEOUT",
        Failure::Version => "LOGIN_ERR_PROTO_VERSION",
        Failure::Refused(code) => match code {
            -2 => "LOGIN_ERR_UNKNOWN_ACC",
            -3 => "LOGIN_ERR_BADPASS",
            -4 => "LOGIN_ERR_BFALOCK",
            -5 => "LOGIN_ERR_ALREADY",
            -6 => "LOGIN_ERR_IPBLOCK",
            -7 => "LOGIN_ERR_BANLOCK",
            -20..=-11 => &format!("GHLOGIN_ERR_{}", 90 - code),
            -30 => "LOGIN_ERR_WEBLOGIN_OTP_LIMIT",
            -50 => "LOGIN_ERR_IRAUTH_CONNERR",
            -51 => "LOGIN_ERR_STATE_NOT_100",
            _ => {
                let text = texts.get("GAME_SMSG_LOGIN_ERR_ERR");
                return text.replace("%d", &code.to_string());
            }
        },
    };
    texts.get(&format!("GAME_SMSG_{key}")).to_owned()
}

impl LoginUi {
    pub fn new(
        texts: Rc<Texts>,
        settings: Settings,
        mut servers: Vec<Server>,
        text: &Text,
    ) -> Self {
        // Unless the last one is known, the order is left to chance (`0x75adc0`).
        if !servers.iter().any(|s| is_at(&s.1, &settings.server)) {
            let random = RandomState::new();
            servers.sort_by_cached_key(|(name, _)| random.hash_one(name));
        }
        let mut ui = Self {
            desktop: Desktop::default(),
            fade: Fade::default(),
            settings,
            texts,
            servers,
            worlds: Vec::new(),
            phase: Phase::Servers,
            password: String::new(),
        };
        ui.show_servers(text);
        // Until the logos are gone.
        ui.desktop.hide(LOGIN);
        ui
    }

    /// The logos are gone.
    pub fn appear(&mut self) {
        self.desktop.show(LOGIN);
    }

    fn show_servers(&mut self, text: &Text) {
        self.phase = Phase::Servers;
        self.worlds.clear();
        let names = self.servers.iter().map(|s| s.0.clone()).collect();
        let last = &self.settings.server;
        let selected = self.servers.iter().position(|s| is_at(&s.1, last));
        let mut window = window(
            self.texts.get("GAME_LOGIN_TITLE2"),
            names,
            selected.unwrap_or(0),
            true,
        );
        let mut user_line = Input::plain(60, text);
        user_line.set(&self.settings.user);
        let mut password_line = Input::new(40, text);
        password_line.ascii = true;
        password_line.set(&self.password);
        for (id, kind) in [
            (KEEP, Kind::Check(self.settings.keep_user)),
            (USER, Kind::Input(user_line)),
            (PASSWORD, Kind::Input(password_line)),
        ] {
            if let Some(control) = window.control(id) {
                control.kind = kind;
            }
        }
        let empty = self.settings.user.is_empty();
        window.focus_on(if empty { USER } else { PASSWORD });
        self.open(window);
    }

    fn show_worlds(&mut self) {
        self.phase = Phase::Worlds;
        let names = self.worlds.iter().map(|w| w.name.clone()).collect();
        let last = &self.settings.world;
        let selected = self.worlds.iter().position(|w| is_at(&w.addresses, last));
        let title = self.texts.get("GAME_LOGIN_TITLE2");
        self.open(window(title, names, selected.unwrap_or(0), false));
    }

    /// The other form of the window keeps the corner; a new one goes to its place.
    fn open(&mut self, mut window: Window) {
        let old = self.desktop.window(LOGIN).map(|w| (w.at, w.shelved));
        let height = window.size.1;
        let new = || (place(self.desktop.size, height), false);
        (window.at, window.shelved) = old.unwrap_or_else(new);
        // A message stays in front.
        let message = self.desktop.take(MESSAGE);
        self.desktop.open(window);
        if let Some(message) = message {
            self.desktop.open(message);
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        self.desktop.resize((width, height));
        if let Some(w) = self.desktop.window(LOGIN) {
            w.at = place((width, height), w.size.1);
        }
        if let Some(w) = self.desktop.window(MESSAGE) {
            w.at = ((width - w.size.0) / 2, (height - w.size.1) / 2);
        }
    }

    fn typed(&mut self, id: u16) -> String {
        match self.desktop.window(LOGIN).and_then(|w| w.control(id)) {
            Some(Control {
                kind: Kind::Input(input),
                ..
            }) => input.text(),
            _ => String::new(),
        }
    }

    fn selected(&mut self) -> usize {
        match self.desktop.window(LOGIN).and_then(|w| w.control(LIST)) {
            Some(Control {
                kind: Kind::List(list),
                ..
            }) => list.selected,
            _ => 0,
        }
    }

    pub fn command(&mut self, command: Command) -> Option<Action> {
        match command {
            (MESSAGE, _) => {
                self.desktop.close(MESSAGE);
                None
            }
            (LOGIN, OK) => self.login().map(Action::Order),
            (LOGIN, CANCEL) => Some(Action::Quit),
            _ => None,
        }
    }

    /// None if something is missing; then that line gets the keys, and no message (`0x75cda0`).
    fn login(&mut self) -> Option<Order> {
        let selected = self.selected();
        let order = if self.phase == Phase::Servers {
            let (user, password) = (self.typed(USER), self.typed(PASSWORD));
            for (id, text) in [(USER, &user), (PASSWORD, &password)] {
                if text.is_empty() {
                    self.desktop.window(LOGIN)?.focus_on(id);
                    return None;
                }
            }
            let window = self.desktop.window(LOGIN)?;
            let keep = window.control(KEEP).map(|c| &c.kind);
            self.settings.keep_user = matches!(keep, Some(Kind::Check(true)));
            self.settings.user.clone_from(&user);
            self.password.clone_from(&password);
            let server = self.servers.get(selected);
            let addresses = server.map(|s| s.1.clone()).unwrap_or_default();
            self.settings.server = addresses.first().cloned().unwrap_or_default();
            Order::Login {
                addresses,
                user,
                password,
            }
        } else {
            let addresses = self.worlds.get(selected).map(|w| &w.addresses);
            let first = addresses.and_then(|a| a.first());
            self.settings.world = first.cloned().unwrap_or_default();
            Order::World(selected)
        };
        if let Err(e) = self.settings.save() {
            eprintln!("Pengaturan tidak tersimpan: {e}");
        }
        self.busy(true);
        Some(order)
    }

    /// While the servers are asked the window takes nothing, so this cannot be broken off.
    fn busy(&mut self, busy: bool) {
        if let Some(window) = self.desktop.window(LOGIN) {
            window.disabled = busy;
        }
    }

    pub fn worlds(&mut self, worlds: Vec<ServerEntry>) {
        self.worlds = worlds;
        self.show_worlds();
    }

    /// The account is in: the screen goes dark until its characters are there.
    pub fn logged_in(&mut self) {
        self.fade.start(true);
    }

    /// Back to the account. `select`: how dark the characters were, if they were there.
    pub fn failed(&mut self, failure: Failure, select: Option<Fade>, text: &Text) {
        // The client says nothing about a connection that breaks later on, and forgets the password.
        let lost = failure == Failure::Lost;
        if lost {
            self.forget();
        }
        self.show_servers(text);
        if !lost {
            let message = reason(&self.texts, failure);
            let window = message_box(&message, text, self.desktop.size);
            self.desktop.open(window);
        }
        // Without the characters everything starts over from black (`0x9213c0`), else only what is dark gets light.
        let over = lost && select.is_none();
        self.fade = select.unwrap_or(std::mem::take(&mut self.fade));
        if over || self.fade.running() || self.fade.covers() {
            self.fade.start(false);
        }
    }

    /// A new login window knows no password, and the name only if it is to be kept.
    fn forget(&mut self) {
        self.password.clear();
        if !self.settings.keep_user {
            self.settings.user.clear();
        }
    }

    /// The characters take over; what comes after them is a new window in its own place.
    pub fn close(&mut self) {
        self.desktop.close(LOGIN);
    }

    /// Back from the characters, to the worlds if there is a choice.
    pub fn back(&mut self, text: &Text) {
        self.fade = Fade::default();
        if self.worlds.len() > 1 {
            self.show_worlds();
        } else {
            self.forget();
            self.show_servers(text);
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.fade.update(dt);
        self.desktop.update(dt);
        // A click beside the window does not take the keys from it (`0x75bec1`).
        self.desktop.wake(LOGIN);
    }
}

/// Whether one of the addresses is the saved one.
fn is_at(addresses: &[String], saved: &str) -> bool {
    !saved.is_empty() && addresses.iter().any(|a| a == saved)
}

/// In the middle, above the copyright line.
fn place((width, height): (i32, i32), own: i32) -> (i32, i32) {
    ((width - WIDTH) / 2, height - own - 41)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use winit::keyboard::NamedKey;

    fn screen(name: &str) -> (LoginUi, Text) {
        let text = Text::open(crate::text::LINE).unwrap();
        let texts = Rc::new(Texts::open(Path::new("../../data")).unwrap());
        // Nothing is written there before a test is over.
        let own = std::env::temp_dir().join(format!("eco-login-{name}-{}", std::process::id()));
        let mut settings = Settings::open(Path::new("/nowhere"), own);
        settings.server = "b:1".into();
        let server = |n: &str, a: &str| (n.to_owned(), vec![a.to_owned()]);
        let servers = vec![server("A", "a:1"), server("B", "b:1")];
        let mut ui = LoginUi::new(texts, settings, servers, &text);
        ui.resize(1024, 768);
        ui.appear();
        (ui, text)
    }

    fn enter(ui: &mut LoginUi) -> Option<Action> {
        let command = ui.desktop.key_down(NamedKey::Enter, false)?;
        ui.command(command)
    }

    fn world(name: &str) -> ServerEntry {
        ServerEntry {
            name: name.into(),
            addresses: vec![format!("{name}:2")],
        }
    }

    #[test]
    fn account_then_world() {
        let (mut ui, text) = screen("order");
        assert_eq!(ui.desktop.window(LOGIN).unwrap().at, (388, 479));
        ui.desktop.typed("tester");
        assert!(enter(&mut ui).is_none(), "goes to the password");
        ui.desktop.typed("rahasia");
        let Some(Action::Order(Order::Login {
            addresses,
            user,
            password,
        })) = enter(&mut ui)
        else {
            panic!()
        };
        assert_eq!((user.as_str(), password.as_str()), ("tester", "rahasia"));
        assert_eq!(addresses, ["b:1"]);
        assert!(enter(&mut ui).is_none(), "nothing works meanwhile");

        ui.worlds(vec![world("X"), world("Y")]);
        ui.desktop.key_down(NamedKey::ArrowDown, false);
        assert!(matches!(
            enter(&mut ui),
            Some(Action::Order(Order::World(1)))
        ));
        assert_eq!(ui.settings.world, "Y:2");
        ui.back(&text);
        assert!(matches!(
            enter(&mut ui),
            Some(Action::Order(Order::World(1)))
        ));
        // A new window goes to its own place.
        ui.close();
        ui.back(&text);
        assert_eq!(ui.desktop.window(LOGIN).unwrap().at, (388, 533));
        // The next server has only one world: back to the account, which can be used.
        ui.failed(Failure::Timeout, None, &text);
        ui.command((MESSAGE, OK));
        ui.logged_in();
        ui.back(&text);
        assert_eq!(ui.phase, Phase::Servers);
        assert!(!ui.desktop.window(LOGIN).unwrap().disabled);
        std::fs::remove_file(ui.settings.save().map(|()| own("order")).unwrap()).unwrap();
    }

    fn own(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("eco-login-{name}-{}", std::process::id()))
    }

    #[test]
    fn failures_come_back_to_the_account() {
        let (mut ui, text) = screen("failure");
        ui.desktop.typed("tester");
        enter(&mut ui);
        ui.desktop.typed("salah");
        enter(&mut ui);
        ui.logged_in();
        ui.failed(Failure::Refused(-3), None, &text);
        ui.update(2.0);
        ui.update(2.0);
        assert!(!ui.fade.covers(), "not left in the dark");
        assert_eq!(
            (ui.typed(USER), ui.typed(PASSWORD)),
            ("tester".into(), "salah".into())
        );
        // The message is in front.
        ui.update(0.1);
        ui.desktop.key_down(NamedKey::Enter, false);
        let close = ui.desktop.key_up(NamedKey::Enter).unwrap();
        assert_eq!(close, (MESSAGE, OK));
        ui.command(close);
        ui.update(0.1);
        assert!(enter(&mut ui).is_some());
        ui.worlds(vec![world("X"), world("Y")]);
        ui.failed(Failure::Connect, None, &text);
        assert_eq!(ui.typed(PASSWORD), "salah");
        ui.command((MESSAGE, OK));
        ui.failed(Failure::Lost, Some(Fade::default()), &text);
        assert!(!ui.fade.running());
        assert!(ui.desktop.window(MESSAGE).is_none());
        assert_eq!(
            (ui.typed(USER), ui.typed(PASSWORD)),
            (String::new(), String::new())
        );
        std::fs::remove_file(own("failure")).unwrap();
    }

    #[test]
    fn every_reason_has_a_text() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let codes = (-7..=-2).chain(-20..=-11).chain([-30, -50, -51, -99, 5]);
        let refused = codes.map(Failure::Refused);
        for f in refused.chain([Failure::Connect, Failure::Timeout, Failure::Version]) {
            assert!(!reason(&texts, f).is_empty(), "{f:?}");
        }
        assert_eq!(reason(&texts, Failure::Refused(-11)), "Account has expired");
        assert_eq!(reason(&texts, Failure::Refused(-99)), "Unknown Error(-99)");
    }
}
