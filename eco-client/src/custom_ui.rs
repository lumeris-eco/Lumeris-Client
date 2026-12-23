//! The window where cubes tell the own partner what to do and when.
//!
//! From eco.exe: `CAICustomSettingWnd` `0x63f800`, its lines `0x643700`, what it draws `0x640fc0`, buttons `0x640b80`, cubes that
//! are dropped `0x642200`, what is typed `0x641730`, which cubes fit `0x63f290`, lists `0x63f560` and `0x642da0`, saving `0x642c20`.

use crate::hud::wrap;
use crate::info::Texts;
use crate::partners::{Book, Cube, Own};
use crate::stock::{self, Deed, Shelf};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet as Page, Slot, Sprite,
    Window, question,
};
use eco_assets::ssp::{Skill, Skills};
use eco_protocol::partner::{self, Sheet};

pub const CUSTOM: u16 = 0x27B0;
/// Asks whether lines that cannot work are saved.
pub const WARNING: u16 = 0x27B1;
const UNDO: u16 = 0x10;
const RESET: u16 = 0x11;
const SAVE: u16 = 0x12;
/// The buttons for the two lists to choose from.
pub const KINDS: u16 = 0x13;
pub const MODES: u16 = 0x16;
const PAGE: u16 = 0x18;
/// These have one for each line.
const UP: u16 = 0x20;
const DOWN: u16 = 0x30;
const BEFORE: u16 = 0x40;
const AFTER: u16 = 0x50;
const SWITCH: u16 = 0x60;
const PERCENT: u16 = 0x70;
const DELAY: u16 = 0x80;
const CONDITION: u16 = 0x90;
const ACTION: u16 = 0xA0;
const CUBES: u16 = 0xB0;
const LINES: u16 = 0xC0;
const LIST: u16 = 0xC1;
const ABOUT: u16 = 0xC2;

const SIZE: (i32, i32) = (933, 446);
const VIEW: usize = 5;
const LISTED: usize = 7;
/// Height of a line, and the edges between the columns.
const STEP: i32 = 44;
const COLUMNS: [i32; 8] = [6, 45, 255, 355, 425, 575, 626, 683];
/// Order of the modes to choose from (`0xc9fae4`), and of the targets (`0xabee20`).
const ORDER: [u8; 8] = [0, 5, 6, 7, 1, 2, 3, 4];
const TARGETS: [u8; 4] = [1, 2, 4, 3];

const WHITE: u32 = u32::MAX;
/// Lines that are switched off and on.
const OFF: u32 = 0xFF80_8080;
const ON: u32 = 0xFF80_0000;
const BOX: u32 = 0xFFAF_9687;
/// Seconds in which the sign of a wrong target appears; a guess, as is its even pace.
const BLINK_SECONDS: f32 = 0.5;

#[derive(Default)]
pub struct Custom {
    /// What is in the window, and what the server has.
    edited: [Sheet; 2],
    saved: [Sheet; 2],
    page: usize,
    /// Known cubes: conditions, actions, active and passive skills, and which of them are listed.
    cubes: [Vec<u32>; 4],
    listed: usize,
    /// The line that the fields begin with, and whether what they show is out of date.
    first: usize,
    stale: bool,
    /// The page that was sent.
    sent: usize,
    time: f32,
}

fn set(cube: u16) -> bool {
    !matches!(cube, 0 | 0xFFFF)
}

/// Numbers of its lines, the ones the server has not given yet too.
fn lines(own: &Own, page: usize) -> usize {
    usize::from(own.basic.lines[page]).clamp(VIEW, 10)
}

fn swap(sheet: &mut Sheet, a: usize, b: usize) {
    sheet.conditions.swap(a, b);
    sheet.percent.swap(a, b);
    sheet.target.swap(a, b);
    sheet.actions.swap(a, b);
    sheet.delays.swap(a, b);
    if (sheet.on >> a ^ sheet.on >> b) & 1 != 0 {
        sheet.on ^= 1 << a | 1 << b;
    }
}

