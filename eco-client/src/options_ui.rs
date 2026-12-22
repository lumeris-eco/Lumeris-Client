//! The Game Settings window. Changes count only with OK or Apply.
//!
//! From eco.exe: building it `0x7f2ea0`, its rows `0x7f5340` and `0x7f3900`, the lists of resolutions `0x7f68c0`, arrows
//! `0x7f29c0` and `0x7f2bf0`, buttons `0x7f36a0`, applying `0x7f2150`.

use crate::info::Texts;
use crate::options::{Kind as Row, Options, PRESETS, Place, RESOLUTION, TABS, Values};
use crate::ui::{CLOSE, Control, Desktop, Kind, Sheet, Sprite, Window};
use std::rc::Rc;

pub const WINDOW: u16 = 0x334;
const OK: u16 = 0x335;
const CANCEL: u16 = 0x336;
const APPLY: u16 = 0x337;
/// Two for each row in view: to the next value, and to the one before.
const ARROWS: u16 = 0x338;
const PRESET: u16 = 0x367;
const RESET: u16 = 0x370;
const SCROLL: u16 = 0x372;
/// Ids of this client's own.
const TAB: u16 = 0x380;
const SLIDER: u16 = 0x390;

const PLACE: (i32, i32) = (42, 64);
/// Rows in view.
const VIEW: usize = 13;
const PITCH: i32 = 19;

/// Sizes that the screen can have, and those that a window can.
#[derive(Default)]
pub struct Modes {
    full: Vec<(u32, u32)>,
    window: Vec<(u32, u32)>,
}

impl Modes {
    /// `modes` of the monitor, whose size is `screen`; both in the interface's pixels.
    pub fn new(modes: impl Iterator<Item = (u32, u32)>, screen: (u32, u32)) -> Self {
        let mut full: Vec<_> = modes.filter(|&(w, h)| w >= 1024 || h >= 768).collect();
        // Every graphics card offered this one, but not every screen of today does.
        full.push((1024, 768));
        full.sort_unstable();
        full.dedup();
        let fits = |&(w, h): &(u32, u32)| w <= screen.0 && h <= screen.1;
        Self {
            window: full.iter().copied().filter(fits).collect(),
            full,
        }
    }

    /// What the program starts with for the sizes in the file: only those that the screen has (`0x552a20`, `0x554d88`).
    pub fn check(&self, options: &mut Options, screen: (u32, u32)) {
        let (w, h) = options.window;
        let small = w < 1024 || h < 768;
        if w > screen.0 || h > screen.1 || small && !self.full.contains(&(w, h)) {
            options.window = (1024, 768);
        }
        let (w, h) = options.full;
        let fits = |s: &&(u32, u32)| s.0 >= w && s.1 >= h;
        let full = self.full.iter().find(fits).or(self.full.last());
        options.full = full.copied().unwrap_or((1024, 768));
    }

    fn list(&self, full: bool) -> &[(u32, u32)] {
        if full { &self.full } else { &self.window }
    }
}

pub struct OptionsUi {
    pub modes: Modes,
    texts: Rc<Texts>,
    shown: Values,
    applied: Values,
    tab: usize,
    /// First row in view of each tab.
    scroll: [usize; TABS.len()],
    at: (i32, i32),
}

/// What a click on the window did to the settings.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Applied,
    /// The screen has to be set up anew.
    Screen,
}

impl OptionsUi {
    pub fn new(texts: Rc<Texts>) -> Self {
        Self {
            modes: Modes::default(),
            texts,
            shown: Values::default(),
            applied: Values::default(),
            tab: 0,
            scroll: Default::default(),
            at: PLACE,
        }
    }

    /// The number in a row that counts while the window is open, before it is applied.
    pub fn shown(&self, (tab, row): Place) -> i32 {
        self.shown[tab][row]
    }

    /// Opens the window, or closes it.
    pub fn toggle(&mut self, desktop: &mut Desktop, options: &Options) {
        if desktop.window(WINDOW).is_some() {
            return self.close(desktop);
        }
        self.start_over(options);
        desktop.open(self.window());
    }

    fn close(&mut self, desktop: &mut Desktop) {
        if let Some(window) = desktop.take(WINDOW) {
            self.at = window.at;
        }
    }

    fn start_over(&mut self, options: &Options) {
        (self.tab, self.scroll) = (0, Default::default());
        self.load(options);
    }