/// Whether a skill can be for this target.
fn aims(skill: &Skill, target: u8) -> bool {
    let flag = |bit: u32, targets: u8| match skill.flags & bit {
        0 => 0,
        _ => targets,
    };
    let can = match skill.target {
        1 => 4,
        2..=4 => flag(0x40, 0x16) | flag(0x10, 8) | flag(8, 0x16) | flag(0x200, 0x12),
        _ => 0,
    };
    can >> target & 1 != 0
}

/// Whether the partner can have this cube on that side of a line, or the number of the text that says why not.
fn fits(cube: &Cube, action: bool, own: &Own, system: u32) -> Result<(), u8> {
    let basic = &own.basic;
    match () {
        () if (cube.kind > 0) != action => Err(0),
        () if u32::from(basic.rank) < cube.rank => Err(1),
        () if u32::from(basic.reborn) < cube.reborn => Err(0),
        () if u32::from(basic.trust) < cube.trust => Err(2),
        () if cube.system != 0 && cube.system != system => Err(0),
        () => Ok(()),
    }
}

/// However it closes, the server is told (`0x640f30`).
pub fn close(desktop: &mut Desktop) -> Option<Deed> {
    desktop.take(CUSTOM)?;
    desktop.close(WARNING);
    Some(Deed::Send(partner::CLOSE_CUSTOM.to_vec()))
}

impl Custom {
    /// The server has told all of it, which opens the window.
    pub fn told(
        &mut self,
        mut sheets: [Sheet; 2],
        cubes: [Vec<u32>; 4],
        book: &Book,
        desktop: &mut Desktop,
        texts: &Texts,
    ) {
        for sheet in &mut sheets {
            tidy(sheet, book);
        }
        if desktop.window(CUSTOM).is_some() {
            // One of them was forgotten.
            let gone = self.cubes.iter().flatten().copied();
            let gone: Vec<u32> = gone
                .filter(|c| !cubes.iter().any(|list| list.contains(c)))
                .collect();
            for cube in gone {
                self.forget(cube as u16);
            }
            (self.saved, self.cubes) = (sheets, cubes);
            return;
        }
        *self = Self {
            edited: sheets.clone(),
            saved: sheets,
            cubes,
            ..Default::default()
        };
        desktop.open(Window {
            id: CUSTOM,
            at: ((desktop.size.0 - SIZE.0) / 2, (desktop.size.1 - SIZE.1) / 2),
            size: SIZE,
            title: Some(texts.get("GAME_AICUSTOMSETTINGWND_TITTLE").to_owned()),
            ..Default::default()
        });
    }

    /// Takes a cube out of all lines (`0x63f360`).
    pub fn forget(&mut self, cube: u16) {
        for sheet in &mut self.edited {
            for i in 0..10 {
                if sheet.conditions[i] == cube {
                    clear(sheet, i, false);
                }
                if sheet.actions[i] == cube {
                    clear(sheet, i, true);
                }
            }
        }
    }

    /// The number of the page that the server has just saved.
    pub fn saved_page(&self) -> usize {
        self.sent
    }

    /// Rows of a list to choose from, by the button for it.
    pub fn choices(control: u16, texts: &Texts) -> Vec<String> {
        let get = |name: &str, i: u8| texts.get(&format!("GAME_AICUSTOMSETTINGWND_{name}{i}"));
        match control {
            KINDS => (0..4).map(|i| get("CUBE", i).to_owned()).collect(),
            _ => ORDER.map(|i| get("SIMPLE", i).to_owned()).into(),
        }
    }

    pub fn choose(&mut self, control: u16, row: usize, desktop: &mut Desktop) {
        match control {
            KINDS => self.listed = row.min(3),
            _ => self.edited[self.page].basic = ORDER[row.min(7)],
        }
        let bar = if control == KINDS { LIST } else { ABOUT };
        top(desktop, bar);
    }

    fn save(&mut self, slot: u32) -> Deed {
        self.sent = self.page;
        self.saved[self.page] = self.edited[self.page].clone();
        let packet = partner::save_custom(slot, self.page as u8, &self.edited[self.page]);
        Deed::Send(packet)
    }

    pub fn command(
        &mut self,
        control: u16,
        own: &Own,
        desktop: &mut Desktop,
        shelf: &Shelf,
        skills: &Skills,
        text: &Text,
    ) -> Option<Deed> {
        let book = &shelf.tables.pets;
        self.typed(desktop, book);
        let first = desktop.window(CUSTOM)?.scrolled(LINES);
        let line = first + usize::from(control % 16);
        let sheet = &mut self.edited[self.page];
        match control {
            CLOSE => return close(desktop),
            UNDO => *sheet = self.saved[self.page].clone(),
            RESET => {
                *sheet = Sheet {
                    conditions: [0xFFFF; 10],
                    actions: [0xFFFF; 10],
                    target: [1; 10],
                    ..Default::default()
                };
            }
            SAVE => {
                if (0..10).any(|i| wrong(sheet, i, book, skills)) {
                    let line = shelf.texts.get("GAME_AICUSTOMSETTINGWND_TARGET_WARNING");
                    let line = line.replace("$r", "\n");
                    desktop.open(question(WARNING, &line, text, desktop.size));
                    return None;
                }
                return Some(self.save(own.basic.slot));
            }
            PAGE..UP => {
                let page = usize::from(control - PAGE).min(1);
                if page != self.page {
                    // What was not saved is lost.
                    *sheet = self.saved[self.page].clone();
                    self.page = page;
                    top(desktop, LINES);
                }
            }
            _ if line > 9 => {}
            UP..DOWN if line > 0 => swap(sheet, line, line - 1),
            DOWN..BEFORE if line + 1 < lines(own, self.page) => swap(sheet, line, line + 1),
            BEFORE..SWITCH => {
                let now = TARGETS.iter().position(|t| *t == sheet.target[line]);
                let by = if control < AFTER { 3 } else { 1 };
                sheet.target[line] = TARGETS[(now.unwrap_or(0) + by) % 4];
            }
            SWITCH..PERCENT => {
                if set(sheet.conditions[line]) && set(sheet.actions[line]) {
                    sheet.on ^= 1 << line;
                } else {
                    let line = shelf.texts.get("GAME_AICUSTOMSETTINGWND_SLOT_ERR2");
                    return Some(Deed::Line(line.to_owned()));
                }
            }
            _ => {}
        }
        None
    }

    /// The answer to the question whether it is saved all the same.
    pub fn answered(&mut self, control: u16, own: &Own, desktop: &mut Desktop) -> Option<Deed> {
        desktop.close(WARNING);
        (control == OK).then(|| self.save(own.basic.slot))
    }

    /// Numbers that are being typed count at once.
    fn typed(&mut self, desktop: &mut Desktop, book: &Book) {
        let Some(window) = desktop.window(CUSTOM) else {
            return;
        };
        let Some(id) = window.focused_id() else {
            return;
        };
        let Some(Kind::Input(input)) = window.control(id).map(|c| &mut c.kind) else {
            return;
        };
        let line = self.first + usize::from(id % 16);
        let Ok(number) = input.text().parse::<u16>() else {
            return;
        };
        let sheet = &mut self.edited[self.page];
        if line > 9 {
            return;
        }
        if (DELAY..CONDITION).contains(&id) {
            sheet.delays[line] = number;
        } else if (PERCENT..DELAY).contains(&id) && cube(sheet.conditions[line], book).is_some() {
            if number > 100 {
                input.set("100");
            }
            sheet.percent[line] = number.min(100) as u8;
        }
    }