    fn load(&mut self, options: &Options) {
        self.shown = options.rows.clone();
        let full = options.full_screen();
        let size = if full { options.full } else { options.window };
        // The first one shows for a size that is not in the list.
        let at = self.modes.list(full).iter().position(|&s| s == size);
        self.shown[RESOLUTION.0][RESOLUTION.1] = at.unwrap_or(0) as i32;
        self.applied = self.shown.clone();
    }

    fn full(&self) -> bool {
        self.shown[0][1] != 0
    }

    /// How many values a row can have.
    fn count(&self, row: Row) -> i32 {
        match row {
            Row::Choice(_, count) => count,
            Row::Resolution => self.modes.list(self.full()).len() as i32,
            Row::Skin => 1,
            _ => 0,
        }
    }

    fn value(&self, row: Row, value: i32) -> String {
        match row {
            // Nothing for a number from the file that has no text.
            _ if !(0..self.count(row)).contains(&value) => String::new(),
            Row::Choice(kind, _) => {
                let key = format!("GAME_SYS_TYPE_{kind}_{value}");
                self.texts.get(&key).to_owned()
            }
            Row::Resolution => {
                let full = self.full();
                let (w, h) = self.modes.list(full)[value as usize];
                let form = self.texts.get(if full {
                    "GAME_SYS_TYPE_1_0"
                } else {
                    "GAME_SYS_TYPE_1_1"
                });
                [w, h, 32].iter().fold(form.to_owned(), |text, n| {
                    text.replacen("%d", &n.to_string(), 1)
                })
            }
            _ => "Default Skin".to_owned(),
        }
    }

    fn window(&self) -> Window {
        Window {
            id: WINDOW,
            at: self.at,
            size: (460, 350),
            title: Some(self.texts.get("GAME_SYS_TITLE").to_owned()),
            icon: true,
            mascot: true,
            controls: self.controls(),
            // Nothing in it has the keys at first.
            focus: usize::MAX,
            ..Default::default()
        }
    }

    fn controls(&self) -> Vec<Control> {
        let control = |id, rect, kind| Control { id, rect, kind };
        let tabs = [
            (Sheet::Tabs, (120, 57)),
            (Sheet::Tabs, (170, 57)),
            (Sheet::Tabs, (0, 114)),
            (Sheet::Tabs2, (206, 0)),
        ];
        let line = Kind::Picture(Sprite(Sheet::Frames, [16, 84, 16, 16]));
        let mut controls = Vec::new();
        for (i, (sheet, (u, v))) in tabs.into_iter().enumerate() {
            let x = 10 + 53 * i as i32;
            // Its lowest lines cannot be clicked.
            let kind = Kind::Tab {
                sprite: Sprite(sheet, [u, v, 50, 19]),
                selected: i == self.tab,
            };
            controls.push(control(TAB + i as u16, [x, 44, x + 50, 60], kind));
        }
        // The line goes over the other tabs and under the selected one.
        controls.push(control(0, [0, 62, 459, 78], line));
        let selected = controls.remove(self.tab);
        controls.push(selected);
        let cross = Control::button(CLOSE, [432, -13, 24, 24], Sheet::Title, (208, 28));
        controls.push(cross.looks([0, 1, 0, 3, 0]));
        let button = |id, x, at| Control::button(id, [x, 324, 56, 16], Sheet::Buttons, at);
        controls.extend([
            button(OK, 125, (0, 0)),
            button(CANCEL, 202, (56, 0)),
            button(APPLY, 279, (56, 80)),
        ]);
        let title = self.texts.get("GAME_SYS_RENDER0_0");
        controls.push(control(
            0,
            [9, 28, 190, 40],
            Kind::Name(title.into(), "".into()),
        ));
        // The client has a set of each and gives them to the rows in view, so scrolling leaves the focus where it was.
        // The order is that of the Tab key.
        let (mut reset, mut arrows, mut sliders) = (vec![], vec![], vec![]);
        let rows = TABS[self.tab];
        let first = self.scroll[self.tab];
        let values = &self.shown[self.tab];
        let view = rows.iter().zip(values).skip(first).take(VIEW);
        for (i, (row, &value)) in view.enumerate() {
            let y = PITCH * i as i32;
            let tip = match row.tip {
                "" => "",
                tip => self.texts.get(&format!("GAME_SYS_TIP_{tip}")),
            };
            let name = self.texts.get(&format!("GAME_SYS_{}", row.name));
            let name = Kind::Name(name.to_owned(), tip.to_owned());
            controls.push(control(0, [9, 72 + y, 308, 82 + y], name));
            match row.kind {
                Row::Text => {}
                Row::Choice(..) | Row::Resolution | Row::Skin => {
                    let text = self.value(row.kind, value);
                    let arrow = |id, x, u| {
                        Control::button(id, [x, 70 + y, 16, 16], Sheet::Arrows, (u, 160))
                    };
                    let id = ARROWS + arrows.len() as u16;
                    arrows.extend([arrow(id, 415, 210), arrow(id + 1, 292, 194)]);
                    let rect = [310, 70 + y, 412, 86 + y];
                    controls.push(control(0, rect, Kind::Value(text, 0)));
                }
                Row::Slider(max) => {
                    let value = value.clamp(1, max);
                    let number = Kind::Value(value.to_string(), 1);
                    let slider = Kind::Slider { value, max };
                    controls.push(control(0, [405, 69 + y, 430, 85 + y], number));
                    let id = SLIDER + sliders.len() as u16;
                    sliders.push(control(id, [292, 71 + y, 404, 83 + y], slider));
                }
                Row::Reset => {
                    let rect = [330, 71 + y, 56, 16];
                    reset.push(Control::button(RESET, rect, Sheet::Buttons, (0, 0)));
                }
            }
        }
        controls.extend(reset.into_iter().chain(arrows).chain(sliders));
        for i in 0..3 {
            let rect = [250 + 69 * i, 23, 61, 18];
            let id = PRESET + i as u16;
            let preset = Control::button(id, rect, Sheet::Presets, (61 * i, 204));
            controls.push(preset.looks([0, 0, 0, 1, 0]));
        }
        if rows.len() > VIEW {
            let kind = Kind::Scroll {
                rows: rows.len(),
                view: VIEW,
                first,
            };
            // First, as the mouse knows it by its index and dragging it changes how many others there are.
            controls.insert(0, control(SCROLL, [436, 70, 452, 314], kind));
        }
        controls
    }