    /// Takes cubes that were let go of. Those of the lines are numbered with their place, see [`mark`].
    pub fn mouse(&mut self, own: &Own, desktop: &mut Desktop, shelf: &Shelf) -> Option<Deed> {
        self.typed(desktop, &shelf.tables.pets);
        let drop = desktop.dropped.take_if(|d| d.from == CUSTOM)?;
        self.stale = true;
        let (cursor, window) = (desktop.cursor, desktop.window(CUSTOM)?);
        let (x, y) = (cursor.0 - window.at.0, cursor.1 - window.at.1);
        // Anywhere in the two columns with cubes, which reach a bit over the edges of a line.
        let columns = (45..256).contains(&x) || (425..576).contains(&x);
        let row = (0..VIEW as i32).find(|i| (114 + STEP * i..161 + STEP * i).contains(&y));
        let to = row.filter(|_| columns);
        let to = to.map(|i| window.scrolled(LINES) + i as usize);
        let (id, from) = ((drop.item & 0xFFFF) as u16, (drop.item >> 16) as usize);
        let tables = shelf.tables;
        let known = cube(id, &tables.pets)?;
        let sheet = &mut self.edited[self.page];
        let Some(to) = to.filter(|to| *to < 10) else {
            if let Some(from) = from.checked_sub(1) {
                clear(sheet, from / 2, from % 2 != 0);
            }
            return None;
        };
        if known.kind > 2 {
            return None;
        }
        let action = known.kind > 0;
        let worn = shelf.bag.worn(crate::partners::PLACE)?;
        let info = tables.items.get(&worn.kind);
        let info = info.and_then(|r| tables.pets.partner(r.pet))?;
        if let Err(n) = fits(known, action, own, info.system) {
            let line = format!("GAME_AICUSTOMSETTINGWND_SLOT_SETERR{n}");
            return Some(Deed::Line(shelf.texts.get(&line).to_owned()));
        }
        let Some(from) = from.checked_sub(1).map(|from| from / 2) else {
            let place = if action {
                &mut sheet.actions[to]
            } else {
                &mut sheet.conditions[to]
            };
            *place = id;
            tidy(sheet, &tables.pets);
            return None;
        };
        if from == to {
            return None;
        }
        if action {
            sheet.actions.swap(from, to);
            sheet.delays.swap(from, to);
        } else {
            sheet.conditions.swap(from, to);
            sheet.percent.swap(from, to);
            sheet.target.swap(from, to);
        }
        if !set(if action {
            sheet.actions[from]
        } else {
            sheet.conditions[from]
        }) {
            clear(sheet, from, action);
        }
        tidy(sheet, &tables.pets);
        None
    }

    pub fn update(&mut self, dt: f32) {
        self.time = (self.time + dt) % (2.0 * BLINK_SECONDS);
    }

    pub fn prepare(
        &mut self,
        own: &Own,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        skills: &Skills,
        painter: &Painter,
    ) {
        let pressed = desktop.pressed();
        let Some(window) = desktop.window(CUSTOM) else {
            return;
        };
        let (tables, texts, small) = (shelf.tables, shelf.texts, &painter.small);
        let book = &tables.pets;
        let get = |name: &str| texts.get(&format!("GAME_AICUSTOMSETTINGWND_{name}"));
        // All fixed texts are moved by this in their fields.
        let write = |(x, y): (i32, i32), font, line: &str, color, shadow| {
            Art::Text(font, (x + 4, y + 4), line.to_owned(), color, shadow)
        };
        let middle = |[l, t, r, b]: [i32; 4], font, line: &str, shadow| {
            let letters = painter.font(font);
            let x = (l + r - letters.width(line)) / 2;
            let y = (t + b - letters.line()) / 2;
            Art::Text(font, (x, y), line.to_owned(), WHITE, shadow)
        };
        let across = Sprite(Page::Frames, [16, 84, 16, 16]);
        let upright = Sprite(Page::Frames, [32, 84, 16, 16]);
        let mut art = vec![
            write((5, 16), Font::Usual, get("NAME0"), BROWN, false),
            write((695, 16), Font::Usual, get("NAME1"), BROWN, false),
            write((25, 343), Font::Usual, get("NAME2"), BROWN, false),
            Art::Stretch(across, [1, 60, SIZE.0 - 1, 76]),
            Art::Stretch(upright, [704, 61, 720, 445]),
        ];
        let button = |id, rect, from| Control::button(id, rect, Page::Part30, from);
        let mut controls = vec![stock::cross(SIZE.0)];
        for (i, v) in [43, 103].into_iter().enumerate() {
            let tab = button(PAGE + i as u16, [1 + 97 * i as i32, 41, 97, 20], (159, v));
            let look = i32::from(self.page == i);
            let tab = tab.looks([look, look, look, 1, 2]);
            controls.push(tab.when(i == 0 || own.basic.second));
        }
        for (id, x, v, down) in [(UNDO, 403, 163, 44), (RESET, 497, 203, 134)] {
            let rect = [x, 70, 90, 20];
            controls.push(match pressed == Some((CUSTOM, id)) {
                true => Control::button(id, rect, Page::Part27, (down, 23)).looks([0; 5]),
                false => button(id, rect, (166, v)).looks([0; 5]),
            });
        }
        controls.push(button(SAVE, [536, 400, 127, 37], (0, 34)).looks([0, 0, 0, 1, 0]));
        for (i, edges) in COLUMNS.windows(2).enumerate() {
            let (l, r) = (edges[0], edges[1] + 1);
            for (u, w, from, to) in [(0, 8, l, l + 8), (8, 4, l + 8, r - 20), (58, 20, r - 20, r)] {
                let part = Sprite(Page::Buttons2, [u, 170, w, 17]);
                art.push(Art::Stretch(part, [from, 98, to, 116]));
            }
            let name = get(&format!("SLOT_TEXTBTN{i}")).to_owned();
            art.push(middle([l, 98, r, 116], Font::Small, &name, false));
        }

        let sheet = &self.edited[self.page];
        let rows = lines(own, self.page);
        let first = window.scrolled(LINES).min(rows - VIEW);
        // The field that is typed in gets the number of its new line too (`0x641730`).
        let typing = window.focused_id();
        if first != self.first || self.stale {
            window.focus = usize::MAX;
        }
        (self.first, self.stale) = (first, false);
        let mut over = Vec::new();
        for i in 0..VIEW {
            let (line, n, y) = (first + i, i as u16, STEP * i as i32);
            let on = sheet.on >> line & 1 != 0;
            let row = [COLUMNS[0], 116 + y, COLUMNS[7], 161 + y];
            art.push(Art::Fill(row, if on { ON } else { OFF }));
            // The colour of the lines around the fields is a guess.
            art.push(Art::Fill([row[0], row[1], row[2], row[1] + 1], BOX));
            let number = (line + 1).to_string();
            art.push(middle(
                [10, 132 + y, 24, 146 + y],
                Font::Usual,
                &number,
                true,
            ));
            let arrow = |id, x, y, u, can| {
                let arrow = Control::button(id, [x, y, 14, 14], Page::Buttons, (u, 136));
                arrow.looks([0, 1, 4, 3, 2]).when(can)
            };
            controls.push(arrow(UP + n, 28, 123 + y, 224, line > 0));
            controls.push(arrow(DOWN + n, 28, 141 + y, 238, line + 1 < rows));
            let when = cube(sheet.conditions[line], book);
            let free = when.is_some_and(|c| c.free);
            controls.push(arrow(BEFORE + n, 410, 123 + y, 224, free));
            controls.push(arrow(AFTER + n, 410, 141 + y, 238, free));

            let sides = [
                (CONDITION + n, sheet.conditions[line], 50, 170),
                (ACTION + n, sheet.actions[line], 430, 110),
            ];
            for (side, (id, cube_id, x, width)) in sides.into_iter().enumerate() {
                let mark = (2 * line + side + 1) as u32;
                let place = place(cube_id, mark, shelf);
                controls.push(slot(id, x, 122 + y, place));
                if let Some(cube) = cube(cube_id, book) {
                    let name = small.shorten(&cube.name, width);
                    let at = (x + 33, 130 + y);
                    art.push(write(at, Font::Small, &name, WHITE, true));
                    let rect = [x + 33, 130 + y, x + 33 + width, 146 + y];
                    controls.push(tip(rect, &cube.name));
                }
            }
            let percent = match when {
                Some(cube) if !cube.free => cube.percent,
                _ => sheet.percent[line],
            };
            let mut edit = |id, x: i32, value: u16, can| {
                let rect = [x, 128 + y, x + 30, 144 + y];
                if can {
                    art.push(Art::Dark([x - 2, 129 + y, x + 27, 145 + y]));
                    let mut input = Input::plain(3, small);
                    (input.digits, input.bare) = (true, true);
                    input.set(&value.to_string());
                    let kind = Kind::Input(input);
                    controls.push(Control { id, rect, kind });
                } else {
                    let line = value.to_string();
                    let at = (x + 27 - small.width(&line), 134 + y);
                    art.push(Art::Text(Font::Small, at, line, WHITE, false));
                }
            };
            edit(PERCENT + n, 260, percent.into(), free);
            let can = set(sheet.actions[line]);
            edit(DELAY + n, 580, sheet.delays[line], can);
            let terms = match when.is_some_and(|c| c.more) {
                true => "TERMS1",
                false => "TERMS0",
            };
            art.push(write((287, 130 + y), Font::Small, get(terms), WHITE, true));
            let target = match when {
                Some(cube) if !cube.free => cube.target,
                Some(_) => sheet.target[line],
                None => 1,
            };
            let name = get(&format!("TARGET{target}")).to_owned();
            art.push(write((356, 130 + y), Font::Small, &name, WHITE, true));
            let second = texts.get("MISC_SECOND");
            art.push(write((607, 130 + y), Font::Small, second, WHITE, true));
            if wrong(sheet, line, book, skills) {
                let part = (self.time / BLINK_SECONDS - 1.0).abs();
                let color = ((part * 255.0) as u32) << 24 | 0x00FF_FFFF;
                let sign = Sprite(Page::Menu2, [84, 0, 30, 30]);
                over.push(Art::Tint(sign, (375, 123 + y), color));
            }
            let u = if on { 144 } else { 199 };
            let switch = button(SWITCH + n, [627, 117 + y, 55, 43], (u, 0));
            // The other of the two while it is held down.
            let other = if on { 10 } else { -10 };
            controls.push(switch.looks([0, 0, 0, other, 0]));
        }
        let end = 116 + STEP * VIEW as i32 + 1;
        art.push(Art::Fill([COLUMNS[0], end - 1, COLUMNS[7], end], BOX));
        for x in COLUMNS {
            art.push(Art::Fill([x, 116, x + 1, end], BOX));
        }

        let down = |id, x, y| {
            let down = Control::button(id, [x, y, 20, 20], Page::Arrows, (226, 160));
            down.looks([0, 1, 0, 3, 2])
        };
        let kind = get(&format!("CUBE{}", self.listed)).to_owned();
        art.push(Art::Fill([700, 40, 904, 60], BOX));
        art.push(write((702, 38), Font::Usual, &kind, WHITE, false));
        controls.push(down(KINDS, 908, 40));
        let list = &self.cubes[self.listed];
        let from = window.scrolled(LIST).min(list.len().saturating_sub(LISTED));
        for i in 0..LISTED {
            let y = 50 * i as i32;
            let id = list.get(from + i).map_or(0, |id| *id as u16);
            let place = place(id, 0, shelf);
            controls.push(slot(CUBES + i as u16, 709, 78 + y, place));
            if let Some(cube) = cube(id, book) {
                let name = small.shorten(&cube.name, 160);
                art.push(write((746, 86 + y), Font::Small, &name, BROWN, false));
                controls.push(tip([746, 86 + y, 912, 102 + y], &cube.name));
            }
        }

        art.push(Art::Fill([27, 364, 278, 382], BOX));
        art.push(Art::Fill([27, 392, 252, 436], BOX));
        let mode = get(&format!("SIMPLE{}", sheet.basic)).to_owned();
        art.push(write((25, 362), Font::Usual, &mode, WHITE, true));
        controls.push(down(MODES, 282, 364));
        let about = get(&format!("DETAIL{}", sheet.basic)).replace("$r", "\n");
        let about = wrap(&about, 221, small);
        let above = window.scrolled(ABOUT).min(about.len().saturating_sub(3));
        for (line, y) in about.iter().skip(above).take(3).zip([392, 404, 416]) {
            art.push(Art::Text(Font::Small, (27, y), line.clone(), WHITE, false));
        }
        for (id, rect, rows, view, first) in [
            (LINES, [685, 116, 701, 336], rows, VIEW, first),
            (LIST, [912, 78, 928, 412], list.len(), LISTED, from),
            (ABOUT, [255, 390, 271, 434], about.len(), 3, above),
        ] {
            let kind = Kind::Scroll { rows, view, first };
            controls.push(Control { id, rect, kind });
        }
        (window.art, window.over) = (art, over);
        window.refill(controls);
        if let Some(id) = typing {
            window.focus_on(id);
        }
    }
}