    /// The row in view that has the slider or the arrows of this number.
    fn row(&self, number: usize, slider: bool) -> Option<usize> {
        let rows = TABS[self.tab].iter().enumerate();
        let view = rows.skip(self.scroll[self.tab]).take(VIEW);
        let mut same = view.filter(|(_, row)| match row.kind {
            Row::Slider(_) => slider,
            Row::Choice(..) | Row::Resolution | Row::Skin => !slider,
            _ => false,
        });
        same.nth(number).map(|(i, _)| i)
    }

    /// Takes over what the mouse and the keys did to tabs, sliders and the scroll bar.
    pub fn follow(&mut self, desktop: &mut Desktop) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (mut tab, mut changed) = (self.tab, false);
        for control in &window.controls {
            match control.kind {
                Kind::Tab { selected: true, .. } => tab = usize::from(control.id - TAB),
                Kind::Scroll { first, .. } => {
                    changed |= std::mem::replace(&mut self.scroll[self.tab], first) != first;
                }
                _ => {}
            }
        }
        // Where a row was when its slider was drawn: before the list was scrolled.
        let sliders: Vec<_> = window
            .controls
            .iter()
            .filter_map(|c| match c.kind {
                Kind::Slider { value, .. } => Some((usize::from(c.id - SLIDER), value)),
                _ => None,
            })
            .collect();
        if !changed {
            for (i, value) in sliders {
                if let Some(row) = self.row(i, true) {
                    let shown = &mut self.shown[self.tab][row];
                    changed |= std::mem::replace(shown, value) != value;
                }
            }
        }
        if tab != self.tab {
            (self.tab, changed) = (tab, true);
        }
        if changed {
            self.rebuild(desktop);
        }
    }

    fn rebuild(&self, desktop: &mut Desktop) {
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let focus = window.controls.get(window.focus).map(|c| c.id);
        window.controls = self.controls();
        let mut ids = window.controls.iter().map(|c| c.id);
        let found = focus.and_then(|id| ids.position(|other| other == id));
        window.focus = found.unwrap_or(usize::MAX);
    }

    pub fn command(&mut self, id: u16, desktop: &mut Desktop, options: &mut Options) -> Outcome {
        let mut outcome = Outcome::Nothing;
        match id {
            OK | APPLY => {
                outcome = if self.apply(options) {
                    // The client opens the window again after that.
                    self.start_over(options);
                    Outcome::Screen
                } else {
                    self.load(options);
                    Outcome::Applied
                };
                if id == OK {
                    self.close(desktop);
                }
            }
            CANCEL | CLOSE => self.close(desktop),
            RESET => {
                if let Some(window) = desktop.window(WINDOW) {
                    window.at = PLACE;
                }
            }
            _ if (PRESET..PRESET + 3).contains(&id) => {
                for (row, values) in PRESETS {
                    self.shown[0][row] = values[usize::from(id - PRESET)];
                }
            }
            _ if (ARROWS..PRESET).contains(&id) => {
                let n = usize::from(id - ARROWS);
                if let Some(row) = self.row(n / 2, false) {
                    self.step(row, n % 2 == 0);
                }
            }
            _ => {}
        }
        self.rebuild(desktop);
        outcome
    }

    fn step(&mut self, row: usize, next: bool) {
        let count = self.count(TABS[self.tab][row].kind);
        if count == 0 {
            return;
        }
        let value = &mut self.shown[self.tab][row];
        *value = value.wrapping_add(if next { 1 } else { count - 1 }) % count;
        if (self.tab, row) == (0, 1) {
            // Also for the full screen the place is that in the list for windows.
            let mut sizes = self.modes.window.iter();
            let at = sizes.position(|&(w, h)| w >= 1024 && h >= 768);
            let (tab, row) = RESOLUTION;
            self.shown[tab][row] = at.unwrap_or(0) as i32;
            self.applied[tab][row] = -1;
        }
    }

    /// True if the screen has to be set up anew.
    fn apply(&self, options: &mut Options) -> bool {
        let mut screen = false;
        for (tab, rows) in self.shown.iter().enumerate() {
            for (row, &value) in rows.iter().enumerate() {
                if value == self.applied[tab][row] {
                    continue;
                }
                if (tab, row) != RESOLUTION {
                    screen |= options.set((tab, row), value);
                    continue;
                }
                let full = options.full_screen();
                let size = if full {
                    &mut options.full
                } else {
                    &mut options.window
                };
                if let Some(&new) = self.modes.list(full).get(value as usize) {
                    screen |= std::mem::replace(size, new) != new;
                }
            }
        }
        screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use winit::keyboard::NamedKey;

    fn open() -> (OptionsUi, Desktop, Options) {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut ui = OptionsUi::new(Rc::new(texts));
        let modes = [(1280, 800), (800, 600), (1920, 1080), (1280, 800)];
        ui.modes = Modes::new(modes.into_iter(), (1512, 982));
        let mut desktop = Desktop::default();
        desktop.size = (1024, 768);
        let options = Options::read(|_, _| None, true);
        ui.toggle(&mut desktop, &options);
        (ui, desktop, options)
    }

    fn click(ui: &mut OptionsUi, d: &mut Desktop, o: &mut Options, x: i32, y: i32) -> Outcome {
        d.mouse_move(42 + x, 64 + y);
        assert!(d.mouse_down());
        ui.follow(d);
        let command = d.mouse_up();
        ui.follow(d);
        command.map_or(Outcome::Nothing, |(window, id)| {
            assert_eq!(window, WINDOW);
            ui.command(id, d, o)
        })
    }

    #[test]
    fn nothing_counts_before_ok() {
        let (mut ui, mut d, mut o) = open();
        // Shadows, one back from the last; then Cancel.
        let shadow = (300, 70 + 5 * 19 + 8);
        click(&mut ui, &mut d, &mut o, shadow.0, shadow.1);
        assert_eq!((ui.shown[0][5], o.shadow()), (1, 2));
        click(&mut ui, &mut d, &mut o, 230, 330);
        assert!(d.window(WINDOW).is_none());
        ui.toggle(&mut d, &o);
        assert_eq!(ui.shown[0][5], 2);
        // It goes round, and Low sets the rest.
        click(&mut ui, &mut d, &mut o, 423, shadow.1);
        assert_eq!(ui.shown[0][5], 0);
        click(&mut ui, &mut d, &mut o, 270, 30);
        assert_eq!(click(&mut ui, &mut d, &mut o, 300, 330), Outcome::Applied);
        assert_eq!((o.shadow(), o.outlines()), (0, false));
        assert!(d.window(WINDOW).is_some());
    }

    #[test]
    fn tabs_sliders_and_the_scroll_bar() {
        let (mut ui, mut d, mut o) = open();
        // The thumb of the slider for inactive windows, at its right end, 50 to the left.
        d.mouse_move(42 + 398, 64 + 71 + 3 * 19 + 6);
        d.mouse_down();
        d.mouse_move(42 + 348, 500);
        ui.follow(&mut d);
        d.mouse_move(42 + 338, 500);
        ui.follow(&mut d);
        assert_eq!(d.mouse_up(), None);
        assert_eq!(ui.shown[0][3], 103);
        // Wheel, only over the rows, then arrow, and beside the thumb.
        d.wheel(2);
        ui.follow(&mut d);
        assert_eq!(ui.scroll[0], 0);
        d.mouse_move(42 + 100, 64 + 200);
        d.wheel(2);
        ui.follow(&mut d);
        assert_eq!(ui.scroll[0], 2);
        assert_eq!(ui.shown[0][3], 103);
        click(&mut ui, &mut d, &mut o, 444, 305);
        assert_eq!(ui.scroll[0], 3);
        click(&mut ui, &mut d, &mut o, 444, 250);
        assert_eq!(ui.scroll[0], 15);
        // The thumb down to the end, past rows with other controls.
        let top = 85 + (214 - 45) * 15 / 48;
        d.mouse_move(42 + 444, 64 + top + 5);
        d.mouse_down();
        for y in [200, 300, 900] {
            d.mouse_move(42 + 444, y);
            ui.follow(&mut d);
        }
        d.mouse_up();
        assert_eq!(ui.scroll[0], 61 - VIEW);
        // Audio has no scroll bar, and the first tab is where it was.
        click(&mut ui, &mut d, &mut o, 140, 50);
        assert_eq!((ui.tab, ui.scroll[2]), (2, 0));
        d.wheel(1);
        ui.follow(&mut d);
        assert_eq!(ui.scroll[2], 0);
        click(&mut ui, &mut d, &mut o, 30, 50);
        assert_eq!((ui.tab, ui.scroll[0]), (0, 61 - VIEW));
    }

    #[test]
    fn the_focus_stays_when_the_rows_move() {
        let (mut ui, mut d, _) = open();
        // Beside the thumb: only the focus. Then one row down, and a key.
        d.mouse_move(42 + 300, 64 + 71 + 3 * 19 + 6);
        d.mouse_down();
        d.mouse_up();
        d.mouse_move(42 + 100, 64 + 200);
        d.wheel(1);
        ui.follow(&mut d);
        d.key_down(NamedKey::ArrowLeft, false);
        ui.follow(&mut d);
        assert_eq!(ui.shown[0][3..5], [254, 255]);
        // From the tabs: OK, Cancel, Apply, then the first arrow to the right.
        d.mouse_move(42 + 30, 64 + 50);
        d.mouse_down();
        d.mouse_up();
        for _ in 0..4 {
            d.key_down(NamedKey::Tab, false);
        }
        let window = d.window(WINDOW).unwrap();
        assert_eq!(window.controls[window.focus].id, ARROWS);
    }

    #[test]
    fn only_sizes_that_the_screen_has() {
        let modes = [(1280, 720), (1280, 800), (1920, 1080)];
        let modes = Modes::new(modes.into_iter(), (1920, 1080));
        let mut o = Options::read(|_, _| None, true);
        for (given, window, full) in [
            ((800, 600), (1024, 768), (1024, 768)),
            ((1280, 9), (1024, 768), (1280, 720)),
            ((1280, 720), (1280, 720), (1280, 720)),
            ((1280, 710), (1024, 768), (1280, 720)),
            ((2560, 1440), (1024, 768), (1920, 1080)),
        ] {
            (o.window, o.full) = (given, given);
            modes.check(&mut o, (1920, 1080));
            assert_eq!((o.window, o.full), (window, full));
        }
    }

    #[test]
    fn full_screen_brings_its_own_sizes() {
        let (mut ui, mut d, mut o) = open();
        assert_eq!(ui.modes.window, [(1024, 768), (1280, 800)]);
        assert_eq!(ui.value(Row::Resolution, 1), "1280x800");
        let y = |row: i32| 70 + 19 * row + 8;
        click(&mut ui, &mut d, &mut o, 423, y(2));
        assert_eq!(click(&mut ui, &mut d, &mut o, 300, 330), Outcome::Screen);
        assert_eq!((o.window, o.full_screen()), ((1280, 800), false));
        click(&mut ui, &mut d, &mut o, 423, y(1));
        assert_eq!(ui.value(Row::Resolution, 2), "1920x1080 32 bit");
        click(&mut ui, &mut d, &mut o, 300, y(2));
        assert_eq!(click(&mut ui, &mut d, &mut o, 150, 330), Outcome::Screen);
        assert_eq!((o.full, o.full_screen()), ((1920, 1080), true));
        assert!(d.window(WINDOW).is_none());
    }
}