fn cube(id: u16, book: &Book) -> Option<&Cube> {
    book.cubes.get(&u32::from(id)).filter(|_| set(id))
}

/// A cube that can be dragged. `mark`: 0 in the list, else its line and side.
fn place(id: u16, mark: u32, shelf: &mut Shelf) -> Slot {
    let tables = shelf.tables;
    let mut place = Slot::default();
    if let Some(cube) = cube(id, &tables.pets) {
        place = shelf.slot(&stock::as_new(cube.item, tables), true);
        (place.item, place.count) = (Some(mark << 16 | u32::from(id)), 0);
    }
    place.frame = Some(Sprite(Page::Frames, [104, 0, 36, 36]));
    place
}

fn slot(id: u16, x: i32, y: i32, slot: Slot) -> Control {
    Control {
        id,
        rect: [x, y, x + 34, y + 34],
        kind: Kind::Slot(slot),
    }
}

fn tip(rect: [i32; 4], tip: &str) -> Control {
    Control {
        id: 0,
        rect,
        kind: Kind::Tip(tip.to_owned()),
    }
}

/// Back to the first row.
fn top(desktop: &mut Desktop, bar: u16) {
    let control = desktop.window(CUSTOM).and_then(|w| w.control(bar));
    if let Some(Kind::Scroll { first, .. }) = control.map(|c| &mut c.kind) {
        *first = 0;
    }
}

fn clear(sheet: &mut Sheet, line: usize, action: bool) {
    let i = line.min(9);
    if action {
        (sheet.actions[i], sheet.delays[i]) = (0xFFFF, 0);
    } else {
        (sheet.conditions[i], sheet.percent[i], sheet.target[i]) = (0xFFFF, 0, 1);
    }
    sheet.on &= !(1 << i);
}

/// A line works only with both cubes, and its target is that of the condition if there is no choice.
fn tidy(sheet: &mut Sheet, book: &Book) {
    for i in 0..10 {
        match cube(sheet.conditions[i], book) {
            Some(cube) if !cube.free => sheet.target[i] = cube.target,
            Some(_) if TARGETS.contains(&sheet.target[i]) => {}
            _ => sheet.target[i] = 1,
        }
        if !set(sheet.conditions[i]) || !set(sheet.actions[i]) {
            sheet.on &= !(1 << i);
        }
    }
}

/// Whether the skill of a line cannot be for its target.
fn wrong(sheet: &Sheet, line: usize, book: &Book, skills: &Skills) -> bool {
    let both = cube(sheet.conditions[line], book).zip(cube(sheet.actions[line], book));
    both.is_some_and(|(_, action)| {
        let skill = skills.get(&(action.skill as u16, 1));
        skill.is_some_and(|skill| !aims(skill, sheet.target[line]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::partners::{Cube, Own};
    use eco_protocol::partner::Basic;

    fn book() -> Book {
        let cube = |kind, free, skill| Cube {
            kind,
            free,
            skill,
            target: 3,
            rank: 5,
            ..Default::default()
        };
        let cubes = [cube(0, true, 0), cube(0, false, 0), cube(2, false, 7)];
        let mut book = Book::default();
        book.cubes.extend((1..).zip(cubes));
        book
    }

    #[test]
    fn lines_move_and_switch() {
        let mut sheet = Sheet {
            conditions: [1, 2, 0, 0, 0, 0, 0, 0, 0, 0],
            actions: [3, 3, 3, 0, 0, 0, 0, 0, 0, 0],
            on: 0b111,
            ..Default::default()
        };
        tidy(&mut sheet, &book());
        // The third has no condition; the second one has the target of its cube.
        assert_eq!(
            (sheet.on, sheet.target[..3].to_vec()),
            (0b11, vec![1, 3, 1])
        );
        swap(&mut sheet, 1, 2);
        assert_eq!((sheet.on, sheet.conditions[2]), (0b101, 2));
        clear(&mut sheet, 0, true);
        assert_eq!((sheet.on, sheet.actions[0]), (0b100, 0xFFFF));
    }

    /// A number that has the keys belongs to its line, not to its place in the window.
    #[test]
    fn numbers_stay_with_their_lines() {
        let data = std::path::Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let painter = Painter::open(&renderer, data).unwrap();
        let loader = crate::actor::Loader::start(data.into());
        let (mut stock, bag) = (Default::default(), Default::default());
        let mut shelf = Shelf {
            bag: &bag,
            stock: &mut stock,
            tables: &tables,
            texts: &texts,
            loader: &loader,
            wearer: Default::default(),
        };
        let own = Own {
            basic: Basic {
                lines: [10; 2],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let book = &tables.pets;
        let action = *book.cubes.iter().find(|(_, c)| c.kind == 1).unwrap().0 as u16;
        let delays: [u16; 10] = std::array::from_fn(|i| 10 * (i as u16 + 1));
        let sheet = Sheet {
            actions: [action; 10],
            delays,
            ..Default::default()
        };
        let mut custom = Custom::default();
        let sheets = [sheet.clone(), sheet];
        custom.told(sheets, Default::default(), book, &mut desktop, &texts);
        let skills = Skills::default();
        custom.prepare(&own, &mut desktop, &mut shelf, &skills, &painter);
        let window = desktop.window(CUSTOM).unwrap();
        window.focus_on(DELAY);
        let at = window.at;
        // The button for the modes is not taken for the lock of a title.
        desktop.mouse_move(at.0 + 290, at.1 + 372);
        desktop.mouse_down();
        assert_eq!(desktop.mouse_up(), Some((CUSTOM, MODES)));
        desktop.window(CUSTOM).unwrap().focus_on(DELAY);
        desktop.mouse_move(at.0 + 300, at.1 + 200);
        for _ in 0..3 {
            desktop.wheel(1);
            custom.mouse(&own, &mut desktop, &shelf);
            custom.prepare(&own, &mut desktop, &mut shelf, &skills, &painter);
        }
        assert_eq!(custom.edited[0].delays, delays);
        desktop.key_down(winit::keyboard::NamedKey::Backspace, false);
        custom.mouse(&own, &mut desktop, &shelf);
        assert_eq!(custom.edited[0].delays[..5], [10, 20, 30, 4, 50]);
        assert!(close(&mut desktop).is_some());
        assert!(close(&mut desktop).is_none());
    }

    #[test]
    fn cubes_that_fit() {
        let own = |rank| Own {
            basic: Basic {
                rank,
                ..Default::default()
            },
            ..Default::default()
        };
        let book = book();
        assert_eq!(fits(&book.cubes[&1], false, &own(5), 0), Ok(()));
        assert_eq!(fits(&book.cubes[&1], true, &own(5), 0), Err(0));
        assert_eq!(fits(&book.cubes[&3], true, &own(4), 0), Err(1));
    }
}
